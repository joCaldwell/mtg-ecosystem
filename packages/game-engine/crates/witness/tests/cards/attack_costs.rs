//! CR 106.4, 508.1d/f-k, 601.2f, 734.1: attack costs, planeswalker taxes, Sphere of Safety, multiplied colored tax.
use mtg_contracts::{
    ManaCost,
    kir::{StaticEffect, StaticRule, Tiers, definition_tiers},
};
use mtg_core::testkit::*;
use mtg_witness::{exec, record as r7, setup};

const PROPAGANDA: &str = r7!("ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd");
const BAIRD: &str = r7!("69aa6809-5468-413a-94c9-562e6de93957");
const SPHERE_OF_SAFETY: &str = r7!("92f6c063-a740-4c3c-a60a-569fd298854d");

fn generic(n: i64) -> ManaCost {
    ManaCost {
        generic: n.into(),
        colored: vec![],
    }
}
fn attack_cost(def: &Definition) -> &StaticRule {
    def.static_abilities
        .iter()
        .find_map(|a| match &a.effect {
            StaticEffect::Rule { rule, .. } if matches!(rule, StaticRule::AttackCost { .. }) => {
                Some(rule)
            }
            _ => None,
        })
        .expect("attack cost")
}
fn attacking(g: &Game) -> Vec<ObjectId> {
    g.state.rules.combat.iter().map(|a| a.attacker).collect()
}

#[test]
fn propaganda_attack_tax_reversal_and_self_mana_exclusion() {
    assert!(
        matches!(attack_cost(&mtg_witness::lower_tiers(PROPAGANDA, Tiers::EXECUTES)), StaticRule::AttackCost { mana, multiplier: None, planeswalkers: false, .. } if *mana == generic(2))
    );

    // Two attackers lock {4}, tap during payment with 0 tap actuals until commit, decline payment advice.
    let mut g = setup(
        &[PROPAGANDA],
        "profile=attack-costs; seed=31; step=BeginningCombat; 0B Grizzly Bears*2; 0B Plains*4; 1B Propaganda; libs Plains*4",
    );
    let bears = [g.obj(0), g.obj(1)];
    g.actual_journal = Some(Box::default());
    exec(&mut g, "to Attackers");
    let d = g.req();
    let both = d.attack(bears.iter().map(|b| (*b, PlayerId(1))).collect());
    assert_eq!(g.quote_attack_cost(PlayerId(0), &both).unwrap(), generic(4));
    assert_eq!(
        g.quote_attack_cost(PlayerId(0), &d.attack(vec![(bears[0], PlayerId(1))]))
            .unwrap(),
        generic(2)
    );
    assert_eq!(
        g.quote_attack_cost(PlayerId(0), &d.attack(vec![])).unwrap(),
        generic(0)
    );
    assert!(g.quote_attack_cost(PlayerId(1), &both).is_err());
    g.reply(&d, both);
    let pay = Driver::request(&mut g, 1);
    assert!(matches!(&pay.shape, Shape::Pay { cost, .. } if *cost == generic(4)));
    crate::payment_advice::assert_no_advice(&g, pay.player);
    let tap_count = |g: &Game, o: ObjectId| {
        g.actual_journal.as_ref().unwrap().actuals.iter().filter(|a| matches!(a.facet(FacetKind::TapStatus), Some(Facet::TapStatus { object, tapped: true, .. }) if *object == o)).count()
    };
    assert!(attacking(&g).is_empty() && tap_count(&g, bears[0]) == 0);
    exec(
        &mut g,
        "chk tap 0=y; chk tap 1=y; recover; pay 2..=5; chk tap 0=y; chk tap 1=y; chk tap 2=y; chk tap 5=y; recover",
    );
    assert!(attacking(&g) == bears && bears.iter().all(|b| tap_count(&g, *b) == 1));

    // Unpaid declaration returns to Attackers, untaps attacker and land; chosen Llanowar Elves can't tap for own tax.
    let mut g = setup(
        &[PROPAGANDA],
        "profile=attack-costs; seed=31; step=BeginningCombat; unstarted; 0B Grizzly Bears; 0B Plains; 1B Propaganda; libs Plains*4",
    );
    exec(
        &mut g,
        "atk 0->1; pay 1; req; chk reason=Attackers; chk mana 0=-; chk tap 0=n; chk tap 1=n; recover; atk -; recover",
    );
    assert!(attacking(&g).is_empty());

    let mut g = setup(
        &[PROPAGANDA],
        "profile=attack-costs; seed=31; step=BeginningCombat; unstarted; 0B Llanowar Elves; 0B Grizzly Bears; 0B Plains; 1B Propaganda; libs Plains*4",
    );
    exec(
        &mut g,
        "atk 0->1; req; chk can_mana 0=n; chk can_mana 2=y; recover; pay 2; req; chk reason=Attackers; atk 1->1; req; chk can_mana 0=y; pay 0,2; chk tap 0=y; recover",
    );
    assert_eq!(attacking(&g), vec![g.obj(1)]);
}

