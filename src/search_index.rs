//! A disposable, session-bound index. Only the SDK persists message history.
use super::*;
use matrix_sdk::event_cache::RoomEventCacheGenericUpdate;
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::broadcast::{Receiver, error::TryRecvError};

#[derive(Clone, uniffi::Record)]
pub struct SearchHit {
    pub room: String,
    pub event: String,
    pub sender: String,
    pub timestamp: u64,
    pub media: Option<MediaKind>,
    pub preview: String,
}

impl SearchHit {
    fn key(&self) -> (u64, &str, &str) {
        (self.timestamp, &self.room, &self.event)
    }
}

struct Entry {
    hit: SearchHit,
    text: String,
}

impl Entry {
    fn new(room: &str, post: Post) -> Self {
        let mut text = post.body;
        if let Some(name) = post.filename
            && name != text
        {
            text = format!("{name} · {text}");
        }
        let preview = post
            .protection
            .chat_preview(&text)
            .chars()
            .take(180)
            .collect();
        Self {
            hit: SearchHit {
                room: room.into(),
                event: post.id,
                sender: post.sender,
                timestamp: post.timestamp,
                media: post.media,
                preview,
            },
            text: text.to_lowercase(),
        }
    }
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.text.capacity()
            + self.hit.preview.capacity()
            + self.hit.room.capacity()
            + self.hit.event.capacity()
            + self.hit.sender.capacity()
    }
}

pub struct SearchIndex {
    owner: Weak<Session>,
    updates: Option<Receiver<RoomEventCacheGenericUpdate>>,
    rooms: HashMap<String, Vec<Entry>>,
    blocked: std::collections::BTreeSet<ruma::OwnedUserId>,
}

impl SearchIndex {
    pub fn new(session: &Arc<Session>) -> Self {
        Self {
            owner: Arc::downgrade(session),
            updates: session
                .client
                .event_cache()
                .map(|cache| cache.subscribe_to_room_generic_updates()),
            rooms: HashMap::new(),
            blocked: Default::default(),
        }
    }

    pub fn retain_rooms(&mut self, allowed: &std::collections::HashSet<&str>) {
        self.rooms.retain(|id, _| allowed.contains(id.as_str()));
    }

    fn invalidate(&mut self) {
        let Some(updates) = &mut self.updates else {
            self.rooms.clear();
            return;
        };
        loop {
            match updates.try_recv() {
                Ok(update) => {
                    self.rooms.remove(update.room_id.as_str());
                }
                Err(TryRecvError::Empty) => break,
                Err(_) => {
                    self.rooms.clear();
                    break;
                }
            }
        }
    }

    /// The extra match signals that another page is available.
    pub fn search(
        &mut self,
        session: &Arc<Session>,
        rooms: &[String],
        query: &str,
        before: Option<&SearchHit>,
        mut include: impl FnMut(&SearchHit) -> bool,
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<SearchHit>, ChatError> {
        if !self.owner.ptr_eq(&Arc::downgrade(session)) {
            return Err(ChatError::Login);
        }
        self.invalidate();
        let blocked = organize::blocked_users(&session.client);
        if self.blocked != blocked {
            self.rooms.clear();
            self.blocked = blocked;
        }
        let mut budget = (32usize * 1024 * 1024)
            .saturating_sub(self.rooms.values().flatten().map(Entry::bytes).sum());
        let term = query.trim().to_lowercase();
        let mut hits = BTreeMap::new();
        let mut collect = |entry: &Entry| {
            let h = &entry.hit;
            if before.is_some_and(|cursor| h.key() >= cursor.key())
                || !include(h)
                || !entry.text.contains(&term)
            {
                return;
            }
            hits.insert((h.timestamp, h.room.clone(), h.event.clone()), h.clone());
            if hits.len() > timeline::PAGE + 1 {
                hits.pop_first();
            }
        };
        for id in rooms {
            if cancelled() {
                return Err(ChatError::Cancelled);
            }
            let Ok(room) = session.joined(id) else {
                self.rooms.remove(id);
                continue;
            };
            if room.is_space() {
                continue;
            }
            if let Some(entries) = self.rooms.get(id) {
                let end = before.map_or(entries.len(), |cursor| {
                    entries.partition_point(|entry| entry.hit.key() < cursor.key())
                });
                for entry in entries[..end].iter().rev() {
                    if cancelled() {
                        return Err(ChatError::Cancelled);
                    }
                    collect(entry);
                }
                continue;
            }
            let timeline = Timeline::new(session.clone(), id.clone());
            let mut entries = Vec::new();
            let mut size = 0;
            session.runtime.block_on(timeline.scan(|post, _| {
                if cancelled() {
                    return true;
                }
                if post.undecrypted {
                    return false;
                }
                let entry = Entry::new(id, post);
                collect(&entry);
                size += entry.bytes();
                // Over-budget rooms are searched in full but never partially cached.
                if size <= budget {
                    entries.push(entry);
                }
                false
            }))?;
            if cancelled() {
                return Err(ChatError::Cancelled);
            }
            if size <= budget && !entries.is_empty() && self.updates.is_some() {
                entries.sort_unstable_by(|a, b| a.hit.key().cmp(&b.hit.key()));
                budget -= size;
                self.rooms.insert(id.clone(), entries);
            }
        }
        Ok(hits.into_values().rev().collect())
    }
}

pub struct ServerPage {
    pub hits: Vec<(SearchHit, ArchiveHit)>,
    pub next: Option<String>,
}

impl Session {
    pub fn search_names(
        &self,
        senders: &HashMap<String, String>,
        cancelled: impl Fn() -> bool,
    ) -> HashMap<String, String> {
        self.runtime.block_on(async {
            let mut names = HashMap::new();
            for (sender, id) in senders {
                if cancelled() {
                    break;
                }
                if let Ok(room) = self.joined(id)
                    && let Ok(user) = <&UserId>::try_from(sender.as_str())
                    && let Ok(Some(member)) = room.get_member_no_sync(user).await
                {
                    names.insert(sender.clone(), member.name().to_owned());
                }
            }
            names
        })
    }

