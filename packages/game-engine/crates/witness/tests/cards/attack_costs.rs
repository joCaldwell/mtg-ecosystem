//! CR 106.4, 508.1d/f-k, 601.2f, 734.1: attack costs, planeswalker taxes, Sphere of Safety, multiplied colored tax.
use mtg_contracts::{
    ManaCost,
    kir::{AttackDefenderTest, CostDeclaration, StaticEffect, StaticRule, Tiers, definition_tiers},
};
use mtg_core::testkit::*;
use mtg_witness::{exec, record as r7, setup};

const ANNEX: &str = r7!("9a1fbe72-4a17-42be-8e23-d7d30a5e59c1");
const ARCHANGEL: &str = r7!("ff5caed4-0276-476d-8fae-edae2536df7f");
const OATHKEEPER: &str = r7!("080df9eb-c26b-494a-96b4-d7e47e501866");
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
            StaticEffect::Rule { rule, .. }
                if matches!(rule, StaticRule::DeclarationCost { .. }) =>
            {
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
        matches!(attack_cost(&mtg_witness::lower_tiers(PROPAGANDA, Tiers::EXECUTES)), StaticRule::DeclarationCost { mana, multiplier: None, declaration: CostDeclaration::Attack { defender: AttackDefenderTest { planeswalker_controller: None, .. } }, .. } if *mana == generic(2))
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
    assert_eq!(
        g.quote_declaration_cost(PlayerId(0), &both).unwrap().mana,
        generic(4)
    );
    assert_eq!(
        g.quote_declaration_cost(PlayerId(0), &d.attack(vec![(bears[0], PlayerId(1))]))
            .unwrap()
            .mana,
        generic(2)
    );
    assert_eq!(
        g.quote_declaration_cost(PlayerId(0), &d.attack(vec![]))
            .unwrap()
            .mana,
        generic(0)
    );
    assert!(g.quote_declaration_cost(PlayerId(1), &both).is_err());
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
        matches!(attack_cost(&mtg_witness::lower_tiers(BAIRD, Tiers::EXECUTES)), StaticRule::DeclarationCost { declaration: CostDeclaration::Attack { defender: AttackDefenderTest { planeswalker_controller: Some(_), .. } }, mana, .. } if *mana == generic(1))
    );
    assert!(matches!(
        attack_cost(&mtg_witness::lower_tiers(SPHERE_OF_SAFETY, Tiers::EXECUTES)),
        StaticRule::DeclarationCost {
            declaration: CostDeclaration::Attack {
                defender: AttackDefenderTest {
                    planeswalker_controller: Some(_),
                    ..
                }
            },
            multiplier: Some(_),
            ..
        }
    ));

    // Baird taxes planeswalker attack {1}; Propaganda does not ({0}).
    for (card, name, cost) in [
        (BAIRD, "Baird, Steward of Argive", 1),
        (PROPAGANDA, "Propaganda", 0),
        (OATHKEEPER, "Onakke Oathkeeper", 1),
    ] {
        let mut g = setup(
            &[card, super::planeswalker::JACE],
            &format!(
                "profile=attack-costs; seed=31; step=BeginningCombat; 0B Grizzly Bears; 0B Plains; 1B {name}; 1B Jace Beleren; libs Plains*4"
            ),
        );
        let (bears, jace) = (g.obj(0), g.obj(3));
        exec(&mut g, "to Attackers");
        let d = g.req();
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!("pick")
        };
        if card == OATHKEEPER {
            assert!(
                g.quote_declaration_cost(d.player, &d.attack(vec![(bears, PlayerId(1))]))
                    .unwrap()
                    .is_free()
            );
        }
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
            g.quote_declaration_cost(PlayerId(0), &ans).unwrap().mana,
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
            g.quote_declaration_cost(PlayerId(0), &ans).unwrap().mana,
            generic(cost)
        );
        g.reply(&d, ans);
        g.checked_recoverable();
    }

    // Multiplied colored attack cost ({W} * 2 * 2 attackers = {W}{W}{W}{W}).
    let mut def = mtg_witness::lower_tiers(PROPAGANDA, Tiers::EXECUTES);
    for a in &mut def.static_abilities {
        if let StaticEffect::Rule {
            rule: StaticRule::DeclarationCost {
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
    assert_eq!(
        g.quote_declaration_cost(PlayerId(0), &both).unwrap().mana,
        four
    );
    g.reply(&d, both);
    assert!(matches!(&Driver::request(&mut g, 1).shape, Shape::Pay { cost, .. } if *cost == four));
    exec(&mut g, "recover; pay 2..=5; recover");
    assert_eq!(attacking(&g), bears);
}

#[test]
fn declaration_costs_follow_the_chosen_creatures() {
    // CR 107.4f, 119.4, 508.1h: one symbol for the player and one for
    // their planeswalker. An attacker at another player costs nothing.
    let mut g = setup(
        &[ANNEX, super::planeswalker::JACE],
        "0H Norn's Annex; 0B Plains*3; 0B Jace Beleren; 1B Grizzly Bears*3; 1B Plains; libs Plains*6",
    );
    exec(
        &mut g,
        "cast 0; hyb life,life; pay 1..=3; settle_stack; chk life 0=36; to_main 1; to Attackers",
    );
    let d = g.req();
    let Answer::Pick { mut picks } =
        d.attack(vec![(g.obj(5), PlayerId(0)), (g.obj(7), PlayerId(2))])
    else {
        unreachable!()
    };
    picks[1] = vec![d.index(&Candidate::Object { object: g.obj(4) }).unwrap()];
    g.reply(&d, Answer::Pick { picks });
    exec(
        &mut g,
        "req; chk reason=1:ManaCostChoices; restore; hyb W,life; pay 8; chk mana 1=-; chk life 1=38",
    );
    assert_eq!(attacking(&g), [g.obj(5), g.obj(6), g.obj(7)]);

    // Paying every symbol with life still requires the payment window.
    let mut g = setup(&[ANNEX], "0B Grizzly Bears; 1B Norn's Annex");
    exec(&mut g, "atk 0->1; hyb life; finish; chk life 0=38");
    assert_eq!(attacking(&g), [g.obj(0)]);

    // CR 509.1d–g: one blocker covers two attackers. The unpaid attempt
    // returns to the same defender. The Archangel is tapped next turn.
    let mut g = setup(
        &[ARCHANGEL, r7!("5c92f375-ae6a-4be5-a499-ab87d6bdc49b")],
        "0B Archangel of Tithes; 0B Grizzly Bears*2; 1B Palace Guard; 1B Plains; 1B Grizzly Bears; libs Plains*6",
    );
    exec(
        &mut g,
        "atk 0->1,1->1,2->1; blk 3->1,3->2; req; chk reason=1:Mana; recover; finish_undo; req; chk reason=1:Blockers; blk 3->1,3->2; pay 4; chk mana 1=-; to_choice; dmg_dist 1=1,2=0; to_main 1; atk 5->0; req; chk reason=Priority",
    );
    assert_eq!(attacking(&g), [g.obj(5)]);

    let mut g = setup(
        &[ARCHANGEL],
        "0B Grizzly Bears; 0B Plains; 1B Archangel of Tithes",
    );
    exec(&mut g, "atk 0->1; req; chk reason=0:Mana");
    for exit in [true, false] {
        let d = g.req();
        let seen = crate::checked_decision_labels(&g, &d);
        assert!(!d.cancel);
        assert_eq!(
            seen.decision_context.unwrap().production.unwrap().exit,
            exit
        );
        if exit {
            exec(&mut g, "mana 1");
        }
    }
    exec(&mut g, "finish; chk mana 0=-");
    assert_eq!(attacking(&g), [g.obj(0)]);
}
