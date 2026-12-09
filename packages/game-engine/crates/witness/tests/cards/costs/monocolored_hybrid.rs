//! SPECIAL-MANA: monocolored hybrid symbols `{2/C}` from exact current-cut
//! source. Each is announced as one mana of its color or {2} before the cost
//! locks, and counts 2 toward mana value in every zone (CR 107.4e, 202.3f,
//! 601.2b, 601.2f-h, 734.1).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const SPECTRAL_PROCESSION: &str = record!("376271a6-80f0-47a6-990a-5ec5517aae42");

fn white_or_two() -> [Candidate<Rules>; 2] {
    [
        Candidate::HybridPayment {
            payment: HybridPayment::Mana(Color::W),
        },
        Candidate::HybridPayment {
            payment: HybridPayment::PayTwoGeneric,
        },
    ]
}

fn procession() -> Game {
    let prepared = board(&[(SPECTRAL_PROCESSION, Some(Tiers::EXECUTES))])
        .hand(0, "Spectral Procession")
        .battlefield(0, "Plains")
        .battlefield_n(0, "Island", 4)
        .libraries("Island", 4)
        .prepare();
    Game::with_trace(prepared, TraceMode::Detailed)
}

fn battlefield(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield)
        .count()
}

/// White, then {2} twice, costs {W}{4}: a Plains and four Islands pay it,
/// the spell's mana value on the stack stays 6, and three Spirits enter.
#[test]
fn procession_announces_white_or_two_per_symbol() {
    let mut g = procession();
    Driver::cast(&mut g, CardId(0));
    let d = g.expect_decision(0, Reason::ManaCostChoices);
    assert_eq!(d.candidates, white_or_two());
    let picks = [
        HybridPayment::Mana(Color::W),
        HybridPayment::PayTwoGeneric,
        HybridPayment::PayTwoGeneric,
    ]
    .iter()
    .map(|payment| {
        vec![
            d.index(&Candidate::HybridPayment { payment: *payment })
                .unwrap(),
        ]
    })
    .collect();
    g.reply(&d, Answer::Pick { picks });
    let d = g.req();
    assert!(matches!(d.reason, Reason::Mana { .. }), "{d:?}");
    assert_restorable(&g);
    let entry = g.state.rules.stack.last().unwrap();
    assert_eq!(
        entry.total_cost,
        ManaCost {
            generic: 4.into(),
            colored: vec![Color::W],
        }
    );
    assert_eq!(g.stack_mana_value(entry).unwrap(), 6.into());
    let before = battlefield(&g);
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    g.settle_and_recover();
    assert_eq!(battlefield(&g), before + 3);
}

/// Develop announces white where the Plains pays it and {2} otherwise, and
/// the engine accepts the plan.
#[test]
fn simulator_plans_monocolored_hybrid_payments() {
    use mtg_sim::policy::{Policy, Strategy};
    let mut g = procession();
    let prepared = g.prepared.clone();
    let mut strategy = Strategy::new(&prepared.catalog, Policy::Develop, [0; 4]);
    let mut announced = vec![];
    for _ in 0..24 {
        let d = g.req();
        if d.reason == Reason::Priority && !g.state.rules.stack.is_empty() {
            break;
        }
        let answer = strategy.choose_with_game(&g.observe_seat(0), &g).unwrap();
        if let (Reason::ManaCostChoices, Answer::Pick { picks }) = (&d.reason, &answer) {
            announced.extend(picks.iter().map(|p| d.candidates[p[0] as usize].clone()));
        }
        g.reply(&d, answer);
        assert_restorable(&g);
    }
    assert_eq!(
        announced,
        [
            white_or_two()[0].clone(),
            white_or_two()[1].clone(),
            white_or_two()[1].clone()
        ]
    );
    assert_eq!(
        g.state.rules.stack.last().unwrap().paid,
        Some(ManaCost {
            generic: 4.into(),
            colored: vec![Color::W],
        })
    );
}

/// Merrow Skyswimmer ({3}{W/U}{W/U}, convoke) with Pearl Medallion locks at
/// {2}{W}{W} once white is announced for both symbols (CR 601.2f); Develop
/// quotes that total and convokes four white creatures for it (CR 702.51a).
#[test]
fn simulator_convokes_a_quoted_hybrid_total() {
    use mtg_sim::policy::{Policy, Strategy};
    const PEARL_MEDALLION: &str = record!("19015380-1332-4960-8cc6-0732009525a2");
    const MERROW_SKYSWIMMER: &str = record!("d709f396-021f-49eb-adb5-374aa790eaae");
    let board = board(&[
        (MERROW_SKYSWIMMER, Some(Tiers::EXECUTES)),
        (PEARL_MEDALLION, None),
    ])
    .hand(0, "Merrow Skyswimmer")
    .battlefield(0, "Pearl Medallion")
    .battlefield_n(0, "Soul's Attendant", 4);
    let mut g = board.libraries("Island", 4).game(TraceMode::Detailed);
    let prepared = g.prepared.clone();
    let mut strategy = Strategy::new(&prepared.catalog, Policy::Develop, [0; 4]);
    let mut announced = vec![];
    for _ in 0..24 {
        let d = g.req();
        if d.reason == Reason::Priority && !g.state.rules.stack.is_empty() {
            break;
        }
        let answer = strategy.choose_with_game(&g.observe_seat(0), &g).unwrap();
        if let (Reason::ManaCostChoices, Answer::Pick { picks }) = (&d.reason, &answer) {
            announced.extend(picks.iter().map(|p| d.candidates[p[0] as usize].clone()));
        }
        g.reply(&d, answer);
        assert_restorable(&g);
    }
    let white = Candidate::HybridPayment {
        payment: HybridPayment::Mana(Color::W),
    };
    assert_eq!(announced, [white.clone(), white]);
    let entry = g.state.rules.stack.last().unwrap();
    assert_eq!(g.card_zone(0), Some(Zone::Stack));
    assert_eq!(
        entry.total_cost,
        ManaCost {
            generic: 2.into(),
            colored: vec![Color::W, Color::W],
        }
    );
    assert!((2..=5).all(|card| g.current(g.obj(card)).unwrap().tapped));
}
