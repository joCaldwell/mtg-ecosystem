//! Trusted trace evidence consists of committed batches and diagnostic events.
//! A batch carries its full occurrence lineage. Detailed retains these
//! records, Stream drains them, Compact verifies them and Off discards them.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceMode {
    Off,
    Compact,
    Stream,
    Detailed,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TraceVerification {
    pub records: u64,
    pub sha256: String,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EvidenceRecord {
    Event { event: Box<Event> },
    Batch { batch: Box<CommittedBatch> },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TraceRecord {
    pub sequence: u64,
    pub boundary: u64,
    pub decisions_seen: u64,
    pub concessions_seen: u64,
    pub record: EvidenceRecord,
}
/// Trusted native evidence. Never send to a player or use for rules evaluation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TraceEvidence {
    pub mode: TraceMode,
    pub verification: Option<TraceVerification>,
    pub records: History<TraceRecord>,
}
impl TraceEvidence {
    /// Borrow diagnostic records in publication order. Detailed traces retain
    /// records here; Stream callers receive the same records through the drain.
    pub fn diagnostics(&self) -> impl DoubleEndedIterator<Item = &Event> {
        self.records
            .iter()
            .filter_map(|record| match &record.record {
                EvidenceRecord::Event { event } => Some(event.as_ref()),
                EvidenceRecord::Batch { .. } => None,
            })
    }

    /// Borrow committed batches in publication order.
    pub fn batches(&self) -> impl DoubleEndedIterator<Item = &CommittedBatch> {
        self.records
            .iter()
            .filter_map(|record| match &record.record {
                EvidenceRecord::Batch { batch } => Some(batch.as_ref()),
                EvidenceRecord::Event { .. } => None,
            })
    }

    /// Borrow the outcomes of each whole committed batch.
    pub fn occurrences(&self) -> impl DoubleEndedIterator<Item = &OccurrenceResult> {
        self.batches().flat_map(|batch| batch.occurrences.iter())
    }

    pub(super) fn new(mode: TraceMode) -> Self {
        Self {
            mode,
            verification: (mode != TraceMode::Off).then(|| TraceVerification {
                records: 0,
                sha256: sha256(b"mtg-event-trace-v2"),
            }),
            records: History::default(),
        }
    }
}
impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn with_trace(prepared: Prepared, mode: TraceMode) -> Self {
        with_trace(prepared, mode)
    }

    #[inline]
    pub fn trace(&self) -> &TraceEvidence {
        trace(self)
    }

    #[inline]
    pub(super) fn initial_trace() -> TraceEvidence {
        initial_trace()
    }

    #[inline]
    pub(super) fn record_event(&mut self, event: Event) -> Result<(), String> {
        record_event(self, event)
    }

    #[inline]
    pub(super) fn record_evidence(&mut self, record: EvidenceRecord) -> Result<(), String> {
        record_evidence(self, record)
    }

    #[inline]
    pub(super) fn record_batch(&mut self, batch: &CommittedBatch) -> Result<(), String> {
        record_batch(self, batch)
    }
}

