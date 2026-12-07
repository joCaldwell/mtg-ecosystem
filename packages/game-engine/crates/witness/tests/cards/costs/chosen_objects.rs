//! Chosen costs from current-cut. CR 302.6, 400.2, 601.2c/g-h, 602.2b,
//! 701.9, 701.13 and 701.26.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const HOUNDS: &str = record!("0184d74b-e9aa-4b5a-8db0-b15cecbc17fb");
const HAUNTED_DEAD: &str = record!("03259490-a789-4f96-8c5b-b410425bdd02");
const METEOR_STORM: &str = record!("03f96c23-de0b-4b85-81f8-febc850aa621");
const CLOCK: &str = record!("5d0f4665-aa10-4251-b590-129b59274fb3");
const GOBLIN: &str = record!("2055eb91-ee36-4752-a6dc-581eaef335c8");
const BRAMBLESNAP: &str = record!("312ce96b-6abe-4f72-a205-9b27c885a5fe");
const MINES: &str = record!("583cdebe-0195-45be-bd2e-5765f07cb902");
const EVANGEL: &str = record!("4a2fea39-99d6-4766-9f2c-0a63925349cb");
const INFESTATION: &str = record!("bdce1af0-3643-4e77-88f9-320206a191d4");
const LEAFKIN: &str = record!("55eb9310-f24b-410b-850b-a7d0d5117946");

fn reason(action: ChosenCostAction) -> Reason<Rules> {
    Reason::ChosenObjectCost {
        action: action.into(),
    }
}

