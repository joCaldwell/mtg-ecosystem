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
fn observation(g: &Game, player: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(o)) =
        g.observe(PlayerId(player), Budget::unlimited())
    else {
        panic!("observation")
    };
    o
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
fn declined_hand_replacement_allows_untaxed_hand_cast_and_scoped_owner_choice() {
    let mut g = game(ScenarioConfig::command_casting());
    cast_commander(&mut g, &[1]);
    resolve(&mut g);
    bounce(&mut g);
    let own = observation(&g, 0);
    let Some(Decision {
        id: token,
        reason: Reason::CommanderReturn { object, .. },
        ..
    }) = own.decision
    else {
        panic!("owner choice")
    };
    assert!(observation(&g, 1).decision.is_none());
    let before = g.snapshot().unwrap();
    assert!(
        g.respond(
            PlayerId(1),
            g.state.rules.revision,
            g.next_test_decision().select(Candidate::Flag {
                flag: Flag::CommandZone
            })
        )
        .is_err()
    );
    assert_eq!(before, g.snapshot().unwrap());
    let QueryResult::Complete(QueryValue::Validated(receipt)) = g.check_player_response(
        PlayerId(0),
        token.clone(),
        g.next_test_viewer_decision().select(Candidate::Flag {
            flag: Flag::Destination,
        }),
        Budget::unlimited(),
    ) else {
        panic!("validated")
    };
    let mut branch = g.fork();
    assert!(branch.submit(receipt).is_err());
    {
        let selected_answer = g.next_test_decision().select(Candidate::Flag {
            flag: Flag::Destination,
        });
        answer(&mut g, selected_answer)
    };
    Driver::request(&mut g, u64::MAX);
    assert!(g.resolve_handle(PlayerId(0), &object.unwrap()).is_err());
    assert!(matches!(
        g.check_player_response(
            PlayerId(0),
            token,
            branch.next_test_viewer_decision().select(Candidate::Flag {
                flag: Flag::CommandZone
            }),
            Budget::unlimited()
        ),
        QueryResult::Rejected(_)
    ));
    cast_commander(&mut g, &[2]);
    assert_eq!(
        g.top().unwrap().paid.as_ref().unwrap().generic,
        Quantity::zero()
    );
    assert_eq!(
        g.commander_ledger().tax(CardId(0), PlayerId(0)).unwrap(),
        Quantity::from(2)
    );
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
fn departure_exile_chooses_owner_and_owner_departure_never_resurrects_commander() {
    for to_command in [true, false] {
        let mut g = game(ScenarioConfig::commander_exile());
        g.concede(PlayerId(1)).unwrap();
        assert!(matches!(
            Driver::request(&mut g, u64::MAX),
            Decision {
                player: PlayerId(0),
                reason: Reason::CommanderReturn {
                    destination: Zone::Exile,
                    ..
                },
                ..
            }
        ));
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
        Driver::request(&mut g, u64::MAX);
        assert_eq!(
            g.state.rules.objects[&CardId(0)].zone,
            if to_command {
                Zone::Command { owner: PlayerId(0) }
            } else {
                Zone::Exile
            }
        );
        assert!(g.state.rules.commander_returns.is_empty());
    }
    let mut g = game(ScenarioConfig::commander_exile());
    g.concede(PlayerId(1)).unwrap();
    Driver::request(&mut g, u64::MAX);
    g.concede(PlayerId(0)).unwrap();
    Driver::request(&mut g, u64::MAX);
    assert!(!g.state.rules.objects.contains_key(&CardId(0)));
    assert!(g.commander_ledger().history(CardId(0)).is_some());
}
#[test]
fn commander_damage_uses_the_ledger_in_earliest_commander_catalog() {
    let mut g = game(ScenarioConfig::commander_lifecycle());
    let result = g.commit_combat_damage(vec![
        DamageOccurrence {
            source: g.object_id(CardId(14)).unwrap(),
            controller: PlayerId(1),
            recipient: DamageRecipient::Player {
                player: PlayerId(2),
            },
            amount: Quantity::from(2),
        },
        DamageOccurrence {
            source: g.object_id(CardId(0)).unwrap(),
            controller: PlayerId(0),
            recipient: DamageRecipient::Player {
                player: PlayerId(1),
            },
            amount: Quantity::from(2),
        },
    ]);
    let EventFacts {
        damage: Some(DamageSettlement {
            commander_damage, ..
        }),
        ..
    } = result.as_ref().unwrap().result(&[]).unwrap()
    else {
        panic!("damage outcome")
    };
    assert_eq!(commander_damage.len(), 1);
    assert_eq!(commander_damage[0].commander, CardId(0));
    assert_eq!(commander_damage[0].current, Quantity::from(2));
    assert_eq!(g.state.rules.players[1].life, Quantity::from(38));
    assert_eq!(g.state.rules.players[2].life, Quantity::from(38));
}
#[test]
fn exact_commander_profiles_reject_changes_and_cross_catalog_admission() {
    let old = FixtureCatalog::Base.get().clone();
    for config in [
        ScenarioConfig::command_casting(),
        ScenarioConfig::commander_lifecycle(),
        ScenarioConfig::commander_exile(),
    ] {
        assert!(Prepared::admit(old.clone(), config.clone()).is_err());
        let mutations: [fn(&mut ScenarioConfig); 7] = [
            |c| c.cards[0].owner = PlayerId(1),
            |c| c.cards[0].controller = PlayerId(2),
            |c| c.commanders.clear(),
            |c| c.cards[1].oracle_id = ISLAND.into(),
            |c| c.cards.reverse(),
            |c| c.mode = Mode::CommanderMatch,
            |c| c.cards[0].zone = Zone::Exile,
        ];
        for mutation in mutations {
            let mut bad = config.clone();
            mutation(&mut bad);
            assert!(Prepared::admit(catalog(), bad).is_err());
        }
    }
    assert!(Prepared::admit(catalog(), ScenarioConfig::combat_game()).is_err());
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

#[test]
fn commander_choice_validation_sidecar_recovers_and_choice_invalidates_work() {
    let mut g = game(ScenarioConfig::command_casting());
    cast_commander(&mut g, &[1]);
    resolve(&mut g);
    bounce(&mut g);
    let token = observation(&g, 0).decision.unwrap().id.clone();
    let QueryResult::Incomplete { work, .. } = g.check_player_response(
        PlayerId(0),
        token,
        g.next_test_viewer_decision().select(Candidate::Flag {
            flag: Flag::CommandZone,
        }),
        Budget::new(1),
    ) else {
        panic!("expected suspended owner validation")
    };
    let saved = g.save_work(&work).unwrap();
    let before = g.snapshot().unwrap();
    let mut restored = Game::restore(g.prepared.as_ref().clone(), &before).unwrap();
    let recovered_work = restored.restore_work(&saved).unwrap();
    let mut result = restored.resume_work(recovered_work, Budget::new(1));
    let receipt = loop {
        match result {
            QueryResult::Complete(QueryValue::Validated(receipt)) => break receipt,
            QueryResult::Incomplete { work, .. } => {
                result = restored.resume_work(work, Budget::new(1))
            }
            _ => panic!("owner validation recovery failed"),
        }
    };
    assert_eq!(g.snapshot().unwrap(), before);
    restored.submit(receipt).unwrap();
    Driver::request(&mut restored, u64::MAX);
    {
        let selected_answer = g.next_test_decision().select(Candidate::Flag {
            flag: Flag::CommandZone,
        });
        answer(&mut g, selected_answer)
    };
    Driver::request(&mut g, u64::MAX);
    assert_eq!(restored.state, g.state);
    assert_eq!(restored.trace, g.trace);
    assert!(matches!(
        g.resume_work(work, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
}

/// CR 608.2h, 903.9a, 704.3: a spell exiles the opponent's commander and then
/// reads "if it's a creature card" from the step's result. The commander is in
/// exile until the next state-based check, so the read sees it; only after
/// the spell resolves is its owner offered the command zone.
#[test]
fn a_read_of_an_exiled_commander_sees_it_before_the_return_check() {
    use mtg_contracts::kir::{
        self, Amount, Cmp, Cond, Context, Destination, Node, PlayerExpr, Pred, SetExpr, Verb,
        ZoneExpr,
    };
    let mut prepared = Prepared::admit(catalog(), ScenarioConfig::commander_exile()).unwrap();
    let catalog = Arc::make_mut(&mut prepared.catalog);
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|d| d.oracle_id == SPELL)
        .unwrap();
    let node = Node::Seq(vec![
        Node::Do(Verb::Move {
            what: SetExpr::target(0),
            to: Destination::Exile,
        }),
        Node::If {
            condition: Cond::Compare {
                left: Amount::Count {
                    set: SetExpr::Result {
                        step: 0,
                        filter: Pred(vec![kir::Atom::Type {
                            kind: CardKind::Creature,
                        }]),
                        destination: Some(ZoneExpr::Exile),
                    },
                },
                cmp: Cmp::AtLeast,
                right: Amount::fixed(1),
            },
            then: Box::new(Node::Do(Verb::GainLife {
                player: PlayerExpr::you(Context::Spell),
                amount: Amount::fixed(3),
            })),
            otherwise: None,
        },
    ]);
    let program = spell.spell.as_mut().unwrap();
    // CR 115.1: "target creature", spelled as the permanent domain the
    // exile move is audited for.
    program.targets[0].domain = TargetDomain::BattlefieldPermanent;
    program.targets[0].filter = Some(mtg_contracts::PermanentFilter {
        types: vec![CardKind::Creature],
        non_types: vec![],
        non_colors: vec![],
        opponent: false,
        tapped: false,
        power: None,
        predicate: None,
    });
    kir::check(
        &node,
        &kir::Env {
            in_combat: false,
            granted: false,
            context: Context::Spell,
            source_zone: FunctioningZone::Stack,
            targets: &program.targets,
            event: None,
            announced_x: false,
            single_cost_object: false,
            chosen_counter_removal: false,
        },
    )
    .unwrap();
    program.instructions = vec![Instruction::Kernel {
        node,
        source_block: 0,
    }];
    spell.capabilities = spell.requirements();
    prepared.catalog_digest = mtg_contracts::digest(catalog).unwrap();
    let mut digests = Vec::new();
    for quantum in [1, u64::MAX] {
        let g = &mut Game::new(prepared.clone());
        let pass = |g: &mut Game| {
            Driver::answer(
                g,
                quantum,
                Answer::Pick {
                    picks: vec![vec![0]],
                },
            )
        };
        pass(g); // P1 receives priority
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
        let life = g.state.rules.players[1].life.clone();
        for _ in 0..4 {
            pass(g);
        }
        let decision = Driver::request(g, quantum);
        assert!(
            matches!(
                decision,
                Decision {
                    player: PlayerId(0),
                    reason: Reason::CommanderReturn {
                        destination: Zone::Exile,
                        ..
                    },
                    ..
                }
            ),
            "{decision:?}"
        );
        assert_eq!(g.zone(g.object_id(CardId(0)).unwrap()), Some(Zone::Exile));
        let mut gained = life;
        gained.add(&3.into());
        assert_eq!(g.state.rules.players[1].life, gained);
        assert_recoverable((&*g).into());
        digests.push(g.state_digest().unwrap());
    }
    assert_eq!(digests[0], digests[1]);
}
