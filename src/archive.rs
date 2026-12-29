//! Read the SDK's own room chunks, including older chunks no longer in RAM.
//! No /messages requests and no second, plaintext search index.
use super::*;
use crate::timeline::PAGE;
use matrix_sdk::ruma::OwnedEventId;
use matrix_sdk::{
    cross_process_lock::MappedCrossProcessLockState::{Clean, Dirty},
    linked_chunk::{ChunkContent, ChunkIdentifier, LinkedChunkId},
};
use std::collections::{BTreeSet, HashSet, VecDeque};

// The SDK can enumerate chunks inside a thread, but not thread IDs in a room.
// Persist only the IDs for pages fetched independently of the room timeline.
async fn roots(
    client: &private::Records<'_>,
    room: &RoomId,
) -> Result<BTreeSet<OwnedEventId>, ChatError> {
    let key = format!("archive.threads.{room}");
    let Some(bytes) = client.read(key.as_bytes()).await? else {
        return Ok(BTreeSet::new());
    };
    serde_json::from_slice(&bytes).map_err(|_| ChatError::Storage)
}

pub(super) async fn remember_thread(
    client: &private::Records<'_>,
    room: &RoomId,
    root: &EventId,
) -> Result<(), ChatError> {
    static WRITE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = WRITE.lock().await;
    let mut ids = roots(client, room).await?;
    if ids.insert(root.to_owned()) {
        let bytes = serde_json::to_vec(&ids).map_err(|_| ChatError::Storage)?;
        client
            .write(format!("archive.threads.{room}").as_bytes(), &bytes)
            .await?;
    }
    Ok(())
}

#[derive(uniffi::Record)]
pub struct ArchiveHit {
    pub posts: Vec<Post>,
    pub target: String,
}

#[cfg(test)]
pub(super) fn check_search(timeline: &Timeline) {
    let find = |q: &str, from: Option<&str>, older| {
        timeline
            .archive_search(q.into(), from.map(str::to_owned), older)
            .unwrap()
    };
    assert!(find("  ", None, true).is_none());
    let by_author = |text: &str, author: &str, time: u64| {
        timeline
            .search_filtered(text, None, true, |p| {
                p.sender == author && p.timestamp == time
            })
            .unwrap()
            .map(|h| h.target)
    };
    assert_eq!(
        by_author("", "@bob:localhost", 2).as_deref(),
        Some("$post1")
    );
    assert_eq!(
        by_author("Сообщение 1", "@bob:localhost", 2).as_deref(),
        Some("$post1")
    );
    assert_eq!(by_author("Сообщение 0", "@bob:localhost", 2), None);
    assert_eq!(by_author("", "@alice:localhost", 2), None);
    let last = find("сообщение", None, true).unwrap().target;
    assert_eq!(
        find("сообщение", Some("$post0"), true).unwrap().target,
        last
    );
    assert_eq!(
        find("сообщение", Some(&last), false).unwrap().target,
        "$post0"
    );
    assert_eq!(find("сообщение", Some("$gone"), true).unwrap().target, last);
    assert!(find("Не существует", None, true).is_none());
    let first = find(" СООБЩЕНИЕ 0 ", None, true).unwrap();
    assert_eq!(first.target, "$post0");
    assert_eq!(first.posts.len(), PAGE);
    assert_eq!(first.posts[0].id, first.target);
    assert_eq!(
        find("сообщение", Some("$post1"), true).unwrap().target,
        "$post0"
    );
    assert_eq!(
        find("сообщение", Some("$post0"), false).unwrap().target,
        "$post1"
    );
    assert_eq!(
        find("сообщение 0", Some("$post0"), true).unwrap().target,
        "$post0"
    );
    assert_eq!(
        timeline.archive_event("$post1".into()).unwrap().posts[0].body,
        "Сообщение 1"
    );
    assert!(matches!(
        timeline.archive_event("$absent".into()),
        Err(ChatError::Archive)
    ));
    assert_eq!(timeline.load(false).unwrap().posts.len(), PAGE);
}

// Release the SDK lock before parsing events so live sync can keep writing.
async fn read_block(
    client: &Client,
    id: LinkedChunkId<'_>,
    before: Option<ChunkIdentifier>,
    encrypted: bool,
) -> Result<(Option<ChunkIdentifier>, Vec<edits::CachedEvent>), ChatError> {
    let store = match client
        .event_cache_store()
        .lock()
        .await
        .map_err(|_| ChatError::Storage)?
    {
        Clean(store) | Dirty(store) => store,
    };
    let chunk = match before {
        None => store.load_last_chunk(id).await.map(|pair| pair.0),
        Some(cursor) => store.load_previous_chunk(id, cursor).await,
    }
    .map_err(|_| ChatError::Storage)?;
    let Some(chunk) = chunk else {
        return Ok((None, vec![]));
    };
    let next = chunk.previous.map(|_| chunk.identifier);
    let ChunkContent::Items(items) = chunk.content else {
        return Ok((next, vec![]));
    };
    let mut duplicates = HashSet::new();
    if let LinkedChunkId::Thread(room, _) = id {
        let ids = items
            .iter()
            .filter_map(|e| e.event_id().map(ToOwned::to_owned))
            .collect();
        let overlap = store
            .filter_duplicated_events(LinkedChunkId::Room(room), ids)
            .await
            .map_err(|_| ChatError::Storage)?;
        duplicates.extend(overlap.into_iter().map(|(id, _)| id));
    }
    drop(store);
    let events = items
        .into_iter()
        .filter_map(|event| {
            if duplicates.contains(event.event_id()?) {
                return None;
            }
            edits::CachedEvent::read(&event, encrypted)
        })
        .collect();
    Ok((next, events))
}

