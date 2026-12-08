//! Source-only oracle tests for immutable Prepared ownership, not timing claims.
use super::*;

fn historical() -> Prepared {
    FixtureCatalog::Base.admit(ScenarioConfig::land_return())
}
fn admitted_match() -> Prepared {
    Prepared::admit_pod(
        FixtureCatalog::Match.get().clone(),
        MatchConfig::for_profile("commander-foundations-v1", [21; 32], PlayerId(0)).unwrap(),
    )
    .unwrap()
}

// Independently spell out ALL original derived-Clone Prepared fields. A new
// Prepared field must be accounted for here at compile time. Catalog was already
// shared in the frozen implementation; all other owned data are deeply copied.
// This is the old fork ownership oracle, NOT an alternate rules interpreter.
fn old_deep_owned_fork(game: &Game) -> Game {
    Game {
        committed: RulesTxn {
            sampled_history_origin: None,
            opening_library_sizes: game.opening_library_sizes,
            prepared: Arc::new(Prepared {
                match_source: game.prepared.match_source.clone(),
                catalog: Arc::clone(&game.prepared.catalog),
                catalog_digest: game.prepared.catalog_digest.clone(),
                config: game.prepared.config.clone(),
                profile_digest: game.prepared.profile_digest.clone(),
                stack_limit: game.prepared.stack_limit,
            }),
            definition_index: Arc::clone(&game.definition_index),
            state: game.state.clone(),
            trace: game.trace.clone(),
            cast_reversals: game.cast_reversals(),
            stream_buffer: Vec::new(),
            executor: Arc::new(()),
            priority_cache: Default::default(),
            state_token: Arc::new(()),
            in_rule_step: false,
            // The deep fork owns nothing derived: its first publication is complete.
            published: None,
            actual_journal: None,
            prospective_entry: None,
            step_first_batch: None,
            replacement_answers: Arc::new([]),
            replacement_request: None,
            quantity_log: vec![],
        },
    }
}
fn complete(game: &Game, mut value: QueryResult) -> QueryValue {
    for _ in 0..100_000 {
        match value {
            QueryResult::Complete(v) => return v,
            QueryResult::Incomplete { work, .. } => value = game.resume_work(work, Budget::new(1)),
            QueryResult::Rejected(e) => panic!("query rejected: {e:?}"),
        }
    }
    panic!("bounded query did not complete")
}
fn observation(game: &Game, viewer: PlayerId) -> Observation {
    match complete(game, game.observe(viewer, Budget::new(1))) {
        QueryValue::Observation(v) => v,
        _ => panic!("wrong query result"),
    }
}
fn ready(game: &mut Game, units: u64) -> Decision<Rules> {
    for _ in 0..10_000 {
        match game.advance(Budget::new(units)) {
            Advance::AwaitingDecision(r) => return r,
            Advance::Suspended { .. } => (),
            other => panic!("unexpected boundary: {other:?}"),
        }
    }
    panic!("bounded advance did not complete")
}
fn full_equal(a: &Game, b: &Game) {
    assert_eq!(a.state, b.state);
    assert_eq!(a.trace, b.trace);
    assert_eq!(a.config(), b.config());
    assert_eq!(a.prepared.match_config(), b.prepared.match_config());
    assert_eq!(a.prepared.catalog_digest(), b.prepared.catalog_digest());
    assert_eq!(a.prepared.profile_digest(), b.prepared.profile_digest());
    // Full generic canonical State, independent of production history/digest
    // memoization. No fields, history rows, RNG or trace facts are projected out.
    let generic = canonical(&a.state).unwrap();
    assert_eq!(generic, canonical(&b.state).unwrap());
    assert_eq!(sha256(generic.as_bytes()), a.state_digest().unwrap());
    assert_eq!(sha256(generic.as_bytes()), b.state_digest().unwrap());
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
}
fn checked_pass(game: &Game) -> ValidatedResponse {
    let o = observation(game, PlayerId(0));
    let QueryValue::Validated(receipt) = complete(
        game,
        game.check_player_response(
            PlayerId(0),
            o.decision.unwrap().id.clone(),
            Answer::Pick {
                picks: vec![vec![0]],
            },
            Budget::new(1),
        ),
    ) else {
        panic!("pass validation")
    };
    receipt
}

