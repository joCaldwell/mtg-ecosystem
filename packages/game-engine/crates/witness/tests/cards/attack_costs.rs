//! Costs to attack (CR 508.1d, 508.1f-k): "creatures can't attack you
//! [or planeswalkers you control] unless their controller pays [cost] for
//! each creature they control that's attacking you". The declaration's
//! total is locked in, the chosen attackers are tapped while it is paid, and
//! an unpaid declaration returns the game to the declaration (CR 508.1,
//! 734.1). Witnessed from pinned Oracle text; every decision replays in all
//! trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{StaticEffect, StaticRule, Tiers, definition_tiers};
use mtg_contracts::{Definition, ManaCost};
use mtg_core::testkit::*;

use mtg_witness::record as r7;

const PROPAGANDA: &str = r7!("ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd");
const GHOSTLY_PRISON: &str = r7!("e828b189-0e8f-43b8-b909-4c23e742e028");
const WINDBORN_MUSE: &str = r7!("75e09ac6-d789-4c4d-9aca-845d68f3899f");
const BAIRD: &str = r7!("69aa6809-5468-413a-94c9-562e6de93957");
const SPHERE_OF_SAFETY: &str = r7!("92f6c063-a740-4c3c-a60a-569fd298854d");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn board_with(definitions: Vec<Definition>) -> Board {
    Board::from_catalog(mtg_witness::catalog_defs(definitions), "attack-costs")
        .step(TurnStep::BeginningCombat)
        .seed([31; 32])
}

fn attack_cost(definition: &Definition) -> &StaticRule {
    definition
        .static_abilities
        .iter()
        .find_map(|a| match &a.effect {
            StaticEffect::Rule { rule, .. } if matches!(rule, StaticRule::AttackCost { .. }) => {
                Some(rule)
            }
            _ => None,
        })
        .expect("attack cost rule")
}

fn generic(n: i64) -> ManaCost {
    ManaCost {
        generic: n.into(),
        colored: vec![],
    }
}

/// Pass priority until the attack declaration.
fn attackers(g: &mut Game) -> Decision<Rules> {
    for _ in 0..16 {
        let d = g.req();
        if d.reason == Reason::Attackers {
            return d;
        }
        assert_eq!(d.reason, Reason::Priority);
        Driver::pass(g);
    }
    panic!("no attack declaration");
}

fn declare(g: &mut Game, d: &Decision<Rules>, answer: Answer) {
    g.reply(d, answer);
}

/// Attack `defender`'s planeswalker `object` with `attacker`.
fn at_planeswalker(d: &Decision<Rules>, attacker: ObjectId, object: ObjectId) -> Answer {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("expected pick")
    };
    let subject = d.index(&Candidate::Object { object: attacker }).unwrap();
    let target = d.index(&Candidate::Object { object }).unwrap();
    Answer::Pick {
        picks: slots
            .iter()
            .map(|s| {
                if s.subject == Some(subject) {
                    vec![target]
                } else {
                    vec![]
                }
            })
            .collect(),
    }
}

fn attacking(g: &Game) -> Vec<ObjectId> {
    g.state.rules.combat.iter().map(|a| a.attacker).collect()
}

fn tap_occurrences(g: &Game, target: ObjectId) -> usize {
    g.actual_journal
        .as_ref()
        .unwrap()
        .actuals
        .iter()
        .filter(|a| {
            matches!(a.facet(FacetKind::TapStatus), Some(Facet::TapStatus { object, tapped: true, .. }) if *object == target)
        })
        .count()
}

/// Propaganda, Ghostly Prison and Windborn Muse: attacking their
/// controller costs {2} per attacker, quoted by the engine; paying it
/// declares the attack, and the payment frame replays in every mode.
#[test]
fn each_attacker_pays_the_tax_to_attack_its_controller() {
    for (card, name) in [
        (PROPAGANDA, "Propaganda"),
        (GHOSTLY_PRISON, "Ghostly Prison"),
        (WINDBORN_MUSE, "Windborn Muse"),
    ] {
        let definition = mtg_witness::lower_tiers(card, Tiers::EXECUTES);
        assert!(
            matches!(attack_cost(&definition), StaticRule::AttackCost { mana, multiplier: None, planeswalkers: false, .. } if *mana == generic(2)),
            "{name}"
        );
        let mut g = Game::new(
            Board::from_catalog(mtg_witness::catalog_executes(&[card]), "attack-costs")
                .step(TurnStep::BeginningCombat)
                .seed([31; 32])
                .battlefield_n(0, "Grizzly Bears", 2)
                .battlefield_n(0, "Plains", 4)
                .battlefield(1, name)
                .libraries("Plains", 4)
                .prepare(),
        );
        let bears = [g.obj(0), g.obj(1)];
        g.actual_journal = Some(Box::default());
        let d = attackers(&mut g);
        let both = d.attack(bears.iter().map(|b| (*b, P1)).collect());
        assert_eq!(
            g.quote_attack_cost(P0, &both).unwrap(),
            generic(4),
            "{name}"
        );
        let one = d.attack(vec![(bears[0], P1)]);
        assert_eq!(g.quote_attack_cost(P0, &one).unwrap(), generic(2), "{name}");
        assert_eq!(
            g.quote_attack_cost(P0, &d.attack(vec![])).unwrap(),
            generic(0)
        );
        assert!(g.quote_attack_cost(P1, &one).is_err());
        declare(&mut g, &d, both);
        let d = Driver::request(&mut g, 1);
        assert!(matches!(&d.shape, Shape::Pay { cost, .. } if *cost == generic(4)));
        crate::payment_advice::assert_no_advice(&g, d.player);
        // CR 508.1f: the chosen attackers are tapped while the cost is paid.
        assert!(attacking(&g).is_empty());
        assert!(bears.iter().all(|b| g.current(*b).unwrap().tapped));
        assert_eq!(tap_occurrences(&g, bears[0]), 0);
        g.checked_recoverable();
        Driver::pay(&mut g, &[2, 3, 4, 5]);
        assert_eq!(attacking(&g), bears.to_vec(), "{name}");
        assert!(bears.iter().all(|b| g.current(*b).unwrap().tapped));
        assert!(bears.iter().all(|b| tap_occurrences(&g, *b) == 1));
        assert!((2..6).all(|n| g.current(g.obj(n)).unwrap().tapped));
        g.checked_recoverable();
    }
}

