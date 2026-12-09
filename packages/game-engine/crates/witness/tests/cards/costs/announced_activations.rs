//! SPECIAL-MANA: activated abilities whose costs announce two-color hybrid,
//! single-color Phyrexian and X symbols, from exact current-cut source. Each
//! symbol is announced as the ability is activated, before targets, and the
//! total cost adds what was announced (CR 107.3a, 107.4e-f, 119.4, 601.2b,
//! 601.2f-h, 602.2b, 734.1).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const AZORIUS_LOCKET: &str = record!("ca13dda2-fbb0-4b6b-9126-3c8df04dee2b");
const KESSIG_WOLF_RUN: &str = record!("c6911265-54ef-4c16-bcf2-1ffb24b7d426");
const INSATIABLE_SOULEATER: &str = record!("f81c0ddc-cd3c-42c0-a7d9-0057b69a5df1");

fn hybrid(payment: HybridPayment) -> Candidate<Rules> {
    Candidate::HybridPayment { payment }
}

/// Answers a hybrid announcement with one payment per printed symbol.
fn announce(g: &mut Game, payments: &[HybridPayment]) {
    let d = g.expect_decision(0, Reason::ManaCostChoices);
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("hybrid pick expected");
    };
    assert_eq!(slots.len(), payments.len());
    let picks = payments
        .iter()
        .map(|p| vec![d.index(&hybrid(*p)).unwrap()])
        .collect();
    g.reply(&d, Answer::Pick { picks });
}

fn top_cost(g: &Game) -> ManaCost {
    g.state.rules.stack.last().unwrap().total_cost.clone()
}

fn locket(payments: &[HybridPayment]) -> Game {
    let prepared = board(&[(AZORIUS_LOCKET, Some(Tiers::EXECUTES))])
        .battlefield(0, "Azorius Locket")
        .battlefield_n(0, "Plains", 2)
        .battlefield_n(0, "Island", 2)
        .libraries("Island", 4)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let source = g.obj(0);
    Driver::action(&mut g, activate(source, 0));
    let d = g.expect_decision(0, Reason::ManaCostChoices);
    let allowed = [
        hybrid(HybridPayment::Mana(Color::W)),
        hybrid(HybridPayment::Mana(Color::U)),
    ];
    assert_eq!(d.candidates, allowed);
    // CR 107.4e: each symbol is announced as one of its two colors.
    assert_eq!(
        top_cost(&g),
        ManaCost {
            generic: Quantity::zero(),
            colored: vec![],
        }
    );
    announce(&mut g, payments);
    g
}