#[test]
fn prepared_arc_matches_old_deep_fork_and_keeps_receipts_and_work_executor_scoped() {
    let parent = Game::with_trace(historical(), TraceMode::Detailed);
    let mut shared = parent.fork();
    let owned = old_deep_owned_fork(&parent);
    assert!(Arc::ptr_eq(&parent.prepared, &shared.prepared));
    assert!(!Arc::ptr_eq(&parent.prepared, &owned.prepared));
    assert!(Arc::ptr_eq(
        &parent.prepared.catalog,
        &owned.prepared.catalog
    ));
    assert_ne!(
        parent.config().cards.as_ptr(),
        owned.config().cards.as_ptr()
    );
    full_equal(&shared, &owned);
    let before = canonical(&shared.state).unwrap();
    assert!(shared.submit(checked_pass(&parent)).is_err());
    assert_eq!(before, canonical(&shared.state).unwrap());
    let QueryResult::Incomplete { work, .. } = parent.observe(PlayerId(0), Budget::new(0)) else {
        panic!("Budget0 must suspend")
    };
    assert!(matches!(
        shared.resume_work(work, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    shared.submit(checked_pass(&shared)).unwrap();
    assert_ne!(shared.state, parent.state);
    assert!(Arc::ptr_eq(&shared.prepared, &parent.prepared));
    assert!(parent.state.rules.pending.is_none());
}

#[test]
fn prepared_arc_frozen_payment_journal_matches_owned_oracle_at_every_budget_boundary() {
    let raw: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/payment-inputs.json"
    ))
    .unwrap();
    let inputs: Vec<AcceptedInput> =
        serde_json::from_value(raw["accepted_inputs"].clone()).unwrap();
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        let mut actual = Game::with_trace(historical(), mode);
        let mut reference = old_deep_owned_fork(&actual);
        for input in &inputs {
            // Every top-level reference operation starts from an independently
            // owned Prepared copy. Nested rules remain the identical engine;
            // this tests representation equivalence, not independent MTG rules.
            reference = old_deep_owned_fork(&reference);
            let a = ready(&mut actual, 1);
            let b = ready(&mut reference, u64::MAX);
            assert_eq!(a, b);
            full_equal(&actual, &reference);
            assert_eq!(a.player, input.player);
            assert_eq!(a.id, input.decision_id);
            actual
                .respond(input.player, input.decision_id, input.answer.clone())
                .unwrap();
            reference
                .respond(input.player, input.decision_id, input.answer.clone())
                .unwrap();
            full_equal(&actual, &reference);
        }
        ready(&mut actual, 1);
        ready(&mut reference, u64::MAX);
        full_equal(&actual, &reference);
        let replay = Game::replay_with_trace(
            actual.prepared.as_ref().clone(),
            &actual.replay_journal(),
            mode,
        )
        .unwrap();
        full_equal(&actual, &replay);
    }
}

