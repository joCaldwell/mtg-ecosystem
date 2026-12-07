//! Chosen sacrifice uses the written-cost selection and the committed move proof.
use super::*;
use mtg_core::HistoryFact;

const ASHNODS_ALTAR: &str = frozen!("4d18bcba-a346-445e-a182-6cc30b7e066d");
const TOWER: &str = frozen!("1861e642-21d5-4232-89f3-b5557f2946c1");
const IRONWORKS: &str = frozen!("68e1f7e0-a9b3-437f-8086-0c0cb85f2880");

#[test]
fn duplicate_once_per_turn_use_in_distinct_mana_receipts_is_rejected() {
    let CompileResult::Lowered { mut definition } = mtg_witness::compile(CURRENT, HERITAGE) else {
        panic!("Heritage Druid must lower");
    };
    // A checked synthetic tap ability gives both permanents a real use key.
    let ability = &mut definition.mana_abilities[0];
    ability.costs.0 = vec![CostTerm::TapSource];
    ability.restriction = Some(mtg_contracts::ManaActivationRestriction::OnceEachTurn);
    definition.source_labels = None;
    definition.capabilities = definition.requirements();
    definition.validate().unwrap();
    let mut game = Game::new(
        with_definition(*definition, "Heritage Druid", false)
            .permanent_or_hand("Heritage Druid", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(2));
    for index in [0, 1] {
        let source = Driver::object(&game, index);
        begin_mana_for(&mut game, source, true);
        Driver::request(&mut game, u64::MAX);
    }
    assert_restorable(&game);

    let mut snapshot: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let receipts = snapshot["state"]["frame"]["cast"]["mana_activations"]
        .as_array_mut()
        .unwrap();
    let [first, second] = receipts.as_mut_slice() else {
        panic!("expected two paid abilities");
    };
    assert!(first["ability_use"].is_object() && second["ability_use"].is_object());
    assert_ne!(first["ability_use"], second["ability_use"]);
    assert_ne!(first["cost_events"], second["cost_events"]);
    second["ability_use"] = first["ability_use"].clone();
    snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
    assert!(
        Game::restore(game.prepared.as_ref().clone(), &snapshot.to_string())
            .err()
            .is_some_and(|error| error.contains("duplicate mana receipt ability use"))
    );
}

fn abandon_spell(game: &mut Game) {
    Driver::answer(
        game,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    Driver::request(game, u64::MAX);
    assert!(game.state.rules.stack.is_empty());
}

#[test]
fn repeated_chosen_sacrifices_restore_and_undo_in_reverse_order() {
    for (record, source_name, member_name) in [
        (ASHNODS_ALTAR, "Ashnod's Altar", "Grizzly Bears"),
        (IRONWORKS, "Krark-Clan Ironworks", "Sol Ring"),
    ] {
        let mut game = Game::new(
            cohort_board(&[record, DRAGON])
                .permanent_or_hand(source_name, 0, 0, false)
                .permanent_or_hand(member_name, 0, 0, false)
                .permanent_or_hand(member_name, 0, 0, false)
                .permanent_or_hand("Rapacious Dragon", 0, 0, true)
                .libraries("Forest", 4)
                .prepare(),
        );
        let members = [1, 2].map(|index| Driver::object(&game, index));
        let initial_rows = members.map(|member| game.current(member).unwrap().clone());
        let history = game.state.rules.history.clone();
        let pool = game.state.rules.players[0].mana.clone();

        Driver::cast(&mut game, CardId(3));
        for (member, total) in members.into_iter().zip([2, 4]) {
            begin(&mut game, true);
            let request = Driver::request(&mut game, u64::MAX);
            assert_eq!(request.reason, Reason::SacrificeCost);
            assert_restorable(&game);
            Driver::pick_object(&mut game, member);
            Driver::request(&mut game, u64::MAX);
            assert!(game.current(member).is_err());
            assert_eq!(game.mana(PlayerId(0), Color::C), Some(total.into()));
            game = mtg_core::testkit::restore_snapshot(&game, &game.snapshot().unwrap());
        }

        abandon_spell(&mut game);
        for before in initial_rows {
            assert_eq!(game.current(before.id).unwrap(), &before);
        }
        assert_eq!(game.state.rules.players[0].mana, pool);
        assert_eq!(game.state.rules.history, history);
        assert!(game.state.rules.pending_triggers.is_empty() && game.state.rules.stack.is_empty());
        assert_restorable(&game);
    }
}

#[test]
fn ironworks_can_reverse_a_treasure_paid_as_its_chosen_artifact() {
    let mut board = cohort_board(&[IRONWORKS, DRAGON])
        .permanent_or_hand("Krark-Clan Ironworks", 0, 0, false)
        .permanent_or_hand("Rapacious Dragon", 0, 0, true)
        .permanent_or_hand("Colossal Dreadmaw", 0, 0, true);
    for _ in 0..5 {
        board = board.permanent_or_hand("Mountain", 0, 0, false);
    }
    let mut game = Game::new(board.libraries("Forest", 4).prepare());
    Driver::cast(&mut game, CardId(1));
    Driver::pay(&mut game, &[3, 4, 5, 6, 7]);
    resolve_cohort_spell(&mut game);
    let token = game
        .state
        .rules
        .objects
        .values()
        .find(|row| game.state.rules.tokens.contains_key(&row.id.card))
        .unwrap()
        .clone();
    let history = game.state.rules.history.clone();
    Driver::cast(&mut game, CardId(2));
    begin(&mut game, true);
    assert_eq!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::SacrificeCost
    );
    Driver::pick_object(&mut game, token.id);
    Driver::request(&mut game, u64::MAX);
    assert!(game.current(token.id).is_err());
    assert_eq!(game.mana(PlayerId(0), Color::C), Some(2.into()));
    assert_restorable(&game);
    abandon_spell(&mut game);
    assert_eq!(game.current(token.id).unwrap(), &token);
    assert_eq!(game.state.rules.history, history);
    assert_restorable(&game);
}

/// CR 733.1: an abandoned spell reverses Tower and Treasure together if
/// both can be undone. A face-down departure reveals the card (CR 708.9).
#[test]
fn tower_and_treasure_reverse_as_one_set_and_restore_priority_passes() {
    const ISAMARU: &str = frozen!("cfb756dd-6fe1-430a-8f04-8b10cac62a86");
    const ARTIST: &str = frozen!("310f141c-7f37-4729-aed6-dd9c09db448d");
    for face_down in [false, true] {
        let board = cohort_board(&[TOWER, DRAGON, ISAMARU, AINOK, ARTIST])
            .permanent_or_hand("Phyrexian Tower", 0, 0, false)
            .permanent_or_hand("Rapacious Dragon", 0, 0, true)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Unsummon", 1, 1, true)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Blood Artist", 0, 0, false);
        let mut board = if face_down {
            board.permanent_or_hand("Ainok Survivalist", 0, 0, true)
        } else {
            board
                .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
                .commander(CardId(6))
        };
        for _ in 0..9 {
            board = board.permanent_or_hand("Mountain", 0, 0, false);
        }
        let mut game = Game::new(board.libraries("Forest", 4).prepare());
        if face_down {
            let card = Driver::object(&game, 6);
            Driver::action(&mut game, Action::CastFaceDown { card });
            Driver::pay(&mut game, &[12, 13, 14]);
            resolve_cohort_spell(&mut game);
        }
        let cast = Driver::request(&mut game, u64::MAX);
        let answer = cast
            .pick_one(&Candidate::Action {
                action: Action::Cast {
                    card: Driver::object(&game, 1),
                },
            })
            .expect("Rapacious Dragon is offered");
        game.respond(cast.player, cast.id, answer).unwrap();
        Driver::pay(&mut game, &[7, 8, 9, 10, 11]);
        resolve_cohort_spell(&mut game);
        let [tower, dragon, victim] = [0, 1, 6].map(|card| Driver::object(&game, card));
        let treasure = game
            .state
            .rules
            .objects
            .values()
            .find(|row| game.state.rules.tokens.contains_key(&row.id.card))
            .unwrap()
            .id;

        Driver::pass(&mut game);
        let cast = Driver::request(&mut game, u64::MAX);
        let answer = cast
            .pick_one(&Candidate::Action {
                action: Action::Cast {
                    card: Driver::object(&game, 3),
                },
            })
            .expect("Unsummon is offered");
        game.respond(cast.player, cast.id, answer).unwrap();
        Driver::pick_object(&mut game, dragon);
        Driver::pay(&mut game, &[4]);
        let stack = game.state.rules.stack.last().unwrap().id;
        let cast = loop {
            Driver::pass(&mut game);
            let priority = Driver::request(&mut game, u64::MAX);
            if priority.player == PlayerId(0) {
                break priority;
            }
            assert_eq!(priority.reason, Reason::Priority);
        };
        let passes = game.state.rules.passes.clone();
        assert!(!passes.is_empty());
        let history = game.state.rules.history.clone();
        assert_eq!(cast.player, PlayerId(0));
        let answer = cast
            .pick_one(&Candidate::Action {
                action: Action::Cast {
                    card: Driver::object(&game, 2),
                },
            })
            .unwrap_or_else(|_| panic!("Lightning Bolt is absent: {cast:?}"));
        game.respond(cast.player, cast.id, answer).unwrap();
        Driver::pick_object(&mut game, dragon);
        begin_mana_for(&mut game, tower, true);
        choose_mana_ability(&mut game, 1);
        Driver::pick_object(&mut game, victim);
        let order = Driver::request(&mut game, u64::MAX);
        assert_eq!(order.reason, Reason::OrderCosts);
        let answer = order
            .pick_one(&Candidate::CostTerm { order: vec![0, 1] })
            .unwrap();
        game.respond(order.player, order.id, answer).unwrap();
        Driver::request(&mut game, u64::MAX);
        assert_eq!(game.state.rules.pending_triggers.len(), 1);
        if !face_down {
            assert!(
                game.state
                    .rules
                    .commander_returns
                    .contains(&Driver::object(&game, 6))
            );
        }
        begin_mana_for(&mut game, treasure, true);
        choose_color(&mut game, Color::U);
        let Frame::Mana { cast } = &game.state.rules.frame else {
            panic!("Lightning Bolt is still being paid");
        };
        let abandoned = cast.stack_id;
        assert_eq!(cast.mana_activations.len(), 2);
        assert_eq!(cast.mana_activations[0].kept, face_down);
        assert!(!cast.mana_activations[1].kept);
        assert_restorable(&game);

        Driver::answer(
            &mut game,
            u64::MAX,
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            },
        );
        for _ in 0..8 {
            match game.advance(Budget::new(1)) {
                Advance::Fault(error) => panic!("abandoned cast faulted: {error:?}"),
                _ if game
                    .state
                    .rules
                    .stack
                    .iter()
                    .all(|entry| entry.id != abandoned) =>
                {
                    break;
                }
                _ => {}
            }
        }
        assert!(
            game.state
                .rules
                .stack
                .iter()
                .all(|entry| entry.id != abandoned),
            "the failed cast is still on the stack in {:?}",
            game.state.rules.frame,
        );
        if face_down {
            assert!(game.current(victim).is_err());
            assert!(game.current(treasure).is_err());
            assert!(game.current(tower).unwrap().tapped);
            assert!(game.state.rules.passes.is_empty());
            assert_eq!(game.mana(PlayerId(0), Color::U), Some(1.into()));
            assert_ne!(game.state.rules.history, history);
        } else {
            assert_eq!(game.current(victim).unwrap().zone, Zone::Battlefield);
            assert_eq!(game.current(treasure).unwrap().zone, Zone::Battlefield);
            assert!(!game.current(tower).unwrap().tapped);
            assert_eq!(game.state.rules.passes, passes);
            assert_eq!(game.state.rules.history, history);
            assert!(game.state.rules.pending_triggers.is_empty());
            assert!(game.state.rules.commander_returns.is_empty());
        }
        assert_eq!(game.state.rules.stack.len(), 1);
        assert_eq!(game.state.rules.stack[0].id, stack);
        assert_restorable(&game);
    }
}

