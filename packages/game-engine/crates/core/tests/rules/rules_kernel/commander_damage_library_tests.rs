use super::*;

fn prepared(config: ScenarioConfig) -> Prepared {
    let source = include_str!("../../../../../tests/fixtures/expected-action-ir.json");
    Prepared::admit(Catalog::read(source).unwrap(), config).unwrap()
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
fn view(g: &Game, player: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        g.observe(PlayerId(player), Budget::unlimited())
    else {
        panic!("observation")
    };
    observation
}
fn passive(request: Decision<Rules>) -> Answer {
    match request.clone() {
        Decision {
            reason: Reason::Priority,
            ..
        } => Answer::Pick {
            picks: vec![vec![0]],
        },
        Decision {
            reason: Reason::Attackers,
            ..
        } => request.attack(vec![]),
        Decision {
            reason: Reason::Blockers,
            ..
        } => request.block(vec![]),
        found @ Decision {
            reason: Reason::Discard,
            ..
        } => {
            let count = found.required_count();
            let candidates = found.objects_offered();
            request.pick_objects(candidates.into_iter().take(count).collect())
        }
        other => panic!("unexpected {other:?}"),
    }
}
fn tuck_choice(g: &mut Game, target: u32) {
    answer(g, g.next_test_decision().cast(CardId(0)));
    answer(
        g,
        g.next_test_decision()
            .targets(vec![g.object_id(CardId(target)).unwrap()]),
    );
    for land in 1..=3 {
        answer(
            g,
            g.next_test_decision()
                .activate_mana(g.object_id(CardId(land)).unwrap()),
        );
    }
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
    Driver::request(g, u64::MAX);
}
fn reach_draw_choice(g: &mut Game) {
    for _ in 0..1000 {
        let request = Driver::request(g, u64::MAX);
        if matches!(
            request,
            Decision {
                reason: Reason::CommanderReturn {
                    destination: Zone::Hand { .. },
                    ..
                },
                ..
            }
        ) {
            return;
        }
        answer(g, passive(request));
    }
    panic!("no draw choice")
}

#[test]
fn natural_commander_damage_counts_actual_hits_and_loses_at_next_sba() {
    for borrowed in [false, true] {
        let mut g = Game::new(prepared(if borrowed {
            ScenarioConfig::commander_damage_borrowed()
        } else {
            ScenarioConfig::commander_damage()
        }));
        let attacker = if borrowed { PlayerId(1) } else { PlayerId(0) };
        let mut witnessed = vec![];
        for _ in 0..5000 {
            let result = g.advance(Budget::new(1));
            let damage = g
                .commander_ledger()
                .history(CardId(0))
                .unwrap()
                .combat_damage
                .get(&PlayerId(2))
                .cloned()
                .unwrap_or_default();
            if damage > Quantity::zero() && witnessed.last() != Some(&damage) {
                witnessed.push(damage.clone());
                assert!(g.is_live(PlayerId(2)), "loss must await next SBA");
                assert_eq!(
                    g.state.rules.players[2].life,
                    if damage == Quantity::from(18) {
                        Quantity::from(22)
                    } else {
                        Quantity::from(4)
                    }
                );
            }
            if !g.is_live(PlayerId(2)) {
                break;
            }
            if let Advance::AwaitingDecision(request) = result {
                let response = if matches!(request,Decision{player,reason:Reason::Attackers,..} if player==attacker)
                {
                    g.next_test_decision()
                        .attack(vec![(g.object_id(CardId(0)).unwrap(), PlayerId(2))])
                } else {
                    passive(request.clone())
                };
                g.respond(request.player, request.id, response).unwrap();
            } else {
                assert!(matches!(result, Advance::Suspended { .. }));
            }
        }
        assert_eq!(witnessed, vec![Quantity::from(18), Quantity::from(36)]);
        assert!(!g.is_live(PlayerId(2)));
        assert_eq!(g.state.rules.players[2].life, Quantity::from(4));
        assert!(g.trace().batches().any(|batch| {
            batch
                .player_losses()
                .eq([(PlayerId(2), PlayerLossReason::CommanderDamage)])
        }));

        Driver::request(&mut g, u64::MAX);
        let replay = Game::replay(g.prepared.as_ref().clone(), &g.replay_journal()).unwrap();
        assert_eq!(replay.state_digest().unwrap(), g.state_digest().unwrap());
    }
}
#[test]
fn top_library_replacement_and_draw_replacement_are_separate_owner_choices() {
    for (tuck_return, draw_return) in [(true, false), (false, true), (false, false)] {
        let mut g = Game::new(prepared(ScenarioConfig::commander_library()));
        let original = g.object_id(CardId(4)).unwrap();
        tuck_choice(&mut g, 4);
        assert!(
            matches!(Driver::request(&mut g, u64::MAX),Decision{player:PlayerId(1),reason:Reason::CommanderReturn{object,destination:Zone::Library {owner:PlayerId(1)},..},..} if object==Some(original))
        );

        let own = view(&g, 1);
        let Some(Decision {
            reason:
                Reason::CommanderReturn {
                    object: Some(handle),
                    designation,
                    ..
                },
            ..
        }) = own.decision
        else {
            panic!("visible tuck choice")
        };
        assert_eq!(designation, own.view.commanders[0].designation);
        {
            let selected_answer = g.next_test_decision().select(Candidate::Flag {
                flag: if tuck_return {
                    Flag::CommandZone
                } else {
                    Flag::Destination
                },
            });
            answer(&mut g, selected_answer)
        };
        Driver::request(&mut g, u64::MAX);
        assert!(g.resolve_handle(PlayerId(1), &handle).is_err());
        if tuck_return {
            assert_eq!(
                g.state.rules.libraries[&PlayerId(1)],
                vec![CardId(10), CardId(11)]
            );
            assert_eq!(
                g.state.rules.objects[&CardId(4)].zone,
                Zone::Command { owner: PlayerId(1) }
            );
        } else {
            assert_eq!(
                g.state.rules.libraries[&PlayerId(1)],
                vec![CardId(4), CardId(10), CardId(11)]
            );
            for player in 0..4 {
                assert!(
                    !view(&g, player)
                        .view
                        .objects
                        .iter()
                        .any(|object| object.oracle_id == ISAMARU)
                );
            }
            reach_draw_choice(&mut g);
            let observation = view(&g, 1);
            let Some(Decision {
                reason:
                    Reason::CommanderReturn {
                        object: None,
                        designation: draw_designation,
                        destination: Zone::Hand { owner: PlayerId(1) },
                        ..
                    },
                ..
            }) = observation.decision
            else {
                panic!("hidden draw choice")
            };
            assert_eq!(draw_designation, designation);
            assert_eq!(observation.view.players[1].library_count, 3);
            assert_eq!(observation.view.priority, None);
            for player in 0..4 {
                assert!(
                    !view(&g, player)
                        .view
                        .objects
                        .iter()
                        .any(|object| object.oracle_id == ISAMARU)
                );
            }

            {
                let selected_answer = g.next_test_decision().select(Candidate::Flag {
                    flag: if draw_return {
                        Flag::CommandZone
                    } else {
                        Flag::Destination
                    },
                });
                answer(&mut g, selected_answer)
            };
            Driver::request(&mut g, u64::MAX);
            assert_eq!(
                g.state.rules.libraries[&PlayerId(1)],
                vec![CardId(10), CardId(11)]
            );
            assert_eq!(
                g.state.rules.objects[&CardId(4)].zone,
                if draw_return {
                    Zone::Command { owner: PlayerId(1) }
                } else {
                    Zone::Hand { owner: PlayerId(1) }
                }
            );
            assert_eq!(g.object_id(CardId(4)).unwrap().incarnation, 2);
        }
    }
}

fn damage(g: &mut Game, source: u32, recipient: DamageRecipient, amount: i64) {
    let source = g.object_id(CardId(source)).unwrap();
    // Set the private fixture's power so the production assignment check
    // still proves each exact hit used in the commander ledger assertions.
    let oracle_id = g.definition(source.card).unwrap().oracle_id.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut g.prepared).catalog)
        .definitions
        .iter_mut()
        .find(|definition| definition.oracle_id == oracle_id)
        .unwrap()
        .characteristics
        .power = Some(amount.into());
    g.commit_combat_damage(vec![DamageOccurrence {
        source,
        controller: g.current(source).unwrap().controller,
        recipient,
        amount: amount.into(),
    }])
    .unwrap();
}
#[test]
fn commander_and_life_loss_candidates_commit_one_simultaneous_wave() {
    let mut g = Game::new(prepared(ScenarioConfig::commander_damage()));
    damage(
        &mut g,
        0,
        DamageRecipient::Player {
            player: PlayerId(1),
        },
        21,
    );
    g.state.rules.players[2].life = Quantity::zero();
    g.state.rules.players[3].failed_draw = true;
    g.stabilize().unwrap();
    assert_eq!(
        g.advance(Budget::new(1)),
        Advance::Finished {
            winner: PlayerId(0)
        }
    );
    let mut waves = g
        .trace()
        .batches()
        .filter(|batch| batch.player_losses().next().is_some());
    let batch = waves.next().unwrap();
    assert!(waves.next().is_none());
    assert_eq!(batch.cause, BatchCause::StateBased);
    assert!(batch.player_losses().eq([
        (PlayerId(1), PlayerLossReason::CommanderDamage),
        (PlayerId(2), PlayerLossReason::Life),
        (PlayerId(3), PlayerLossReason::FailedDraw),
    ]));
    assert_eq!(
        batch.before.commander_damage,
        vec![CommanderDamageBefore {
            commander: CardId(0),
            recipient: PlayerId(1),
            previous: Quantity::from(21)
        }]
    );
    assert_eq!(
        g.trace()
            .diagnostics()
            .filter(|event| matches!(event, Event::GameWon { .. }))
            .count(),
        1
    );
}
