use super::*;

fn land(player: u8) -> CardId {
    if player == 0 {
        CardId(0)
    } else {
        CardId(2 * u32::from(player) + 1)
    }
}
fn spell(player: u8) -> CardId {
    CardId(land(player).0 + 1)
}
fn input(game: &mut Game, player: u8, response: Answer) {
    let finish = matches!(
        response,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    );
    let Advance::AwaitingDecision(request) = Driver::settle(game, u64::MAX) else {
        panic!("missing decision")
    };
    assert_eq!(request.player, PlayerId(player));
    game.respond(request.player, request.id, response).unwrap();
    if finish {
        game.complete_test_mana();
    }
}
fn announce(game: &mut Game, player: u8) {
    input(game, player, game.next_test_decision().cast(spell(player)));
    input(
        game,
        player,
        game.next_test_decision().targets(vec![ObjectId {
            face: Default::default(),
            card: CardId(2),
            incarnation: 0,
        }]),
    );
    assert!(
        matches!(Driver::settle(game, u64::MAX), Advance::AwaitingDecision(Decision{player:p,reason:Reason::Mana{..},..}) if p == PlayerId(player))
    );
}
fn activate(game: &mut Game, player: u8, card: CardId) {
    input(
        game,
        player,
        game.next_test_decision()
            .activate_mana(game.object_id(card).unwrap()),
    );
    assert!(
        matches!(Driver::settle(game, u64::MAX), Advance::AwaitingDecision(Decision{player:p,reason:Reason::Mana{..},..}) if p == PlayerId(player))
    );
}
fn finish(game: &mut Game, player: u8, undo_mana: bool) {
    input(
        game,
        player,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: undo_mana,
            },
        },
    );
    assert!(
        matches!(Driver::settle(game, u64::MAX), Advance::AwaitingDecision(Decision{player:p,reason:Reason::Priority,..}) if p == PlayerId(player))
    );
}
fn paid_cast(game: &mut Game, player: u8) {
    announce(game, player);
    activate(game, player, land(player));
    finish(game, player, true);
}
fn extra_land(p: &mut Prepared, owner: u8, controller: u8, oracle: &str) -> CardId {
    // Private interpreter fixture, not another admitted production configuration.
    let card = CardId(p.config.cards.len() as u32);
    p.config.cards.push(CardSetup {
        id: card,
        oracle_id: oracle.into(),
        owner: PlayerId(owner),
        controller: PlayerId(controller),
        zone: Zone::Battlefield,
    });
    card
}
fn wrong_color_prepared() -> (Prepared, CardId) {
    // The original Island becomes a Forest only in this private interpreter fixture.
    let mut p = FixtureCatalog::Base.admit(ScenarioConfig::stack_response());
    p.config
        .cards
        .iter_mut()
        .find(|c| c.id == land(1))
        .unwrap()
        .oracle_id = FOREST.into();
    let extra = extra_land(&mut p, 1, 1, FOREST);
    (p, extra)
}

