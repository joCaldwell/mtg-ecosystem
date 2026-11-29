use super::*;

fn game() -> Game {
    let catalog = FixtureCatalog::Action.get().clone();
    Game::new(Prepared::admit(catalog, ScenarioConfig::mixed_mana()).unwrap())
}
fn selection(black: i64, green: i64) -> BTreeMap<Color, Quantity> {
    [(Color::B, black.into()), (Color::G, green.into())].into()
}
fn spending_game() -> Game {
    let mut g = game();
    {
        let selected_answer = g.next_test_decision().cast(CardId(0));
        Driver::answer(&mut g, u64::MAX, selected_answer)
    };
    for card in 1..=9 {
        let object = g.object_id(CardId(card)).unwrap();
        {
            let selected_answer = g.next_test_decision().activate_mana(object);
            Driver::answer(&mut g, u64::MAX, selected_answer)
        };
    }
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        };
        Driver::answer(&mut g, u64::MAX, selected_answer)
    };
    assert!(matches!(
        Driver::request(&mut g, u64::MAX),
        Decision {
            reason: Reason::SpendMana { .. },
            ..
        }
    ));
    g
}

#[test]
fn player_selects_generic_colors_and_both_branches_recover_exactly() {
    let g = spending_game();
    for (spending, remaining_b, remaining_g) in [(selection(2, 4), 2, 1), (selection(4, 2), 0, 3)] {
        let mut branch = g.fork();
        {
            let selected_answer = Answer::Pay {
                pay: PayAnswer::Spend {
                    unrestricted: spending.clone(),
                },
            };
            Driver::answer(&mut branch, u64::MAX, selected_answer)
        };
        Driver::request(&mut branch, u64::MAX);
        assert_eq!(branch.mana(PlayerId(0), Color::B), Some(remaining_b.into()));
        assert_eq!(branch.mana(PlayerId(0), Color::G), Some(remaining_g.into()));
        let restored = Game::restore(
            branch.prepared.as_ref().clone(),
            &branch.snapshot().unwrap(),
        )
        .unwrap();
        let replay =
            Game::replay(branch.prepared.as_ref().clone(), &branch.replay_journal()).unwrap();
        assert_eq!(
            branch.state_digest().unwrap(),
            restored.state_digest().unwrap()
        );
        assert_eq!(
            branch.state_digest().unwrap(),
            replay.state_digest().unwrap()
        );
        assert!(branch.trace().occurrences().any(|event| matches!(event,
            OccurrenceResult { actual: EventFacts { mana: Some(ManaChange { spending: actual, .. }), .. }, .. } if actual == &spending
        )));
    }
    assert_eq!(g.mana(PlayerId(0), Color::B), Some(4.into()));
    assert_eq!(g.mana(PlayerId(0), Color::G), Some(5.into()));
}

#[test]
fn invalid_selections_do_not_mutate_state_receipts_or_history() {
    let mut g = spending_game();
    let request = Driver::request(&mut g, u64::MAX);
    let mut zero = selection(2, 4);
    zero.insert(Color::U, Quantity::zero());
    let mut unavailable = BTreeMap::new();
    unavailable.insert(Color::U, 6.into());
    for spending in [
        selection(1, 5),
        selection(2, 3),
        selection(3, 4),
        selection(5, 1),
        selection(-1, 7),
        zero,
        unavailable,
        BTreeMap::new(),
    ] {
        let before = g.snapshot().unwrap();
        let journal = g.replay_journal();
        assert!(
            g.respond(
                request.player,
                request.id,
                Answer::Pay {
                    pay: PayAnswer::Spend {
                        unrestricted: spending
                    }
                }
            )
            .is_err()
        );
        assert_eq!(g.snapshot().unwrap(), before);
        assert_eq!(g.replay_journal(), journal);
    }
    assert!(
        g.respond(
            PlayerId(1),
            request.id,
            Answer::Pay {
                pay: PayAnswer::Spend {
                    unrestricted: selection(2, 4)
                }
            }
        )
        .is_err()
    );
    assert!(
        g.respond(
            request.player,
            request.id,
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true
                }
            }
        )
        .is_err()
    );
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: selection(2, 4),
            },
        };
        Driver::answer(&mut g, u64::MAX, selected_answer)
    };
    Driver::request(&mut g, u64::MAX);
}