fn setup_and_empty_combat_policy(r: &Decision<Rules>) -> Answer {
    match r.clone() {
        Decision {
            reason: Reason::OpeningHandAction,
            ..
        } => Answer::Pick {
            picks: vec![vec![]],
        },
        found @ Decision {
            reason: Reason::OpeningHand { .. },
            ..
        } => {
            let player = found.player;
            let mulligans_taken = match &found.reason {
                Reason::OpeningHand {
                    mulligans_taken, ..
                } => mulligans_taken,
                _ => unreachable!(),
            };
            let can_mulligan = found
                .index(&Candidate::Flag {
                    flag: Flag::Mulligan,
                })
                .is_some();
            r.select(Candidate::Flag {
                flag: if can_mulligan && *mulligans_taken < player.0 {
                    Flag::Mulligan
                } else {
                    Flag::Keep
                },
            })
        }
        found @ Decision {
            reason: Reason::BottomOpening,
            ..
        } => {
            let candidates = found.objects_offered();
            let count = &found.required_count();
            r.order_objects(candidates.iter().rev().take(*count).copied().collect())
        }
        Decision {
            reason: Reason::Priority,
            ..
        } => Answer::Pick {
            picks: vec![vec![0]],
        },
        Decision {
            reason: Reason::Attackers,
            ..
        } => r.attack(vec![]),
        Decision {
            reason: Reason::Blockers,
            ..
        } => r.block(vec![]),
        found @ Decision {
            reason: Reason::Discard,
            ..
        } => {
            let candidates = found.objects_offered();
            let count = &found.required_count();
            r.pick_objects(candidates.iter().rev().take(*count).copied().collect())
        }
        other => panic!("undeclared fixture request: {other:?}"),
    }
}
#[test]
fn prepared_arc_real400_decks_setup_knowledge_and_departures_match_deep_owned_reference() {
    let root = Game::with_trace(admitted_match(), TraceMode::Off);
    let mut actual = root.fork();
    let mut reference = old_deep_owned_fork(&root);
    // Per PR 16 steps with departures at 6 and 12;
    // `MTG_RECOVERY=full` walks 64 with departures at 24 and 48.
    let steps = if full_recovery() { 64 } else { 16 };
    for i in 0..steps {
        if let Some(player) = match i {
            i if i == steps * 3 / 8 => Some(PlayerId(2)),
            i if i == steps * 3 / 4 => Some(PlayerId(1)),
            _ => None,
        } {
            actual.concede(player).unwrap();
            reference.concede(player).unwrap();
        }
        reference = old_deep_owned_fork(&reference);
        let a = ready(&mut actual, 1);
        let b = ready(&mut reference, u64::MAX);
        assert_eq!(a, b);
        full_equal(&actual, &reference);
        for viewer in (0..4).map(PlayerId) {
            assert_eq!(
                observation(&actual, viewer),
                observation(&reference, viewer)
            );
        }
        let response = setup_and_empty_combat_policy(&a);
        actual.respond(a.player, a.id, response.clone()).unwrap();
        reference.respond(b.player, b.id, response).unwrap();
        full_equal(&actual, &reference);
    }
    ready(&mut actual, 1);
    ready(&mut reference, u64::MAX);
    full_equal(&actual, &reference);
    assert_eq!(actual.state.rules.cards.len(), 400);
    assert_eq!(actual.config().cards.len(), 400);
    assert_eq!(actual.live_players(), [PlayerId(0), PlayerId(3)]);
    let restored = Game::restore(
        actual.prepared.as_ref().clone(),
        &actual.snapshot().unwrap(),
    )
    .unwrap();
    full_equal(&actual, &restored);
}

#[test]
fn prepared_arc_failed_atomic_batch_keeps_state_trace_and_preexisting_receipt_valid() {
    let parent = Game::with_trace(historical(), TraceMode::Detailed);
    let mut actual = parent.fork();
    let mut reference = old_deep_owned_fork(&parent);
    for game in [&mut actual, &mut reference] {
        let before = canonical(&game.state).unwrap();
        let trace = canonical(&game.trace).unwrap();
        let receipt = checked_pass(game);
        let object = game.object_id(CardId(0)).unwrap();
        let group = EventGroup::Ordered {
            children: vec![
                EventGroup::Occurrence {
                    proposed: ProposedEvent::Tap { object },
                },
                EventGroup::Occurrence {
                    proposed: ProposedEvent::AddMana {
                        player: PlayerId(0),
                        source: object,
                        buckets: vec![ManaBucket {
                            color: Color::U,
                            amount: Quantity::from(-1),
                            restriction: None,
                        }],
                        activation: None,
                    },
                },
            ],
        };
        assert!(game.commit_batch(BatchCause::Fixture, group).is_err());
        assert_eq!(before, canonical(&game.state).unwrap());
        assert_eq!(trace, canonical(&game.trace).unwrap());
        game.submit(receipt).unwrap();
    }
    full_equal(&actual, &reference);
    assert!(Arc::ptr_eq(&parent.prepared, &actual.prepared));
    assert!(parent.state.rules.pending.is_none());
}