#[test]
fn casting_mana_is_a_saved_decision_before_atomic_payment() {
    let mode = TraceMode::Detailed;
    let mut game = Game::with_trace(
        FixtureCatalog::Base.admit(ScenarioConfig::stack_response()),
        mode,
    );
    announce(&mut game, 0);
    assert!(game.state.rules.stack[0].paid.is_none());
    assert!(game.state.rules.players[0].mana.is_empty());
    let Frame::Mana { cast } = &game.state.rules.frame else {
        panic!()
    };
    assert!(cast.mana_activations.is_empty());
    activate(&mut game, 0, land(0));
    let Frame::Mana { cast } = &game.state.rules.frame else {
        panic!()
    };
    assert_eq!(cast.mana_activations.len(), 1);
    assert_eq!(game.mana(PlayerId(0), Color::U), Some(Quantity::from(1)));
    let r = game.decision_for(PlayerId(0)).unwrap().unwrap();
    game.respond(
        r.player,
        r.id,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    )
    .unwrap();
    assert!(matches!(
        game.advance(Budget::new(1)),
        Advance::AwaitingDecision(Decision {
            reason: Reason::SpendMana { .. },
            ..
        })
    ));

    assert!(game.state.rules.stack[0].paid.is_none());
    assert_eq!(game.mana(PlayerId(0), Color::U), Some(Quantity::from(1)));
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: BTreeMap::from([(Color::U, 1.into())]),
            },
        };
        input(&mut game, 0, selected_answer)
    };
    assert!(matches!(
        Driver::settle(&mut game, u64::MAX),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(0),
            reason: Reason::Priority,
            ..
        })
    ));
    assert!(game.state.rules.stack[0].paid.is_some());
    assert!(game.state.rules.objects[&land(0)].tapped);
    assert_eq!(game.mana(PlayerId(0), Color::U), Some(Quantity::from(0)));
    let replay = Game::replay_with_trace(
        FixtureCatalog::Base.admit(ScenarioConfig::stack_response()),
        &game.replay_journal(),
        mode,
    )
    .unwrap();
    assert_eq!(replay.state, game.state);
    assert_eq!(replay.trace, game.trace);
}

#[test]
fn affordable_spell_still_offers_mana_and_extra_mana_remains_after_payment() {
    let mut p = FixtureCatalog::Base.admit(ScenarioConfig::stack_response());
    let extra = extra_land(&mut p, 0, 0, ISLAND);
    let mut game = Game::new(p);
    let object = game.object_id(land(0)).unwrap();
    {
        let selected_answer = game.next_test_decision().activate_mana(object);
        input(&mut game, 0, selected_answer)
    };
    announce(&mut game, 0);
    // CR 601.2g gives a chance to activate even when the initial pool suffices.
    activate(&mut game, 0, extra);
    finish(&mut game, 0, true);
    assert!(game.state.rules.objects[&extra].tapped);
    assert!(game.state.rules.objects[&land(0)].tapped);
    assert_eq!(game.mana(PlayerId(0), Color::U), Some(Quantity::from(1)));
    assert!(game.state.rules.stack[0].paid.is_some());
}

#[test]
fn failed_payment_can_undo_or_keep_casting_mana_without_undoing_floated_mana() {
    for undo_mana in [false, true] {
        let (p, extra) = wrong_color_prepared();
        let mut game = Game::new(p);
        paid_cast(&mut game, 0);
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            input(&mut game, 0, selected_answer)
        };
        let object = game.object_id(extra).unwrap();
        {
            let selected_answer = game.next_test_decision().activate_mana(object);
            input(&mut game, 1, selected_answer)
        };
        let _ = Driver::settle(&mut game, u64::MAX);
        let before_pool = game.state.rules.players[1].mana.clone();
        announce(&mut game, 1);
        activate(&mut game, 1, land(1));
        finish(&mut game, 1, undo_mana);
        assert_eq!(game.state.rules.stack.len(), 1);
        assert_eq!(game.object_id(spell(1)).unwrap().incarnation, 0);
        assert_eq!(
            game.zone(game.object_id(spell(1)).unwrap()),
            Some(Zone::Hand { owner: PlayerId(1) })
        );
        assert!(game.state.rules.objects[&extra].tapped);
        assert_eq!(game.state.rules.objects[&land(1)].tapped, !undo_mana);
        if undo_mana {
            assert_eq!(game.state.rules.players[1].mana, before_pool);
        } else {
            assert_eq!(game.mana(PlayerId(1), Color::G), Some(Quantity::from(2)));
        }
    }
}

