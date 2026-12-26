use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    remaining: u64,
}
impl Budget {
    pub fn new(units: u64) -> Self {
        Self { remaining: units }
    }
    pub fn unlimited() -> Self {
        Self::new(u64::MAX)
    }
    pub(crate) fn consume(&mut self) -> bool {
        if self.remaining == 0 {
            false
        } else {
            self.remaining -= 1;
            true
        }
    }
}
pub enum QueryValue {
    Observation(Observation),
    Decision(Option<Decision<Viewer>>),
    Validated(ValidatedResponse),
    SearchContext(SearchContext),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryRejection {
    UnavailableDuringSetup,
    InvalidViewer,
    InvalidResponse,
    UnsupportedBoundary,
    StaleOrForeignWork,
    InvalidRecoveryWork,
    Invariant,
}
pub enum QueryResult {
    Complete(QueryValue),
    Rejected(QueryRejection),
    Incomplete { work: Work, required_minimum: u64 },
}
testkit_fields! {
    pub struct Work {
        executor: u64,
        state_token: u64,
        data: WorkData,
        cache: Box<WorkCache>,
    }
}

impl Work {
    pub(crate) fn belongs_to_viewer(&self, viewer: PlayerId) -> bool {
        let (Query::Observe { viewer: owner }
        | Query::Decision { viewer: owner }
        | Query::Check { viewer: owner, .. }
        | Query::Search { viewer: owner, .. }) = &self.data.query;
        *owner == viewer
    }
}

// Pure derived accelerators live only in opaque, source/state-scoped Work.
// They never enter SavedWork or semantic State. Initialization remains lazy:
// Budget0 does not enumerate anything. The first existing unit computes each
// domain exactly as before; later units reuse it without changing row counts.
#[derive(Default)]
pub struct WorkCache {
    pub projection: Option<visibility::ProjectionIndex>,
    pub last_object: Option<CardId>,
    pub effects: Option<Vec<EffectKey>>,
    history_replay: Option<Box<HistoryReplay>>,
}
/// Replays `Prepared` and `audit.journal` from boundary zero to reconstruct a
/// viewer's complete `PermittedHistory`, verified against the seat's whole
/// `Knowledge`. Each Search history unit steps until the next
/// distinct view appears, so a full Search query is O(game length).
struct HistoryReplay {
    viewer: PlayerId,
    replay: Game,
    journal: ReplayJournal,
    target_boundary: u64,
    decision_index: usize,
    concession_index: usize,
    emitted: u64,
    verified: bool,
}
impl HistoryReplay {
    fn new(txn: &RulesTxn, viewer: PlayerId) -> Self {
        #[cfg_attr(not(feature = "testkit"), allow(unused_mut))]
        let mut prepared = txn.prepared.as_ref().clone();
        // Testkit's SearchWorldWitness attaches a profile match_source to a
        // Scenario board; replaying that board must preserve its Scenario origin.
        #[cfg(feature = "testkit")]
        if prepared.config.mode != Mode::Match {
            prepared.match_source = None;
        }
        let journal = txn.replay_journal();
        let mut replay = Game::with_trace(prepared, TraceMode::Off);
        // A refused room leaves the replay short, which `verified` then catches.
        replay.replay_in_room(journal.room).ok();
        Self {
            viewer,
            replay,
            journal,
            target_boundary: txn.state.rules.rule_steps,
            decision_index: 0,
            concession_index: 0,
            emitted: 0,
            verified: false,
        }
    }
    fn take_seat_view(
        &self,
        seat: usize,
        emitted: &mut u64,
    ) -> Result<Option<publish::stored_history::StoredPermittedView>, QueryRejection> {
        let knowledge = &self.replay.state.knowledge.visibility[seat];
        if knowledge.history_len == *emitted {
            return Ok(None);
        }
        if knowledge.history_len != *emitted + 1 {
            return Err(QueryRejection::Invariant);
        }
        *emitted = knowledge.history_len;
        knowledge
            .last_view
            .clone()
            .ok_or(QueryRejection::Invariant)
            .map(Some)
    }
    fn take_new_view(
        &mut self,
    ) -> Result<Option<publish::stored_history::StoredPermittedView>, QueryRejection> {
        let mut emitted = self.emitted;
        let view = self.take_seat_view(self.viewer.0 as usize, &mut emitted)?;
        self.emitted = emitted;
        Ok(view)
    }
    /// Executes at most one rules step, concession or decision so each call
    /// invokes `refresh_visibility` at most once (`history_len` grows by <= 1).
    fn step_one(&mut self) -> Result<bool, QueryRejection> {
        let decisions_done = self.decision_index;
        if let Some(input) = self.journal.concessions.get(self.concession_index)
            && input.after_decisions == decisions_done as u64
        {
            if input.boundary > self.target_boundary {
                return Err(QueryRejection::Invariant);
            }
            let current = self.replay.rule_boundary();
            if current < input.boundary {
                let _ = self.replay.advance(Budget::new(1));
                if self.replay.rule_boundary() <= current {
                    return Err(QueryRejection::Invariant);
                }
                return Ok(true);
            }
            if current != input.boundary {
                return Err(QueryRejection::Invariant);
            }
            self.replay
                .concede(input.player)
                .map_err(|_| QueryRejection::Invariant)?;
            if self.replay.state.audit.external_inputs.last() != Some(input) {
                return Err(QueryRejection::Invariant);
            }
            self.concession_index += 1;
            return Ok(true);
        }
        if let Some(input) = self.journal.decisions.get(self.decision_index) {
            // Probe with Budget(0) first so we never execute a rule step AND
            // submit an input in one call (which could advance history_len by 2).
            match self.replay.advance(Budget::new(0)) {
                Advance::AwaitingDecision(request) => {
                    if request.player != input.player || request.id != input.decision_id {
                        return Err(QueryRejection::Invariant);
                    }
                    self.replay
                        .respond(input.player, input.decision_id, input.answer.clone())
                        .map_err(|_| QueryRejection::Invariant)?;
                    self.decision_index += 1;
                    return Ok(true);
                }
                Advance::Suspended { .. } => {
                    let current = self.replay.rule_boundary();
                    if current >= self.target_boundary {
                        return Err(QueryRejection::Invariant);
                    }
                    let _ = self.replay.advance(Budget::new(1));
                    if self.replay.rule_boundary() <= current {
                        return Err(QueryRejection::Invariant);
                    }
                    return Ok(true);
                }
                _ => return Err(QueryRejection::Invariant),
            }
        }
        if self.concession_index != self.journal.concessions.len() {
            return Err(QueryRejection::Invariant);
        }
        let current = self.replay.rule_boundary();
        if current < self.target_boundary {
            let _ = self.replay.advance(Budget::new(1));
            if self.replay.rule_boundary() <= current {
                return Err(QueryRejection::Invariant);
            }
            return Ok(true);
        }
        if current != self.target_boundary {
            return Err(QueryRejection::Invariant);
        }
        Ok(false)
    }
    fn next_view(
        &mut self,
    ) -> Result<publish::stored_history::StoredPermittedView, QueryRejection> {
        loop {
            if let Some(view) = self.take_new_view()? {
                return Ok(view);
            }
            if !self.step_one()? {
                return Err(QueryRejection::Invariant);
            }
        }
    }
    fn finish_and_verify(&mut self, txn: &RulesTxn) -> Result<(), QueryRejection> {
        if self.verified {
            return Ok(());
        }
        while self.step_one()? {
            if self.take_new_view()?.is_some() {
                return Err(QueryRejection::Invariant);
            }
        }
        let expected = &txn.state.knowledge.visibility[self.viewer.0 as usize];
        let actual = &self.replay.state.knowledge.visibility[self.viewer.0 as usize];
        if actual != expected {
            return Err(QueryRejection::Invariant);
        }
        self.verified = true;
        Ok(())
    }
}
/// Computes every seat's domain-separated rolling SHA-256 view-history digest
/// in a single replay from `Prepared` and `audit.journal`, verifying each
/// seat's whole `Knowledge` at the current boundary.
pub(in crate::engine) fn view_history_sha256(txn: &RulesTxn) -> Result<Seats<String>, String> {
    let seating = txn.seating();
    let mut digests = seating.seats(|_| String::new());
    let mut emitted = seating.seats(|_| 0u64);
    let mut replay = HistoryReplay::new(txn, PlayerId(0));
    loop {
        for viewer in seating.all() {
            let seat = usize::from(viewer.0);
            if let Some(view) = replay
                .take_seat_view(seat, &mut emitted[viewer])
                .map_err(|e| format!("view history replay failed for seat {seat}: {e:?}"))?
            {
                digests[viewer] = visibility::next_history_digest(&digests[viewer], &view)?;
            }
        }
        if !replay
            .step_one()
            .map_err(|e| format!("view history replay failed: {e:?}"))?
        {
            break;
        }
    }
    for viewer in seating.all() {
        let seat = usize::from(viewer.0);
        let expected = &txn.state.knowledge.visibility[seat];
        let actual = &replay.replay.state.knowledge.visibility[seat];
        if emitted[viewer] != expected.history_len || actual != expected {
            return Err(format!(
                "view history verify failed for seat {seat}: {:?}",
                QueryRejection::Invariant
            ));
        }
    }
    Ok(digests)
}
impl WorkCache {
    fn history_replay(&mut self, game: &RulesTxn, viewer: PlayerId) -> &mut HistoryReplay {
        self.history_replay
            .get_or_insert_with(|| Box::new(HistoryReplay::new(game, viewer)))
    }
    fn projection(&mut self, game: &RulesTxn) -> &visibility::ProjectionIndex {
        self.projection
            .get_or_insert_with(|| game.projection_index())
    }
    fn next_object<'a>(&mut self, game: &'a RulesTxn) -> Option<&'a Object> {
        use std::ops::Bound::{Excluded, Unbounded};
        let next = match self.last_object {
            None => game.state.rules.objects.first_key_value(),
            Some(last) => game
                .state
                .rules
                .objects
                .range((Excluded(last), Unbounded))
                .next(),
        };
        if let Some((key, _)) = next {
            self.last_object = Some(key);
        }
        next.map(|(_, object)| object)
    }
    fn effects(&mut self, game: &RulesTxn) -> &[EffectKey] {
        self.effects
            .get_or_insert_with(|| game.published_effect_keys())
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "query", rename_all = "snake_case", deny_unknown_fields)]
pub enum Query {
    Observe {
        viewer: PlayerId,
    },
    Decision {
        viewer: PlayerId,
    },
    Check {
        viewer: PlayerId,
        token: DecisionToken,
        answer: Answer,
    },
    Search {
        viewer: PlayerId,
        sampling_seed: String,
    },
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
/// The captured decision uses the public joint-rule vocabulary in saved work.
pub struct ObservationWork {
    pub cursor: u32,
    pub view: PermittedView,
    pub decision: Option<Decision<Viewer>>,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "task", rename_all = "snake_case", deny_unknown_fields)]
