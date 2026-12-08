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