#[test]
fn exact_large_generic_costs_never_round_or_spend_extra() {
    let mut g = game();
    let huge: Quantity = "900719925474099312345678901234567890".parse().unwrap();
    g.state.rules.players[0].mana = [(Color::B, huge.clone()), (Color::G, 1.into())].into();
    let cost = ManaCost {
        generic: huge.clone(),
        colored: vec![Color::G],
    };
    let spending = [(Color::B, huge), (Color::G, 1.into())].into();
    let remaining = g
        .selected_payment_pool(PlayerId(0), &cost, &spending)
        .unwrap();
    assert!(remaining.values().all(|n| *n == Quantity::zero()));
    assert!(
        g.selected_payment_pool(PlayerId(0), &cost, &selection(4, 1))
            .is_err()
    );
}

fn query(game: &Game, mut result: QueryResult) -> QueryValue {
    for _ in 0..200 {
        match result {
            QueryResult::Complete(value) => return value,
            QueryResult::Incomplete { work, .. } => result = game.resume_work(work, Budget::new(1)),
            QueryResult::Rejected(reason) => panic!("query rejected: {reason:?}"),
        }
    }
    panic!("query budget exhausted")
}

#[test]
fn spending_queries_are_private_pure_resumable_and_executor_scoped() {
    let mut g = spending_game();
    let before = g.snapshot().unwrap();
    let QueryValue::Observation(own) = query(&g, g.observe(PlayerId(0), Budget::new(0))) else {
        panic!("observation")
    };
    let Some(Decision {
        id: token,
        shape:
            Shape::Pay {
                pool:
                    ManaPool {
                        unrestricted: available,
                        ..
                    },
                cost,
                ..
            },
        reason: Reason::SpendMana { .. },
        ..
    }) = own.decision
    else {
        panic!("spending")
    };
    assert_eq!(own.view.priority, None);
    assert_eq!(available, selection(4, 5));
    assert_eq!(cost.generic, 3.into());
    for player in [PlayerId(1), PlayerId(2), PlayerId(3)] {
        let QueryValue::Observation(other) = query(&g, g.observe(player, Budget::new(1))) else {
            panic!("observation")
        };
        assert!(other.decision.is_none());
        assert_eq!(other.view.priority, None);
    }
    let QueryResult::Incomplete { work, .. } = g.check_player_response(
        PlayerId(0),
        token,
        Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: selection(2, 4),
            },
        },
        Budget::new(0),
    ) else {
        panic!("incomplete validation")
    };
    let saved = g.save_work(&work).unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
    let recovered = restored.restore_work(&saved).unwrap();
    let QueryValue::Validated(foreign) =
        query(&restored, restored.resume_work(recovered, Budget::new(1)))
    else {
        panic!("receipt")
    };
    assert!(g.submit(foreign).is_err());
    assert_eq!(g.snapshot().unwrap(), before);
    let QueryResult::Incomplete { work: stale, .. } = g.observe(PlayerId(0), Budget::new(0)) else {
        panic!("incomplete observation")
    };
    let QueryValue::Validated(receipt) = query(&g, g.resume_work(work, Budget::new(1))) else {
        panic!("receipt")
    };
    g.submit(receipt).unwrap();
    assert!(matches!(
        g.resume_work(stale, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    Driver::request(&mut g, u64::MAX);
}

#[test]
fn failed_mixed_cast_keeps_or_undoes_only_its_recorded_mana() {
    for undo_mana in [false, true] {
        let mut g = game();
        {
            let selected_answer = g.next_test_decision().activate_mana(ObjectId {
                face: Default::default(),
                card: CardId(1),
                incarnation: 0,
            });
            Driver::answer(&mut g, u64::MAX, selected_answer)
        };
        {
            let selected_answer = g.next_test_decision().cast(CardId(0));
            Driver::answer(&mut g, u64::MAX, selected_answer)
        };
        {
            let selected_answer = g.next_test_decision().activate_mana(ObjectId {
                face: Default::default(),
                card: CardId(5),
                incarnation: 0,
            });
            Driver::answer(&mut g, u64::MAX, selected_answer)
        };
        {
            let selected_answer = Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: undo_mana,
                },
            };
            Driver::answer(&mut g, u64::MAX, selected_answer)
        };
        assert!(matches!(
            Driver::request(&mut g, u64::MAX),
            Decision {
                player: PlayerId(0),
                reason: Reason::Priority,
                ..
            }
        ));
        assert_eq!(
            g.zone(g.object_id(CardId(0)).unwrap()),
            Some(Zone::Command { owner: PlayerId(0) })
        );
        assert_eq!(g.mana(PlayerId(0), Color::B), Some(1.into()));
        assert_eq!(
            g.mana(PlayerId(0), Color::G),
            Some(if undo_mana { 0.into() } else { 1.into() })
        );
        assert_eq!(
            g.current(g.object_id(CardId(5)).unwrap()).unwrap().tapped,
            !undo_mana
        );
        assert!(
            g.commander_ledger()
                .history(CardId(0))
                .unwrap()
                .command_casts
                .is_empty()
        );
        Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
    }
}