#[test]
fn only_undone_mana_activations_restore_the_prior_pass_round() {
    for undo_mana in [false, true] {
        let (p, _) = wrong_color_prepared();
        let mut game = Game::new(p);
        paid_cast(&mut game, 0);
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            input(&mut game, 0, selected_answer)
        };
        announce(&mut game, 1);
        activate(&mut game, 1, land(1));
        finish(&mut game, 1, undo_mana);
        assert_eq!(
            game.state.rules.passes,
            if undo_mana { vec![PlayerId(0)] } else { vec![] }
        );
        assert_eq!(game.state.rules.priority, PlayerId(1));
        if undo_mana {
            assert!(game.state.rules.players[1].mana.is_empty());
        }
    }
}

#[test]
fn mana_stage_rejects_opponents_pass_cast_and_stale_or_repeated_activations_atomically() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::stack_response()));
    announce(&mut game, 0);
    let request = game.decision_for(PlayerId(0)).unwrap().unwrap();
    let before = game.snapshot().unwrap();
    for (player, response) in [
        (
            PlayerId(1),
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            },
        ),
        (
            PlayerId(0),
            Answer::Pick {
                picks: vec![vec![0]],
            },
        ),
        (PlayerId(0), game.next_test_decision().cast(spell(0))),
        (
            PlayerId(0),
            game.next_test_decision()
                .activate_mana(game.object_id(land(1)).unwrap()),
        ),
        (
            PlayerId(0),
            game.next_test_decision().activate_mana(ObjectId {
                face: Default::default(),
                card: land(0),
                incarnation: 1,
            }),
        ),
    ] {
        assert!(game.respond(player, request.id, response).is_err());
        assert_eq!(before, game.snapshot().unwrap());
    }
    let original_id = request.id;
    activate(&mut game, 0, land(0));
    let request = game.decision_for(PlayerId(0)).unwrap().unwrap();
    let before = game.snapshot().unwrap();
    assert!(
        game.respond(
            PlayerId(0),
            request.id,
            game.next_test_decision()
                .activate_mana(game.object_id(land(0)).unwrap())
        )
        .is_err()
    );
    assert!(
        game.respond(
            PlayerId(0),
            original_id,
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true
                }
            }
        )
        .is_err()
    );
    assert_eq!(before, game.snapshot().unwrap());
    for player in 1..4 {
        assert!(game.decision_for(PlayerId(player)).unwrap().is_none());
    }
}

#[test]
fn unrelated_and_target_departures_preserve_legal_casting_mana_until_payment() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::stack_response()));
    announce(&mut game, 0);
    activate(&mut game, 0, land(0));
    game.concede(PlayerId(3)).unwrap();

    assert!(game.decision_for(PlayerId(0)).unwrap().is_none());
    assert!(matches!(
        Driver::settle(&mut game, u64::MAX),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(0),
            reason: Reason::Mana { .. },
            ..
        })
    ));
    assert!(game.state.rules.objects[&land(0)].tapped);
    assert_eq!(game.mana(PlayerId(0), Color::U), Some(Quantity::from(1)));
    let departed = game.state.rules.players[3].last_known.clone();
    let announced = game.top().unwrap().clone();
    game.concede(PlayerId(1)).unwrap();
    assert!(matches!(
        Driver::settle(&mut game, u64::MAX),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(0),
            reason: Reason::Mana { .. },
            ..
        })
    ));
    assert_eq!(game.state.rules.stack.len(), 1);
    assert!(game.state.rules.objects[&land(0)].tapped);
    assert_eq!(game.mana(PlayerId(0), Color::U), Some(1.into()));
    assert_eq!(game.state.rules.players[3].last_known, departed);
    assert!(game.object_id(CardId(2)).is_none());
    complete_paid_cast_with_departed_target(&mut game, announced);
    assert!(game.state.rules.objects[&land(0)].tapped);
    assert_eq!(game.state.rules.players[3].last_known, departed);
}