    pub fn search_server(
        &self,
        query: String,
        rooms: &[String],
        next: Option<String>,
    ) -> Result<ServerPage, ChatError> {
        use matrix_sdk::ruma::api::client::search::search_events::v3::*;
        let allowed: Vec<_> = rooms
            .iter()
            .filter_map(|id| self.joined(id).ok())
            .filter(|r| {
                !r.is_space()
                    && !r.encryption_state().is_unknown()
                    && !r.encryption_state().is_encrypted()
            })
            .map(|r| r.room_id().to_owned())
            .collect();
        if allowed.is_empty() || query.trim().is_empty() {
            return Ok(ServerPage {
                hits: vec![],
                next: None,
            });
        }
        let mut criteria = Criteria::new(query);
        criteria.filter.rooms = Some(allowed.clone());
        criteria.filter.limit = Some(50u32.into());
        criteria.order_by = Some(OrderBy::Recent);
        criteria.event_context.before_limit = 0u32.into();
        criteria.event_context.after_limit = 6u32.into();
        let mut categories = Categories::new();
        categories.room_events = Some(criteria);
        let mut request = Request::new(categories);
        request.next_batch = next;
        let response = self
            .runtime
            .block_on(async { self.client.send(request).await })
            .map_err(|_| ChatError::Network)?;
        let results = response.search_categories.room_events;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let mut hits = Vec::new();
        let blocked = organize::blocked_users(&self.client);
        for row in results.results {
            let Some(event) = row.result.and_then(|raw| raw.deserialize().ok()) else {
                continue;
            };
            let id = event.room_id().to_owned();
            if !allowed.contains(&id) || blocked.contains(event.sender()) {
                continue;
            }
            let mut edits = edits::Edits::default();
            let mut posts: Vec<_> = row
                .context
                .events_after
                .into_iter()
                .rev()
                .filter_map(|raw| raw.deserialize().ok())
                .filter(|e| e.room_id() == id && !blocked.contains(e.sender()))
                .filter_map(|e| edits.project(e.into(), me))
                .collect();
            posts.reverse();
            let Some(item) = edits.project(event.into(), me) else {
                continue;
            };
            if item.undecrypted {
                continue;
            }
            let hit = Entry::new(id.as_str(), item.clone()).hit;
            posts.insert(0, item);
            hits.push((
                hit.clone(),
                ArchiveHit {
                    target: hit.event,
                    posts,
                },
            ));
        }
        Ok(ServerPage {
            hits,
            next: results.next_batch,
        })
    }
}

#[derive(Clone, uniffi::Record)]
pub struct HistoryQuery {
    pub text: String,
    pub author: String,
    pub since: Option<u64>,
    pub until: Option<u64>,
    pub files_only: bool,
}

impl HistoryQuery {
    fn filter(&self) -> impl Fn(&SearchHit) -> bool {
        let author = self.author.trim().to_lowercase();
        move |hit| {
            (!self.files_only || hit.media.is_some())
                && self.since.is_none_or(|start| hit.timestamp >= start)
                && self.until.is_none_or(|end| hit.timestamp < end)
                && (author.is_empty() || hit.sender.to_lowercase().contains(&author))
        }
    }
}

#[derive(uniffi::Record)]
pub struct HistoryPage {
    pub hits: Vec<SearchHit>,
    pub contexts: HashMap<String, ArchiveHit>,
    pub more: bool,
    pub next: Option<String>,
}

#[derive(uniffi::Object)]
pub struct HistorySearch {
    index: Mutex<SearchIndex>,
    cancelled: AtomicBool,
}

#[uniffi::export]
impl HistorySearch {
    #[uniffi::constructor]
    pub fn new(session: Arc<Session>) -> Arc<Self> {
        Arc::new(Self {
            index: Mutex::new(SearchIndex::new(&session)),
            cancelled: AtomicBool::new(false),
        })
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn local(
        &self,
        rooms: Vec<String>,
        query: HistoryQuery,
        before: Option<SearchHit>,
    ) -> Result<HistoryPage, ChatError> {
        let mut index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let session = index.owner.upgrade().ok_or(ChatError::Login)?;
        let mut hits = index.search(
            &session,
            &rooms,
            &query.text,
            before.as_ref(),
            query.filter(),
            || self.cancelled.load(Ordering::Relaxed),
        )?;
        let more = hits.len() > timeline::PAGE;
        hits.truncate(timeline::PAGE);
        Ok(HistoryPage {
            hits,
            contexts: HashMap::new(),
            more,
            next: None,
        })
    }
}

#[uniffi::export]
impl Session {
    pub fn server_history(
        &self,
        rooms: Vec<String>,
        query: HistoryQuery,
        next: Option<String>,
    ) -> Result<HistoryPage, ChatError> {
        let page = self.search_server(query.text.clone(), &rooms, next)?;
        let include = query.filter();
        let mut hits = Vec::new();
        let mut contexts = HashMap::new();
        for (hit, context) in page.hits {
            if include(&hit) {
                contexts.insert(hit.event.clone(), context);
                hits.push(hit);
            }
        }
        Ok(HistoryPage {
            hits,
            contexts,
            more: page.next.is_some(),
            next: page.next,
        })
    }
}
