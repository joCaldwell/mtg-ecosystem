//! CR 602.5, 605.1a, 101.2: a static rule that forbids activating the
//! activated abilities of the permanents it affects. The ban reads current
//! characteristics, control and attachment, covers granted and intrinsic
//! mana abilities, and applies on the battlefield only (CR 109.2).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{ActivationBan, Tiers};
use mtg_core::mana_advice::{PaymentAdvice, payment_advice, plan_for};
use mtg_core::testkit::*;

use mtg_witness::{check, exec, record, setup};

const NULL_ROD: &str = record!("2f83ca86-e23d-40f7-8085-6928d8cfef9b");
const DAMPING_MATRIX: &str = record!("10403a8c-2534-421e-8809-5fc019623452");
const ARREST: &str = record!("81728b98-8cf9-4734-a318-69184bb4d15c");
const CLARION_CONQUEROR: &str = record!("f1266a1b-bae6-4ded-b4d5-7586a5b6c5d0");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");

const P0: PlayerId = PlayerId(0);

fn actions(g: &mut Game) -> Vec<Action<Rules>> {
    let actions = g.priority_actions();
    assert_restorable(g);
    assert_recoverable_pending(g);
    actions
}

fn mana(object: ObjectId) -> Action<Rules> {
    Action::ActivateMana { object }
}

fn ability(object: ObjectId, index: u32) -> Action<Rules> {
    Action::ActivateAbility {
        object,
        ability: ActivatedAbilityIdentity::Printed { index },
    }
}

fn visible<'a>(o: &'a Observation, name: &str) -> Vec<&'a VisibleObject> {
    o.view
        .objects
        .iter()
        .filter(|object| {
            object.zone == Zone::Battlefield
                && object
                    .names
                    .as_ref()
                    .is_some_and(|names| names.iter().any(|n| n == name))
        })
        .collect()
}

/// The planner's plan for `cost` from seat 0's view, as source names.
fn planned(g: &Game, generic: u64, colored: Vec<Color>) -> Option<Vec<String>> {
    let o = g.observe_seat(P0.0);
    let cost = mtg_contracts::ManaCost {
        generic: Quantity::from_u64(generic),
        colored,
    };
    let plan = plan_for(&g.prepared.catalog, &o.view, &cost, None)?;
    Some(
        plan.iter()
            .map(|step| {
                o.view
                    .objects
                    .iter()
                    .find(|object| object.handle == step.source)
                    .and_then(|object| object.names.as_ref()?.first().cloned())
                    .unwrap()
            })
            .collect(),
    )
}

/// Null Rod: "Activated abilities of artifacts can't be activated." Sol Ring
/// is not offered at priority, is not a source while paying, and neither the
/// live payment advice nor the planner names it. A basic land is not an
/// artifact and keeps its intrinsic mana.
#[test]
fn null_rod_stops_an_artifacts_mana_by_hand_in_advice_and_in_the_planner() {
    for raw in [
        record!("88dadc31-dfac-41b3-bf2a-65fa89e3c16d"), // Linvala, Keeper of Silence
        record!("6225a704-430a-4f56-ad87-0e8d87f285f5"), // Cursed Totem
    ] {
        mtg_witness::lower_tiers(raw, Tiers::EXECUTES);
    }
    for (rod, source) in [(false, ""), (true, "; 1B Null Rod")] {
        let mut g = setup(
            &[NULL_ROD],
            &format!("profile=activation-bans; 0H Grizzly Bears; 0B Sol Ring; 0B Forest{source}"),
        );
        let (ring, forest) = (g.obj(1), g.obj(2));
        let offered = actions(&mut g);
        assert_eq!(offered.contains(&mana(ring)), !rod);
        assert!(offered.contains(&mana(forest)));
        let o = g.observe_seat(P0.0);
        assert_eq!(
            visible(&o, "Sol Ring")[0].activation_ban,
            rod.then_some(ActivationBan::All)
        );
        assert_eq!(visible(&o, "Forest")[0].activation_ban, None);
        let ring_plan = planned(&g, 2, vec![]);
        if rod {
            assert_eq!(ring_plan, None, "one Forest cannot pay {{2}}");
            assert_eq!(planned(&g, 1, vec![]), Some(vec!["Forest".into()]));
        } else {
            assert!(ring_plan.unwrap().iter().any(|name| name == "Sol Ring"));
        }

        // Paying for Grizzly Bears: Sol Ring is a source only without the Rod.
        exec(&mut g, "cast 0");
        let d = g.req();
        let Shape::Pay {
            step: PayStep::Produce { sources },
            ..
        } = &d.shape
        else {
            panic!("expected a payment, got {:?}", d.shape);
        };
        let offered_ring = d
            .index(&Candidate::Action { action: mana(ring) })
            .is_some_and(|i| sources.contains(&i));
        assert_eq!(offered_ring, !rod);
        assert_restorable(&g);
        assert_recoverable_pending(&g);
        let o = g.observe_seat(P0.0);
        let ring_handle = &visible(&o, "Sol Ring")[0].handle;
        match payment_advice(&g.prepared.catalog, &o) {
            Some(PaymentAdvice::Plan { activations, .. }) => {
                assert!(!rod, "Forest alone cannot pay {{1}}{{G}}");
                assert!(activations.iter().any(|step| &step.source == ring_handle));
            }
            None => assert!(rod),
            Some(other) => panic!("unexpected advice {other:?}"),
        }
    }
}