#[test]
fn typed_discard_is_private_until_paid_and_rejected_without_a_match() {
    for with_creature in [false, true] {
        let b = board(&[(HOUNDS, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Vampire Hounds", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, true);
        let prepared = if with_creature {
            b.permanent_or_hand("Colossal Dreadmaw", 0, 0, true)
                .empty_libraries()
                .prepare()
        } else {
            b.empty_libraries().prepare()
        };
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let hounds = Driver::object(&g, 0);
        if !with_creature {
            assert!(!actions(&mut g).contains(&activate(hounds, 0)));
            continue;
        }

        let discard = Driver::object(&g, 3);
        let identity = g.state.rules.cards[&discard.card].oracle_id.clone();
        let shown = |g: &Game| {
            observation(g, 1)
                .view
                .objects
                .iter()
                .any(|o| o.oracle_id == identity)
        };
        Driver::action(&mut g, activate(hounds, 0));
        let d = expect(&mut g, 0, reason(ChosenCostAction::Discard));
        assert_eq!(offered_objects(&d), [discard]);
        assert_eq!(observation(&g, 1).decision, None);
        assert!(!shown(&g));
        let answer = d.pick_one(&Candidate::Object { object: discard }).unwrap();
        assert!(g.respond(PlayerId(1), d.id, answer.clone()).is_err());
        g.respond(d.player, d.id, answer).unwrap();
        assert!(!shown(&g));
        expect(&mut g, 0, Reason::Priority);
        assert_eq!(zone(&g, 3), Some(Zone::Graveyard { owner: PlayerId(0) }));
        assert_eq!(zone(&g, 1), Some(Zone::Hand { owner: PlayerId(0) }));
        assert!(shown(&g));
        assert_recoverable((&g).into());
        settle(&mut g);
        assert_eq!(
            observation(&g, 0)
                .view
                .objects
                .iter()
                .find(|o| o.oracle_id == g.state.rules.cards[&hounds.card].oracle_id)
                .unwrap()
                .characteristics
                .as_ref()
                .unwrap()
                .power,
            Some(4.into())
        );
    }
}

#[test]
fn discard_two_keeps_the_prefix_private_and_pays_only_on_completion() {
    for hand in [1, 3] {
        let mut b = board(&[(INFESTATION, Some(Tiers::EXECUTES))]).permanent_or_hand(
            "Zombie Infestation",
            0,
            0,
            false,
        );
        for _ in 0..hand {
            b = b.permanent_or_hand("Forest", 0, 0, true);
        }
        let mut g = Game::with_trace(b.empty_libraries().prepare(), TraceMode::Detailed);
        let ability = activate(Driver::object(&g, 0), 0);
        if hand < 2 {
            assert!(!actions(&mut g).contains(&ability));
            continue;
        }
        Driver::action(&mut g, ability);
        let [first, second, third] = [1, 2, 3].map(|n| Driver::object(&g, n));
        let pick_discard = reason(ChosenCostAction::Discard);
        let d = expect(&mut g, 0, pick_discard.clone());
        assert_eq!(offered_objects(&d), [first, second]);
        Driver::pick_object(&mut g, second);
        let d = expect(&mut g, 0, pick_discard);
        assert_eq!(offered_objects(&d), [third]);
        assert_eq!(hand_size(&g, 0), 3);
        assert!(observation(&g, 1).decision.is_none());
        let mut forged = g.fork();
        let Frame::ChosenObjectCost { selected, .. } = &mut forged.state.rules.frame else {
            panic!("missing partial chosen-cost frame");
        };
        *selected = vec![third];
        assert!(
            forged
                .validate_state()
                .unwrap_err()
                .contains("chosen-object cost progress")
        );
        assert_recoverable((&g).into());
        Driver::pick_object(&mut g, third);
        expect(&mut g, 0, Reason::Priority);
        assert_eq!(hand_size(&g, 0), 1);
        assert_eq!(zone(&g, 2), Some(Zone::Graveyard { owner: PlayerId(0) }));
        assert_eq!(zone(&g, 3), Some(Zone::Graveyard { owner: PlayerId(0) }));

        let mut forged = g.fork();
        let mut entry = serde_json::to_value(&forged.state.rules.stack[0]).unwrap();
        entry["chosen_payment"].as_array_mut().unwrap().swap(0, 1);
        forged.state.rules.stack[0] = serde_json::from_value(entry).unwrap();
        assert!(
            forged
                .validate_state()
                .unwrap_err()
                .contains("count or order")
        );
        settle(&mut g);
        assert_eq!(g.state.rules.tokens.len(), 1);
    }
}

#[test]
fn paid_discard_two_publishes_the_same_cards_and_handles() {
    let [mut left, mut right] = [
        (["Forest", "Grizzly Bears", "Island"], [1, 2]),
        (["Grizzly Bears", "Island", "Forest"], [1, 3]),
    ]
    .map(|(hand, picks)| {
        let mut fixture = board(&[(INFESTATION, Some(Tiers::EXECUTES))]).permanent_or_hand(
            "Zombie Infestation",
            0,
            0,
            false,
        );
        for name in hand {
            fixture = fixture.permanent_or_hand(name, 0, 0, true);
        }
        let mut game = Game::new(fixture.empty_libraries().prepare());
        let source = Driver::object(&game, 0);
        Driver::action(&mut game, activate(source, 0));
        (game, picks)
    });
    for step in 0..2 {
        for (game, picks) in [&mut left, &mut right] {
            let decision = expect(game, 0, reason(ChosenCostAction::Discard));
            let chosen = Driver::object(game, picks[step]);
            assert!(offered_objects(&decision).contains(&chosen));
        }
        assert_eq!(observation(&left.0, 1), observation(&right.0, 1));
        for (game, picks) in [&mut left, &mut right] {
            Driver::pick_object(game, Driver::object(game, picks[step]));
        }
    }
    for (game, _) in [&mut left, &mut right] {
        expect(game, 0, Reason::Priority);
        assert_recoverable((&*game).into());
        settle(game);
        assert_eq!(hand_size(game, 0), 1);
    }
    assert_eq!(observation(&left.0, 1), observation(&right.0, 1));
}

#[test]
fn tap_two_targets_first_and_another_activation_can_untap_a_paid_object() {
    let prepared = board(&[(CLOCK, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Clock of Omens", 0, 0, false)
        .permanent_or_hand("Wooden Sphere", 0, 0, false)
        .permanent_or_hand("Pristine Talisman", 0, 0, false)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .permanent_or_hand("Wooden Sphere", 1, 1, false)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let [clock, sphere, talisman, ring, opponent] = [0, 1, 2, 3, 4].map(|n| Driver::object(&g, n));
    Driver::action(&mut g, activate(clock, 0));
    assert!(matches!(
        Driver::request(&mut g, u64::MAX).reason,
        Reason::Targets { .. }
    ));
    Driver::pick_object(&mut g, opponent);
    let tap = reason(ChosenCostAction::Tap);
    let d = expect(&mut g, 0, tap.clone());
    assert_eq!(offered_objects(&d), [clock, sphere, talisman]);
    Driver::pick_object(&mut g, sphere);
    let d = expect(&mut g, 0, tap.clone());
    assert_eq!(offered_objects(&d), [talisman, ring]);
    assert!(!g.current(sphere).unwrap().tapped);
    Driver::pick_object(&mut g, talisman);
    expect(&mut g, 0, Reason::Priority);
    assert!(g.current(sphere).unwrap().tapped && g.current(talisman).unwrap().tapped);

    let mut forged = g.fork();
    forged
        .state
        .rules
        .objects
        .get_mut(&sphere.card)
        .unwrap()
        .tapped = false;
    assert!(
        forged
            .validate_state()
            .unwrap_err()
            .contains("chosen-object cost outcome")
    );

    Driver::action(&mut g, activate(clock, 0));
    Driver::pick_object(&mut g, sphere);
    assert_eq!(offered_objects(&expect(&mut g, 0, tap.clone())), [clock]);
    Driver::pick_object(&mut g, clock);
    assert_eq!(offered_objects(&expect(&mut g, 0, tap)), [ring]);
    Driver::pick_object(&mut g, ring);
    assert!(!actions(&mut g).contains(&activate(clock, 0)));
    for _ in g.live_players() {
        Driver::pass(&mut g);
    }
    Driver::request(&mut g, u64::MAX);
    assert_eq!(g.state.rules.stack.len(), 1);
    assert!(!g.current(sphere).unwrap().tapped);
    checked(&g);
    settle(&mut g);
}

#[test]
fn written_tap_can_pay_with_the_summoning_sick_source_without_a_symbol() {
    let prepared = board(&[(BRAMBLESNAP, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Bramblesnap", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    settle(&mut g);
    let source = Driver::object(&g, 0);
    assert!(!g.current(source).unwrap().attack_ready);
    Driver::action(&mut g, activate(source, 0));
    let d = expect(&mut g, 0, reason(ChosenCostAction::Tap));
    assert_eq!(offered_objects(&d), [source]);
    Driver::pick_object(&mut g, source);
    expect(&mut g, 0, Reason::Priority);
    assert!(g.current(source).unwrap().tapped);
    settle(&mut g);
}

#[test]
fn evangel_offer_reserves_a_creature_after_funding_mana() {
    for second_creature in [false, true] {
        let board = board(&[(EVANGEL, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Selesnya Evangel", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false);
        let board = if second_creature {
            board.permanent_or_hand("Llanowar Elves", 0, 0, false)
        } else {
            board
        };
        let mut game = Game::with_trace(board.empty_libraries().prepare(), TraceMode::Detailed);
        assert!(game.state.rules.players[0].mana.is_empty());
        let source = Driver::object(&game, 0);
        let elves = Driver::object(&game, 1);
        let activation = activate(source, 0);
        assert_eq!(actions(&mut game).contains(&activation), second_creature);
        if second_creature {
            let other_elves = Driver::object(&game, 2);
            Driver::action(&mut game, activation);
            Driver::pay(&mut game, &[1]);
            let request = expect(&mut game, 0, reason(ChosenCostAction::Tap));
            assert_eq!(offered_objects(&request), [other_elves]);
            Driver::pick_object(&mut game, other_elves);
            expect(&mut game, 0, Reason::Priority);
            assert!(
                [source, elves, other_elves]
                    .into_iter()
                    .all(|id| game.current(id).unwrap().tapped)
            );
            settle(&mut game);
            assert_eq!(game.state.rules.tokens.len(), 1);
        }
    }
}

#[test]
fn source_symbol_and_chosen_tap_need_different_objects_and_recheck_after_mana() {
    for mana_uses_creature in [false, true] {
        let prepared = board(&[(EVANGEL, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Selesnya Evangel", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let [source, forest, elves] = [0, 1, 2].map(|n| Driver::object(&g, n));
        Driver::action(&mut g, activate(source, 0));
        Driver::pay(&mut g, &[if mana_uses_creature { 2 } else { 1 }]);
        if mana_uses_creature {
            expect(&mut g, 0, Reason::Priority);
            assert!(g.state.rules.stack.is_empty());
            assert!(!g.current(elves).unwrap().tapped);
            assert!(!g.current(source).unwrap().tapped);
            assert!(g.state.rules.players[0].mana.is_empty());
            assert_recoverable((&g).into());
        } else {
            let d = expect(&mut g, 0, reason(ChosenCostAction::Tap));
            assert_eq!(offered_objects(&d), [elves]);
            assert!(!g.current(source).unwrap().tapped);
            assert!(g.current(forest).unwrap().tapped);
            Driver::pick_object(&mut g, elves);
            expect(&mut g, 0, Reason::Priority);
            assert!(g.current(elves).unwrap().tapped && g.current(source).unwrap().tapped);
            settle(&mut g);
            assert_eq!(g.state.rules.tokens.len(), 1);
        }
    }
}

#[test]
fn source_tap_and_discard_pay_together() {
    let prepared = board(&[(GOBLIN, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Rummaging Goblin", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, true)
        .libraries("Island", 2)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let [source, discard] = [0, 1].map(|n| Driver::object(&g, n));
    Driver::action(&mut g, activate(source, 0));
    expect(&mut g, 0, reason(ChosenCostAction::Discard));
    assert!(!g.current(source).unwrap().tapped);
    Driver::pick_object(&mut g, discard);
    expect(&mut g, 0, Reason::Priority);
    assert!(g.current(source).unwrap().tapped);
    assert_eq!(hand_size(&g, 0), 0);
    settle(&mut g);
    assert_eq!(hand_size(&g, 0), 1);
}

#[test]
fn source_tap_and_chosen_sacrifice_can_pay_with_the_same_ready_creature() {
    const ASSASSIN: &str = record!("35826db0-b6ff-47b5-be16-c5b878d9e842");
    for (cast_source, sacrifice_source) in [(true, false), (false, false), (false, true)] {
        let prepared = board(&[(ASSASSIN, None)])
            .permanent_or_hand("Stronghold Assassin", 0, 0, cast_source)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .empty_libraries()
            .prepare();
        let mut game = Game::new(prepared);
        if cast_source {
            Driver::cast(&mut game, CardId(0));
            Driver::pay(&mut game, &[3, 4, 5]);
            settle(&mut game);
        }
        let [source, other, target] = [0, 1, 2].map(|n| Driver::object(&game, n));
        let action = activate(source, 0);
        if cast_source {
            assert!(!game.current(source).unwrap().attack_ready);
            assert!(!actions(&mut game).contains(&action));
            assert_recoverable((&game).into());
            continue;
        }

        Driver::action(&mut game, action.clone());
        Driver::pick_object(&mut game, target);
        let choice = expect(&mut game, 0, Reason::SacrificeCost);
        assert_eq!(offered_objects(&choice), [source, other]);
        assert_recoverable((&game).into());
        Driver::pick_object(&mut game, if sacrifice_source { source } else { other });
        expect(&mut game, 0, Reason::Priority);
        if sacrifice_source {
            assert_eq!(zone(&game, 0), Some(Zone::Graveyard { owner: PlayerId(0) }));
        } else {
            assert!(game.current(source).unwrap().tapped);
            assert!(!actions(&mut game).contains(&action));
        }
        assert_recoverable((&game).into());
    }
}

#[test]
fn solitary_cell_offers_only_a_legendary_card_to_discard() {
    const CELL: &str = record!("66a22b35-3dc0-4a74-8474-e73293403de6");
    let prepared = board(&[(CELL, None)])
        .permanent_or_hand("Solitary Cell", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, true)
        .libraries("Forest", 1)
        .prepare();
    let mut game = Game::new(prepared);
    let [source, not_legendary, card] = [0, 2, 3].map(|n| Driver::object(&game, n));
    Driver::action(&mut game, activate(source, 0));
    Driver::pay(&mut game, &[1]);
    let choice = expect(&mut game, 0, reason(ChosenCostAction::Discard));
    assert_eq!(offered_objects(&choice), [card]);
    assert_eq!(observation(&game, 1).decision, None);
    assert!(
        choice
            .index(&Candidate::Object {
                object: not_legendary
            })
            .is_none()
    );
    assert_recoverable((&game).into());
    Driver::pick_object(&mut game, card);
    expect(&mut game, 0, Reason::Priority);
    assert_eq!(zone(&game, 3), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(zone(&game, 2), Some(Zone::Hand { owner: PlayerId(0) }));

    let mut snapshot: Snapshot = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let stack = &mut snapshot.state.rules.stack[0];
    let mut entry = serde_json::to_value(&*stack).unwrap();
    let legendary = &mut entry["chosen_payment"][1]["before"]["characteristics"]["legendary"];
    assert_eq!(*legendary, true);
    *legendary = false.into();
    *stack = serde_json::from_value(entry).unwrap();
    snapshot.state_sha256 = mtg_contracts::digest(&snapshot.state).unwrap();
    let raw = mtg_contracts::canonical(&snapshot).unwrap();
    assert!(matches!(
        Game::restore(game.prepared.as_ref().clone(), &raw),
        Err(error) if error.contains("chosen-object filter")
    ));
    settle(&mut game);
    assert_eq!(hand_size(&game, 0), 2);
}

#[test]
fn conditional_mana_funds_the_mana_portion_of_a_chosen_object_cost() {
    for (bear_controller, payable) in [(0, true), (1, false)] {
        let yard = Zone::Graveyard { owner: PlayerId(0) };
        let prepared = board(&[(MINES, Some(Tiers::EXECUTES)), (LEAFKIN, None)])
            .permanent_or_hand("Mines of Moria", 0, 0, false)
            .permanent_or_hand("Leafkin Druid", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, bear_controller, false)
            .card("Island", 0, 0, yard)
            .card("Forest", 0, 0, yard)
            .card("Plains", 0, 0, yard)
            .empty_libraries()
            .prepare();
        let mut game = Game::new(prepared);
        let mine = Driver::object(&game, 0);
        let activation = activate(mine, 0);
        assert_eq!(actions(&mut game).contains(&activation), payable);
        if payable {
            Driver::action(&mut game, activation);
            Driver::pay(&mut game, &[1, 2, 3]);
            expect(&mut game, 0, reason(ChosenCostAction::ExileFromGraveyard));
        }
        assert_recoverable((&game).into());
    }
}

#[test]
fn graveyard_exile_follows_mana_and_moves_only_own_cards() {
    let yard = |owner| Zone::Graveyard {
        owner: PlayerId(owner),
    };
    let mut b =
        board(&[(MINES, Some(Tiers::EXECUTES))]).permanent_or_hand("Mines of Moria", 0, 0, false);
    for _ in 0..4 {
        b = b.permanent_or_hand("Mountain", 0, 0, false);
    }
    let prepared = b
        .card("Island", 0, 0, yard(0))
        .card("Forest", 0, 0, yard(0))
        .card("Plains", 0, 0, yard(0))
        .card("Swamp", 1, 1, yard(1))
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let [source, first, second, third] = [0, 5, 6, 7].map(|n| Driver::object(&g, n));
    Driver::action(&mut g, activate(source, 0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    let exile = reason(ChosenCostAction::ExileFromGraveyard);
    for object in [first, second, third] {
        let d = expect(&mut g, 0, exile.clone());
        assert_eq!(offered_objects(&d), [object]);
        assert_eq!(zone(&g, 5), Some(yard(0)));
        if object == third {
            let mut forged = g.fork();
            let Frame::ChosenObjectCost { selected, .. } = &mut forged.state.rules.frame else {
                panic!("missing exile selection");
            };
            selected.swap(0, 1);
            assert!(
                forged
                    .validate_state()
                    .unwrap_err()
                    .contains("chosen-object cost progress")
            );
        }
        Driver::pick_object(&mut g, object);
    }
    expect(&mut g, 0, Reason::Priority);
    assert!(g.current(source).unwrap().tapped);
    for card in [5, 6, 7] {
        assert_eq!(zone(&g, card), Some(Zone::Exile));
    }
    assert_eq!(zone(&g, 8), Some(yard(1)));
    assert!(g.state.rules.tokens.is_empty());

    let mut forged = g.fork();
    let moved = Driver::object(&g, 5);
    forged
        .state
        .rules
        .objects
        .get_mut(&moved.card)
        .unwrap()
        .zone = yard(0);
    forged.state.rules.graveyards[0].push(moved);
    assert!(
        forged
            .validate_state()
            .unwrap_err()
            .contains("chosen-object cost outcome")
    );
    settle(&mut g);
    assert_eq!(g.state.rules.tokens.len(), 2);
}

#[test]
fn rejects_random_discard_and_unaudited_graveyard_source_actions() {
    for raw in [
        METEOR_STORM,
        HAUNTED_DEAD,
        record!("76c036df-44f5-4021-b7fc-656147351341"),
    ] {
        let result = mtg_witness::compile_pinned(raw);
        assert!(
            matches!(result, mtg_compiler::CompileResult::Unsupported { .. }),
            "{result:?}"
        );
    }
}

#[test]
fn pooled_artifact_mana_funds_a_chosen_discard_cost() {
    let prepared = board(&[
        (
            record!("06600efe-1718-4cc1-b1c0-59c82e2efd73"),
            Some(Tiers::EXECUTES),
        ),
        (
            record!("4baa7847-dfcc-4aa3-aa64-2deeaa3f013b"),
            Some(Tiers::EXECUTES),
        ),
    ])
    .permanent_or_hand("Soldevi Machinist", 0, 0, false)
    .permanent_or_hand("Murmuring Volume", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, true)
    .empty_libraries()
    .prepare();
    let mut game = Game::new(prepared);
    let source = Driver::object(&game, 0);
    let artifact = Driver::object(&game, 1);
    Driver::action(&mut game, Action::ActivateMana { object: source });
    Driver::action(&mut game, activate(artifact, 0));
    let decision = Driver::request(&mut game, u64::MAX);
    game.respond(
        decision.player,
        decision.id,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    )
    .unwrap();
    let decision = Driver::request(&mut game, u64::MAX);
    let Shape::Pay {
        cost,
        pool,
        step: PayStep::Spend,
    } = &decision.shape
    else {
        panic!("expected Murmuring Volume's spend decision");
    };
    let pay = pool.spend(cost).unwrap();
    assert!(
        matches!(&pay, PayAnswer::SpendRestricted { restricted, .. } if restricted.len() == 1 && restricted[0].amount == 2.into())
    );
    game.respond(decision.player, decision.id, Answer::Pay { pay })
        .unwrap();
    let choice = expect(&mut game, 0, reason(ChosenCostAction::Discard));
    let discard = Driver::object(&game, 2);
    assert_eq!(offered_objects(&choice), [discard]);
    Driver::pick_object(&mut game, discard);
    expect(&mut game, 0, Reason::Priority);
    assert!(game.state.rules.players[0].restricted_mana.is_empty());
    assert_eq!(zone(&game, 2), Some(Zone::Graveyard { owner: PlayerId(0) }));
    checked(&game);
}