pub enum Task {
    // Sidecar v37 includes copied spells in public stack observations.
    // Projection/request headers remain explicit work, never hidden work
    // performed even when the caller grants no budget.
    Initialize,
    Observe {
        builder: ObservationWork,
    },
    Decision,
    Check,
    Search {
        builder: ObservationWork,
        observation: Option<Box<Observation>>,
        history: PermittedHistory,
        decks: Vec<OpenDecklist>,
    },
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkData {
    pub query: Query,
    pub task: Task,
    pub units_done: u64,
}
#[mtg_de::via_value]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedWork {
    pub work_version: u32,
    pub build_id: String,
    pub catalog_digest: String,
    pub state_sha256: String,
    pub data: WorkData,
}

impl RulesTxn {
    /// When the entire observation fits and the decision has no candidate
    /// enumeration, the last published history row is the completed builder.
    /// Partial budgets still produce their original resumable work prefix.
    #[inline]
    pub(in crate::engine) fn observe_committed(
        &self,
        viewer: PlayerId,
        budget: Budget,
    ) -> QueryResult {
        observe_committed(self, viewer, budget)
    }

    /// Returns the viewer's committed observation backed by `StoredPermittedView`
    /// when the committed fast path applies, or `Ok(None)` when the full query
    /// builder is needed.
    #[inline]
    pub(in crate::engine) fn observe_committed_view(
        &self,
        viewer: PlayerId,
        budget: Budget,
    ) -> Result<Option<publish::stored_history::CommittedObservation>, QueryRejection> {
        observe_committed_view(self, viewer, budget)
    }

