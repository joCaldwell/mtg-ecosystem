//! The transaction every change to a game commits through.
//!
//! A change runs on a staged copy that shares the game's tables and copies
//! only what it writes. `transact` then publishes the staged state to every
//! viewer, checks the retained-history capacity and, only if all of
//! that succeeded, replaces the game's state and issues a new state token.
//! A failed change leaves the game exactly as it was. With
//! `debug_assertions`, a transaction that starts from a valid state must
//! also commit one (`validate_state`). Which tables changed
//! is read from table identity: a written table or object chunk is a new
//! allocation, so publication needs no separate dirty set.
use crate::engine::*;
use std::ops::Deref;

mod queries;

/// A committed executor only lends its rules for reads. Rule routines receive
/// an owned, copy-on-write stage. Only this module installs its changes.
pub struct Game {
    committed: RulesTxn,
    // The stack entry that was resolving when this game faulted. A fact about
    // the dropped step, so it is no part of the state and never saved.
    fault_entry: Option<StackId>,
    // Debug-only (test/testkit) cached `validate_state().is_ok()` for `committed`.
    // Private alongside `committed`, so every write path (`from_initial`,
    // `DerefMut`, `enter_fault`, `transact`) clears or proves it for the exact state.
    #[cfg(all(debug_assertions, any(test, feature = "testkit")))]
    committed_valid: Option<bool>,
}
impl Deref for Game {
    type Target = RulesTxn;
    fn deref(&self) -> &RulesTxn {
        &self.committed
    }
}
// White-box witnesses construct and corrupt otherwise unreachable states.
#[cfg(any(test, feature = "testkit"))]
impl std::ops::DerefMut for Game {
    fn deref_mut(&mut self) -> &mut RulesTxn {
        self.committed.published = None;
        self.committed.priority_cache.take();
        #[cfg(debug_assertions)]
        {
            self.committed_valid = None;
        }
        &mut self.committed
    }
}

impl Game {
    pub(in crate::engine) fn from_initial(committed: RulesTxn) -> Self {
        Self {
            committed,
            fault_entry: None,
            #[cfg(all(debug_assertions, any(test, feature = "testkit")))]
            committed_valid: None,
        }
    }
    pub fn new(prepared: Prepared) -> Self {
        Self::from_initial(RulesTxn::new(prepared))
    }
    pub fn with_trace(prepared: Prepared, mode: TraceMode) -> Self {
        Self::from_initial(RulesTxn::with_trace(prepared, mode))
    }
    /// Test-only: a fresh `Game` for a replay that ends in a full state or
    /// state-digest comparison, skipping the debug complete-projection check.
    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn for_verified_replay(prepared: Prepared, mode: TraceMode) -> Self {
        Self::for_verified_replay_shared(Arc::new(prepared), mode)
    }
    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn for_verified_replay_shared(prepared: Arc<Prepared>, mode: TraceMode) -> Self {
        let mut txn = RulesTxn::new_shared(prepared);
        txn.trace = TraceEvidence::new(mode);
        let mut game = Self::from_initial(txn);
        #[cfg(debug_assertions)]
        {
            game.committed.skip_projection_check = true;
        }
        game
    }
    #[cfg(feature = "testkit")]
    pub(crate) fn is_committed_valid(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.committed_valid == Some(true)
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }
    /// Committed cast reversals since admission or snapshot restore. This
    /// executor diagnostic is independent of the trace mode and rule state.
    pub fn cast_reversals(&self) -> u32 {
        self.committed.cast_reversals
    }
    /// Deliver committed records once. Delivery is local to this executor.
    pub fn drain_trace(&mut self, visit: &mut impl FnMut(&TraceRecord)) {
        for record in self.committed.stream_buffer.drain(..) {
            visit(&record);
        }
    }

    /// Live hosting only. Simulations and durable replay use ordinary advances.
    pub fn advance_with_table_events(
        &mut self,
        budget: Budget,
    ) -> (AdvanceReport, Seats<Vec<VisibleTableEvent>>) {
        self.collect_table_events(|game| game.advance_with_report(budget))
    }

