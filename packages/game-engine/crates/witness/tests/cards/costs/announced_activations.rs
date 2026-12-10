//! CR 107.3a, 107.4e–f, 119.4, 601.2b/f–h, 602.2b: activated abilities announcing hybrid, Phyrexian, and X mana.
use mtg_contracts::ColorHybridSymbol;
use mtg_core::testkit::*;
use mtg_witness::{exec, record, setup};

const AZORIUS_LOCKET: &str = record!("ca13dda2-fbb0-4b6b-9126-3c8df04dee2b");
const KESSIG_WOLF_RUN: &str = record!("c6911265-54ef-4c16-bcf2-1ffb24b7d426");
const INSATIABLE_SOULEATER: &str = record!("f81c0ddc-cd3c-42c0-a7d9-0057b69a5df1");
const SILKLASH_SPIDER: &str = record!("2d0c73da-ed8c-44fc-abd9-7c344b1f890d");

fn hybrid(p: HybridPayment) -> Candidate<Rules> {
    Candidate::HybridPayment { payment: p }
}

fn announce(g: &mut Game, want_cands: &[HybridPayment], picks: &[HybridPayment]) {
    let d = g.expect_decision(0, Reason::ManaCostChoices);
    assert_eq!(
        d.candidates,
        want_cands.iter().map(|&p| hybrid(p)).collect::<Vec<_>>()
    );
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("pick")
    };
    assert_eq!(slots.len(), picks.len());
    let picks = picks
        .iter()
        .map(|&p| vec![d.index(&hybrid(p)).unwrap()])
        .collect();
    g.reply(&d, Answer::Pick { picks });
}

fn develop(g: &mut Game) -> (Vec<Candidate<Rules>>, Option<Quantity>) {
    use mtg_sim::policy::{Policy, Strategy};
    let prepared = g.prepared.clone();
    let mut strat = Strategy::new(&prepared.catalog, Policy::Develop, [0; 4]);
    let (mut hyb, mut x) = (vec![], None);
    for _ in 0..24 {
        let d = g.req();
        assert_eq!(d.player, PlayerId(0));
        if d.reason == Reason::Priority && !g.state.rules.stack.is_empty() {
            return (hyb, x);
        }
        let ans = strat.choose_with_game(&g.observe_seat(0), g).unwrap();
        match (&d.reason, &ans) {
            (Reason::ManaCostChoices, Answer::Pick { picks }) => {
                hyb.extend(picks.iter().map(|p| d.candidates[p[0] as usize].clone()))
            }
            (Reason::AnnounceX, Answer::Number { value }) => x = Some(value.clone()),
            (Reason::Priority, _) => assert_ne!(
                ans,
                d.pick_one(&Candidate::Action {
                    action: Action::Pass
                })
                .unwrap()
            ),
            _ => {}
        }
        g.reply(&d, ans);
        assert_restorable(g);
    }
    panic!("Develop never activated");
}

#[test]
fn hybrid_x_and_phyrexian_activated_announcements() {
    use HybridPayment::{Mana, PayTwoLife};
    // Azorius Locket: 4 W/U symbols announced before mana window, restore mid-payment, draw 2.
    let mut g = setup(
        &[AZORIUS_LOCKET],
        "profile=r4-cost-witness; unstarted; 0B Azorius Locket; 0B Plains*2; 0B Island*2; libs Island*4",
    );
    exec(&mut g, "act 0; req; chk cost=0");
    announce(
        &mut g,
        &[Mana(Color::W), Mana(Color::U)],
        &[
            Mana(Color::W),
            Mana(Color::U),
            Mana(Color::W),
            Mana(Color::U),
        ],
    );
    exec(
        &mut g,
        "req; chk reason=Pay; chk cost=0+W,U,W,U; restore; pay 1..=4; settle; chk zone 0=G0; chk hand 0=2",
    );

    // Kessig Wolf Run: X announced before target, adds generic + pumps power & grants trample.
    let mut g = setup(
        &[KESSIG_WOLF_RUN],
        "unstarted; 0B Kessig Wolf Run; 0B Mountain; 0B Forest; 0B Mountain*2; 0B Grizzly Bears; libs Island*4",
    );
    exec(&mut g, "act 0");
    let d = g.expect_decision(0, Reason::AnnounceX);
    assert!(matches!(&d.shape, Shape::Number { min, .. } if *min == Quantity::zero()));
    g.reply(&d, Answer::Number { value: 2.into() });
    exec(
        &mut g,
        "req; chk reason=Targets; restore; t 5; chk cost=2+R,G",
    );
    assert_eq!(g.top().unwrap().x, Some(2.into()));
    exec(
        &mut g,
        "pay 1..=4; settle; chk pt 5=4/2; chk has_kw 5=Trample",
    );

    // Insatiable Souleater: {G/P} pays 2 life, reverses at 1 life, or pays {G} at 1 life.
    for (start, pay, life, trample) in [
        (20, PayTwoLife, 18, true),
        (1, PayTwoLife, 1, false),
        (1, Mana(Color::G), 1, true),
    ] {
        let mut g = setup(
            &[INSATIABLE_SOULEATER],
            &format!(
                "unstarted; life 0={start}; 0B Insatiable Souleater; 0B Forest; libs Island*4"
            ),
        );
        exec(&mut g, "act 0");
        announce(&mut g, &[Mana(Color::G), PayTwoLife], &[pay]);
        if pay != PayTwoLife {
            exec(&mut g, "pay 1");
        }
        exec(
            &mut g,
            &format!("req; chk reason=Priority; restore; chk life 0={life}"),
        );
        if trample {
            exec(&mut g, "settle; recover; chk has_kw 0=Trample");
        } else {
            exec(&mut g, "recover; chk stack=0; chk no_kw 0=Trample");
        }
    }
}

#[test]
fn simulator_develop_announces_x_and_hybrid_phyrexian_activations() {
    let mut g = setup(
        &[SILKLASH_SPIDER],
        "profile=r4-cost-witness; unstarted; 0B Silklash Spider; 0B Forest*4; 1B Storm Crow; 1B Birds of Paradise; libs Island*4",
    );
    let (hyb, x) = develop(&mut g);
    assert!(hyb.is_empty() && x == Some(2.into()));
    exec(
        &mut g,
        "chk paid=2+G,G; settle; recover; chk zone 5=G1; chk zone 6=G1",
    );

    let mut spider = mtg_witness::lower(SILKLASH_SPIDER);
    spider.activated[0].cost = ActivationCost(vec![CostTerm::Mana {
        cost: ManaCost {
            generic: 0.into(),
            colored: vec![],
        },
    }]);
    spider.activated[0].hybrid_mana = vec![ColorHybridSymbol {
        colors: [HybridPayment::Mana(Color::G), HybridPayment::PayTwoLife],
    }];
    spider.capabilities = spider.requirements();
    spider.validate().unwrap();
    let mut cat = FixtureCatalog::Witness.get().clone();
    cat.definitions.push(spider);
    cat.definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut g = Board::from_catalog(cat, "special-mana-x-hybrid-policy")
        .battlefield(0, "Silklash Spider")
        .battlefield_n(0, "Forest", 2)
        .battlefield(1, "Storm Crow")
        .libraries("Island", 4)
        .game(TraceMode::Detailed);
    let (hyb, x) = develop(&mut g);
    assert!(x == Some(2.into()) && hyb == [hybrid(HybridPayment::PayTwoLife)]);
    exec(&mut g, "chk life 0=38; settle; recover; chk zone 3=G1");
}
