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

#[cfg(test)]
mod tests {
    use super::*;

    fn finish(s: &PlayerSession<'_>, mut r: QueryResult) -> QueryValue {
        loop {
            r = match r {
                QueryResult::Complete(v) => return v,
                QueryResult::Incomplete { work, .. } => s.resume(work, Budget::new(1)),
                QueryResult::Rejected(e) => panic!("{e:?}"),
            };
        }
    }

    #[test]
    fn sessions_enforce_privacy_purity_and_token_boundaries() {
        let raw = include_str!("../../../../tests/fixtures/expected-ir.json");
        let g = Game::new(
            Prepared::admit(Catalog::read(raw).unwrap(), ScenarioConfig::land_return()).unwrap(),
        );
        let (before, pass) = (
            g.snapshot().unwrap(),
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
        for v in [PlayerId(0), PlayerId(1)] {
            let s = g.player_session(v);
            let QueryValue::Observation(obs) = finish(&s, s.observe(Budget::new(0))) else {
                panic!()
            };
            assert!(
                obs.view.viewer == v
                    && obs.view.objects.iter().any(|o| o.oracle_id == SPELL) == (v == PlayerId(0))
            );
            let QueryValue::Decision(dec) = finish(&s, s.decision(Budget::new(0))) else {
                panic!()
            };
            assert_eq!(dec, obs.decision);
            let QueryValue::SearchContext(ctx) =
                finish(&s, s.search_context("s".into(), Budget::new(0)))
            else {
                panic!()
            };
            let QueryResult::Complete(QueryValue::SearchContext(exp)) =
                g.search_context(v, "s".into(), Budget::unlimited())
            else {
                panic!()
            };
            assert_eq!(ctx, exp);
        }
        let s0 = g.player_session(PlayerId(0));
        let QueryValue::Decision(Some(req)) = finish(&s0, s0.decision(Budget::new(0))) else {
            panic!()
        };
        assert!(matches!(
            finish(
                &s0,
                s0.check_response(req.id.clone(), pass.clone(), Budget::new(0))
            ),
            QueryValue::Validated(_)
        ));
        assert_eq!(g.snapshot().unwrap(), before);
        let inv = g.player_session(PlayerId(4));
        for res in [
            inv.observe(Budget::new(0)),
            inv.decision(Budget::new(0)),
            inv.check_response(DecisionToken("x".into()), pass.clone(), Budget::new(0)),
            inv.search_context("s".into(), Budget::new(0)),
        ] {
            assert!(matches!(
                res,
                QueryResult::Rejected(QueryRejection::InvalidViewer)
            ));
        }
        assert!(matches!(
            g.player_session(PlayerId(1))
                .check_response(req.id, pass, Budget::unlimited()),
            QueryResult::Rejected(QueryRejection::InvalidResponse)
        ));
    }
}