    /// A witness script may advance several times before the next frame.
    #[cfg(feature = "testkit")]
    pub fn capture_table_events(
        &mut self,
        script: impl FnOnce(&mut Self),
    ) -> Seats<Vec<VisibleTableEvent>> {
        self.collect_table_events(script).1
    }

    fn collect_table_events<T>(
        &mut self,
        run: impl FnOnce(&mut Self) -> T,
    ) -> (T, Seats<Vec<VisibleTableEvent>>) {
        self.committed.table_events = Some(Box::new(publish::table_events::TableEvents::new(
            self.seating(),
        )));
        let result = run(self);
        let events = self.committed.table_events.take();
        let published = events.map(|events| events.published);
        (
            result,
            published.unwrap_or_else(|| self.seating().seats(|_| vec![])),
        )
    }

    pub fn fork(&self) -> Self {
        let forked = self.committed.fork();
        // Committed state is identical, so a warm priority decision can be
        // reused by `check_player_response` before any mutation runs.
        if let Some(cached) = self.committed.priority_cache.get() {
            let _ = forked.priority_cache.set(Arc::clone(cached));
        }
        Self {
            committed: forked,
            fault_entry: self.fault_entry,
            #[cfg(all(debug_assertions, any(test, feature = "testkit")))]
            committed_valid: self.committed_valid,
        }
    }
    /// The place on the stack, bottom first, of the entry that was resolving
    /// at this game's capacity fault: an index into every seat's view of it.
    pub fn fault_entry(&self) -> Option<usize> {
        let id = self.fault_entry?;
        (self.state.rules.stack.iter()).position(|entry| entry.id == id)
    }
    /// The next larger room (`capacities::ROOMS`), if there is one.
    pub fn next_room(&self) -> Option<u32> {
        let room = self.state.rules.room;
        capacities::ROOMS.into_iter().find(|next| *next > room)
    }
    /// Gives a stopped game the next room (`capacities::ROOMS`). No rule and
    /// no answer: every player keeps the same view.
    pub fn raise_room(&mut self, to: u32) -> Result<(), String> {
        if self.next_room() != Some(to) {
            return Err("not the next room".into());
        }
        self.set_room(to)
    }
    /// Gives a replay the room its journal ended with, skipping sizes: what
    /// was accepted in a smaller room happens alike in a larger one.
    pub(crate) fn replay_in_room(&mut self, room: u32) -> Result<(), String> {
        if room == self.state.rules.room {
            return Ok(());
        }
        if room < self.state.rules.room || !capacities::ROOMS.contains(&room) {
            return Err("replay room is not one the game can reach".into());
        }
        self.set_room(room)
    }
    fn set_room(&mut self, room: u32) -> Result<(), String> {
        if matches!(self.state.rules.frame, Frame::Fault { .. }) {
            return Err("a faulted game has no room to raise".into());
        }
        self.committed.rules_mut_preserving_layers().room = room;
        self.committed.state_token = crate::engine::next_identity_token();
        Ok(())
    }
    /// A failed step is never a rules outcome: the game keeps its pre-step
    /// state and stops at a fault, typed when a capacity was exhausted.
    pub(in crate::engine) fn enter_fault(&mut self, error: RuleError) -> Advance {
        self.committed.published = None;
        self.committed.priority_cache.take();
        #[cfg(all(debug_assertions, any(test, feature = "testkit")))]
        {
            self.committed_valid = None;
        }
        let rules = self.committed.rules_mut();
        rules.frames.clear();
        rules.replacement_bodies.clear();
        rules.interrupted.clear();
        self.committed.rules_mut().typed_fault = error.fault().cloned();
        self.fault_entry = error.entry();
        let reason = String::from(error);
        self.committed.rules_mut().frame = Frame::Fault {
            reason: reason.clone(),
        };
        self.committed.state_token = crate::engine::next_identity_token();
        self.committed.priority_cache.take();
        Advance::Fault(reason)
    }
}

impl RulesTxn {
    /// A stage starts with an empty delivery buffer. Publish its suffix only
    /// after success, keeping any undrained records from the parent first.
    #[inline]
    pub(in crate::engine) fn commit_staged_state(&mut self, staged: Self) {
        commit_staged_state(self, staged)
    }

