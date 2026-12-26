//! Snapshot encoding, authenticated restore and journal replay.
use crate::engine::*;

impl RulesTxn {
    #[inline]
    pub fn snapshot(&self) -> Result<String, String> {
        snapshot(self)
    }

    #[inline]
    pub(in crate::engine) fn snapshot_ref<'a>(&'a self, state_sha256: &'a str) -> SnapshotRef<'a> {
        snapshot_ref(self, state_sha256)
    }

    /// Snapshot JSON and its semantic digest, computed once at this boundary.
    /// String convenience still retains the complete output allocation.
    #[inline]
    pub fn snapshot_with_digest(&self) -> Result<(String, String), String> {
        snapshot_with_digest(self)
    }

    /// Write every canonical snapshot byte without a complete output String.
    /// The sink may contain a prefix on Err; the host owns its publication.
    #[inline]
    pub fn write_snapshot<W: std::io::Write>(
        &self,
        sink: &mut W,
    ) -> Result<SnapshotWriteInfo, String> {
        write_snapshot(self, sink)
    }
}

fn snapshot(txn: &RulesTxn) -> Result<String, String> {
    txn.snapshot_with_digest().map(|(json, _)| json)
}
fn snapshot_ref<'a>(txn: &'a RulesTxn, state_sha256: &'a str) -> SnapshotRef<'a> {
    SnapshotRef {
        snapshot_version: crate::formats::SNAPSHOT_VERSION,
        build_id: build_id(),
        catalog_digest: &txn.prepared.catalog_digest,
        profile_digest: &txn.prepared.profile_digest,
        state_sha256,
        state: &txn.state,
        trace: &txn.trace,
    }
}
fn snapshot_with_digest(txn: &RulesTxn) -> Result<(String, String), String> {
    snapshot_codec::encode_with_digest(&txn.snapshot_ref(""))
}
fn write_snapshot<W: std::io::Write>(
    txn: &RulesTxn,
    sink: &mut W,
) -> Result<SnapshotWriteInfo, String> {
    let state_sha256 = txn.state_digest()?;
    let raw = snapshot_codec::write_counted(&txn.snapshot_ref(&state_sha256), sink)?;
    Ok(SnapshotWriteInfo {
        bytes: raw.bytes,
        snapshot_sha256: raw.sha256,
        state_sha256,
    })
}

/// CR 601.2c, 700.2c: the announced program fixes each target occurrence and
/// the mode it belongs to. A save's copy is compared with it, never trusted.
fn saved_targets_match_program(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let Some(saved) = rules.pending.as_ref().map(|input| &input.decision.reason) else {
        return Ok(());
    };
    if !matches!(saved, Reason::Targets { .. }) || matches!(rules.frame, Frame::Fault { .. }) {
        return Ok(());
    }
    if let Frame::Stabilize { resume, .. } = &rules.frame {
        let mut resumed = txn.fork();
        resumed.rules_mut().frame = txn.saved_frame(*resume)?.clone();
        return saved_targets_match_program(&resumed);
    }
    if txn.frame_decision()?.is_none_or(|d| d.reason != *saved) {
        return Err("target occurrences differ from their program".into());
    }
    Ok(())
}