    #[inline]
    pub(in crate::engine) fn observe_for_policy<'c>(
        &self,
        viewer: PlayerId,
        budget: Budget,
        cache: &'c mut publish::stored_history::PublicViewCache,
    ) -> Result<Option<&'c Observation>, QueryRejection> {
        observe_for_policy(self, viewer, budget, cache)
    }

    #[inline]
    pub fn observe(&self, viewer: PlayerId, budget: Budget) -> QueryResult {
        observe(self, viewer, budget)
    }

    #[inline]
    pub fn player_decision_for(&self, viewer: PlayerId, budget: Budget) -> QueryResult {
        player_decision_for(self, viewer, budget)
    }

    #[inline]
    pub fn check_player_response(
        &self,
        viewer: PlayerId,
        token: DecisionToken,
        answer: Answer,
        budget: Budget,
    ) -> QueryResult {
        check_player_response(self, viewer, token, answer, budget)
    }

    #[inline]
    pub fn search_context(
        &self,
        viewer: PlayerId,
        sampling_seed: String,
        budget: Budget,
    ) -> QueryResult {
        search_context(self, viewer, sampling_seed, budget)
    }

    #[inline]
    pub(crate) fn start_work(&self, query: Query) -> Result<Work, QueryRejection> {
        start_work(self, query)
    }

    #[inline]
    pub(crate) fn initial_query_task(&self, query: &Query) -> Result<Task, QueryRejection> {
        initial_query_task(self, query)
    }

    #[inline]
    fn begin_query(&self, query: Query, budget: Budget) -> QueryResult {
        begin_query(self, query, budget)
    }

    #[inline]
    pub fn resume_work(&self, work: Work, budget: Budget) -> QueryResult {
        resume_work(self, work, budget)
    }

    #[inline]
    fn observation_unit(
        &self,
        b: &mut ObservationWork,
        cache: &mut WorkCache,
    ) -> Result<bool, QueryRejection> {
        observation_unit(self, b, cache)
    }

    #[inline]
    fn query_unit(
        &self,
        data: &mut WorkData,
        cache: &mut WorkCache,
    ) -> Result<Option<QueryValue>, QueryRejection> {
        query_unit(self, data, cache)
    }

    #[inline]
    pub fn save_work(&self, work: &Work) -> Result<String, String> {
        save_work(self, work)
    }

    #[inline]
    pub fn restore_work(&self, json: &str) -> Result<Work, String> {
        restore_work(self, json)
    }
}

