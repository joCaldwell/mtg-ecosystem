//! Worker-memory private stream pages, kept as the bytes `views::Encoded`
//! serialised once. Durable storage keeps only each seat's latest publication
//! per kind (`store::resume_publications`); this ring keeps each seat's newest
//! entries, up to `RING_BYTES`, for event paging. A cursor older than the ring
//! receives the latest publication of each kind (a full view), exactly as a
//! resume does, and the table log loses the plays in between.
use crate::protocol::{StreamEntry, StreamPage};
use crate::start::CardLooks;
use crate::views::{Encoded, LatestPayload, Staged, WirePayload};
use mtg_core::CommittedObservation;
use std::{collections::VecDeque, fmt::Write as _, sync::Arc};

/// Entry bytes kept per seat. Bots keep playing once the human is out, and
/// a seat's whole bot-only finish arrives faster than a reader pages it (a
/// real one: 519 entries in 88 ms), so the ring holds a whole game's stream
/// rather than a few steps: a 35-turn bot game is 1,391 entries, 1.3 MB.
/// Charged at the wire size, or the full view's for a seat's deferred diffs.
pub const RING_BYTES: usize = 8 * 1024 * 1024;
/// Per-entry charge on top of its bytes, so tiny entries stay bounded too.
const ENTRY_BYTES: usize = 64;
/// Entries per page; `PAGE_BYTES` is the binding cap.
pub(crate) const PAGE_ENTRIES: u32 = 64;
/// Serialized entry bytes per page, so a page of full views stays inside one
/// IPC frame (`ipc::MAX_FRAME_BYTES`). A page always carries one entry.
const PAGE_BYTES: usize = 7 * 1024 * 1024;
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
/// A cursor, its wire payload and its `RING_BYTES` charge.
type RingEntry = (u64, WirePayload, usize);

#[doc(hidden)]
pub struct Recent {
    entries: [VecDeque<RingEntry>; 4],
    bytes: [usize; 4],
    /// `RING_BYTES`; a test shrinks it.
    #[doc(hidden)]
    pub budget: usize,
    latest: [[Option<Stamped>; 3]; 4],
    /// Each seat's latest view, the base its next changes are computed from.
    views: [Option<CommittedObservation>; 4],
    /// What every one of those views puts on the cards it shows.
    looks: CardLooks,
}
impl Default for Recent {
    fn default() -> Self {
        Self {
            entries: Default::default(),
            bytes: [0; 4],
            budget: RING_BYTES,
            latest: Default::default(),
            views: Default::default(),
            looks: Default::default(),
        }
    }
}
impl Recent {
    pub fn with_looks(looks: CardLooks) -> Self {
        Self {
            looks,
            ..Self::default()
        }
    }
    pub(crate) fn looks(&self) -> &CardLooks {
        &self.looks
    }
    #[doc(hidden)]
    pub fn view(&self, seat: usize) -> Option<&CommittedObservation> {
        self.views[seat].as_ref()
    }
    /// Cursor of `seat`'s latest published view entry (`view_replaced`), if any.
    pub(crate) fn view_cursor(&self, seat: usize) -> Option<u64> {
        self.latest
            .get(seat)?
            .first()?
            .as_ref()
            .map(|(cursor, _)| *cursor)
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
        let charge = ENTRY_BYTES
            + match &publication.wire {
                WirePayload::Ready(bytes) => bytes.len(),
                WirePayload::Lazy(lazy) => lazy.full.len(),
            };
        let (ring, bytes) = (&mut self.entries[seat], &mut self.bytes[seat]);
        ring.push_back((cursor, publication.wire.clone(), charge));
        *bytes += charge;
        while *bytes > self.budget && ring.len() > 1 {
            *bytes -= ring.pop_front().map_or(0, |(_, _, charge)| charge);
        }
        self.latest[seat][kind(publication.kind)] = Some((cursor, publication.latest.clone()));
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
            if ring.front().is_some_and(|(first, ..)| *first <= after + 1) {
                ring.range(ring.partition_point(|(cursor, ..)| *cursor <= after)..)
                    .take(limit as usize)
                    .map(|(cursor, payload, _)| Ok((*cursor, payload.render()?)))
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