#[test]
fn pending_spending_survives_unrelated_departure_but_never_resurrects_a_departed_payer() {
    for player in [PlayerId(2), PlayerId(0)] {
        let mut g = spending_game();
        {
            let selected_answer = Answer::Pay {
                pay: PayAnswer::Spend {
                    unrestricted: selection(2, 4),
                },
            };
            Driver::answer(&mut g, u64::MAX, selected_answer)
        };
        g.concede(player).unwrap();
        Driver::request(&mut g, u64::MAX);
        if player == PlayerId(0) {
            assert!(g.object_id(CardId(0)).is_none());
            assert!(g.state.rules.stack.is_empty());
            // Departed seats retain their last-known table for diagnostics;
            // the accepted spend must neither pay nor reverse that table.
            assert_eq!(g.state.rules.players[0].mana, selection(4, 5));
            assert_eq!(
                g.state.rules.players[0].last_known.as_ref().unwrap().mana,
                selection(4, 5)
            );
            assert!(
                g.commander_ledger()
                    .history(CardId(0))
                    .unwrap()
                    .command_casts
                    .is_empty()
            );
        } else {
            assert_eq!(g.mana(PlayerId(0), Color::B), Some(2.into()));
            assert_eq!(g.state.rules.stack.len(), 1);
            assert!(g.state.rules.stack[0].paid.is_some());
        }
        let restored = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
        assert_eq!(restored.state_digest().unwrap(), g.state_digest().unwrap());
    }
}