#[test]
fn planeswalker_sphere_of_safety_and_multiplied_colored_attack_costs() {
    assert!(
        matches!(attack_cost(&mtg_witness::lower_tiers(BAIRD, Tiers::EXECUTES)), StaticRule::AttackCost { planeswalkers: true, mana, .. } if *mana == generic(1))
    );
    assert!(matches!(
        attack_cost(&mtg_witness::lower_tiers(SPHERE_OF_SAFETY, Tiers::EXECUTES)),
        StaticRule::AttackCost {
            planeswalkers: true,
            multiplier: Some(_),
            ..
        }
    ));

    // Baird taxes planeswalker attack {1}; Propaganda does not ({0}).
    for (card, name, cost) in [
        (BAIRD, "Baird, Steward of Argive", 1),
        (PROPAGANDA, "Propaganda", 0),
    ] {
        let mut g = setup(
            &[card, super::planeswalker::JACE],
            &format!(
                "any; profile=attack-costs; seed=31; step=BeginningCombat; 0B Grizzly Bears; 0B Plains; 1B {name}; 1B Jace Beleren; libs Plains*4"
            ),
        );
        let (bears, jace) = (g.obj(0), g.obj(3));
        exec(&mut g, "to Attackers");
        let d = g.req();
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!("pick")
        };
        let (subj, tgt) = (
            d.index(&Candidate::Object { object: bears }).unwrap(),
            d.index(&Candidate::Object { object: jace }).unwrap(),
        );
        let ans = Answer::Pick {
            picks: slots
                .iter()
                .map(|s| {
                    if s.subject == Some(subj) {
                        vec![tgt]
                    } else {
                        vec![]
                    }
                })
                .collect(),
        };
        assert_eq!(
            g.quote_attack_cost(PlayerId(0), &ans).unwrap(),
            generic(cost)
        );
        g.reply(&d, ans);
        if cost > 0 {
            exec(&mut g, "recover; pay 1");
        } else {
            Driver::settle(&mut g, u64::MAX);
        }
        assert!(attacking(&g) == [bears] && g.state.rules.combat[0].planeswalker == Some(jace));
        g.checked_recoverable();
    }

    // Sphere of Safety counts enchantments and stacks with Propaganda (1 vs 4).
    for (prop, cost) in [(false, 1), (true, 4)] {
        let mut g = setup(
            &[SPHERE_OF_SAFETY, PROPAGANDA],
            &format!(
                "profile=attack-costs; seed=31; step=BeginningCombat; 0B Grizzly Bears; 1B Sphere of Safety{}; libs Plains*4",
                if prop { "; 1B Propaganda" } else { "" }
            ),
        );
        exec(&mut g, "to Attackers");
        let d = g.req();
        let ans = d.attack(vec![(g.obj(0), PlayerId(1))]);
        assert_eq!(
            g.quote_attack_cost(PlayerId(0), &ans).unwrap(),
            generic(cost)
        );
        g.reply(&d, ans);
        g.checked_recoverable();
    }

    // Multiplied colored attack cost ({W} * 2 * 2 attackers = {W}{W}{W}{W}).
    let mut def = mtg_witness::lower_tiers(PROPAGANDA, Tiers::EXECUTES);
    for a in &mut def.static_abilities {
        if let StaticEffect::Rule {
            rule: StaticRule::AttackCost {
                mana, multiplier, ..
            },
            ..
        } = &mut a.effect
        {
            *mana = ManaCost {
                generic: 0.into(),
                colored: vec![Color::W],
            };
            *multiplier = Some(mtg_contracts::kir::Amount::Fixed { value: 2.into() });
        }
    }
    assert_eq!(definition_tiers(&def).unwrap(), Tiers::EXECUTES);
    let mut g = Board::from_catalog(mtg_witness::catalog_defs([def]), "attack-costs")
        .step(TurnStep::BeginningCombat)
        .seed([31; 32])
        .battlefield_n(0, "Grizzly Bears", 2)
        .battlefield_n(0, "Plains", 4)
        .battlefield(1, "Propaganda")
        .libraries("Plains", 4)
        .start();
    let bears = [g.obj(0), g.obj(1)];
    exec(&mut g, "to Attackers");
    let d = g.req();
    let both = d.attack(bears.iter().map(|b| (*b, PlayerId(1))).collect());
    let four = ManaCost {
        generic: 0.into(),
        colored: vec![Color::W; 4],
    };
    assert_eq!(g.quote_attack_cost(PlayerId(0), &both).unwrap(), four);
    g.reply(&d, both);
    assert!(matches!(&Driver::request(&mut g, 1).shape, Shape::Pay { cost, .. } if *cost == four));
    exec(&mut g, "recover; pay 2..=5; recover");
    assert_eq!(attacking(&g), bears);
}