/// CR 508.1, 734.1: a declaration whose cost can't be paid is illegal; the
/// game returns to the declaration, the activated mana is undone, and a free
/// declaration (attacking nobody taxed) is then made.
#[test]
fn an_unpaid_declaration_returns_to_the_declaration() {
    let mut g = Game::new(
        Board::from_catalog(mtg_witness::catalog_executes(&[PROPAGANDA]), "attack-costs")
            .step(TurnStep::BeginningCombat)
            .seed([31; 32])
            .battlefield(0, "Grizzly Bears")
            .battlefield(0, "Plains")
            .battlefield(1, "Propaganda")
            .libraries("Plains", 4)
            .prepare(),
    );
    let (bears, plains) = (g.obj(0), g.obj(1));
    let d = attackers(&mut g);
    declare(&mut g, &d, d.attack(vec![(bears, P1)]));
    Driver::pay(&mut g, &[1]);
    let d = Driver::request(&mut g, 1);
    assert_eq!(d.reason, Reason::Attackers);
    assert!(attacking(&g).is_empty());
    assert!(!g.current(bears).unwrap().tapped);
    assert!(!g.current(plains).unwrap().tapped);
    assert_eq!(
        g.state.rules.players[0]
            .mana
            .values()
            .filter(|n| **n > Quantity::zero())
            .count(),
        0
    );
    g.checked_recoverable();
    declare(&mut g, &d, d.attack(vec![]));
    assert!(attacking(&g).is_empty());
    g.checked_recoverable();
}

/// Interaction (CR 508.1f with CR 106.4): a chosen attacker is tapped while
/// the cost is paid, so Llanowar Elves attacking past Ghostly Prison can't
/// tap for the mana; Grizzly Bears attacking alone can be paid by the Elves.
#[test]
fn a_chosen_attacker_cannot_tap_to_pay_its_own_tax() {
    let mut g = Game::new(
        Board::from_catalog(
            mtg_witness::catalog_executes(&[GHOSTLY_PRISON]),
            "attack-costs",
        )
        .step(TurnStep::BeginningCombat)
        .seed([31; 32])
        .battlefield(0, "Llanowar Elves")
        .battlefield(0, "Grizzly Bears")
        .battlefield(0, "Plains")
        .battlefield(1, "Ghostly Prison")
        .libraries("Plains", 4)
        .prepare(),
    );
    let (elves, bears) = (g.obj(0), g.obj(1));
    let d = attackers(&mut g);
    declare(&mut g, &d, d.attack(vec![(elves, P1)]));
    let d = Driver::request(&mut g, 1);
    let elves_mana = Candidate::Action {
        action: Action::ActivateMana { object: elves },
    };
    assert!(d.index(&elves_mana).is_none());
    assert!(
        d.index(&Candidate::Action {
            action: Action::ActivateMana { object: g.obj(2) }
        })
        .is_some()
    );
    g.checked_recoverable();
    Driver::pay(&mut g, &[2]);
    let d = Driver::request(&mut g, 1);
    assert_eq!(d.reason, Reason::Attackers);
    declare(&mut g, &d, d.attack(vec![(bears, P1)]));
    let d = Driver::request(&mut g, 1);
    assert!(d.index(&elves_mana).is_some());
    Driver::pay(&mut g, &[0, 2]);
    assert_eq!(attacking(&g), vec![bears]);
    assert!(g.current(elves).unwrap().tapped);
    g.checked_recoverable();
}