#[test]
fn prepared_arc_private_cow_tamper_does_not_mutate_admitted_parent() {
    let parent = Game::with_trace(admitted_match(), TraceMode::Off);
    let mut branch = parent.fork();
    let original = canonical(parent.config()).unwrap();
    // Deliberate internal corruption only. Public Game exposes no mutable
    // Prepared access; any future deliberate mutation must explicitly detach.
    Arc::make_mut(&mut branch.prepared).config.cards[0].owner = PlayerId(3);
    assert!(!Arc::ptr_eq(&parent.prepared, &branch.prepared));
    assert_eq!(canonical(parent.config()).unwrap(), original);
    assert!(parent.validate_state().is_ok());
    assert!(branch.validate_state().is_err());
    let restored = Game::restore(
        parent.prepared.as_ref().clone(),
        &parent.snapshot().unwrap(),
    )
    .unwrap();
    full_equal(&parent, &restored);
}

#[test]
fn stream_delivery_belongs_to_one_executor_and_survives_undrained_snapshot() {
    let p = admitted_match();
    let mut stream = Game::with_trace(p.clone(), TraceMode::Stream);
    let mut detailed = Game::with_trace(p.clone(), TraceMode::Detailed);
    for game in [&mut stream, &mut detailed] {
        game.advance(Budget::new(8));
    }
    let snapshot = stream.snapshot().unwrap();
    let mut restored = Game::restore(p, &snapshot).unwrap();
    let mut fork = stream.fork();
    for game in [&mut fork, &mut restored] {
        game.drain_trace(&mut |_| panic!("redelivered a parent's record"));
    }
    let mut records = vec![];
    stream.drain_trace(&mut |r| records.push(r.clone()));
    assert!(!records.is_empty());
    assert!(records.iter().eq(detailed.trace().records.iter()));
    assert_eq!(stream.trace().verification, detailed.trace().verification);
    assert_eq!(stream.snapshot().unwrap(), snapshot);
    stream.drain_trace(&mut |_| panic!("duplicate delivery"));
    fork.advance(Budget::new(1));
    let mut fork_rows = vec![];
    fork.drain_trace(&mut |r| fork_rows.push(r.clone()));
    assert_eq!(
        fork_rows.first().unwrap().sequence,
        records.last().unwrap().sequence + 1
    );
    stream.drain_trace(&mut |_| panic!("fork leaked a record"));
}

#[test]
fn stream_delivers_committed_non_step_batches_in_order() {
    let p = historical();
    let mut stream = Game::with_trace(p.clone(), TraceMode::Stream);
    let mut detailed = Game::with_trace(p, TraceMode::Detailed);
    for game in [&mut stream, &mut detailed] {
        for card in [CardId(0), CardId(2)] {
            let object = game.object_id(card).unwrap();
            game.commit_batch(
                BatchCause::Fixture,
                EventGroup::Occurrence {
                    proposed: ProposedEvent::Tap { object },
                },
            )
            .unwrap();
        }
    }
    assert_eq!(
        detailed
            .trace()
            .records
            .iter()
            .filter(|r| matches!(r.record, EvidenceRecord::Batch { .. }))
            .count(),
        2
    );
    let mut records = vec![];
    stream.drain_trace(&mut |r| records.push(r.clone()));
    assert!(records.iter().eq(detailed.trace().records.iter()));
}
