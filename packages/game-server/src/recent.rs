//! Worker-memory private stream pages. Durable storage keeps only each seat's
//! latest publication per kind (`store::resume_publications`); this ring keeps
//! the last `RECENT` entries per seat for event paging. A cursor older than the
//! ring receives the latest publication of each kind, exactly as a resume does.
use crate::protocol::{Counter, Publication, StreamEntry, StreamPage};
use std::collections::VecDeque;

/// The web table log compares up to 64 consecutive views (`TRAIL_STEPS`).
pub(crate) const RECENT: usize = 64;
/// Entries per page: a whole ring, so one page carries a whole bot turn;
/// `PAGE_BYTES` is the binding cap.
pub(crate) const PAGE_ENTRIES: u32 = RECENT as u32;
/// Serialized entry bytes per page, so a page of full views stays inside one
/// IPC frame (`ipc::MAX_FRAME_BYTES`). A page always carries one entry.
const PAGE_BYTES: usize = 2 * 1024 * 1024;
const _: () =
    assert!(crate::store::MAX_VIEW_BYTES < PAGE_BYTES && PAGE_BYTES < crate::ipc::MAX_FRAME_BYTES);

pub(crate) fn kind(publication: &Publication) -> usize {
    match publication {
        Publication::ViewReplaced { .. } => 0,
        Publication::Lifecycle { .. } => 1,
        Publication::Outcome { .. } => 2,
    }
}

#[derive(Default)]
pub(crate) struct Recent {
    entries: [VecDeque<StreamEntry>; 4],
    latest: [[Option<StreamEntry>; 3]; 4],
}
impl Recent {
    pub(crate) fn push(&mut self, seat: usize, entry: StreamEntry) {
        let ring = &mut self.entries[seat];
        if ring.len() == RECENT {
            ring.pop_front();
        }
        self.latest[seat][kind(&entry.publication)] = Some(entry.clone());
        ring.push_back(entry);
    }
    /// This seat's latest publication of each kind, by cursor.
    pub(crate) fn latest(&self, seat: usize) -> Vec<StreamEntry> {
        let mut rows: Vec<_> = self.latest[seat].iter().flatten().cloned().collect();
        rows.sort_by_key(|entry| entry.cursor.get());
        rows
    }
    pub(crate) fn page(
        &self,
        seat: u8,
        after: u64,
        head: u64,
        limit: u32,
    ) -> Result<StreamPage, String> {
        if seat >= 4 || !(1..=PAGE_ENTRIES).contains(&limit) {
            return Err("invalid private page bound".into());
        }
        if after > head {
            return Err("cursor exceeds viewer history".into());
        }
        let index = usize::from(seat);
        let ring = &self.entries[index];
        let candidates: Vec<StreamEntry> = if ring
            .front()
            .is_some_and(|first| first.cursor.get() <= after + 1)
        {
            ring.iter()
                .filter(|entry| entry.cursor.get() > after)
                .take(limit as usize)
                .cloned()
                .collect()
        } else {
            self.latest(index)
                .into_iter()
                .filter(|entry| entry.cursor.get() > after)
                .take(limit as usize)
                .collect()
        };
        let mut bytes = 0;
        let mut entries = Vec::with_capacity(candidates.len());
        for entry in candidates {
            bytes += serde_json::to_vec(&entry).map_err(|e| e.to_string())?.len();
            if bytes > PAGE_BYTES && !entries.is_empty() {
                break;
            }
            entries.push(entry);
        }
        let next = entries
            .last()
            .map_or_else(|| Counter::new(after), |entry| entry.cursor.clone());
        Ok(StreamPage {
            protocol_version: crate::protocol::PROTOCOL_VERSION,
            has_more: next.get() < head,
            entries,
            next,
        })
    }
}