#[test]
fn targeted_player_leaving_during_spending_preserves_payment_then_prevents_resolution() {
    // Pinned CR 601.2e/g/h, 601.6, 608.2b (2026-09-25), SHA-256
    // 8d860e451f20f38865b725b42d82feb714c725373dd8f3b32b8652b3eeb070ca:
    // proposal legality precedes mana/payment. A target leaving during costs
    // cannot reverse that legal proposal; all-illegal targets stop resolution.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    let catalog = FixtureCatalog::Action.get().clone();
    let prepared = Prepared::admit(catalog, ScenarioConfig::actions()).unwrap();
    // Before acceptance, accepted but unconsumed (the original failing case),
    // and after consumption/payment must preserve the same target and costs.
    for boundary in 0..3 {
        let mut g = Game::new(prepared.clone());
        {
            let selected_answer = g.next_test_decision().cast(CardId(4));
            Driver::answer(&mut g, u64::MAX, selected_answer)
        };
        {
            let selected_answer = g.next_test_decision().player_targets(vec![PlayerId(1)]);
            Driver::answer(&mut g, u64::MAX, selected_answer)
        };
        for card in [2, 3] {
            let object = g.object_id(CardId(card)).unwrap();
            {
                let selected_answer = g.next_test_decision().activate_mana(object);
                Driver::answer(&mut g, u64::MAX, selected_answer)
            };
        }
        {
            let selected_answer = Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            };
            Driver::answer(&mut g, u64::MAX, selected_answer)
        };
        assert!(matches!(
            Driver::request(&mut g, u64::MAX),
            Decision {
                reason: Reason::SpendMana { .. },
                ..
            }
        ));
        let stack = g.top().unwrap().clone();
        assert!(stack.paid.is_none());
        if boundary > 0 {
            {
                let selected_answer = Answer::Pay {
                    pay: PayAnswer::Spend {
                        unrestricted: selection(1, 1),
                    },
                };
                Driver::answer(&mut g, u64::MAX, selected_answer)
            };
        }
        if boundary == 2 {
            Driver::request(&mut g, u64::MAX);
            assert_eq!(g.top().unwrap().paid, Some(stack.total_cost.clone()));
        }
        g.concede(PlayerId(1)).unwrap();
        // Recovery must preserve both queued external departure and accepted spend,
        // without exposing a second decision before those inputs are processed.
        assert!(g.decision_for(PlayerId(0)).unwrap().is_none());
        spending_recovery(&g);
        // The external departure runs first, in one atomic step. In the queued
        // case the selected payment is still pending and no mana was consumed.
        let _ = g.advance(Budget::new(1));
        assert!(!g.is_live(PlayerId(1)));
        assert_eq!(g.top().unwrap().id, stack.id);
        assert_eq!(g.top().unwrap().paid.is_some(), boundary == 2);
        for color in [Color::B, Color::G] {
            assert_eq!(
                g.mana(PlayerId(0), color),
                Some(if boundary == 2 { 0.into() } else { 1.into() })
            );
        }
        if boundary == 1 {
            assert!(matches!(&g.state.rules.pending.as_ref().unwrap().answer,
                Answer::Pay {pay:PayAnswer::Spend{unrestricted:spending}} if spending == &selection(1, 1)));
        }
        spending_recovery(&g);
        Driver::request(&mut g, u64::MAX);
        if boundary == 0 {
            assert!(matches!(g.state.rules.frame, Frame::SpendMana { .. }));
            assert!(g.top().unwrap().paid.is_none());
            {
                let selected_answer = Answer::Pay {
                    pay: PayAnswer::Spend {
                        unrestricted: selection(1, 1),
                    },
                };
                Driver::answer(&mut g, u64::MAX, selected_answer)
            };
            Driver::request(&mut g, u64::MAX);
        }
        assert_eq!(g.state.rules.stack.len(), 1);
        assert_eq!(g.top().unwrap().id, stack.id);
        assert_eq!(g.top().unwrap().source, stack.source);
        assert_eq!(g.top().unwrap().player_targets, vec![PlayerId(1)]);
        assert_eq!(g.top().unwrap().paid, Some(stack.total_cost));
        assert_eq!(g.zone(g.object_id(CardId(4)).unwrap()), Some(Zone::Stack));
        assert_eq!(g.mana(PlayerId(0), Color::B), Some(0.into()));
        assert_eq!(g.mana(PlayerId(0), Color::G), Some(0.into()));
        for card in [2, 3] {
            assert!(
                g.current(g.object_id(CardId(card)).unwrap())
                    .unwrap()
                    .tapped
            );
        }
        assert_eq!(
            g.trace()
                .diagnostics()
                .filter(|e| matches!(e, Event::SpellCast { stack_id } if *stack_id == stack.id))
                .count(),
            1
        );
        assert_eq!(
            g.trace().occurrences()
                .filter(|e| matches!(e,
                    OccurrenceResult { actual: EventFacts { mana: Some(ManaChange { spending, .. }), .. }, .. }
                        if spending == &selection(1, 1)
                ))
                .count(),
            1
        );
        assert!(
            !g.trace()
                .diagnostics()
                .any(|e| matches!(e, Event::CastReversed { .. }))
        );
        spending_recovery(&g);
        for player in [PlayerId(0), PlayerId(2), PlayerId(3)] {
            let request = Driver::request(&mut g, u64::MAX);
            assert!(
                matches!(request, Decision{player:actual,reason:Reason::Priority,..} if actual == player)
            );
            g.respond(
                player,
                request.id,
                Answer::Pick {
                    picks: vec![vec![0]],
                },
            )
            .unwrap();
        }
        Driver::request(&mut g, u64::MAX);
        assert!(g.state.rules.stack.is_empty());
        assert_eq!(
            g.zone(g.object_id(CardId(4)).unwrap()),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
        assert!(g.trace().diagnostics().any(|event| event
            == &Event::SpellCompleted {
                stack_id: stack.id,
                resolved: false,
            }));
        assert_eq!(g.mana(PlayerId(0), Color::B), Some(0.into()));
        assert_eq!(g.mana(PlayerId(0), Color::G), Some(0.into()));
        for card in [2, 3] {
            assert!(
                g.current(g.object_id(CardId(card)).unwrap())
                    .unwrap()
                    .tapped
            );
        }
        assert!(
            !g.trace()
                .diagnostics()
                .any(|e| matches!(e, Event::CastReversed { .. }))
        );
        spending_recovery(&g);
        let replay = Game::replay(g.prepared.as_ref().clone(), &g.replay_journal()).unwrap();
        assert_eq!(replay.state_digest().unwrap(), g.state_digest().unwrap());
    }
}

