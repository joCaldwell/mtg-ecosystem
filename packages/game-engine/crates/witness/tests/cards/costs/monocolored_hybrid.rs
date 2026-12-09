//! SPECIAL-MANA: monocolored hybrid symbols `{2/C}` from exact current-cut
//! source. Each is announced as one mana of its color or {2} before the cost
//! locks, and counts 2 toward mana value in every zone (CR 107.4e, 202.3f,
//! 601.2b, 601.2f-h, 734.1).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_sim::policy::{Policy, Strategy};
use mtg_witness::{check, exec, setup};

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
    setup(
        &[SPECTRAL_PROCESSION],
        "0H Spectral Procession; 0B Plains; 0B Island*4",
    )
}

/// White, then {2} twice, costs {W}{4}: a Plains and four Islands pay it,
/// the spell's mana value on the stack stays 6, and three Spirits enter.
#[test]
fn procession_announces_white_or_two_per_symbol() {
    let mut g = procession();
    exec(&mut g, "cast 0");
    let d = g.expect_decision(0, Reason::ManaCostChoices);
    assert_eq!(d.candidates, white_or_two());
    exec(&mut g, "hyb W,2,2");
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
    exec(&mut g, "pay 1,2,3,4,5; settle");
    check(&g, "tok 0=3; zone 0=G0");
}

fn develop_hybrid(g: &mut Game) -> Vec<Candidate<Rules>> {
    let prepared = g.prepared.clone();
    let mut strategy = Strategy::new(&prepared.catalog, Policy::Develop, [0; 4]);
    let mut announced = vec![];
    for _ in 0..24 {
        let d = g.req();
        if d.reason == Reason::Priority && !g.state.rules.stack.is_empty() {
            break;
        }
        let answer = strategy.choose_with_game(&g.observe_seat(0), g).unwrap();
        if let (Reason::ManaCostChoices, Answer::Pick { picks }) = (&d.reason, &answer) {
            announced.extend(picks.iter().map(|p| d.candidates[p[0] as usize].clone()));
        }
        g.reply(&d, answer);
        assert_restorable(g);
    }
    announced
}

/// Develop announces white where the Plains pays it and {2} otherwise, and
/// the engine accepts the plan.
#[test]
fn simulator_plans_monocolored_hybrid_payments() {
    let mut g = procession();
    let announced = develop_hybrid(&mut g);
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
    const PEARL_MEDALLION: &str = record!("19015380-1332-4960-8cc6-0732009525a2");
    const MERROW_SKYSWIMMER: &str = record!("d709f396-021f-49eb-adb5-374aa790eaae");
    mtg_witness::lower_tiers(MERROW_SKYSWIMMER, Tiers::EXECUTES);
    let mut g = setup(
        &[MERROW_SKYSWIMMER, PEARL_MEDALLION],
        "any; 0H Merrow Skyswimmer; 0B Pearl Medallion; 0B Soul's Attendant*4",
    );
    let announced = develop_hybrid(&mut g);
    let white = Candidate::HybridPayment {
        payment: HybridPayment::Mana(Color::W),
    };
    assert_eq!(announced, [white.clone(), white]);
    let entry = g.state.rules.stack.last().unwrap();
    check(&g, "zone 0=S");
    assert_eq!(
        entry.total_cost,
        ManaCost {
            generic: 2.into(),
            colored: vec![Color::W, Color::W],
        }
    );
    check(&g, "tap 2=y; tap 3=y; tap 4=y; tap 5=y");
}
