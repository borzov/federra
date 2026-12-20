//! A disposable, session-bound index. Only the SDK persists message history.
use super::*;
use matrix_sdk::event_cache::RoomEventCacheGenericUpdate;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Weak,
};
use tokio::sync::broadcast::{Receiver, error::TryRecvError};

#[derive(Clone)]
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
        let preview = text.chars().take(180).collect();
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
        include: impl Fn(&SearchHit) -> bool,
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<SearchHit>, ChatError> {
        if !self.owner.ptr_eq(&Arc::downgrade(session)) {
            return Err(ChatError::Login);
        }
        self.invalidate();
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
