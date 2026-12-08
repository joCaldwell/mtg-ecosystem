use super::*;

fn catalog() -> Catalog {
    FixtureCatalog::Action.get().clone()
}
fn game(config: ScenarioConfig) -> Game {
    Game::new(Prepared::admit(catalog(), config).unwrap())
}
fn answer(g: &mut Game, response: Answer) {
    let finish = matches!(
        response,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    );
    let r = Driver::request(g, u64::MAX);
    g.respond(r.player, r.id, response).unwrap();
    if finish {
        g.complete_test_mana();
    }
}
fn mana(g: &mut Game, card: u32) {
    answer(
        g,
        g.next_test_decision()
            .activate_mana(g.object_id(CardId(card)).unwrap()),
    );
}
fn cast_commander(g: &mut Game, lands: &[u32]) {
    answer(g, g.next_test_decision().cast(CardId(0)));
    for land in lands {
        mana(g, *land);
    }
    answer(
        g,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    Driver::request(g, u64::MAX);
}
fn resolve(g: &mut Game) {
    for _ in 0..4 {
        answer(
            g,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
    }
    Driver::request(g, u64::MAX);
}
fn bounce(g: &mut Game) {
    answer(
        g,
        Answer::Pick {
            picks: vec![vec![0]],
        },
    ); // P1 receives priority
    answer(g, g.next_test_decision().cast(CardId(7)));
    answer(
        g,
        g.next_test_decision()
            .targets(vec![g.object_id(CardId(0)).unwrap()]),
    );
    mana(g, 6);
    answer(
        g,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    for _ in 0..4 {
        answer(
            g,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
    }
    assert!(matches!(
        Driver::request(g, u64::MAX),
        Decision {
            player: PlayerId(0),
            reason: Reason::CommanderReturn {
                destination: Zone::Hand { owner: PlayerId(0) },
                ..
            },
            ..
        }
    ));
}
#[test]
fn command_casts_charge_exact_tax_and_failed_cast_reverses_original_zone() {
    let mut g = game(ScenarioConfig::command_casting());
    let original = g.object_id(CardId(0)).unwrap();
    {
        let selected_answer = g.next_test_decision().cast(CardId(0));
        answer(&mut g, selected_answer)
    };
    assert!(
        matches!(Driver::request(&mut g, u64::MAX), Decision{shape:Shape::Pay{cost,..},reason:Reason::Mana{..},..} if cost.generic == Quantity::zero() && cost.colored == vec![Color::W])
    );
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        };
        answer(&mut g, selected_answer)
    };
    Driver::request(&mut g, u64::MAX);
    assert_eq!(g.object_id(CardId(0)), Some(original));
    assert_eq!(
        g.state.rules.objects[&CardId(0)].zone,
        Zone::Command { owner: PlayerId(0) }
    );
    assert_eq!(
        g.commander_ledger().tax(CardId(0), PlayerId(0)).unwrap(),
        Quantity::zero()
    );
    cast_commander(&mut g, &[1]);
    assert_eq!(
        g.commander_ledger().tax(CardId(0), PlayerId(0)).unwrap(),
        Quantity::from(2)
    );
    resolve(&mut g);
    bounce(&mut g);
    {
        let selected_answer = g.next_test_decision().select(Candidate::Flag {
            flag: Flag::CommandZone,
        });
        answer(&mut g, selected_answer)
    };
    Driver::request(&mut g, u64::MAX);
    let returned = g.object_id(CardId(0)).unwrap();
    {
        let selected_answer = g.next_test_decision().cast(CardId(0));
        answer(&mut g, selected_answer)
    };
    assert!(
        matches!(Driver::request(&mut g, u64::MAX), Decision{shape:Shape::Pay{cost,..},reason:Reason::Mana{..},..} if cost.generic == Quantity::from(2) && cost.colored == vec![Color::W])
    );
    mana(&mut g, 2);
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        };
        answer(&mut g, selected_answer)
    };
    Driver::request(&mut g, u64::MAX);
    assert_eq!(g.object_id(CardId(0)), Some(returned));
    assert!(!g.state.rules.objects[&CardId(2)].tapped);
    assert_eq!(
        g.commander_ledger().tax(CardId(0), PlayerId(0)).unwrap(),
        Quantity::from(2)
    );
    cast_commander(&mut g, &[2, 3, 4]);
    assert_eq!(
        g.commander_ledger().tax(CardId(0), PlayerId(0)).unwrap(),
        Quantity::from(4)
    );
    assert_eq!(
        g.top().unwrap().paid.as_ref().unwrap().generic,
        Quantity::from(2)
    );
    resolve(&mut g);
}
#[test]
fn lethal_combat_enters_graveyard_then_fresh_sba_choice_is_consumed_once() {
    for to_command in [true, false] {
        let mut g = game(ScenarioConfig::commander_lifecycle());
        loop {
            if matches!(
                Driver::request(&mut g, u64::MAX),
                Decision {
                    reason: Reason::Attackers,
                    ..
                }
            ) {
                break;
            }
            {
                let selected_answer = Answer::Pick {
                    picks: vec![vec![0]],
                };
                answer(&mut g, selected_answer)
            };
        }
        let commander = g.object_id(CardId(0)).unwrap();
        {
            let selected_answer = g
                .next_test_decision()
                .attack(vec![(commander, PlayerId(1))]);
            answer(&mut g, selected_answer)
        };
        loop {
            if matches!(
                Driver::request(&mut g, u64::MAX),
                Decision {
                    reason: Reason::Blockers,
                    ..
                }
            ) {
                break;
            }
            {
                let selected_answer = Answer::Pick {
                    picks: vec![vec![0]],
                };
                answer(&mut g, selected_answer)
            };
        }
        let blocker = g.object_id(CardId(14)).unwrap();
        {
            let selected_answer = g.next_test_decision().block(vec![(blocker, commander)]);
            answer(&mut g, selected_answer)
        };
        loop {
            if matches!(
                Driver::request(&mut g, u64::MAX),
                Decision {
                    reason: Reason::CommanderReturn { .. },
                    ..
                }
            ) {
                break;
            }
            {
                let selected_answer = Answer::Pick {
                    picks: vec![vec![0]],
                };
                answer(&mut g, selected_answer)
            };
        }
        assert_eq!(
            g.state.rules.objects[&CardId(0)].zone,
            Zone::Graveyard { owner: PlayerId(0) }
        );
        assert_eq!(
            g.state.rules.objects[&CardId(14)].zone,
            Zone::Graveyard { owner: PlayerId(1) }
        );
        let dead_commander = g.object_id(CardId(0)).unwrap();
        let dead_blocker = g.object_id(CardId(14)).unwrap();
        assert_eq!(g.state.rules.graveyards[0], [dead_commander]);
        assert_eq!(g.state.rules.graveyards[1], [dead_blocker]);
        assert!(g.state.rules.commander_returns.is_empty());
        {
            let selected_answer = g.next_test_decision().select(Candidate::Flag {
                flag: if to_command {
                    Flag::CommandZone
                } else {
                    Flag::Destination
                },
            });
            answer(&mut g, selected_answer)
        };
        assert!(matches!(
            Driver::request(&mut g, u64::MAX),
            Decision {
                reason: Reason::Priority,
                ..
            }
        ));
        assert_eq!(
            g.state.rules.objects[&CardId(0)].zone,
            if to_command {
                Zone::Command { owner: PlayerId(0) }
            } else {
                Zone::Graveyard { owner: PlayerId(0) }
            }
        );
        assert_eq!(
            g.state.rules.graveyards[0].last().copied(),
            (!to_command).then_some(dead_commander)
        );
        assert_eq!(g.state.rules.graveyards[1], [dead_blocker]);
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            answer(&mut g, selected_answer)
        };
        assert!(matches!(
            Driver::request(&mut g, u64::MAX),
            Decision {
                reason: Reason::Priority,
                ..
            }
        ));
    }
}
#[test]
fn commander_metadata_and_continuations_cannot_be_forged() {
    let mut g = game(ScenarioConfig::command_casting());
    cast_commander(&mut g, &[1]);
    resolve(&mut g);
    bounce(&mut g);
    for mutation in 0..2 {
        let mut snapshot: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
        match mutation {
            0 => snapshot
                .state
                .rules
                .commanders
                .records
                .get_mut(&CardId(0))
                .unwrap()
                .command_casts
                .insert(PlayerId(0), Quantity::from(20))
                .map(|_| ()),
            1 => {
                snapshot
                    .state
                    .rules
                    .commander_returns
                    .insert(g.object_id(CardId(0)).unwrap());
                None
            }
            _ => None,
        };
        snapshot.state_sha256 = digest(&snapshot.state).unwrap();
        assert!(
            Game::restore(g.prepared.as_ref().clone(), &canonical(&snapshot).unwrap()).is_err()
        );
    }
    // CR 903.9b: the suspended move names the commander's owner as its
    // chooser and its own instruction; neither can be forged.
    for mutation in 0..2 {
        let mut snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        let order = &mut snapshot["state"]["frame"]["order"];
        let request = &mut order["request"];
        assert_eq!(request["choice"]["offer"]["commander_consent"], true);
        assert_eq!(request["chooser"], 0);
        match mutation {
            0 => request["chooser"] = 2.into(),
            _ => snapshot["state"]["frames"][0]["frame"]["cursor"] = 1.into(),
        }
        snapshot["state_sha256"] = digest(&snapshot["state"]).unwrap().into();
        assert!(
            Game::restore(
                g.prepared.as_ref().clone(),
                &serde_json::to_string(&snapshot).unwrap()
            )
            .is_err()
        );
    }
}
