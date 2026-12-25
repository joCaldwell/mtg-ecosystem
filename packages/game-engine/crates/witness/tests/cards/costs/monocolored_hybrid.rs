//! CR 107.4e, 202.3f, 601.2b/f–h, 702.51a: monocolored hybrid {2/C} announcements, MV=6, and Develop/convoke planning.
use mtg_contracts::kir::Tiers;
use mtg_core::testkit::*;
use mtg_sim::policy::{Policy, Strategy};
use mtg_witness::{exec, outcome, record, setup};

const SPECTRAL_PROCESSION: &str = record!("376271a6-80f0-47a6-990a-5ec5517aae42");
const PEARL_MEDALLION: &str = record!("19015380-1332-4960-8cc6-0732009525a2");
const MERROW_SKYSWIMMER: &str = record!("d709f396-021f-49eb-adb5-374aa790eaae");
const PHYREXIAN_ALTAR: &str = record!("8d02b297-97c4-4379-9862-0a462400f66f");

fn develop_hybrid(g: &mut Game) -> Vec<Candidate<Rules>> {
    let prepared = g.prepared.clone();
    let mut strat = Strategy::new(&prepared.catalog, Policy::Develop);
    let mut out = vec![];
    for _ in 0..24 {
        let d = g.req();
        if d.reason == Reason::Priority && !g.state.rules.stack.is_empty() {
            break;
        }
        let ans = strat.choose_with_game(&g.observe_seat(0), g).unwrap();
        if let (Reason::ManaCostChoices, Answer::Pick { picks }) = (&d.reason, &ans) {
            out.extend(picks.iter().map(|p| d.candidates[p[0] as usize].clone()));
        }
        g.reply(&d, ans);
        assert_restorable(g);
    }
    out
}

#[test]
fn monocolored_hybrid_announcements_mv_and_develop_convoke_planning() {
    let (w, two) = (HybridPayment::Mana(Color::W), HybridPayment::PayTwoGeneric);

    // Spectral Procession manual announcement: {W}{2}{2} -> cost 4+W, stack MV=6, 3 Spirit tokens.
    let mut g = setup(
        &[SPECTRAL_PROCESSION],
        "0H Spectral Procession; 0B Plains; 0B Island*4",
    );
    exec(&mut g, "cast 0");
    assert_eq!(
        g.expect_decision(0, Reason::ManaCostChoices).candidates,
        [[w, w, w], [w, w, two], [w, two, two], [two, two, two]].map(|p| outcome(&p))
    );
    exec(
        &mut g,
        "hyb W,W,W; req; announce W,2,2; req; chk reason=Pay; restore; chk cost=4+W",
    );
    assert_eq!(g.stack_mana_value(g.top().unwrap()).unwrap(), 6.into());
    exec(&mut g, "pay 1..=5; settle; chk tok 0=3; chk zone 0=G0");

    // Develop plans [W, 2, 2] for Spectral Procession with 1 Plains + 4 Islands.
    let mut g = setup(
        &[SPECTRAL_PROCESSION],
        "0H Spectral Procession; 0B Plains; 0B Island*4",
    );
    assert_eq!(develop_hybrid(&mut g), [outcome(&[w, two, two])]);
    exec(&mut g, "chk paid=4+W");

    // Merrow Skyswimmer + Pearl Medallion: Develop announces [W, W], locks 2+W,W, convokes 4 white creatures.
    mtg_witness::lower_tiers(MERROW_SKYSWIMMER, Tiers::EXECUTES);
    let mut g = setup(
        &[MERROW_SKYSWIMMER, PEARL_MEDALLION],
        "any; 0H Merrow Skyswimmer; 0B Pearl Medallion; 0B Soul's Attendant*4",
    );
    assert_eq!(develop_hybrid(&mut g), [outcome(&[w, w])]);
    exec(
        &mut g,
        "chk zone 0=S; chk cost=2+W,W; chk tap 2=y; chk tap 3=y; chk tap 4=y; chk tap 5=y",
    );

    // Announced again, the lower price stands and the white creature pays what it still can.
    let mut g = setup(
        &[MERROW_SKYSWIMMER, PEARL_MEDALLION],
        "any; 0H Merrow Skyswimmer; 0B Pearl Medallion; 0B Soul's Attendant; 0B Island*3",
    );
    exec(
        &mut g,
        "cast 0; hyb W,W; reserve 2; announce U,U; req; chk cost=2+U,U; restore; pay 3,4,5; chk zone 0=S; chk tap 2=y",
    );
    // A source that is used up doesn't ask for the colors before it pays, but
    // a creature that could tap for one of them does.
    for (creature, named) in [("Grizzly Bears", true), ("Storm Crow", false)] {
        let mut g = setup(
            &[MERROW_SKYSWIMMER, PHYREXIAN_ALTAR],
            &format!("any; 0H Merrow Skyswimmer; 0B Phyrexian Altar; 0B {creature}; 0B Island*5"),
        );
        exec(&mut g, "cast 0");
        g.req();
        let hint = g.observe_seat(0).decision.unwrap().mana_hint;
        let announced = matches!(
            hint,
            Some(mtg_core::ManaHint::CostOutcomes {
                announce: Some(_),
                ..
            })
        );
        assert_eq!(announced, named, "{creature}");
    }

    // A tap that needn't move leaves the new symbol to the mana picked for it.
    let mut g = setup(
        &[MERROW_SKYSWIMMER],
        "any; 0H Merrow Skyswimmer; 0B Storm Crow; 0B Plains*4",
    );
    exec(&mut g, "cast 0; hyb W,W; reserve 1; announce W,U");
    let d = g.req();
    assert!(matches!(
        &d.shape,
        Shape::Pay { step: PayStep::Produce { tapped, .. }, .. }
            if tapped[0].pay.as_ref().unwrap().symbol == CostPart::Generic
    ));
}