#[test]
fn payer_departure_retains_last_known_mana_and_does_not_reverse_foreign_lands() {
    let mut p = FixtureCatalog::Base.admit(ScenarioConfig::stack_response());
    let borrowed = extra_land(&mut p, 3, 0, ISLAND);
    let mut game = Game::new(p);
    announce(&mut game, 0);
    activate(&mut game, 0, borrowed);
    game.concede(PlayerId(0)).unwrap();
    assert!(matches!(
        Driver::settle(&mut game, u64::MAX),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(1),
            reason: Reason::Priority,
            ..
        })
    ));
    assert_eq!(
        game.state.rules.players[0]
            .last_known
            .as_ref()
            .unwrap()
            .mana
            .get(&Color::U),
        Some(&Quantity::from(1))
    );
    // Departing controller's remaining foreign permanent is exiled by CR 800.4a.
    assert_eq!(
        game.zone(game.object_id(borrowed).unwrap()),
        Some(Zone::Exile)
    );
    assert!(game.state.rules.stack.is_empty());
    assert!(game.object_id(spell(0)).is_none());
}

#[test]
fn vanished_mana_source_is_not_resurrected_and_its_mana_still_pays_the_legal_cast() {
    let mut p = FixtureCatalog::Base.admit(ScenarioConfig::stack_response());
    let borrowed = extra_land(&mut p, 1, 0, ISLAND);
    let mut game = Game::new(p);
    announce(&mut game, 0);
    activate(&mut game, 0, borrowed);
    let announced = game.top().unwrap().clone();
    game.concede(PlayerId(1)).unwrap();
    assert!(matches!(
        Driver::settle(&mut game, u64::MAX),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(0),
            reason: Reason::Mana { .. },
            ..
        })
    ));
    assert!(game.object_id(borrowed).is_none());
    assert!(game.object_id(CardId(2)).is_none());
    assert_eq!(game.mana(PlayerId(0), Color::U), Some(1.into()));
    assert_eq!(game.state.rules.players[1].status, PlayerStatus::Left);
    complete_paid_cast_with_departed_target(&mut game, announced);
    assert!(game.object_id(borrowed).is_none());
    assert!(game.object_id(CardId(2)).is_none());
}

fn complete_paid_cast_with_departed_target(game: &mut Game, announced: StackInstance) {
    // Pinned CR 601.2e/g/h, 601.6 and 608.2b (2026-09-25), SHA-256
    // 8d860e451f20f38865b725b42d82feb714c725373dd8f3b32b8652b3eeb070ca:
    // target departure during costs preserves the legal proposal and mana;
    // pay fully, then the all-illegal-target spell does not resolve.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    assert_eq!(game.top().unwrap().id, announced.id);
    assert_eq!(game.top().unwrap().source, announced.source);
    assert_eq!(game.top().unwrap().targets, announced.targets);
    assert!(announced.paid.is_none());
    assert_eq!(
        announced.targets,
        vec![ObjectId {
            face: Default::default(),
            card: CardId(2),
            incarnation: 0,
        }]
    );
    let Advance::AwaitingDecision(
        request @ Decision {
            reason: Reason::Mana { .. },
            ..
        },
    ) = Driver::settle(game, u64::MAX)
    else {
        panic!("legal cast must retain its mana window")
    };
    game.respond(
        PlayerId(0),
        request.id,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    )
    .unwrap();

    assert!(matches!(
        Driver::settle(game, u64::MAX),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(0),
            reason: Reason::SpendMana { .. },
            ..
        })
    ));
    input(
        game,
        0,
        Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: BTreeMap::from([(Color::U, 1.into())]),
            },
        },
    );
    assert!(matches!(
        Driver::settle(game, u64::MAX),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(0),
            reason: Reason::Priority,
            ..
        })
    ));
    let paid = game.top().unwrap();
    assert_eq!(paid.id, announced.id);
    assert_eq!(paid.targets, announced.targets);
    assert_eq!(paid.paid, Some(announced.total_cost));
    assert_eq!(game.mana(PlayerId(0), Color::U), Some(0.into()));
    assert_eq!(
        game.zone(game.object_id(spell(0)).unwrap()),
        Some(Zone::Stack)
    );
    for player in 0..4 {
        if game.is_live(PlayerId(player)) {
            input(
                game,
                player,
                Answer::Pick {
                    picks: vec![vec![0]],
                },
            );
        }
    }
    Driver::settle(game, u64::MAX);
    assert!(game.state.rules.stack.is_empty());
    assert_eq!(
        game.zone(game.object_id(spell(0)).unwrap()),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    assert_eq!(game.mana(PlayerId(0), Color::U), Some(0.into()));
    assert!(game.trace().diagnostics().any(|event| event
        == &Event::SpellCompleted {
            stack_id: announced.id,
            resolved: false,
        }));
    assert!(
        !game
            .trace()
            .diagnostics()
            .any(|event| matches!(event, Event::CastReversed { .. }))
    );
    let replay = Game::replay(game.prepared.as_ref().clone(), &game.replay_journal()).unwrap();
    assert_eq!(replay.state, game.state);
}