/// Damping Matrix: "Activated abilities of artifacts and creatures can't be
/// activated unless they're mana abilities." Llanowar Elves and Sol Ring
/// still make mana and the planner still uses them; Kamahl's and Icy
/// Manipulator's non-mana abilities are not offered. The Elves' mana
/// ability activates and adds {G}.
#[test]
fn damping_matrix_leaves_mana_abilities_and_stops_the_rest() {
    for (matrix, source) in [(false, ""), (true, "; 1B Damping Matrix")] {
        let mut g = setup(
            &[DAMPING_MATRIX],
            &format!(
                "profile=activation-bans; 0B Llanowar Elves; 0B Kamahl, Pit Fighter; \
                 0B Icy Manipulator; 0B Sol Ring{source}"
            ),
        );
        let [elves, kamahl, icy, ring] = [0, 1, 2, 3].map(|i| g.obj(i));
        let offered = actions(&mut g);
        assert!(offered.contains(&mana(elves)));
        assert!(offered.contains(&mana(ring)));
        assert_eq!(offered.contains(&ability(kamahl, 0)), !matrix);
        assert_eq!(offered.contains(&ability(icy, 0)), !matrix);
        let o = g.observe_seat(P0.0);
        for name in ["Llanowar Elves", "Kamahl, Pit Fighter", "Sol Ring"] {
            assert_eq!(
                visible(&o, name)[0].activation_ban,
                matrix.then_some(ActivationBan::NonMana),
                "{name}"
            );
        }
        let mut plan = planned(&g, 2, vec![Color::G]).unwrap();
        plan.sort();
        assert_eq!(plan, ["Llanowar Elves", "Sol Ring"]);

        exec(&mut g, "mana 0");
        assert_eq!(g.req().reason, Reason::Priority);
        check(&g, "mana 0=G:1");
        assert_restorable(&g);
        assert_recoverable_pending(&g);
    }
}

/// Clarion Conqueror: "Activated abilities of artifacts, creatures, and
/// planeswalkers can't be activated." Loyalty abilities are activated
/// abilities (CR 606.3), so neither of Jace Beleren's affordable loyalty
/// abilities is offered; Sol Ring's and Llanowar Elves' mana abilities are
/// forbidden too, and the planner finds no source left.
#[test]
fn clarion_conqueror_forbids_loyalty_and_mana_abilities() {
    mtg_witness::lower_tiers(CLARION_CONQUEROR, Tiers::EXECUTES);
    for (conqueror, source) in [(false, ""), (true, "; 1B Clarion Conqueror")] {
        let mut g = setup(
            &[CLARION_CONQUEROR, JACE],
            &format!(
                "any; profile=activation-bans; 0H Jace Beleren; 0B Island*3; 0B Sol Ring; \
                 0B Llanowar Elves{source}"
            ),
        );
        exec(&mut g, "play 0 pay=1,2,3");
        let [jace, ring, elves] = [0, 4, 5].map(|i| g.obj(i));
        let offered = actions(&mut g);
        for index in [0, 1] {
            assert_eq!(
                offered.contains(&ability(jace, index)),
                !conqueror,
                "Jace Beleren loyalty ability {index}"
            );
        }
        assert_eq!(offered.contains(&mana(ring)), !conqueror);
        assert_eq!(offered.contains(&mana(elves)), !conqueror);
        let o = g.observe_seat(P0.0);
        for name in ["Jace Beleren", "Sol Ring", "Llanowar Elves"] {
            assert_eq!(
                visible(&o, name)[0].activation_ban,
                conqueror.then_some(ActivationBan::All),
                "{name}"
            );
        }
        assert_eq!(planned(&g, 1, vec![]).is_some(), !conqueror);
    }
}

/// Arrest: "Enchanted creature can't attack or block, and its activated
/// abilities can't be activated." Its host's mana ability is forbidden and the
/// planner drops it; another Llanowar Elves is untouched.
#[test]
fn arrest_forbids_its_hosts_mana_ability() {
    let mut g = setup(
        &[ARREST],
        "profile=activation-bans; 0H Arrest; 0B Llanowar Elves*2; 0B Plains*3",
    );
    let (arrested, free) = (g.obj(1), g.obj(2));
    assert_eq!(
        planned(&g, 0, vec![Color::G, Color::G]).map(|plan| plan.len()),
        Some(2)
    );
    exec(&mut g, "play 0 t=1; restore");
    assert_recoverable_pending(&g);
    let offered = actions(&mut g);
    assert!(!offered.contains(&mana(arrested)));
    assert!(offered.contains(&mana(free)));
    let o = g.observe_seat(P0.0);
    let mut bans: Vec<_> = visible(&o, "Llanowar Elves")
        .iter()
        .map(|elves| elves.activation_ban)
        .collect();
    bans.sort();
    assert_eq!(bans, [None, Some(ActivationBan::All)]);
    assert_eq!(
        planned(&g, 0, vec![Color::G]),
        Some(vec!["Llanowar Elves".into()])
    );
    assert_eq!(planned(&g, 0, vec![Color::G, Color::G]), None);
    assert_recoverable((&g).into());
}