fn with_trace(prepared: Prepared, mode: TraceMode) -> RulesTxn {
    let mut game = RulesTxn::new(prepared);
    game.trace = TraceEvidence::new(mode);
    game
}
fn trace(txn: &RulesTxn) -> &TraceEvidence {
    &txn.trace
}
fn initial_trace() -> TraceEvidence {
    TraceEvidence::new(TraceMode::Detailed)
}
fn record_event(txn: &mut RulesTxn, event: Event) -> Result<(), String> {
    let reversed = matches!(event, Event::CastReversed { .. });
    txn.record_evidence(EvidenceRecord::Event {
        event: Box::new(event),
    })?;
    if reversed {
        txn.cast_reversals = txn.cast_reversals.saturating_add(1);
    }
    Ok(())
}
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum EvidenceRecordRef<'a> {
    Batch { batch: &'a CommittedBatch },
}
#[derive(Serialize)]
struct TraceRecordRef<'a> {
    sequence: u64,
    boundary: u64,
    decisions_seen: u64,
    concessions_seen: u64,
    record: EvidenceRecordRef<'a>,
}
fn record_batch(txn: &mut RulesTxn, batch: &CommittedBatch) -> Result<(), String> {
    if !matches!(txn.trace.mode, TraceMode::Off | TraceMode::Compact) {
        return record_evidence(
            txn,
            EvidenceRecord::Batch {
                batch: Box::new(batch.clone()),
            },
        );
    }
    let sequence = txn.state.rules.next_event_sequence;
    txn.rules_mut_preserving_layers().next_event_sequence = sequence
        .checked_add(1)
        .ok_or("event sequence resource limit")?;
    let entry = TraceRecordRef {
        sequence,
        boundary: txn.state.rules.rule_steps,
        decisions_seen: u64::try_from(txn.state.audit.journal.len())
            .map_err(|_| "trace input count resource limit")?,
        concessions_seen: u64::try_from(txn.state.audit.external_inputs.len())
            .map_err(|_| "trace input count resource limit")?,
        record: EvidenceRecordRef::Batch { batch },
    };
    let charge = if txn.trace.mode == TraceMode::Off {
        stored_history::payload_charge(&entry)
    } else {
        let verification = txn
            .trace
            .verification
            .as_mut()
            .ok_or("trace verification invariant")?;
        let mut bytes = std::mem::take(&mut verification.sha256).into_bytes();
        bytes.push(0);
        let start = bytes.len();
        serde_json::to_writer(&mut bytes as &mut dyn std::io::Write, &entry)
            .map_err(|e| e.to_string())?;
        verification.sha256 = sha256(&bytes);
        verification.records = txn.state.rules.next_event_sequence;
        bytes.len() - start
    };
    txn.rules_mut_preserving_layers().retained_auxiliary_charge = txn
        .state
        .rules
        .retained_auxiliary_charge
        .saturating_add(charge);
    txn.check_history_capacity()?;
    Ok(())
}
fn record_evidence(txn: &mut RulesTxn, record: EvidenceRecord) -> Result<(), String> {
    let sequence = txn.state.rules.next_event_sequence;
    txn.rules_mut_preserving_layers().next_event_sequence = sequence
        .checked_add(1)
        .ok_or("event sequence resource limit")?;
    let entry = TraceRecord {
        sequence,
        boundary: txn.state.rules.rule_steps,
        decisions_seen: u64::try_from(txn.state.audit.journal.len())
            .map_err(|_| "trace input count resource limit")?,
        concessions_seen: u64::try_from(txn.state.audit.external_inputs.len())
            .map_err(|_| "trace input count resource limit")?,
        record,
    };
    // Charge Detailed's retained payload in every trace mode so trace
    // configuration cannot move the deterministic fault boundary.
    // Trace v2 hashes the compact, typed serde encoding. Struct field
    // order belongs to this build and all map keys are deterministic.
    // Use the same encoding for the charge and the chain, without
    // constructing a JSON Value or serializing the full record twice.
    let charge = if txn.trace.mode == TraceMode::Off {
        stored_history::payload_charge(&entry)
    } else {
        let verification = txn
            .trace
            .verification
            .as_mut()
            .ok_or("trace verification invariant")?;
        let mut bytes = std::mem::take(&mut verification.sha256).into_bytes();
        bytes.push(0);
        let start = bytes.len();
        serde_json::to_writer(&mut bytes as &mut dyn std::io::Write, &entry)
            .map_err(|e| e.to_string())?;
        verification.sha256 = sha256(&bytes);
        verification.records = txn.state.rules.next_event_sequence;
        bytes.len() - start
    };
    txn.rules_mut_preserving_layers().retained_auxiliary_charge = txn
        .state
        .rules
        .retained_auxiliary_charge
        .saturating_add(charge);
    txn.check_history_capacity()?;
    if txn.trace.mode == TraceMode::Stream {
        txn.stream_buffer.push(entry);
    } else if txn.trace.mode == TraceMode::Detailed {
        txn.trace.records.push(entry);
    }
    Ok(())
}

impl Game {
    pub fn replay_with_trace(
        prepared: Prepared,
        journal: &ReplayJournal,
        mode: TraceMode,
    ) -> Result<Self, String> {
        Self::replay_to(prepared, journal, None, mode)
    }
    /// Replay accepted inputs without crossing a recorded successful-step
    /// boundary, as snapshot recovery does. A failed rules attempt at that
    /// boundary is not made: the caller reproduces and classifies the recorded
    /// end. `replay_with_trace` keeps rejecting a journal that faults.
    pub fn replay_to_boundary(
        prepared: Prepared,
        journal: &ReplayJournal,
        boundary: u64,
        mode: TraceMode,
    ) -> Result<Self, String> {
        Self::replay_to(prepared, journal, Some(boundary), mode)
    }
}
