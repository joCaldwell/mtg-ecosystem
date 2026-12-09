//! Chosen costs from current-cut. CR 302.6, 400.2, 601.2c/g-h, 602.2b,
//! 701.9, 701.13 and 701.26.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec, setup};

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
        let creature = if with_creature {
            "; 0H Colossal Dreadmaw"
        } else {
            ""
        };
        let mut g = setup(
            &[HOUNDS],
            &format!(
                "profile=r4-cost-witness; 0B Vampire Hounds; 0H Island; 1H Grizzly Bears{creature}; empty"
            ),
        );
        let hounds = g.obj(0);
        if !with_creature {
            check(&g, "can_act 0=n");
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
        exec(&mut g, "act 0");
        let d = g.expect_decision(0, reason(ChosenCostAction::Discard));
        assert_eq!(offered_objects(&d), [discard]);
        assert_eq!(g.observe_seat(1).decision, None);
        assert!(!shown(&g));
        let answer = d.pick_one(&Candidate::Object { object: discard }).unwrap();
        assert!(g.respond(PlayerId(1), d.id, answer.clone()).is_err());
        g.reply(&d, answer);
        assert!(!shown(&g));
        g.expect_decision(0, Reason::Priority);
        check(&g, "zone 3=G0; zone 1=H0");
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
        let mut g = setup(
            &[INFESTATION],
            &format!("profile=r4-cost-witness; 0B Zombie Infestation; 0H Forest*{hand}; empty"),
        );
        if hand < 2 {
            check(&g, "can_act 0=n");
            continue;
        }
        exec(&mut g, "act 0");
        let [first, second, third] = [1, 2, 3].map(|n| g.obj(n));
        let pick_discard = reason(ChosenCostAction::Discard);
        let d = g.expect_decision(0, pick_discard.clone());
        assert_eq!(offered_objects(&d), [first, second]);
        exec(&mut g, "pickc 2");
        let d = g.expect_decision(0, pick_discard);
        assert_eq!(offered_objects(&d), [third]);
        check(&g, "hand 0=3");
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
        exec(&mut g, "pickc 3");
        g.expect_decision(0, Reason::Priority);
        check(&g, "hand 0=1; zone 2=G0; zone 3=G0");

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
    let mut g = setup(
        &[CLOCK],
        "profile=r4-cost-witness; unstarted; 0B Clock of Omens; 0B Wooden Sphere; 0B Pristine Talisman; \
     0B Sol Ring; 1B Wooden Sphere; empty",
    );
    let [clock, sphere, talisman, ring] = [0, 1, 2, 3].map(|n| g.obj(n));
    exec(&mut g, "act 0");
    assert!(matches!(g.req().reason, Reason::Targets { .. }));
    exec(&mut g, "t 4");
    let tap = reason(ChosenCostAction::Tap);
    let d = g.expect_decision(0, tap.clone());
    assert_eq!(offered_objects(&d), [clock, sphere, talisman]);
    exec(&mut g, "pickc 1");
    let d = g.expect_decision(0, tap.clone());
    assert_eq!(offered_objects(&d), [talisman, ring]);
    assert!(!g.current(sphere).unwrap().tapped);
    exec(&mut g, "pickc 2");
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

    exec(&mut g, "act 0; t 1");
    assert_eq!(offered_objects(&g.expect_decision(0, tap.clone())), [clock]);
    exec(&mut g, "pickc 0");
    assert_eq!(offered_objects(&g.expect_decision(0, tap)), [ring]);
    exec(&mut g, "pickc 3");
    assert!(!g.priority_actions().contains(&activate(clock, 0)));
    for _ in g.live_players() {
        Driver::pass(&mut g);
    }
    g.req();
    check(&g, "stack=1");
    assert!(!g.current(sphere).unwrap().tapped);
    exec(&mut g, "restore; settle");
}

#[test]
fn source_symbol_and_chosen_tap_need_different_objects_and_recheck_after_mana() {
    for mana_uses_creature in [false, true] {
        let mut g = setup(
            &[EVANGEL],
            "profile=r4-cost-witness; unstarted; 0B Selesnya Evangel; 0B Forest; 0B Llanowar Elves; empty",
        );
        let elves = g.obj(2);
        exec(
            &mut g,
            if mana_uses_creature {
                "act 0; pay 2"
            } else {
                "act 0; pay 1"
            },
        );
        if mana_uses_creature {
            g.expect_decision(0, Reason::Priority);
            check(&g, "stack=0; tap 2=n; tap 0=n; mana 0=-");
            assert_recoverable((&g).into());
        } else {
            let d = g.expect_decision(0, reason(ChosenCostAction::Tap));
            assert_eq!(offered_objects(&d), [elves]);
            check(&g, "tap 0=n; tap 1=y");
            exec(&mut g, "pickc 2");
            g.expect_decision(0, Reason::Priority);
            check(&g, "tap 2=y; tap 0=y");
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
    let mut g = setup(
        &[MINES],
        "profile=r4-cost-witness; 0B Mines of Moria; 0B Mountain*4; \
         0G Island; 0G Forest; 0G Plains; 1G Swamp; empty",
    );
    let [first, second, third] = [5, 6, 7].map(|n| g.obj(n));
    exec(&mut g, "act 0; pay 1,2,3,4");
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
    check(&g, "tap 0=y; zone 5=E; zone 6=E; zone 7=E; zone 8=G1");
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