    #[inline]
    fn execute_step(&mut self, coalesce: bool) -> Result<(), RuleError> {
        execute_step(self, coalesce)
    }

    #[inline]
    fn accept_input(&mut self, input: PendingInput) -> Result<(), RuleError> {
        accept_input(self, input)
    }
}

fn commit_staged_state(txn: &mut RulesTxn, mut staged: RulesTxn) {
    if let (Some(out), Some(suffix)) = (&mut txn.table_events, &mut staged.table_events) {
        out.pending.append(&mut suffix.pending);
        out.controls.append(&mut suffix.controls);
        out.prepare_copies.append(&mut suffix.prepare_copies);
    }
    txn.state = staged.state;
    txn.card_index = staged.card_index;
    txn.trace = staged.trace;
    txn.cast_reversals = staged.cast_reversals;
    txn.actual_journal = staged.actual_journal;
    txn.settled_entries = staged.settled_entries;
    txn.token_payments = staged.token_payments;
    txn.stream_buffer.append(&mut staged.stream_buffer);
}
fn execute_step(txn: &mut RulesTxn, coalesce: bool) -> Result<(), RuleError> {
    txn.in_rule_step = coalesce;
    txn.step_first_batch = Some(txn.state.rules.next_batch_id);
    txn.step()?;
    let rules = txn.rules_mut_preserving_layers();
    rules.rule_steps = rules
        .rule_steps
        .checked_add(1)
        .ok_or_else(|| RuleError::resource("execution boundary resource limit"))?;
    Ok(())
}
fn accept_input(txn: &mut RulesTxn, input: PendingInput) -> Result<(), RuleError> {
    let charge = stored_history::payload_charge(&input.input);
    txn.state.audit.journal.push(input.input.clone());
    let rules = txn.rules_mut_preserving_layers();
    rules.revision = rules
        .revision
        .checked_add(1)
        .ok_or_else(|| RuleError::resource("structural revision resource limit"))?;
    rules.retained_auxiliary_charge = rules.retained_auxiliary_charge.saturating_add(charge);
    rules.pending = Some(input);
    Ok(())
}

impl Game {
    /// Runs one rule change atomically: stage, change, publish, check the
    /// history capacity, commit. On failure nothing is committed, and a
    /// capacity fault the change recorded travels with the error.
    pub(in crate::engine) fn commit_rule_step(&mut self, coalesce: bool) -> Result<(), RuleError> {
        match self.transact(true, |tx| tx.execute_step(coalesce)) {
            // CR 616.1: the step reached an unanswered replacement order.
            // Nothing it did is kept; the order frame asks and replays it.
            Err(RuleError::ReplacementOrder(request)) => {
                self.transact(true, |tx| tx.suspend_for_replacement_order(*request))
            }
            ok => ok,
        }
    }

    /// Accepts an input atomically. Retaining an input is charged to history
    /// but never refused here: the next rule step's capacity check faults
    /// instead, so an accepted input is always journaled.
    pub(in crate::engine) fn commit_input(&mut self, input: PendingInput) -> Result<(), RuleError> {
        self.transact(false, |tx| tx.accept_input(input))
    }

    pub(in crate::engine) fn commit_concession(
        &mut self,
        player: PlayerId,
        revision: u64,
    ) -> Result<(), RuleError> {
        self.transact(false, |next| {
            let input = ExternalInput {
                after_decisions: u64::try_from(next.state.audit.journal.len())
                    .map_err(|_| RuleError::resource("input count resource limit"))?,
                boundary: next.state.rules.rule_steps,
                player,
            };
            let charge = stored_history::payload_charge(&input);
            next.state.audit.external_inputs.push(input);
            let rules = next.rules_mut_preserving_layers();
            rules.retained_auxiliary_charge =
                rules.retained_auxiliary_charge.saturating_add(charge);
            rules.pending_concessions.push(player);
            rules.revision = revision;
            Ok(())
        })
    }