impl Game {
    pub(crate) fn read_snapshot(prepared: Prepared, json: &str) -> Result<(Self, String), String> {
        Self::read_snapshot_shared(Arc::new(prepared), json)
    }
    pub(crate) fn read_snapshot_shared(
        prepared: Arc<Prepared>,
        json: &str,
    ) -> Result<(Self, String), String> {
        let seating = prepared.seating();
        let saved = seating.reading(|| strict_read_for_build(json, build_id()))?;
        Self::admit_decoded_snapshot_shared(prepared, saved)
    }
    pub(crate) fn read_snapshot_from_reader<R: std::io::Read + std::io::Seek>(
        prepared: Prepared,
        source: &mut R,
    ) -> Result<(Self, String), String> {
        Self::read_snapshot_from_reader_shared(Arc::new(prepared), source)
    }
    pub(crate) fn read_snapshot_from_reader_shared<R: std::io::Read + std::io::Seek>(
        prepared: Arc<Prepared>,
        source: &mut R,
    ) -> Result<(Self, String), String> {
        let seating = prepared.seating();
        let saved = seating.reading(|| strict_read_seekable_for_build(source, build_id()))?;
        Self::admit_decoded_snapshot_shared(prepared, saved)
    }
    // Exactly one typed verification body for string and seekable input. No
    // RulesTxn is returned before unchanged identity/hash/invariant checks pass.
    pub(in crate::engine) fn admit_decoded_snapshot_shared(
        prepared: Arc<Prepared>,
        s: Snapshot,
    ) -> Result<(Self, String), String> {
        if s.snapshot_version != crate::formats::SNAPSHOT_VERSION
            || s.build_id != build_id()
            || s.catalog_digest != prepared.catalog_digest
            || s.profile_digest != prepared.profile_digest
            || state_digest::state_digest(&s.state)? != s.state_sha256
        {
            return Err("snapshot version/build/catalog/profile/hash mismatch".into());
        }
        let game = RulesTxn {
            sampled_history_origin: None,
            opening_library_sizes: prepared.config.initial_library_sizes(),
            card_index: RulesTxn::card_index(&prepared, &s.state.rules.cards),
            prepared,
            state: s.state,
            trace: s.trace,
            cast_reversals: 0,
            stream_buffer: Vec::new(),
            executor: crate::engine::next_identity_token(),
            state_token: crate::engine::next_identity_token(),
            priority_cache: std::sync::OnceLock::new(),
            in_rule_step: false,
            published: None,
            table_events: None,
            actual_journal: None,
            prospective_entry: None,
            step_first_batch: None,
            replacement_answers: None,
            replacement_request: None,
            settled_entries: vec![],
            token_payments: Default::default(),
            quantity_log: vec![],
            #[cfg(all(debug_assertions, any(test, feature = "testkit")))]
            skip_projection_check: false,
        };
        game.seats_fit()?;
        game.validate_stack_links()?;
        game.validate_state()?;
        saved_targets_match_program(&game)?;
        Ok((Self::from_initial(game), s.state_sha256))
    }
    pub(in crate::engine) fn prove_decoded_snapshot(
        (game, digest): (Self, String),
    ) -> Result<Self, String> {
        SnapshotVerifier::new(game.prepared.as_ref().clone(), game.trace.mode)
            .verify_game(game, digest)
    }
    pub fn restore(prepared: Prepared, json: &str) -> Result<Self, String> {
        Self::prove_decoded_snapshot(Self::read_snapshot(prepared, json)?)
    }
    /// Restore a snapshot of a state this host already committed: identity,
    /// recomputed digest (which must equal `state_sha256`, the digest the
    /// host's own ledger bound) and invariants are checked, but the accepted
    /// inputs are not replayed from the start, so the cost does not grow with
    /// the game.
    pub fn restore_committed(
        prepared: Prepared,
        json: &str,
        state_sha256: &str,
    ) -> Result<Self, String> {
        let (game, digest) = Self::read_snapshot(prepared, json)?;
        if digest != state_sha256 {
            return Err("snapshot digest differs from the committed state".into());
        }
        Ok(game)
    }
    /// Strict duplicate scan and typed decode bind the same complete raw bytes
    /// from current offset through EOF. Reader position on Err is unspecified.
    /// All ordinary identity/hash/invariant/accepted-input replay proofs remain.
    pub fn restore_from_reader<R: std::io::Read + std::io::Seek>(
        prepared: Prepared,
        source: &mut R,
    ) -> Result<Self, String> {
        Self::prove_decoded_snapshot(Self::read_snapshot_from_reader(prepared, source)?)
    }
    pub fn replay(prepared: Prepared, journal: &ReplayJournal) -> Result<Self, String> {
        Self::replay_to(prepared, journal, None, TraceMode::Detailed)
    }
}
