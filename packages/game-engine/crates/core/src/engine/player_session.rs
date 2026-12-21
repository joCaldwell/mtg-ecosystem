use super::*;

/// Read-only native query access for one host-authorized player.
///
/// Hosts authenticate the caller before constructing this facade. Policies can
/// receive a session without receiving the authoritative `RulesTxn`; queries remain
/// budgeted, pure, and scoped to the bound viewer, executor, and state epoch.
///
/// `Work` and `ValidatedResponse` remain opaque host objects. A host may resume
/// work or submit a completed receipt; neither is a client transport payload.
/// Only the existing player projections/requests cross that boundary.
///
/// The facade deliberately provides no snapshot or raw-state access:
///
/// ```compile_fail
/// use mtg_core::PlayerSession;
/// fn snapshot_is_not_player_data(session: &PlayerSession<'_>) {
///     session.snapshot();
/// }
/// ```
pub struct PlayerSession<'a> {
    game: &'a RulesTxn,
    viewer: PlayerId,
}

impl RulesTxn {
    /// Bind query access to a player already authorized by the host.
    /// Invalid player IDs are rejected by the budgeted query entry points.
    #[inline]
    pub fn player_session(&self, viewer: PlayerId) -> PlayerSession<'_> {
        player_session(self, viewer)
    }
}

fn player_session(txn: &RulesTxn, viewer: PlayerId) -> PlayerSession<'_> {
    PlayerSession { game: txn, viewer }
}

impl PlayerSession<'_> {
    pub fn observe(&self, budget: Budget) -> QueryResult {
        self.game.observe(self.viewer, budget)
    }

    pub fn decision(&self, budget: Budget) -> QueryResult {
        self.game.player_decision_for(self.viewer, budget)
    }

    pub fn check_response(
        &self,
        token: DecisionToken,
        response: Answer,
        budget: Budget,
    ) -> QueryResult {
        self.game
            .check_player_response(self.viewer, token, response, budget)
    }

    pub fn resume(&self, work: Work, budget: Budget) -> QueryResult {
        if !work.belongs_to_viewer(self.viewer) {
            return QueryResult::Rejected(QueryRejection::StaleOrForeignWork);
        }
        self.game.resume_work(work, budget)
    }

    pub fn search_context(&self, sampling_seed: String, budget: Budget) -> QueryResult {
        self.game.search_context(self.viewer, sampling_seed, budget)
    }
}