impl Timeline {
    pub(super) async fn scan(
        &self,
        mut visit: impl FnMut(Post, bool) -> bool,
    ) -> Result<(), ChatError> {
        let client = &self.session.client;
        let me = client.user_id().ok_or(ChatError::Login)?;
        let room = self.session.joined(&self.room)?;
        let roots = roots(&self.session.records(), room.room_id()).await?;
        let blocked = organize::blocked_users(client);
        let mut edits = edits::Edits::new(&blocked);
        for thread in std::iter::once(None).chain(roots.iter().map(Some)) {
            let id = match thread {
                None => LinkedChunkId::Room(room.room_id()),
                Some(root) => LinkedChunkId::Thread(room.room_id(), root),
            };
            let mut first = true;
            let mut before = None;
            loop {
                let (next, events) =
                    read_block(client, id, before, room.encryption_state().is_encrypted()).await?;
                for event in events.into_iter().rev() {
                    let Some(item) = edits.cached(event, me) else {
                        continue;
                    };
                    if thread.is_some_and(|root| item.thread_root.as_deref() != Some(root.as_str()))
                    {
                        continue;
                    }
                    if visit(item, first) {
                        return Ok(());
                    }
                    first = false;
                }
                if next.is_none() {
                    break;
                }
                before = next;
            }
        }
        Ok(())
    }
}

#[derive(uniffi::Enum)]
pub enum GalleryFilter {
    Visual,
    Documents,
    Audio,
    Links,
}

#[uniffi::export]
impl Timeline {
    pub fn gallery(&self, before: Option<String>) -> Result<Vec<Post>, ChatError> {
        self.gallery_page(before, None)
    }

    pub fn gallery_page(
        &self,
        before: Option<String>,
        filter: Option<GalleryFilter>,
    ) -> Result<Vec<Post>, ChatError> {
        let mut started = before.is_none();
        let mut items = Vec::new();
        self.session.runtime.block_on(self.scan(|post, _| {
            if !started {
                started = Some(&post.id) == before.as_ref();
            } else if match filter {
                None => post.media.is_some(),
                Some(GalleryFilter::Visual) => matches!(
                    post.media,
                    Some(MediaKind::Photo | MediaKind::Sticker | MediaKind::Video)
                ),
                Some(GalleryFilter::Documents) => matches!(post.media, Some(MediaKind::Document)),
                Some(GalleryFilter::Audio) => {
                    matches!(post.media, Some(MediaKind::Voice | MediaKind::Audio))
                }
                Some(GalleryFilter::Links) => post
                    .spans
                    .iter()
                    .any(|span| span.link.is_some() && !span.spoiler && !span.code),
            } {
                items.push(post);
            }
            items.len() == PAGE
        }))?;
        Ok(items)
    }

    /// Cycle through matches using an event ID, never a shifting row index.
    pub fn archive_search(
        &self,
        query: String,
        from: Option<String>,
        older: bool,
    ) -> Result<Option<ArchiveHit>, ChatError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(None);
        }
        self.search_filtered(query, from, older, |_| true)
    }
}

impl Timeline {
    pub fn search_filtered(
        &self,
        query: &str,
        from: Option<String>,
        older: bool,
        include: impl Fn(&Post) -> bool,
    ) -> Result<Option<ArchiveHit>, ChatError> {
        let query = query.trim().to_lowercase();
        let mut past_cursor = from.is_none();
        let mut selected = None;
        let mut wrap = None;
        self.session.runtime.block_on(self.scan(|post, _| {
            if Some(&post.id) == from.as_ref() {
                past_cursor = true;
                if !older && selected.is_some() {
                    return true;
                }
            }
            if !include(&post) {
                return false;
            }
            if !query.is_empty()
                && !post.body.to_lowercase().contains(&query)
                && !post
                    .filename
                    .as_ref()
                    .is_some_and(|s| s.to_lowercase().contains(&query))
            {
                return false;
            }
            if older {
                if past_cursor && Some(&post.id) != from.as_ref() {
                    selected = Some(post.id);
                    return true;
                }
                wrap.get_or_insert(post.id);
            } else if past_cursor {
                wrap = Some(post.id);
            } else {
                selected = Some(post.id);
            }
            false
        }))?;
        selected
            .or(wrap)
            .map(|id| self.archive_event(id))
            .transpose()
    }
}

#[uniffi::export]
impl Timeline {
    /// Show the requested post first, followed by up to one page of context.
    pub fn archive_event(&self, event: String) -> Result<ArchiveHit, ChatError> {
        let mut posts = VecDeque::with_capacity(PAGE);
        let mut found = false;
        self.session.runtime.block_on(self.scan(|post, first| {
            if first {
                posts.clear();
            }
            found = post.id == event;
            if posts.len() == PAGE {
                posts.pop_back();
            }
            posts.push_front(post);
            found
        }))?;
        if !found {
            // Thread pagination can persist an event without a room position.
            let room = self.session.joined(&self.room)?;
            let id = EventId::parse(&event).map_err(|_| ChatError::Archive)?;
            let (original, related) = self
                .session
                .runtime
                .block_on(self.session.cached_events(&room, &id))
                .map_err(|_| ChatError::Archive)?;
            let me = self.session.client.user_id().ok_or(ChatError::Login)?;
            let mut edits = edits::Edits::default();
            for relation in related {
                edits.cached(relation, me);
            }
            posts.clear();
            posts.push_back(edits.cached(original, me).ok_or(ChatError::Archive)?);
        }
        Ok(ArchiveHit {
            posts: posts.into(),
            target: event,
        })
    }
}