#[test]
fn accepted_activation_is_discarded_when_departure_removes_its_source_before_execution() {
    let mut p = FixtureCatalog::Base.admit(ScenarioConfig::stack_response());
    let borrowed = extra_land(&mut p, 3, 0, ISLAND);
    let mut game = Game::new(p);
    announce(&mut game, 0);
    let object = game.object_id(borrowed).unwrap();
    {
        let selected_answer = game.next_test_decision().activate_mana(object);
        input(&mut game, 0, selected_answer)
    };
    assert!(game.state.rules.pending.is_some());
    game.concede(PlayerId(3)).unwrap();
    assert!(matches!(
        Driver::settle(&mut game, u64::MAX),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(0),
            reason: Reason::Mana { .. },
            ..
        })
    ));
    assert!(game.state.rules.pending.is_none());
    assert!(game.object_id(borrowed).is_none());
    assert!(game.state.rules.players[0].mana.is_empty());
    let Frame::Mana { cast } = &game.state.rules.frame else {
        panic!()
    };
    assert!(cast.mana_activations.is_empty());
    assert!(game.state.rules.stack[0].paid.is_none());
    activate(&mut game, 0, land(0));
    finish(&mut game, 0, true);
    assert!(game.state.rules.stack[0].paid.is_some());
}