#[test]
fn sacrifice_rechecks_control_subtype_and_departure_during_selection() {
    const PROSPECTOR: &str = frozen!("c18013e4-0b99-44e3-a2b2-027ace68723a");
    let mut game = Game::new(
        cohort_board(&[PROSPECTOR])
            .permanent_or_hand("Skirk Prospector", 0, 0, false)
            .permanent_or_hand("Skirk Prospector", 1, 0, false)
            .permanent_or_hand("Skirk Prospector", 2, 2, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    let [source, stolen] = [0, 1].map(|card| Driver::object(&game, card));
    begin(&mut game, false);
    let offer = Driver::request(&mut game, u64::MAX);
    assert_eq!(
        offer.candidates,
        [source, stolen].map(|object| Candidate::Object { object })
    );
    assert_restorable(&game);

    let mut paid = game.fork();
    Driver::pick_object(&mut paid, stolen);
    Driver::request(&mut paid, u64::MAX);
    assert_eq!(paid.mana(PlayerId(0), Color::R), Some(1.into()));
    assert_eq!(
        paid.current(Driver::object(&paid, 1)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    assert_restorable(&paid);

    let mut phased = game.fork();
    phased
        .phase_out_permanents(phasing::PhaseSelection::Target(stolen))
        .unwrap();
    // A choice cannot pay with an object that phased out after the offer.
    let recheck = Driver::request(&mut phased, u64::MAX);
    assert_eq!(recheck.candidates, [Candidate::Object { object: source }]);

    game.concede(PlayerId(1)).unwrap();
    let refreshed = Driver::request(&mut game, u64::MAX);
    assert_eq!(refreshed.candidates, [Candidate::Object { object: source }]);
    Driver::pick_object(&mut game, source);
    Driver::request(&mut game, u64::MAX);
    assert_eq!(game.mana(PlayerId(0), Color::R), Some(1.into()));
    assert_restorable(&game);
}

#[test]
fn face_down_sacrifice_offers_use_public_characteristics() {
    let views = [false, true].map(|artifact| {
        let mut catalog = cohort_catalog(&[ASHNODS_ALTAR, IRONWORKS, AINOK, DRAGON]);
        let mask = catalog
            .definitions
            .iter_mut()
            .find(|row| row.name == "Ainok Survivalist")
            .unwrap();
        if artifact {
            // Whetwheel and Proteus Machine reject for unrelated printed rules.
            // This fixture changes only the face behind the same face-down cast.
            mask.source_labels = None;
            mask.characteristics.kind = CardKind::Artifact;
            mask.characteristics.subtypes.clear();
            mask.characteristics.power = None;
            mask.characteristics.toughness = None;
            mask.triggered.clear();
            mask.capabilities = mask.requirements();
        }
        let mut game = Game::new(
            Board::new(catalog, "face-down-sacrifice")
                .step(TurnStep::PrecombatMain)
                .permanent_or_hand("Ashnod's Altar", 0, 0, false)
                .permanent_or_hand("Krark-Clan Ironworks", 0, 0, false)
                .permanent_or_hand("Ainok Survivalist", 0, 0, true)
                .permanent_or_hand("Rapacious Dragon", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
        );
        let card = Driver::object(&game, 2);
        Driver::action(&mut game, Action::CastFaceDown { card });
        Driver::pay(&mut game, &[4, 5, 6]);
        resolve_cohort_spell(&mut game);
        let hidden = Driver::object(&game, 2);
        let [altar, ironworks] = [0, 1].map(|card| Driver::object(&game, card));
        Driver::cast(&mut game, CardId(3));
        let mut test_ironworks = game.fork();
        begin_mana_for(&mut test_ironworks, ironworks, true);
        let artifacts = Driver::request(&mut test_ironworks, u64::MAX);
        assert_eq!(
            artifacts.candidates,
            [altar, ironworks].map(|object| Candidate::Object { object })
        );
        begin_mana_for(&mut game, altar, true);
        let creatures = Driver::request(&mut game, u64::MAX);
        assert_eq!(creatures.candidates, [Candidate::Object { object: hidden }]);
        let mtg_core::QueryResult::Complete(mtg_core::QueryValue::Observation(before)) =
            game.observe(PlayerId(1), Budget::unlimited())
        else {
            panic!("the opposing seat has a permitted view");
        };
        assert_restorable(&game);

        Driver::pick_object(&mut game, hidden);
        Driver::request(&mut game, u64::MAX);
        let recorded = Driver::object(&game, 2);
        let mtg_core::QueryResult::Complete(mtg_core::QueryValue::Observation(after)) =
            game.observe(PlayerId(1), Budget::unlimited())
        else {
            panic!("the opponent sees the revealed card");
        };
        assert_eq!(
            game.current(recorded).unwrap().zone,
            Zone::Graveyard { owner: PlayerId(0) }
        );
        assert!(!game.current(recorded).unwrap().face_down);
        let revealed = after
            .view
            .objects
            .iter()
            .find(|row| row.zone == Zone::Graveyard { owner: PlayerId(0) })
            .expect("the departed card is public");
        assert!(!revealed.face_down);
        assert_eq!(revealed.names, Some(vec!["Ainok Survivalist".into()]));
        assert_restorable(&game);
        abandon_spell(&mut game);
        assert!(game.current(hidden).is_err());
        assert_eq!(game.mana(PlayerId(0), Color::C), Some(2.into()));
        assert_restorable(&game);

        (artifacts.candidates, creatures.candidates, before)
    });
    assert_eq!(views[0], views[1]);
}

/// CR 614.6, 701.21a, 733.1: all three reachable kinds of exile
/// redirect still pay the sacrifice. Its inverse restores the exact member.
#[test]
fn chosen_sacrifice_restores_each_exile_redirect() {
    const RIP: &str = frozen!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
    const SPRAY: &str = frozen!("fe16f1ab-58b4-4452-abe4-cbd9addd348f");
    const ZOMBIE: &str = frozen!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
    const ARTIST: &str = frozen!("310f141c-7f37-4729-aed6-dd9c09db448d");
    for (route, record) in [(0, RIP), (1, SPRAY), (2, ZOMBIE)] {
        let mut board = cohort_board(&[ASHNODS_ALTAR, DRAGON, ARTIST, record])
            .permanent_or_hand("Ashnod's Altar", 0, 0, false)
            .permanent_or_hand("Rapacious Dragon", 0, 0, true)
            .permanent_or_hand("Blood Artist", 0, 0, false);
        board = match route {
            0 => board
                .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
                .permanent_or_hand("Rest in Peace", 1, 1, false),
            1 => board
                .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
                .permanent_or_hand("Magma Spray", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false),
            2 => board
                .card(
                    "Dregscape Zombie",
                    0,
                    0,
                    Zone::Graveyard { owner: PlayerId(0) },
                )
                .permanent_or_hand("Swamp", 0, 0, false),
            _ => unreachable!(),
        };
        let mut game =
            Game::with_trace(board.libraries("Forest", 4).prepare(), TraceMode::Detailed);
        if route == 1 {
            let member = Driver::object(&game, 3);
            Driver::cast(&mut game, CardId(4));
            Driver::pick_object(&mut game, member);
            Driver::pay(&mut game, &[5]);
            resolve_cohort_spell(&mut game);
        } else if route == 2 {
            activate_printed(&mut game, 3, 0);
            Driver::pay(&mut game, &[4]);
            resolve_cohort_spell(&mut game);
        }
        let member = Driver::object(&game, 3);
        let before = game.current(member).unwrap().clone();
        let original_alias = game.stored_handle_for(PlayerId(0), member).unwrap();
        let history = game.state.rules.history.clone();

        Driver::cast(&mut game, CardId(1));
        begin(&mut game, true);
        game.actual_journal = Some(Box::default());
        Driver::pick_object(&mut game, member);
        Driver::request(&mut game, u64::MAX);
        let journal = game.actual_journal.take().unwrap();
        let movement = journal
            .actuals
            .iter()
            .find_map(|row| match row.facet(FacetKind::Moved) {
                Some(Facet::Moved { change, .. }) if change.previous == member => {
                    assert!(matches!(
                        row.facet(FacetKind::ZoneAction),
                        Some(Facet::ZoneAction(ZoneAction::Sacrifice {
                            player: PlayerId(0)
                        }))
                    ));
                    Some(change)
                }
                _ => None,
            })
            .expect("one committed sacrifice");
        assert_eq!(movement.destination, Zone::Exile);
        let redirect = &movement.redirect.as_ref().unwrap().applied;
        assert!(match route {
            0 => matches!(redirect.as_slice(), [MoveReplacementKey::Static { .. }]),
            1 => matches!(redirect.as_slice(), [MoveReplacementKey::Resolved { .. }]),
            2 => matches!(redirect.as_slice(), [MoveReplacementKey::ExileOnLeave]),
            _ => false,
        });
        assert!(game.state.rules.pending_triggers.is_empty(), "no death");
        assert_restorable(&game);
        assert_recoverable((&game).into());

        let snapshot: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
        let receipt = &snapshot["state"]["frame"]["cast"]["mana_activations"][0];
        assert_eq!(receipt["sacrifice_handles"][0], original_alias.to_string());
        let mut forged = snapshot.clone();
        // A real issued alias of a different permanent cannot stand in for
        // the retired incarnation.
        let other = game
            .stored_handle_for(PlayerId(0), Driver::object(&game, 0))
            .unwrap();
        forged["state"]["frame"]["cast"]["mana_activations"][0]["sacrifice_handles"][0] =
            other.to_string().into();
        forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
        assert!(
            Game::restore(game.prepared.as_ref().clone(), &forged.to_string())
                .err()
                .is_some_and(|error| error.contains("invalid retired mana sacrifice alias"))
        );

        assert!(receipt["chosen_sacrifice"].is_object());
        let check_forgery = |edit: fn(&mut serde_json::Value)| {
            let mut forged = snapshot.clone();
            edit(&mut forged["state"]["frame"]["cast"]["mana_activations"][0]);
            forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
            Game::restore(game.prepared.as_ref().clone(), &forged.to_string())
                .err()
                .expect("forged chosen sacrifice receipt restored")
        };
        assert!(
            check_forgery(|receipt| {
                receipt["chosen_sacrifice"]
                    .as_object_mut()
                    .unwrap()
                    .remove("redirect");
            })
            .contains("invalid chosen sacrifice destination")
        );
        if route == 1 {
            for edit in [
                (|r: &mut serde_json::Value| {
                    r["chosen_sacrifice"]["object"] = r["source"]["object"].clone()
                }) as fn(&mut serde_json::Value),
                |r| r["chosen_sacrifice"]["object"]["incarnation"] = 99.into(),
                |r| r["chosen_sacrifice"]["event"]["member"] = 1.into(),
                |r| r["chosen_sacrifice"]["before"]["controller"] = 1.into(),
                |r| r["chosen_sacrifice"]["before"]["face_down"] = true.into(),
                |r| {
                    r.as_object_mut().unwrap().remove("chosen_sacrifice");
                },
                |r| r["chosen_sacrifice"]["unexpected"] = true.into(),
                |r| r["kept"] = true.into(),
            ] {
                check_forgery(edit);
            }

            let mut invalid = game.fork();
            let Frame::Mana { cast } = &mut invalid.state.rules.frame else {
                panic!("open spell payment");
            };
            let [row, sacrificed] = cast.mana_activations[0].ledger.records.as_mut_slice() else {
                panic!("the cost published its movement and its sacrifice");
            };
            assert!(matches!(sacrificed.fact, HistoryFact::Sacrificed { .. }));
            let HistoryFact::Moved { to, .. } = &mut row.fact else {
                panic!("the cost has a movement facet");
            };
            *to = Some(Zone::Library { owner: PlayerId(0) });
            assert!(
                invalid
                    .validate_state()
                    .unwrap_err()
                    .to_string()
                    .contains("invalid chosen sacrifice destination")
            );

            let Frame::Mana { cast } = &game.state.rules.frame else {
                panic!("open spell payment");
            };
            let receipt = &cast.mana_activations[0];
            let mut changed = game.fork();
            changed
                .state
                .rules
                .objects
                .get_mut(&member.card)
                .unwrap()
                .zone = Zone::Hand { owner: PlayerId(0) };
            let checkpoint = changed.state_digest().unwrap();
            let result = changed.commit(
                ProposedEvent::ReverseManaActivation {
                    receipt: Box::new(receipt.clone()),
                },
                BatchCause::ManaActivation {
                    decision_id: game.state.rules.revision,
                    player: PlayerId(0),
                    source: receipt.source.object,
                },
            );
            assert!(
                result
                    .unwrap_err()
                    .contains("sacrificed mana member changed")
            );
            assert_eq!(changed.state_digest().unwrap(), checkpoint);
        }

        abandon_spell(&mut game);
        assert_eq!(game.current(member).unwrap(), &before);
        assert_eq!(
            game.stored_handle_for(PlayerId(0), member).unwrap(),
            original_alias
        );
        assert_eq!(game.state.rules.history, history);
        assert_restorable(&game);
    }
}

/// CR 610.3c: a sacrifice that releases linked exile has no exact inverse.
#[test]
fn sacrificing_a_linked_exile_source_keeps_the_return_and_the_payment() {
    const PRIEST: &str = frozen!("9f560b83-32d4-4bb4-a956-8f5db18599db");
    const HOLE: &str = frozen!("5e57a8cd-f4f0-40b2-84a0-e002751c0d40");
    for (altar, altar_name, exile, exile_name, mana) in [
        (
            ASHNODS_ALTAR,
            "Ashnod's Altar",
            PRIEST,
            "Banisher Priest",
            &[4, 5, 6][..],
        ),
        (
            IRONWORKS,
            "Krark-Clan Ironworks",
            HOLE,
            "Portable Hole",
            &[4][..],
        ),
        (
            TOWER,
            "Phyrexian Tower",
            PRIEST,
            "Banisher Priest",
            &[4, 5, 6][..],
        ),
    ] {
        let mut game = Game::new(
            cohort_board(&[altar, exile, DRAGON])
                .permanent_or_hand(altar_name, 0, 0, false)
                .permanent_or_hand(exile_name, 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Rapacious Dragon", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
        );
        let bears = Driver::object(&game, 2);
        Driver::cast(&mut game, CardId(1));
        Driver::pay(&mut game, mana);
        for _ in 0..12 {
            let request = Driver::request(&mut game, u64::MAX);
            match request.reason {
                Reason::Targets { .. } => Driver::pick_object(&mut game, bears),
                Reason::Priority if game.state.rules.stack.is_empty() => break,
                Reason::Priority => Driver::pass(&mut game),
                reason => panic!("unexpected linked exile decision: {reason:?}"),
            }
        }
        let source = Driver::object(&game, 1);
        let held = Driver::object(&game, 2);
        assert_eq!(game.current(held).unwrap().zone, Zone::Exile);
        assert_eq!(game.state.rules.linked_exile.len(), 1);

        Driver::cast(&mut game, CardId(3));
        begin(&mut game, true);
        if altar == TOWER {
            choose_mana_ability(&mut game, 1);
        }
        let request = Driver::request(&mut game, u64::MAX);
        let answer = request
            .pick_one(&Candidate::Object { object: source })
            .unwrap();
        game.respond(request.player, request.id, answer).unwrap();
        let mut pending = false;
        for _ in 0..12 {
            let result = game.advance(Budget::new(1));
            if !game.state.rules.linked_returns.is_empty()
                || matches!(game.state.rules.frame, Frame::LinkedReturn { .. })
            {
                assert_restorable(&game);
                pending = true;
            }
            if let Advance::AwaitingDecision(request) = &result {
                if request.reason == Reason::OrderCosts {
                    let answer = request.pick_one(&request.candidates[0]).unwrap();
                    game.respond(request.player, request.id, answer).unwrap();
                    continue;
                }
                break;
            }
            assert!(matches!(result, Advance::Suspended { .. }), "{result:?}");
        }
        assert!(pending, "the return was saved while pending");
        let returned = Driver::object(&game, 2);
        assert_eq!(returned.incarnation, held.incarnation + 1);
        assert_eq!(game.current(returned).unwrap().controller, PlayerId(1));
        assert_eq!(game.current(returned).unwrap().zone, Zone::Battlefield);
        assert_restorable(&game);
        let Frame::Mana { cast } = &game.state.rules.frame else {
            panic!("open spell payment");
        };
        assert!(cast.mana_activations[0].kept);

        let mut forged: serde_json::Value =
            serde_json::from_str(&game.snapshot().unwrap()).unwrap();
        forged["state"]["frame"]["cast"]["mana_activations"][0]["chosen_sacrifice"]["released_links"]
            [0]["exiled"]["incarnation"] = 99.into();
        forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
        assert!(Game::restore(game.prepared.as_ref().clone(), &forged.to_string()).is_err());

        abandon_spell(&mut game);
        assert!(game.current(source).is_err());
        assert_eq!(Driver::object(&game, 2), returned);
        let color = if altar == TOWER { Color::B } else { Color::C };
        assert_eq!(game.mana(PlayerId(0), color), Some(2.into()));
        assert!(game.state.rules.linked_exile.is_empty());
        assert!(game.state.rules.linked_returns.is_empty());
        assert_restorable(&game);
    }
}

#[test]
fn chosen_sacrifice_mana_funds_a_cost_in_its_mana_window_or_before_it() {
    const BROODLINGS: &str = frozen!("7d5e4033-bd58-4854-b9d3-a440240995ee");
    for (altar_available, float_first) in [(true, true), (true, false), (false, false)] {
        let mut game = Game::new(
            cohort_board(&[ASHNODS_ALTAR, BROODLINGS])
                .permanent_or_hand("Ashnod's Altar", 0, 0, !altar_available)
                .permanent_or_hand("Phyrexian Broodlings", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
        );
        let broodlings = Driver::object(&game, 1);
        let [first, second] = [2, 3].map(|index| Driver::object(&game, index));
        if float_first {
            begin(&mut game, false);
            Driver::pick_object(&mut game, first);
        }
        activate_printed(&mut game, 1, 0);
        Driver::request(&mut game, u64::MAX);
        if !float_first {
            crate::payment_advice::assert_no_advice(&game, PlayerId(0));
        }
        if !altar_available {
            let before = game.state.rules.history.clone();
            abandon_spell(&mut game);
            assert_eq!(game.state.rules.history, before);
            assert_eq!(
                game.current(broodlings).unwrap().plus_one_counters,
                0.into()
            );
            assert!(game.current(first).is_ok() && game.current(second).is_ok());
            assert_restorable(&game);
            continue;
        }
        if !float_first {
            begin(&mut game, true);
            Driver::pick_object(&mut game, first);
        }
        Driver::pay(&mut game, &[]);
        Driver::pick_object(&mut game, second);
        resolve_cohort_spell(&mut game);
        assert_eq!(
            game.current(broodlings).unwrap().plus_one_counters,
            1.into()
        );
        assert!(game.current(first).is_err() && game.current(second).is_err());
    }
}

#[test]
fn ironworks_can_sacrifice_and_restore_itself() {
    let mut game = Game::new(
        cohort_board(&[IRONWORKS, DRAGON])
            .permanent_or_hand("Krark-Clan Ironworks", 0, 0, false)
            .permanent_or_hand("Rapacious Dragon", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
    );
    let source = Driver::object(&game, 0);
    let before = game.current(source).unwrap().clone();
    Driver::cast(&mut game, CardId(1));
    begin(&mut game, true);
    assert_eq!(
        Driver::request(&mut game, u64::MAX).candidates,
        [Candidate::Object { object: source }],
    );
    Driver::pick_object(&mut game, source);
    Driver::request(&mut game, u64::MAX);
    assert!(game.current(source).is_err());
    assert_eq!(game.mana(PlayerId(0), Color::C), Some(2.into()));
    assert_restorable(&game);
    abandon_spell(&mut game);
    assert_eq!(game.current(source).unwrap(), &before);
    assert_restorable(&game);
}

#[test]
fn phyrexian_altar_restores_before_its_paid_color_choice() {
    const ALTAR: &str = frozen!("8d02b297-97c4-4379-9862-0a462400f66f");
    let mut game = Game::new(
        cohort_board(&[ALTAR, DRAGON])
            .permanent_or_hand("Phyrexian Altar", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Rapacious Dragon", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
    );
    let bears = Driver::object(&game, 1);
    let before = game.current(bears).unwrap().clone();
    Driver::cast(&mut game, CardId(2));
    begin(&mut game, true);
    Driver::pick_object(&mut game, bears);
    choose_color(&mut game, Color::G);
    assert_eq!(game.mana(PlayerId(0), Color::G), Some(1.into()));
    assert!(game.current(bears).is_err());
    abandon_spell(&mut game);
    assert_eq!(game.current(bears).unwrap(), &before);
    assert_restorable(&game);
}

#[test]
fn stoker_taps_and_pays_with_a_noncreature_artifact() {
    const STOKER: &str = frozen!("756b4bc9-6f3f-4eae-b6b0-63c94ed8482f");
    let mut game = Game::new(
        cohort_board(&[STOKER, DRAGON])
            .permanent_or_hand("Krark-Clan Stoker", 0, 0, false)
            .permanent_or_hand("Rapacious Dragon", 0, 0, true)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    let [source, member] = [0, 2].map(|card| Driver::object(&game, card));
    Driver::cast(&mut game, CardId(1));
    begin(&mut game, true);
    let request = Driver::request(&mut game, u64::MAX);
    assert_eq!(request.reason, Reason::SacrificeCost);
    assert_eq!(request.candidates, [Candidate::Object { object: member }]);
    assert_restorable(&game);
    Driver::pick_object(&mut game, member);
    Driver::request(&mut game, u64::MAX);
    assert!(game.current(source).unwrap().tapped);
    assert!(game.current(member).is_err());
    assert_eq!(game.mana(PlayerId(0), Color::R), Some(2.into()));
    assert_restorable(&game);
    abandon_spell(&mut game);
    assert!(!game.current(source).unwrap().tapped);
    assert_eq!(game.current(member).unwrap().zone, Zone::Battlefield);
    assert_restorable(&game);
}