fn observe_for_policy<'c>(
    txn: &RulesTxn,
    viewer: PlayerId,
    budget: Budget,
    cache: &'c mut publish::stored_history::PublicViewCache,
) -> Result<Option<&'c Observation>, QueryRejection> {
    if txn.setup_automatic() {
        return Err(QueryRejection::UnavailableDuringSetup);
    }
    if !txn.seating().has(viewer) {
        return Err(QueryRejection::InvalidViewer);
    }
    if !txn.state.rules.pending_concessions.is_empty() {
        return Err(QueryRejection::UnsupportedBoundary);
    }
    if txn.published.is_some()
        && let Some(row) = txn.state.knowledge.visibility[viewer.0 as usize]
            .last_view
            .as_ref()
        && budget.remaining
            >= 1 + txn.seating().len() as u64
                + txn.state.rules.objects.len() as u64
                + txn.state.rules.stack.len() as u64
                + row.effects.len() as u64
        && let Ok(decision) = txn.viewer_decision_without_hints(viewer)
    {
        let decision_context = txn.policy_decision_context(viewer, decision.as_ref());
        return Ok(Some(cache.update_seat(
            viewer,
            row,
            decision,
            decision_context,
            crate::formats::OBSERVATION_VERSION,
        )));
    }
    Ok(None)
}
fn observe_committed_view(
    txn: &RulesTxn,
    viewer: PlayerId,
    budget: Budget,
) -> Result<Option<publish::stored_history::CommittedObservation>, QueryRejection> {
    if txn.setup_automatic() {
        return Err(QueryRejection::UnavailableDuringSetup);
    }
    if !txn.seating().has(viewer) {
        return Err(QueryRejection::InvalidViewer);
    }
    if !txn.state.rules.pending_concessions.is_empty() {
        return Err(QueryRejection::UnsupportedBoundary);
    }
    #[cfg(debug_assertions)]
    let _work = txn.start_work(Query::Observe { viewer })?;
    if txn.published.is_some()
        && let Some(row) = txn.state.knowledge.visibility[viewer.0 as usize]
            .last_view
            .as_ref()
        && budget.remaining
            >= 1 + txn.seating().len() as u64
                + txn.state.rules.objects.len() as u64
                + txn.state.rules.stack.len() as u64
                + row.effects.len() as u64
        && let Ok(decision) = txn.viewer_decision(viewer)
    {
        let decision_context = txn.permitted_decision_context(viewer, decision.as_ref());
        let committed = publish::stored_history::CommittedObservation {
            view: row.clone(),
            card_looks: Default::default(),
            combat_forecast: vec![],
            decision,
            decision_context,
            observation_version: crate::formats::OBSERVATION_VERSION,
        };
        #[cfg(debug_assertions)]
        {
            let QueryResult::Complete(QueryValue::Observation(full)) =
                txn.resume_work(_work, budget)
            else {
                panic!("committed observation exceeded its builder budget or was rejected");
            };
            assert_eq!(
                committed.to_observation(),
                full,
                "committed observation differs from full builder"
            );
            let mut streamed = Vec::new();
            committed
                .write_canonical(&mut streamed)
                .expect("streamed canonical observation");
            assert_eq!(
                streamed,
                canonical(&full).expect("canonical observation").as_bytes(),
                "streamed canonical observation differs from canonical()"
            );
        }
        return Ok(Some(committed));
    }
    Ok(None)
}
fn observe_committed(_txn: &RulesTxn, viewer: PlayerId, budget: Budget) -> QueryResult {
    let work = match _txn.start_work(Query::Observe { viewer }) {
        Ok(work) => work,
        Err(error) => return QueryResult::Rejected(error),
    };
    if _txn.published.is_some()
        && let Some(row) = _txn.state.knowledge.visibility[viewer.0 as usize]
            .last_view
            .as_ref()
        && budget.remaining
            >= 5 + _txn.state.rules.objects.len() as u64
                + _txn.state.rules.stack.len() as u64
                + row.effects.len() as u64
        && let Ok(decision) = _txn.viewer_decision(viewer)
    {
        let observation = Observation {
            card_looks: Default::default(),
            combat_forecast: vec![],
            observation_version: crate::formats::OBSERVATION_VERSION,
            decision_context: _txn.permitted_decision_context(viewer, decision.as_ref()),
            view: row.to_public(),
            decision,
        };
        #[cfg(debug_assertions)]
        {
            let QueryResult::Complete(QueryValue::Observation(full)) =
                _txn.resume_work(work, budget)
            else {
                panic!("committed observation exceeded its builder budget or was rejected");
            };
            assert_eq!(
                observation, full,
                "committed observation differs from full builder"
            );
        }
        return QueryResult::Complete(QueryValue::Observation(observation));
    }
    _txn.resume_work(work, budget)
}
fn observe(txn: &RulesTxn, viewer: PlayerId, budget: Budget) -> QueryResult {
    txn.begin_query(Query::Observe { viewer }, budget)
}
fn player_decision_for(txn: &RulesTxn, viewer: PlayerId, budget: Budget) -> QueryResult {
    txn.begin_query(Query::Decision { viewer }, budget)
}
fn check_player_response(
    txn: &RulesTxn,
    viewer: PlayerId,
    token: DecisionToken,
    answer: Answer,
    budget: Budget,
) -> QueryResult {
    txn.begin_query(
        Query::Check {
            viewer,
            token,
            answer,
        },
        budget,
    )
}
fn search_context(
    txn: &RulesTxn,
    viewer: PlayerId,
    sampling_seed: String,
    budget: Budget,
) -> QueryResult {
    txn.begin_query(
        Query::Search {
            viewer,
            sampling_seed,
        },
        budget,
    )
}
fn start_work(txn: &RulesTxn, query: Query) -> Result<Work, QueryRejection> {
    let viewer = match &query {
        Query::Observe { viewer }
        | Query::Decision { viewer }
        | Query::Check { viewer, .. }
        | Query::Search { viewer, .. } => *viewer,
    };
    if txn.setup_automatic() {
        return Err(QueryRejection::UnavailableDuringSetup);
    }
    if !txn.seating().has(viewer) {
        return Err(QueryRejection::InvalidViewer);
    }
    if !txn.state.rules.pending_concessions.is_empty() {
        return Err(QueryRejection::UnsupportedBoundary);
    }
    if let Query::Search { sampling_seed, .. } = &query
        && (!matches!(txn.state.rules.frame, Frame::Priority)
            || txn.state.rules.pending.is_some()
            || txn.sampled_history_origin.is_some()
            || !txn.is_live(viewer)
            || sampling_seed.is_empty()
            || sampling_seed.len() > 128)
    {
        return Err(QueryRejection::UnsupportedBoundary);
    }
    Ok(Work {
        executor: txn.executor,
        state_token: txn.state_token,
        data: WorkData {
            query,
            task: Task::Initialize,
            units_done: 0,
        },
        cache: Box::default(),
    })
}
fn initial_query_task(txn: &RulesTxn, query: &Query) -> Result<Task, QueryRejection> {
    let viewer = match query {
        Query::Observe { viewer }
        | Query::Decision { viewer }
        | Query::Check { viewer, .. }
        | Query::Search { viewer, .. } => *viewer,
    };
    let observe = || -> Result<ObservationWork, QueryRejection> {
        Ok(ObservationWork {
            cursor: 0,
            view: txn
                .blank_view(viewer)
                .map_err(|_| QueryRejection::Invariant)?,
            decision: txn
                .viewer_decision(viewer)
                .map_err(|_| QueryRejection::Invariant)?,
        })
    };
    let task = match query {
        Query::Observe { .. } => Task::Observe {
            builder: observe()?,
        },
        Query::Decision { .. } => Task::Decision,
        Query::Check { .. } => Task::Check,
        Query::Search { .. } => Task::Search {
            builder: observe()?,
            observation: None,
            history: PermittedHistory::default(),
            decks: vec![],
        },
    };
    Ok(task)
}
fn begin_query(txn: &RulesTxn, query: Query, budget: Budget) -> QueryResult {
    match txn.start_work(query) {
        Ok(work) => txn.resume_work(work, budget),
        Err(e) => QueryResult::Rejected(e),
    }
}
fn resume_work(txn: &RulesTxn, mut work: Work, mut budget: Budget) -> QueryResult {
    if work.executor != txn.executor || work.state_token != txn.state_token {
        return QueryResult::Rejected(QueryRejection::StaleOrForeignWork);
    }
    while budget.consume() {
        let Some(units) = work.data.units_done.checked_add(1) else {
            return QueryResult::Rejected(QueryRejection::Invariant);
        };
        work.data.units_done = units;
        match txn.query_unit(&mut work.data, &mut work.cache) {
            Ok(Some(value)) => return QueryResult::Complete(value),
            Ok(None) => {}
            Err(e) => return QueryResult::Rejected(e),
        }
    }
    QueryResult::Incomplete {
        work,
        required_minimum: 1,
    }
}
fn observation_unit(
    txn: &RulesTxn,
    b: &mut ObservationWork,
    cache: &mut WorkCache,
) -> Result<bool, QueryRejection> {
    let cursor = b.cursor as usize;
    let viewer = b.view.viewer;
    let seats = txn.seating().len();
    if cursor < seats {
        b.view.players.push(
            txn.visible_player_indexed(viewer, PlayerId(cursor as u8), cache.projection(txn))
                .map_err(|_| QueryRejection::Invariant)?,
        );
    } else if cursor < seats + txn.state.rules.objects.len() {
        if let Some(object) = cache.next_object(txn)
            && let Some(visible) = txn
                .visible_object_indexed(viewer, object, cache.projection(txn))
                .map_err(|_| QueryRejection::Invariant)?
        {
            if visible.zone == Zone::Exile {
                b.view.players[visible.owner.0 as usize]
                    .exile
                    .push(visible.handle.clone());
            }
            b.view.objects.push(visible);
        }
    } else if cursor < seats + txn.state.rules.objects.len() + txn.state.rules.stack.len() {
        b.view.stack.push(
            txn.visible_stack(viewer, cursor - seats - txn.state.rules.objects.len())
                .map_err(|_| QueryRejection::Invariant)?,
        );
    }
    let base = seats + txn.state.rules.objects.len() + txn.state.rules.stack.len();
    let live_effect_count = cache.effects(txn).len();
    let effect_count = live_effect_count;
    b.cursor = b.cursor.checked_add(1).ok_or(QueryRejection::Invariant)?;
    if cursor >= base && cursor < base + effect_count {
        let effect = txn.visible_effect(viewer, &cache.effects(txn)[cursor - base]);
        b.view
            .effects
            .push(effect.map_err(|_| QueryRejection::Invariant)?);
    }

    let extra = effect_count;
    if b.cursor as usize >= base + extra {
        RulesTxn::order_view_objects(&mut b.view);
        return Ok(true);
    }
    Ok(false)
}
fn query_unit(
    txn: &RulesTxn,
    data: &mut WorkData,
    cache: &mut WorkCache,
) -> Result<Option<QueryValue>, QueryRejection> {
    if matches!(data.task, Task::Initialize) {
        data.task = txn.initial_query_task(&data.query)?;
        return Ok(None);
    }
    match (&data.query, &mut data.task) {
        (Query::Observe { .. }, Task::Observe { builder }) => {
            if !txn.observation_unit(builder, cache)? {
                return Ok(None);
            }
            // Work is consumed at completion. Move its assembled rows out;
            // no observable incomplete prefix is changed by this placeholder.
            let Task::Observe { builder } = std::mem::replace(&mut data.task, Task::Decision)
            else {
                return Err(QueryRejection::Invariant);
            };
            Ok(Some(QueryValue::Observation(Observation {
                card_looks: Default::default(),
                combat_forecast: vec![],
                observation_version: crate::formats::OBSERVATION_VERSION,
                decision_context: txn
                    .permitted_decision_context(builder.view.viewer, builder.decision.as_ref()),
                view: builder.view,
                decision: builder.decision,
            })))
        }
        (Query::Decision { viewer }, Task::Decision) => Ok(Some(QueryValue::Decision(
            txn.viewer_decision(*viewer)
                .map_err(|_| QueryRejection::Invariant)?,
        ))),
        (
            Query::Check {
                viewer,
                token,
                answer,
            },
            Task::Check,
        ) => {
            txn.validate_player_token(*viewer, token)
                .map_err(|_| QueryRejection::InvalidResponse)?;
            let receipt = txn
                .check_response(*viewer, txn.state.rules.revision, answer.clone())
                .map_err(|_| QueryRejection::InvalidResponse)?;
            Ok(Some(QueryValue::Validated(receipt)))
        }
        (
            Query::Search {
                viewer,
                sampling_seed,
            },
            Task::Search {
                builder,
                observation,
                history,
                decks,
            },
        ) => {
            if observation.is_none() {
                if txn.observation_unit(builder, cache)? {
                    // Search remains incomplete here. Keep its historical
                    // builder scratch intact for exact saved-work recovery.
                    *observation = Some(Box::new(Observation {
                        card_looks: Default::default(),
                        combat_forecast: vec![],
                        observation_version: crate::formats::OBSERVATION_VERSION,
                        decision_context: txn.permitted_decision_context(
                            builder.view.viewer,
                            builder.decision.as_ref(),
                        ),
                        view: builder.view.clone(),
                        decision: builder.decision.clone(),
                    }));
                }
                return Ok(None);
            }
            let expected_len = txn.state.knowledge.visibility[viewer.0 as usize].history_len;
            if (history.len() as u64) < expected_len {
                let replay = cache.history_replay(txn, *viewer);
                let view = replay.next_view()?;
                history.push_stored(view);
                if history.len() as u64 == expected_len {
                    replay.finish_and_verify(txn)?;
                }
                return Ok(None);
            }
            if expected_len == 0 {
                cache.history_replay(txn, *viewer).finish_and_verify(txn)?;
            }
            if decks.len() < txn.seating().len() {
                let player = PlayerId(decks.len() as u8);
                let mut definitions = BTreeMap::new();
                for card in txn
                    .prepared
                    .config
                    .cards
                    .iter()
                    .filter(|c| c.owner == player)
                {
                    let count = definitions.entry(card.oracle_id.clone()).or_insert(0_u32);
                    *count = count.checked_add(1).ok_or(QueryRejection::Invariant)?;
                }
                decks.push(OpenDecklist {
                    player,
                    definitions,
                });
                return Ok(None);
            }
            Ok(Some(QueryValue::SearchContext(SearchContext {
                context_version: crate::formats::SEARCH_CONTEXT_VERSION,
                observation: *observation.take().ok_or(QueryRejection::Invariant)?,
                permitted_history: std::mem::take(history),
                open_decklists: std::mem::take(decks),
                catalog_digest: txn.prepared.catalog_digest.clone(),
                profile_id: txn.prepared.config.profile.clone(),
                sampling_seed: sampling_seed.clone(),
            })))
        }
        _ => Err(QueryRejection::Invariant),
    }
}
fn save_work(txn: &RulesTxn, work: &Work) -> Result<String, String> {
    if work.executor != txn.executor || work.state_token != txn.state_token {
        return Err("stale or foreign work".into());
    }
    canonical(&SavedWork {
        work_version: crate::formats::WORK_VERSION,
        build_id: build_id().into(),
        catalog_digest: txn.prepared.catalog_digest.clone(),
        state_sha256: txn.state_digest()?,
        data: work.data.clone(),
    })
}
fn restore_work(txn: &RulesTxn, json: &str) -> Result<Work, String> {
    let saved: SavedWork = strict_read(json)?;
    if saved.work_version != crate::formats::WORK_VERSION
        || saved.build_id != build_id()
        || saved.catalog_digest != txn.prepared.catalog_digest
        || saved.state_sha256 != txn.state_digest()?
    {
        return Err("query recovery identity mismatch".into());
    }
    let mut work = txn
        .start_work(saved.data.query.clone())
        .map_err(|_| "unsupported recovered query")?;
    let total_units = txn.query_work_units(&saved.data.query)?;
    if saved.data.units_done >= total_units {
        return Err("invalid recovered query cursor".into());
    }
    for _ in 0..saved.data.units_done {
        work.data.units_done += 1;
        if txn
            .query_unit(&mut work.data, &mut work.cache)
            .map_err(|_| "invalid query prefix")?
            .is_some()
        {
            return Err("saved work is already complete".into());
        }
    }
    if work.data != saved.data {
        return Err("saved scratch does not match recomputed query prefix".into());
    }
    Ok(work)
}

