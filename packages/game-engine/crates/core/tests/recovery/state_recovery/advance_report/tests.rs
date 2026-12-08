use super::*;

// Frozen pre-report advance algorithm: independent state/budget/trace oracle.
trait ReferenceAdvance {
    fn reference_advance(&mut self, budget: Budget) -> Advance;
}
impl ReferenceAdvance for Game {
    fn reference_advance(&mut self, mut budget: Budget) -> Advance {
        loop {
            if let Frame::Finished { winner } = self.state.rules.frame {
                return Advance::Finished { winner };
            }
            if let Frame::Fault { reason } = &self.state.rules.frame {
                return Advance::Fault(reason.clone());
            }
            if matches!(self.state.rules.frame, Frame::Draw) {
                return Advance::Draw;
            }
            if self.state.rules.pending.is_none() && self.state.rules.pending_concessions.is_empty()
            {
                for p in self.live_players() {
                    match self.decision_for(p) {
                        Ok(Some(r)) => return Advance::AwaitingDecision(r),
                        Ok(None) => {}
                        Err(e) => return Advance::Fault(e),
                    }
                }
            }
            if !budget.consume() {
                return Advance::Suspended {
                    required_minimum: 1,
                };
            }
            // A rules step commits atomically. Resource/invariant failures retain
            // its pre-step state and become faults, never wins/losses/draws.
            let mut next = self.fork();
            if let Err(reason) = next.step() {
                self.state.rules.frames.clear();
                self.state.rules.frame = Frame::Fault {
                    reason: reason.clone(),
                };
                self.state_token = Arc::new(());
                return Advance::Fault(reason);
            }
            let Some(steps) = next.state.rules.rule_steps.checked_add(1) else {
                // Rule-boundary overflow latches a fault like other execution failures.
                let reason = String::from("execution boundary resource limit");
                self.state.rules.typed_fault = None;
                self.state.rules.frames.clear();
                self.state.rules.frame = Frame::Fault {
                    reason: reason.clone(),
                };
                self.state_token = Arc::new(());
                return Advance::Fault(reason);
            };
            next.state.rules.rule_steps = steps;
            if let Err(reason) = next.refresh_visibility() {
                return Advance::Fault(reason);
            }
            self.state = next.committed.state;
            self.trace = next.committed.trace;
            self.state_token = Arc::new(());
        }
    }
}
fn fixture() -> Game {
    Game::with_trace(
        FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
        TraceMode::Off,
    )
}
fn answer(game: &mut Game, response: Answer) {
    let finish = matches!(
        response,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    );
    let Advance::AwaitingDecision(request) = game.advance(Budget::unlimited()) else {
        panic!("decision")
    };
    game.respond(request.player, request.id, response).unwrap();
    if finish {
        game.complete_test_mana();
    }
}
fn pending_identity(game: &Game) -> CoreInputIdentity {
    let counts = game.accepted_input_counts().unwrap();
    let input = game.state.rules.pending.as_ref().unwrap();
    CoreInputIdentity::Decision {
        journal_ordinal: counts.decisions - 1,
        decision_id: input.decision_id,
        player: input.player,
    }
}
fn projection(game: &Game, viewer: PlayerId) -> serde_json::Value {
    match game.observe(viewer, Budget::unlimited()) {
        QueryResult::Complete(QueryValue::Observation(value)) => {
            serde_json::to_value(value).unwrap()
        }
        QueryResult::Rejected(reason) => serde_json::json!({"rejection":format!("{reason:?}")}),
        _ => panic!("query"),
    }
}
fn compare(game: &Game, budget: u64) -> (Game, AdvanceReport) {
    let mut reported = game.fork();
    let mut ordinary = game.fork();
    let mut reference = game.fork();
    let result = reported.advance_with_report(Budget::new(budget));
    assert_eq!(result.advance, ordinary.advance(Budget::new(budget)));
    assert_eq!(
        result.advance,
        reference.reference_advance(Budget::new(budget))
    );
    for other in [&ordinary, &reference] {
        assert_eq!(reported.state, other.state);
        assert_eq!(reported.trace, other.trace);
        assert_eq!(reported.journal(), other.journal());
        assert_eq!(
            reported.state_digest().unwrap(),
            other.state_digest().unwrap()
        );
        for viewer in (0..4).map(PlayerId) {
            assert_eq!(projection(&reported, viewer), projection(other, viewer));
        }
    }
    (reported, result)
}
#[test]
fn ordinary_consumption_matches_original_advance_at_all_budgets_and_trace_modes() {
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        let mut game = Game::with_trace(
            FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
            mode,
        );
        assert_eq!(
            game.accepted_input_counts().unwrap(),
            AcceptedInputCounts {
                decisions: 0,
                concessions: 0
            }
        );
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            answer(&mut game, selected_answer)
        };
        let identity = pending_identity(&game);
        let boundary = game.rule_boundary();
        for budget in [0, 1, 64, u64::MAX] {
            let (_, report) = compare(&game, budget);
            if budget == 0 {
                assert!(report.processed.is_empty());
            } else {
                assert_eq!(
                    report.processed,
                    vec![InputProcessingFact {
                        identity,
                        cause: InputProcessingCause::RulesStep,
                        boundary: boundary + 1
                    }]
                );
            }
        }
        let mut disabled = game.fork();
        let sentinel = InputProcessingFact {
            identity,
            cause: InputProcessingCause::RulesStep,
            boundary: 999,
        };
        let mut facts = vec![sentinel];
        disabled.advance_internal::<false, true>(Budget::unlimited(), &mut facts);
        assert_eq!(facts, vec![sentinel]);
    }
}
#[test]
fn actor_and_target_departures_report_actual_pending_removal_not_boundary_progress() {
    for departing in [0, 1, 2, 3] {
        let mut game = fixture();
        {
            let selected_answer = game.next_test_decision().cast(CardId(1));
            answer(&mut game, selected_answer)
        };
        // Announce target before its owner/default controller disappears.
        let Advance::AwaitingDecision(Decision {
            reason: Reason::Targets { .. },
            ..
        }) = game.advance(Budget::unlimited())
        else {
            panic!("targets")
        };
        let object = game.object_id(CardId(2)).unwrap();
        {
            let selected_answer = game.next_test_decision().targets(vec![object]);
            answer(&mut game, selected_answer)
        };
        let identity = pending_identity(&game);
        game.concede(PlayerId(departing)).unwrap();
        let boundary = game.rule_boundary();
        for budget in [0, 1, 64, u64::MAX] {
            compare(&game, budget);
        }
        let (mut after, report) = compare(&game, 1);
        let concession = InputProcessingFact {
            identity: CoreInputIdentity::Concession {
                concession_ordinal: 0,
                player: PlayerId(departing),
            },
            cause: InputProcessingCause::DepartureStep,
            boundary: boundary + 1,
        };
        if departing == 3 {
            assert_eq!(report.processed, vec![concession]);
            assert!(after.state.rules.pending.is_some());
            let next = after.advance_with_report(Budget::new(1));
            assert_eq!(next.processed[0].identity, identity);
            assert_eq!(next.processed[0].cause, InputProcessingCause::RulesStep);
        } else {
            assert_eq!(
                report.processed,
                vec![
                    InputProcessingFact {
                        identity,
                        cause: InputProcessingCause::DepartureStep,
                        boundary: boundary + 1
                    },
                    concession
                ]
            );
            assert!(after.state.rules.pending.is_none());
        }
    }
}
