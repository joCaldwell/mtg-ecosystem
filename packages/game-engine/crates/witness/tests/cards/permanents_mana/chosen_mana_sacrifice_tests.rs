//! Chosen sacrifice uses the written-cost selection and the committed move proof.
use super::*;
use mtg_core::HistoryFact;

const ASHNODS_ALTAR: &str = frozen!("4d18bcba-a346-445e-a182-6cc30b7e066d");
const IRONWORKS: &str = frozen!("68e1f7e0-a9b3-437f-8086-0c0cb85f2880");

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
    phased.phase_out_permanents(&[stolen]).unwrap();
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