/// Azorius Locket: "{W/U}{W/U}{W/U}{W/U}, {T}, Sacrifice this artifact: Draw
/// two cards." Two white and two blue announcements are paid by two Plains
/// and two Islands; a snapshot inside the payment restores exactly.
#[test]
fn locket_announces_each_hybrid_symbol_before_its_mana_window() {
    use HybridPayment::Mana;
    let mut g = locket(&[
        Mana(Color::W),
        Mana(Color::U),
        Mana(Color::W),
        Mana(Color::U),
    ]);
    let d = g.req();
    assert!(matches!(d.reason, Reason::Mana { .. }), "{d:?}");
    assert_eq!(
        top_cost(&g).colored,
        [Color::W, Color::U, Color::W, Color::U]
    );
    assert_restorable(&g);
    let hand = g.hand_cards(0).len();
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    g.settle_and_recover();
    assert_eq!(g.card_zone(0), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(g.hand_cards(0).len(), hand + 2);
}

fn wolf_run() -> Game {
    let prepared = board(&[(KESSIG_WOLF_RUN, Some(Tiers::EXECUTES))])
        .battlefield(0, "Kessig Wolf Run")
        .battlefield(0, "Mountain")
        .battlefield(0, "Forest")
        .battlefield_n(0, "Mountain", 2)
        .battlefield(0, "Grizzly Bears")
        .libraries("Island", 4)
        .prepare();
    Game::with_trace(prepared, TraceMode::Detailed)
}

/// Kessig Wolf Run: "{X}{R}{G}, {T}: Target creature gets +X/+0 and gains
/// trample until end of turn." X is announced before the target, adds that
/// much generic mana and is the pump (CR 107.3a, 601.2b, 602.2b).
#[test]
fn wolf_run_announces_x_before_its_target_and_pumps_by_it() {
    let mut g = wolf_run();
    let source = g.obj(0);
    Driver::action(&mut g, activate(source, 0));
    let d = g.expect_decision(0, Reason::AnnounceX);
    assert!(matches!(&d.shape, Shape::Number { min, .. } if *min == Quantity::zero()));
    g.reply(&d, Answer::Number { value: 2.into() });
    let bears = g.obj(5);
    let d = g.req();
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    assert_restorable(&g);
    let answer = d.pick_one(&Candidate::Object { object: bears }).unwrap();
    g.reply(&d, answer);
    assert_eq!(
        top_cost(&g),
        ManaCost {
            generic: 2.into(),
            colored: vec![Color::R, Color::G],
        }
    );
    assert_eq!(g.state.rules.stack.last().unwrap().x, Some(2.into()));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    g.settle_and_recover();
    let c = g.characteristics(bears).unwrap();
    assert_eq!(c.power, Some(4.into()));
    assert!(g.has_keyword(bears, KeywordAbility::Trample));
}

/// Insatiable Souleater: "{G/P}: This creature gains trample until end of
/// turn." The symbol is paid with {G} or 2 life; a player with 1 life
/// cannot pay 2 life, so that activation is reversed (CR 107.4f, 119.4).
#[test]
fn phyrexian_activation_pays_green_or_two_life() {
    for (start, payment, paid) in [
        (20, HybridPayment::PayTwoLife, true),
        (1, HybridPayment::PayTwoLife, false),
        (1, HybridPayment::Mana(Color::G), true),
    ] {
        let prepared = board(&[(INSATIABLE_SOULEATER, Some(Tiers::EXECUTES))])
            .battlefield(0, "Insatiable Souleater")
            .battlefield(0, "Forest")
            .life(PlayerId(0), start.into())
            .libraries("Island", 4)
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let souleater = g.obj(0);
        Driver::action(&mut g, activate(souleater, 0));
        let d = g.expect_decision(0, Reason::ManaCostChoices);
        assert_eq!(
            d.candidates,
            [
                hybrid(HybridPayment::Mana(Color::G)),
                hybrid(HybridPayment::PayTwoLife)
            ]
        );
        announce(&mut g, &[payment]);
        // CR 601.2g: 2 life for the whole cost leaves no mana to pay, so no
        // mana window opens; the life is paid (or the activation reversed)
        // at once.
        if payment != HybridPayment::PayTwoLife {
            Driver::pay(&mut g, &[1]);
        }
        let d = g.req();
        assert_eq!(d.reason, Reason::Priority);
        assert_restorable(&g);
        if paid {
            let spent = if payment == HybridPayment::PayTwoLife {
                2
            } else {
                0
            };
            assert_eq!(g.life(0), plus(&start.into(), -spent));
            g.settle_and_recover();
            assert!(g.has_keyword(souleater, KeywordAbility::Trample));
        } else {
            assert!(g.state.rules.stack.is_empty());
            assert_eq!(g.life(0), Quantity::from(1));
            assert!(!g.has_keyword(souleater, KeywordAbility::Trample));
            assert_recoverable((&g).into());
        }
    }
}

const SILKLASH_SPIDER: &str = record!("2d0c73da-ed8c-44fc-abd9-7c344b1f890d");

/// Drives seat 0 with the Develop policy until its first stack entry, and
/// returns the hybrid and X answers it gave. Every answer is one the engine
/// accepts, and every boundary validates and round-trips.
fn develop(g: &mut Game) -> (Vec<Candidate<Rules>>, Option<Quantity>) {
    use mtg_sim::policy::{Policy, Strategy};
    let prepared = g.prepared.clone();
    let mut strategy = Strategy::new(&prepared.catalog, Policy::Develop, [0; 4]);
    let (mut hybrid, mut x) = (vec![], None);
    for _ in 0..24 {
        let d = g.req();
        assert_eq!(d.player, PlayerId(0), "{d:?}");
        if d.reason == Reason::Priority && !g.state.rules.stack.is_empty() {
            return (hybrid, x);
        }
        let answer = strategy.choose_with_game(&g.observe_seat(0), g).unwrap();
        match (&d.reason, &answer) {
            (Reason::ManaCostChoices, Answer::Pick { picks }) => {
                hybrid.extend(picks.iter().map(|p| d.candidates[p[0] as usize].clone()));
            }
            (Reason::AnnounceX, Answer::Number { value }) => x = Some(value.clone()),
            (Reason::Priority, _) => assert_ne!(
                answer,
                d.pick_one(&Candidate::Action {
                    action: Action::Pass
                })
                .unwrap(),
                "Develop passed instead of activating"
            ),
            _ => {}
        }
        g.reply(&d, answer);
        assert_restorable(g);
    }
    panic!("Develop never put the activation on the stack");
}

/// Silklash Spider: "{X}{G}{G}: This creature deals X damage to each
/// creature with flying." Develop announces the largest X four Forests fund
/// and plans that total, which the engine accepts (CR 107.3a, 601.2f-h).
#[test]
fn simulator_announces_and_funds_an_activation_x() {
    let prepared = board(&[(SILKLASH_SPIDER, Some(Tiers::EXECUTES))])
        .battlefield(0, "Silklash Spider")
        .battlefield_n(0, "Forest", 4)
        .battlefield(1, "Storm Crow")
        .battlefield(1, "Birds of Paradise")
        .libraries("Island", 4)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let (hybrid, x) = develop(&mut g);
    assert!(hybrid.is_empty());
    assert_eq!(x, Some(2.into()));
    assert_eq!(
        g.state.rules.stack.last().unwrap().paid,
        Some(ManaCost {
            generic: 2.into(),
            colored: vec![Color::G, Color::G],
        })
    );
    g.settle_and_recover();
    assert_eq!(g.card_zone(5), Some(Zone::Graveyard { owner: PlayerId(1) }));
    assert_eq!(g.card_zone(6), Some(Zone::Graveyard { owner: PlayerId(1) }));
}

/// Silklash Spider's ability rewritten as `{X}{G/P}` (a private IR variant
/// of the frozen card): with two Forests, X = 1 pays green, but only X = 2
/// kills the opposing 1/2 flier, and paying 2 life for the Phyrexian
/// symbol funds it. Develop scores each X across its hybrid announcements
/// (CR 107.3a, 107.4f, 602.2b).
#[test]
fn simulator_scores_each_x_across_hybrid_announcements() {
    let mtg_compiler::CompileResult::Lowered { definition } =
        mtg_witness::compile_pinned(SILKLASH_SPIDER)
    else {
        panic!("frozen Silklash Spider lowers");
    };
    let mut spider = *definition;
    spider.activated[0].cost = ActivationCost(vec![CostTerm::Mana {
        cost: ManaCost {
            generic: Quantity::zero(),
            colored: vec![],
        },
    }]);
    spider.activated[0].hybrid_mana = vec![mtg_contracts::ColorHybridSymbol {
        colors: [HybridPayment::Mana(Color::G), HybridPayment::PayTwoLife],
    }];
    spider.capabilities = spider.requirements();
    spider.validate().unwrap();
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(spider);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let prepared = Board::from_catalog(catalog, "special-mana-x-hybrid-policy")
        .battlefield(0, "Silklash Spider")
        .battlefield_n(0, "Forest", 2)
        .battlefield(1, "Storm Crow")
        .libraries("Island", 4)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let start = g.life(0);
    let (hybrid, x) = develop(&mut g);
    assert_eq!(x, Some(2.into()));
    assert_eq!(
        hybrid,
        [Candidate::HybridPayment {
            payment: HybridPayment::PayTwoLife
        }]
    );
    assert_eq!(g.life(0), plus(&start, -2));
    g.settle_and_recover();
    assert_eq!(g.card_zone(3), Some(Zone::Graveyard { owner: PlayerId(1) }));
}