    fn transact<T>(
        &mut self,
        metered: bool,
        change: impl FnOnce(&mut RulesTxn) -> Result<T, RuleError>,
    ) -> Result<T, RuleError> {
        // A transaction preserves the state invariant. A state that did not
        // satisfy it beforehand (a white-box test's synthetic board) proves
        // nothing either way.
        #[cfg(all(debug_assertions, any(test, feature = "testkit")))]
        let valid_before = *self
            .committed_valid
            .get_or_insert_with(|| self.committed.validate_state().is_ok());
        #[cfg(all(debug_assertions, not(any(test, feature = "testkit"))))]
        let valid_before = true;
        let mut staged = self.committed.fork();
        let outcome = change(&mut staged).and_then(|value| {
            staged.refresh_visibility()?;
            if metered {
                staged.check_history_capacity()?;
            }
            Ok(value)
        });
        match outcome {
            Ok(value) => {
                #[cfg(debug_assertions)]
                if valid_before && let Err(violation) = staged.validate_state() {
                    panic!("a transaction broke the state invariant: {violation}");
                }
                if let Some(mut suffix) = staged.table_events.take() {
                    suffix.project(&self.committed, &staged);
                    if let Some(out) = &mut self.committed.table_events {
                        let seating = suffix.published.seating();
                        for seat in seating.all() {
                            out.published[seat].append(&mut suffix.published[seat]);
                        }
                    }
                }
                self.committed.published = staged.published.take();
                self.committed.commit_staged_state(staged);
                #[cfg(all(debug_assertions, any(test, feature = "testkit")))]
                {
                    self.committed_valid = valid_before.then_some(true);
                }
                self.committed.state_token = crate::engine::next_identity_token();
                self.committed.priority_cache.take();
                Ok(value)
            }
            Err(error) => {
                if let Some(request) = staged.replacement_request.take() {
                    return Err(RuleError::ReplacementOrder(request));
                }
                let rules = &staged.state.rules;
                let entry = rules.frame.innermost(&rules.frames);
                Err(error.with_fault(rules.typed_fault.clone(), entry))
            }
        }
    }
}

/// The rules as they stood before an event, for the triggers that look back
/// at it (CR 603.10a) and for the facts of a damage transaction the event
/// consumes. An explicit read-only capture: it shares every rules table and
/// each viewer's handles with the game, and carries no audit history, trace
/// or publication record, so taking one copies no table.
pub struct PreEvent(RulesTxn);

impl Deref for PreEvent {
    type Target = RulesTxn;
    fn deref(&self) -> &RulesTxn {
        &self.0
    }
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn pre_event(&self) -> PreEvent {
        pre_event(self)
    }

    /// The same rules with `frame`'s program suspended at its instruction
    /// `cursor`, whose addresses and operands are then read as that
    /// instruction reads them.
    #[inline]
    pub(in crate::engine) fn resolving_at(&self, frame: &Resolving, cursor: u32) -> PreEvent {
        resolving_at(self, frame, cursor)
    }
}

fn resolving_at(txn: &RulesTxn, frame: &Resolving, cursor: u32) -> PreEvent {
    let mut at = pre_event(txn);
    let mut frame = frame.clone();
    frame.cursor = cursor;
    at.0.rules_mut().frames = vec![Frame::Resolve { frame }];
    at
}

fn pre_event(txn: &RulesTxn) -> PreEvent {
    PreEvent(RulesTxn {
        opening_library_sizes: txn.opening_library_sizes,
        prepared: txn.prepared.clone(),
        sampled_history_origin: txn.sampled_history_origin,
        card_index: txn.card_index.clone(),
        state: State {
            rules: txn.state.rules.clone(),
            knowledge: txn.state.knowledge.clone(),
            audit: AuditState {
                external_inputs: Shared::default(),
                journal: Shared::default(),
            },
        },
        cast_reversals: txn.cast_reversals,
        stream_buffer: Vec::new(),
        trace: TraceEvidence::new(TraceMode::Off),
        // A capture answers queries only; it never issues a receipt.
        executor: txn.executor,
        state_token: txn.state_token,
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
    })
}