fn spending_recovery(g: &Game) {
    let restored = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
    // Intermediate accepted/queued inputs need the exact rule boundary;
    // unbounded journal replay instead advances to the next decision.
    let replay = Game::replay_to(
        g.prepared.as_ref().clone(),
        &g.replay_journal(),
        Some(g.state.rules.rule_steps),
        TraceMode::Detailed,
    )
    .unwrap();
    assert_eq!(restored.state_digest().unwrap(), g.state_digest().unwrap());
    assert_eq!(replay.state_digest().unwrap(), g.state_digest().unwrap());
    for player in g.live_players() {
        let before = g.snapshot().unwrap();
        if !g.state.rules.pending_concessions.is_empty() {
            for executor in [g, &restored, &replay] {
                assert!(matches!(
                    executor.observe(player, Budget::new(1)),
                    QueryResult::Rejected(QueryRejection::UnsupportedBoundary)
                ));
            }
            assert_eq!(g.snapshot().unwrap(), before);
            continue;
        }
        let QueryValue::Observation(own) = query(g, g.observe(player, Budget::new(1))) else {
            panic!("observation")
        };
        let QueryValue::Observation(recovered) =
            query(&restored, restored.observe(player, Budget::new(1)))
        else {
            panic!("restored observation")
        };
        assert_eq!(own, recovered);
        assert_eq!(own.view.stack.len(), g.state.rules.stack.len());
        for (visible, entry) in own.view.stack.iter().zip(&g.state.rules.stack) {
            assert_eq!(visible.player_targets, entry.player_targets);
            assert_eq!(visible.cast_complete, entry.paid.is_some());
        }
        if g.state.rules.pending.is_some() {
            assert!(own.decision.is_none());
        }
        assert_eq!(g.snapshot().unwrap(), before);
    }
}

fn restricted(restriction: ManaUnitRule, color: Color, amount: i64) -> RestrictedMana {
    RestrictedMana {
        restriction,
        color,
        amount: amount.into(),
    }
}

fn observe_all(g: &Game) -> Vec<Observation> {
    g.live_players()
        .into_iter()
        .map(|player| {
            let QueryValue::Observation(o) = query(g, g.observe(player, Budget::new(1))) else {
                panic!("observation")
            };
            o
        })
        .collect()
}

/// CR 106.4a-b: players announce the mana left in their pools, so pools are
/// public; CR 106.6 restricted mana keeps its spending restriction there. Every seat sees the same
/// restricted buckets beside the unrestricted row; nothing else changes.
#[test]
fn restricted_pool_buckets_are_public_to_every_seat_and_omitted_when_empty() {
    let mut g = game();
    let before = observe_all(&g);
    for o in &before {
        for row in &o.view.players {
            assert!(row.restricted_mana.is_empty());
            assert_eq!(row.mana_total(), row.mana);
            let json = serde_json::to_value(row).unwrap();
            assert!(json.get("restricted_mana").is_none(), "{json}");
        }
    }
    let unrestricted = g.state.rules.players[0].mana.clone();
    let mut buckets = vec![
        restricted(
            ManaUnitRule::new(
                vec![ManaSpendPermit::Activation {
                    source: mtg_contracts::kir::Pred::default(),
                    battlefield: false,
                }],
                None,
            ),
            Color::C,
            2,
        ),
        restricted(
            ManaUnitRule::new(
                vec![ManaSpendPermit::Spell {
                    filter: mtg_contracts::kir::Pred(vec![mtg_contracts::kir::Atom::Type {
                        kind: CardKind::Artifact,
                    }]),
                }],
                None,
            ),
            Color::G,
            1,
        ),
    ];
    buckets.sort_by(|a, b| a.key().cmp(&b.key()));
    g.state.rules.players[0].restricted_mana = buckets.clone();
    g.validate_state().unwrap();
    let after = observe_all(&g);
    let mut expected_total = unrestricted.clone();
    expected_total.entry(Color::C).or_default().add(&2.into());
    expected_total.entry(Color::G).or_default().add(&1.into());
    for (seen, old) in after.iter().zip(&before) {
        let row = &seen.view.players[0];
        assert_eq!(row.mana, unrestricted, "the unrestricted row is unchanged");
        assert_eq!(row.restricted_mana, buckets);
        assert_eq!(row.mana_total(), expected_total);
        assert_eq!(seen.view.players, after[0].view.players);
        // Privacy: removing the public buckets restores the earlier view
        // exactly, so no hidden object, order or count moved with them.
        let mut stripped = seen.view.clone();
        stripped.players[0].restricted_mana.clear();
        assert_eq!(stripped, old.view);
        assert_eq!(
            seen.decision.as_ref().map(|d| &d.candidates),
            old.decision.as_ref().map(|d| &d.candidates),
            "neither artifact-only nor ability-only mana funds a new action"
        );
    }
    // An opponent's serialized row names the same canonical buckets.
    let json = serde_json::to_value(&after[1].view.players[0]).unwrap();
    assert_eq!(
        json["restricted_mana"],
        serde_json::to_value(&buckets).unwrap()
    );
}