impl RulesTxn {
    #[inline]
    pub(crate) fn observation_work_units(&self, _viewer: PlayerId) -> Result<u64, String> {
        observation_work_units(self, _viewer)
    }

    // A saved prefix must fit this exact task's row/conversion count. History
    // cannot stand in for effect, decision-candidate or response-entry work.
    #[inline]
    pub(crate) fn query_work_units(&self, query: &Query) -> Result<u64, String> {
        query_work_units(self, query)
    }
}

fn observation_work_units(txn: &RulesTxn, _viewer: PlayerId) -> Result<u64, String> {
    (txn.seating().len() as u64)
        .checked_add(txn.state.rules.objects.len() as u64)
        .and_then(|n| n.checked_add(txn.state.rules.stack.len() as u64))
        .and_then(|n| n.checked_add(txn.published_effect_keys().len() as u64))
        .ok_or_else(|| "observation work resource limit".into())
}
fn query_work_units(txn: &RulesTxn, query: &Query) -> Result<u64, String> {
    let body_units: Result<u64, String> = match query {
        Query::Observe { viewer } => txn.observation_work_units(*viewer),
        Query::Decision { .. } | Query::Check { .. } => Ok(1),
        Query::Search { viewer, .. } => txn
            .observation_work_units(*viewer)?
            .checked_add(
                txn.state
                    .knowledge
                    .visibility
                    .get(viewer.0 as usize)
                    .ok_or("invalid context viewer")?
                    .history_len,
            )
            .and_then(|n| n.checked_add(txn.seating().len() as u64 + 1))
            .ok_or_else(|| "context work resource limit".into()),
    };
    body_units?
        .checked_add(1)
        .ok_or_else(|| "query initialization work resource limit".into())
}
