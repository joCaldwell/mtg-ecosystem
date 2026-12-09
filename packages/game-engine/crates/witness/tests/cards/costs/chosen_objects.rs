//! Chosen costs from current-cut. CR 302.6, 400.2, 601.2c/g-h, 602.2b,
//! 701.9, 701.13 and 701.26.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const HOUNDS: &str = record!("0184d74b-e9aa-4b5a-8db0-b15cecbc17fb");
const CLOCK: &str = record!("5d0f4665-aa10-4251-b590-129b59274fb3");
const MINES: &str = record!("583cdebe-0195-45be-bd2e-5765f07cb902");
const EVANGEL: &str = record!("4a2fea39-99d6-4766-9f2c-0a63925349cb");
const INFESTATION: &str = record!("bdce1af0-3643-4e77-88f9-320206a191d4");

fn reason(action: ChosenCostAction) -> Reason<Rules> {
    Reason::ChosenObjectCost {
        action: action.into(),
    }
}

#[test]
fn typed_discard_is_private_until_paid_and_rejected_without_a_match() {
    for with_creature in [false, true] {
        let b = board(&[(HOUNDS, Some(Tiers::EXECUTES))])
            .battlefield(0, "Vampire Hounds")
            .hand(0, "Island")
            .hand(1, "Grizzly Bears");
        let prepared = if with_creature {
            b.hand(0, "Colossal Dreadmaw").empty_libraries().prepare()
        } else {
            b.empty_libraries().prepare()
        };
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let hounds = g.obj(0);
        if !with_creature {
            assert!(!g.priority_actions().contains(&activate(hounds, 0)));
            continue;
        }

        let discard = g.obj(3);
        let identity = g.state.rules.cards[&discard.card].oracle_id.clone();
        let shown = |g: &Game| {
            g.observe_seat(1)
                .view
                .objects
                .iter()
                .any(|o| o.oracle_id == identity)
        };
        Driver::action(&mut g, activate(hounds, 0));
        let d = g.expect_decision(0, reason(ChosenCostAction::Discard));
        assert_eq!(offered_objects(&d), [discard]);
        assert_eq!(g.observe_seat(1).decision, None);
        assert!(!shown(&g));
        let answer = d.pick_one(&Candidate::Object { object: discard }).unwrap();
        assert!(g.respond(PlayerId(1), d.id, answer.clone()).is_err());
        g.reply(&d, answer);
        assert!(!shown(&g));
        g.expect_decision(0, Reason::Priority);
        assert_eq!(g.card_zone(3), Some(Zone::Graveyard { owner: PlayerId(0) }));
        assert_eq!(g.card_zone(1), Some(Zone::Hand { owner: PlayerId(0) }));
        assert!(shown(&g));
        assert_recoverable((&g).into());
        g.settle_and_recover();
        assert_eq!(
            g.observe_seat(0)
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
        let mut b =
            board(&[(INFESTATION, Some(Tiers::EXECUTES))]).battlefield(0, "Zombie Infestation");
        for _ in 0..hand {
            b = b.hand(0, "Forest");
        }
        let mut g = b.empty_libraries().game(TraceMode::Detailed);
        let ability = activate(g.obj(0), 0);
        if hand < 2 {
            assert!(!g.priority_actions().contains(&ability));
            continue;
        }
        Driver::action(&mut g, ability);
        let [first, second, third] = [1, 2, 3].map(|n| g.obj(n));
        let pick_discard = reason(ChosenCostAction::Discard);
        let d = g.expect_decision(0, pick_discard.clone());
        assert_eq!(offered_objects(&d), [first, second]);
        Driver::pick_object(&mut g, second);
        let d = g.expect_decision(0, pick_discard);
        assert_eq!(offered_objects(&d), [third]);
        assert_eq!(g.hand_cards(0).len(), 3);
        assert!(g.observe_seat(1).decision.is_none());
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
        g.expect_decision(0, Reason::Priority);
        assert_eq!(g.hand_cards(0).len(), 1);
        assert_eq!(g.card_zone(2), Some(Zone::Graveyard { owner: PlayerId(0) }));
        assert_eq!(g.card_zone(3), Some(Zone::Graveyard { owner: PlayerId(0) }));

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
        g.settle_and_recover();
        assert_eq!(g.state.rules.tokens.len(), 1);
    }
}

#[test]
fn tap_two_targets_first_and_another_activation_can_untap_a_paid_object() {
    let prepared = board(&[(CLOCK, Some(Tiers::EXECUTES))])
        .battlefield(0, "Clock of Omens")
        .battlefield(0, "Wooden Sphere")
        .battlefield(0, "Pristine Talisman")
        .battlefield(0, "Sol Ring")
        .battlefield(1, "Wooden Sphere")
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let [clock, sphere, talisman, ring, opponent] = [0, 1, 2, 3, 4].map(|n| g.obj(n));
    Driver::action(&mut g, activate(clock, 0));
    assert!(matches!(g.req().reason, Reason::Targets { .. }));
    Driver::pick_object(&mut g, opponent);
    let tap = reason(ChosenCostAction::Tap);
    let d = g.expect_decision(0, tap.clone());
    assert_eq!(offered_objects(&d), [clock, sphere, talisman]);
    Driver::pick_object(&mut g, sphere);
    let d = g.expect_decision(0, tap.clone());
    assert_eq!(offered_objects(&d), [talisman, ring]);
    assert!(!g.current(sphere).unwrap().tapped);
    Driver::pick_object(&mut g, talisman);
    g.expect_decision(0, Reason::Priority);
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
    assert_eq!(offered_objects(&g.expect_decision(0, tap.clone())), [clock]);
    Driver::pick_object(&mut g, clock);
    assert_eq!(offered_objects(&g.expect_decision(0, tap)), [ring]);
    Driver::pick_object(&mut g, ring);
    assert!(!g.priority_actions().contains(&activate(clock, 0)));
    for _ in g.live_players() {
        Driver::pass(&mut g);
    }
    g.req();
    assert_eq!(g.state.rules.stack.len(), 1);
    assert!(!g.current(sphere).unwrap().tapped);
    assert_restorable(&g);
    g.settle_and_recover();
}

#[test]
fn source_symbol_and_chosen_tap_need_different_objects_and_recheck_after_mana() {
    for mana_uses_creature in [false, true] {
        let prepared = board(&[(EVANGEL, Some(Tiers::EXECUTES))])
            .battlefield(0, "Selesnya Evangel")
            .battlefield(0, "Forest")
            .battlefield(0, "Llanowar Elves")
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let [source, forest, elves] = [0, 1, 2].map(|n| g.obj(n));
        Driver::action(&mut g, activate(source, 0));
        Driver::pay(&mut g, &[if mana_uses_creature { 2 } else { 1 }]);
        if mana_uses_creature {
            g.expect_decision(0, Reason::Priority);
            assert!(g.state.rules.stack.is_empty());
            assert!(!g.current(elves).unwrap().tapped);
            assert!(!g.current(source).unwrap().tapped);
            assert!(g.state.rules.players[0].mana.is_empty());
            assert_recoverable((&g).into());
        } else {
            let d = g.expect_decision(0, reason(ChosenCostAction::Tap));
            assert_eq!(offered_objects(&d), [elves]);
            assert!(!g.current(source).unwrap().tapped);
            assert!(g.current(forest).unwrap().tapped);
            Driver::pick_object(&mut g, elves);
            g.expect_decision(0, Reason::Priority);
            assert!(g.current(elves).unwrap().tapped && g.current(source).unwrap().tapped);
            g.settle_and_recover();
            assert_eq!(g.state.rules.tokens.len(), 1);
        }
    }
}

#[test]
fn graveyard_exile_follows_mana_and_moves_only_own_cards() {
    let yard = |owner| Zone::Graveyard {
        owner: PlayerId(owner),
    };
    let b = board(&[(MINES, Some(Tiers::EXECUTES))])
        .battlefield(0, "Mines of Moria")
        .battlefield_n(0, "Mountain", 4);
    let prepared = b
        .card("Island", 0, 0, yard(0))
        .card("Forest", 0, 0, yard(0))
        .card("Plains", 0, 0, yard(0))
        .card("Swamp", 1, 1, yard(1))
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let [source, first, second, third] = [0, 5, 6, 7].map(|n| g.obj(n));
    Driver::action(&mut g, activate(source, 0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    let exile = reason(ChosenCostAction::EXILE_FROM_GRAVEYARD);
    for object in [first, second, third] {
        let d = g.expect_decision(0, exile.clone());
        assert_eq!(offered_objects(&d), [object]);
        assert_eq!(g.card_zone(5), Some(yard(0)));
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
    g.expect_decision(0, Reason::Priority);
    assert!(g.current(source).unwrap().tapped);
    for card in [5, 6, 7] {
        assert_eq!(g.card_zone(card), Some(Zone::Exile));
    }
    assert_eq!(g.card_zone(8), Some(yard(1)));
    assert!(g.state.rules.tokens.is_empty());

    let mut forged = g.fork();
    let moved = g.obj(5);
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
    g.settle_and_recover();
    assert_eq!(g.state.rules.tokens.len(), 2);
}
