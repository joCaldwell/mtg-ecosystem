//! Worker-memory private stream pages, kept as the bytes `views::Encoded`
//! serialised once. Durable storage keeps only each seat's latest publication
//! per kind (`store::resume_publications`); this ring keeps the last `RECENT`
//! entries per seat for event paging. A cursor older than the ring receives
//! the latest publication of each kind (a full view), exactly as a resume does.
use crate::protocol::{StreamEntry, StreamPage};
use crate::views::{Encoded, LatestPayload, Staged, WirePayload};
use mtg_core::CommittedObservation;
use std::{collections::VecDeque, fmt::Write as _, sync::Arc};

/// Entries kept per seat: more than one broker step publishes (up to 64
/// automated answers, each a view for every seat), so a reader that polls
/// between steps never falls behind the ring and loses a step's events.
#[doc(hidden)]
pub const RECENT: usize = 512;
/// Entries per page; `PAGE_BYTES` is the binding cap.
pub(crate) const PAGE_ENTRIES: u32 = 64;
/// Serialized entry bytes per page, so a page of full views stays inside one
/// IPC frame (`ipc::MAX_FRAME_BYTES`). A page always carries one entry.
const PAGE_BYTES: usize = 2 * 1024 * 1024;
const _: () =
    assert!(crate::store::MAX_VIEW_BYTES < PAGE_BYTES && PAGE_BYTES < crate::ipc::MAX_FRAME_BYTES);

fn kind(kind: &str) -> usize {
    match kind {
        "view_replaced" => 0,
        "lifecycle" => 1,
        _ => 2,
    }
}

/// One stream page as JSON (`protocol::StreamPage`) and its entry count.
#[derive(Clone, Debug)]
pub struct Page {
    pub entries: u32,
    pub json: String,
}
impl Page {
    pub fn decode(&self) -> Result<StreamPage, String> {
        serde_json::from_str(&self.json).map_err(|e| e.to_string())
    }
}

/// A sequence number and its full payload (materialized lazily if read).
type Stamped = (u64, LatestPayload);
type RingEntry = (u64, WirePayload);

#[derive(Default)]
#[doc(hidden)]
pub struct Recent {
    entries: [VecDeque<RingEntry>; 4],
    latest: [[Option<Stamped>; 3]; 4],
    /// Each seat's latest view, the base its next changes are computed from.
    views: [Option<CommittedObservation>; 4],
}
impl Recent {
    #[doc(hidden)]
    pub fn view(&self, seat: usize) -> Option<&CommittedObservation> {
        self.views[seat].as_ref()
    }
    /// Appends one committed transition after each seat's prior cursor.
    pub(crate) fn apply(&mut self, cursors: &[u64; 4], staged: Staged) {
        for (seat, view) in staged.views.into_iter().enumerate() {
            for (offset, publication) in staged.rows[seat].iter().enumerate() {
                self.push(seat, cursors[seat] + offset as u64 + 1, publication);
            }
            if view.is_some() {
                self.views[seat] = view;
            }
        }
    }
    /// A worker recovered from a snapshot starts from the stored latest
    /// publications and the restored state's committed view as each seat's
    /// change base; its ring starts empty, so a reader older than the ring
    /// still gets the latest full view and the first entry after recovery may
    /// be a delta whose digest guards a wrong base.
    pub(crate) fn seed(
        &mut self,
        seat: usize,
        entries: &[StreamEntry],
        view: CommittedObservation,
    ) -> Result<(), String> {
        for entry in entries {
            let encoded = Encoded::of(&entry.publication)?;
            self.latest[seat][kind(encoded.kind)] = Some((entry.cursor.get(), encoded.latest));
        }
        self.views[seat] = Some(view);
        Ok(())
    }
    fn push(&mut self, seat: usize, cursor: u64, publication: &Encoded) {
        let ring = &mut self.entries[seat];
        if ring.len() == RECENT {
            ring.pop_front();
        }
        self.latest[seat][kind(publication.kind)] = Some((cursor, publication.latest.clone()));
        ring.push_back((cursor, publication.wire.clone()));
    }
    fn latest(&self, seat: usize) -> Result<Vec<(u64, Arc<str>)>, String> {
        let mut rows: Vec<_> = self.latest[seat].iter().flatten().cloned().collect();
        rows.sort_by_key(|(cursor, _)| *cursor);
        rows.into_iter()
            .map(|(cursor, body)| Ok((cursor, body.render()?)))
            .collect()
    }
    /// This seat's latest publication of each kind, by cursor.
    #[doc(hidden)]
    pub fn latest_entries(&self, seat: usize) -> Result<Vec<StreamEntry>, String> {
        self.latest(seat)?
            .into_iter()
            .map(|(cursor, body)| {
                Ok(StreamEntry {
                    cursor: crate::protocol::Counter::new(cursor),
                    publication: serde_json::from_str(&body).map_err(|e| e.to_string())?,
                })
            })
            .collect()
    }
    pub(crate) fn page(&self, seat: u8, after: u64, head: u64, limit: u32) -> Result<Page, String> {
        if seat >= 4 || !(1..=PAGE_ENTRIES).contains(&limit) {
            return Err("invalid private page bound".into());
        }
        if after > head {
            return Err("cursor exceeds viewer history".into());
        }
        let index = usize::from(seat);
        let ring = &self.entries[index];
        let candidates: Vec<(u64, Arc<str>)> =
            if ring.front().is_some_and(|(first, _)| *first <= after + 1) {
                ring.iter()
                    .filter(|(cursor, _)| *cursor > after)
                    .take(limit as usize)
                    .map(|(cursor, payload)| Ok((*cursor, payload.render()?)))
                    .collect::<Result<Vec<_>, String>>()?
            } else {
                self.latest(index)?
                    .into_iter()
                    .filter(|(cursor, _)| *cursor > after)
                    .take(limit as usize)
                    .collect()
            };
        let mut json = String::with_capacity(256);
        json.push_str(r#"{"entries":["#);
        let (mut count, mut next) = (0, after);
        for (cursor, publication) in candidates {
            if json.len() + publication.len() > PAGE_BYTES && count > 0 {
                break;
            }
            if count > 0 {
                json.push(',');
            }
            let _ = write!(
                json,
                r#"{{"cursor":"{cursor}","publication":{publication}}}"#
            );
            (count, next) = (count + 1, cursor);
        }
        let _ = write!(
            json,
            r#"],"has_more":{},"next":"{next}","protocol_version":{}}}"#,
            next < head,
            crate::protocol::PROTOCOL_VERSION
        );
        Ok(Page {
            entries: count,
            json,
        })
    }
}