#[test]
fn reversal_preserves_a_preexisting_zero_mana_entry() {
    // Private two-U-cost interpreter program with a second physical spell.
    // Produce an existing zero entry through a real first payment, then undo
    // one activation during the unpayable second proposal. No state injection.
    let mut p = FixtureCatalog::Base.admit(ScenarioConfig::stack_response());
    let second_land = extra_land(&mut p, 0, 0, ISLAND);
    let second_spell = CardId(p.config.cards.len() as u32);
    p.config.cards.push(CardSetup {
        id: second_spell,
        oracle_id: SPELL.into(),
        owner: PlayerId(0),
        controller: PlayerId(0),
        zone: Zone::Hand { owner: PlayerId(0) },
    });
    let third_land = extra_land(&mut p, 0, 0, ISLAND);
    let mut catalog = p.catalog.as_ref().clone();
    catalog
        .definitions
        .iter_mut()
        .find(|d| d.oracle_id == SPELL)
        .unwrap()
        .characteristics
        .mana_cost
        .colored = vec![Color::U, Color::U];
    p.catalog = Arc::new(catalog);
    let mut game = Game::new(p);
    announce(&mut game, 0);
    activate(&mut game, 0, land(0));
    activate(&mut game, 0, second_land);
    finish(&mut game, 0, false);
    assert_eq!(
        game.state.rules.players[0].mana.get(&Color::U),
        Some(&Quantity::from(0))
    );
    let before = game.state.rules.players[0].mana.clone();
    {
        let selected_answer = game.next_test_decision().cast(second_spell);
        input(&mut game, 0, selected_answer)
    };
    let target = game.object_id(CardId(2)).unwrap();
    {
        let selected_answer = game.next_test_decision().targets(vec![target]);
        input(&mut game, 0, selected_answer)
    };
    let _ = Driver::settle(&mut game, u64::MAX);
    activate(&mut game, 0, third_land);
    let Frame::Mana { cast } = &game.state.rules.frame else {
        panic!()
    };
    assert!(
        !cast.mana_activations[0].credits[0]
            .absent
            .contains(&Color::U)
    );
    finish(&mut game, 0, true);
    assert_eq!(game.state.rules.players[0].mana, before);
    assert!(!game.state.rules.objects[&third_land].tapped);
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_eq!(
        game.zone(game.object_id(second_spell).unwrap()),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
}

#[test]
fn restore_rejects_rehashed_forged_casting_mana_receipts() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::stack_response()));
    announce(&mut game, 0);
    activate(&mut game, 0, land(0));
    let snapshot = game.snapshot().unwrap();
    for mutation in 0..7 {
        let mut saved: Snapshot = strict_read(&snapshot).unwrap();
        let Frame::Mana { cast } = &mut saved.state.rules.frame else {
            panic!()
        };
        match mutation {
            0 => cast.mana_activations[0].player = PlayerId(1),
            1 => cast.mana_activations[0].credits[0].buckets[0].color = Color::G,
            2 => cast.mana_activations[0].credits[0].buckets[0].amount = Quantity::from(2),
            3 => cast.mana_activations[0].source.object.incarnation = 1,
            4 => cast.mana_activations[0].credits[0].absent.clear(),
            5 => cast.undo_mana = true,
            _ => cast.mana_activations.clear(),
        }
        saved.state_sha256 = digest(&saved.state).unwrap();
        assert!(
            Game::restore(
                FixtureCatalog::Base.admit(ScenarioConfig::stack_response()),
                &canonical(&saved).unwrap()
            )
            .is_err()
        );
    }
}

#[test]
fn departing_caster_keeps_mana_action_and_requires_a_fresh_lower_spell_pass_round() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::stack_response()));
    announce(&mut game, 0);
    activate(&mut game, 0, land(0));
    finish(&mut game, 0, false);
    {
        let selected_answer = Answer::Pick {
            picks: vec![vec![0]],
        };
        input(&mut game, 0, selected_answer)
    };
    let _ = Driver::settle(&mut game, u64::MAX);
    assert_eq!(game.state.rules.passes, vec![PlayerId(0)]);
    announce(&mut game, 1);
    activate(&mut game, 1, land(1));
    game.concede(PlayerId(1)).unwrap();
    let _ = Driver::settle(&mut game, u64::MAX);
    assert!(game.state.rules.passes.is_empty());
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_eq!(game.state.rules.priority, PlayerId(2));
    assert_eq!(
        game.state.rules.players[1]
            .last_known
            .as_ref()
            .unwrap()
            .mana[&Color::U],
        Quantity::from(1)
    );
    for player in [2, 3] {
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            input(&mut game, player, selected_answer)
        };
    }
    let _ = Driver::settle(&mut game, u64::MAX);
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_eq!(game.state.rules.priority, PlayerId(0));
    {
        let selected_answer = Answer::Pick {
            picks: vec![vec![0]],
        };
        input(&mut game, 0, selected_answer)
    };
    let _ = Driver::settle(&mut game, u64::MAX);
    assert!(game.state.rules.stack.is_empty());
    assert!(game.object_id(CardId(2)).is_none());
    let replay = Game::replay(
        FixtureCatalog::Base.admit(ScenarioConfig::stack_response()),
        &game.replay_journal(),
    )
    .unwrap();
    assert_eq!(replay.state, game.state);
    assert_eq!(replay.trace, game.trace);
}