/// Baird, Steward of Argive also taxes attacks on planeswalkers its
/// controller controls ({1} each); Propaganda does not, so attacking Jace
/// Beleren under Propaganda alone is free.
#[test]
fn planeswalker_attacks_pay_only_rules_that_name_planeswalkers() {
    assert!(matches!(
        attack_cost(&mtg_witness::lower_tiers(BAIRD, Tiers::EXECUTES)),
        StaticRule::AttackCost { planeswalkers: true, mana, .. } if *mana == generic(1)
    ));
    for (card, name, cost) in [
        (BAIRD, "Baird, Steward of Argive", 1),
        (PROPAGANDA, "Propaganda", 0),
    ] {
        let mut g = Game::new(
            board_with(vec![
                mtg_witness::lower_tiers(card, Tiers::EXECUTES),
                super::evasion::lowered(super::planeswalker::JACE),
            ])
            .battlefield(0, "Grizzly Bears")
            .battlefield(0, "Plains")
            .battlefield(1, name)
            .battlefield(1, "Jace Beleren")
            .libraries("Plains", 4)
            .prepare(),
        );
        let (bears, jace) = (g.obj(0), g.obj(3));
        let d = attackers(&mut g);
        let answer = at_planeswalker(&d, bears, jace);
        assert_eq!(
            g.quote_attack_cost(P0, &answer).unwrap(),
            generic(cost),
            "{name}"
        );
        declare(&mut g, &d, answer);
        if cost > 0 {
            g.checked_recoverable();
            Driver::pay(&mut g, &[1]);
        } else {
            Driver::settle(&mut g, u64::MAX);
        }
        assert_eq!(attacking(&g), vec![bears], "{name}");
        assert_eq!(g.state.rules.combat[0].planeswalker, Some(jace));
        g.checked_recoverable();
    }
}

/// Sphere of Safety's {X} counts the enchantments its controller controls
/// when the declaration is made (CR 508.1h); with Propaganda beside it the
/// two costs add: {2} + {2} for one attacker.
#[test]
fn sphere_of_safety_counts_enchantments_and_adds_to_other_taxes() {
    assert!(matches!(
        attack_cost(&mtg_witness::lower_tiers(SPHERE_OF_SAFETY, Tiers::EXECUTES)),
        StaticRule::AttackCost {
            planeswalkers: true,
            multiplier: Some(_),
            ..
        }
    ));
    for (with_propaganda, cost) in [(false, 1), (true, 4)] {
        let mut b = Board::from_catalog(
            mtg_witness::catalog_executes(&[SPHERE_OF_SAFETY, PROPAGANDA]),
            "attack-costs",
        )
        .step(TurnStep::BeginningCombat)
        .seed([31; 32])
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Sphere of Safety");
        if with_propaganda {
            b = b.battlefield(1, "Propaganda");
        }
        let mut g = Game::new(b.libraries("Plains", 4).prepare());
        let bears = g.obj(0);
        let d = attackers(&mut g);
        let answer = d.attack(vec![(bears, P1)]);
        assert_eq!(g.quote_attack_cost(P0, &answer).unwrap(), generic(cost));
        declare(&mut g, &d, answer);
        g.checked_recoverable();
    }
}

/// CR 508.1d, 601.2f: a multiplied attack cost repeats its coloured
/// symbols. Propaganda changed to {W} for each attacker, times two, quotes
/// {W}{W}{W}{W} for two attackers, and four Plains pay it.
#[test]
fn a_multiplied_attack_cost_repeats_its_coloured_symbols() {
    let mut definition = mtg_witness::lower_tiers(PROPAGANDA, Tiers::EXECUTES);
    for ability in &mut definition.static_abilities {
        if let StaticEffect::Rule {
            rule: StaticRule::AttackCost {
                mana, multiplier, ..
            },
            ..
        } = &mut ability.effect
        {
            *mana = ManaCost {
                generic: 0.into(),
                colored: vec![Color::W],
            };
            *multiplier = Some(mtg_contracts::kir::Amount::Fixed { value: 2.into() });
        }
    }
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    let mut g = Game::new(
        board_with(vec![definition])
            .battlefield_n(0, "Grizzly Bears", 2)
            .battlefield_n(0, "Plains", 4)
            .battlefield(1, "Propaganda")
            .libraries("Plains", 4)
            .prepare(),
    );
    let bears = [g.obj(0), g.obj(1)];
    let d = attackers(&mut g);
    let both = d.attack(bears.iter().map(|b| (*b, P1)).collect());
    let four = ManaCost {
        generic: 0.into(),
        colored: vec![Color::W; 4],
    };
    assert_eq!(g.quote_attack_cost(P0, &both).unwrap(), four);
    declare(&mut g, &d, both);
    let d = Driver::request(&mut g, 1);
    assert!(matches!(&d.shape, Shape::Pay { cost, .. } if *cost == four));
    g.checked_recoverable();
    Driver::pay(&mut g, &[2, 3, 4, 5]);
    assert_eq!(attacking(&g), bears.to_vec());
    g.checked_recoverable();
}
