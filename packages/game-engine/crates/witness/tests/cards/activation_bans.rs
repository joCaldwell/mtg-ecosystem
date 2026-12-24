//! CR 101.2, 602.5, 605.1a, 606.3: static activation bans across priority, payment advice, planner, loyalty, and aura host.
use mtg_contracts::kir::Tiers;
use mtg_core::mana_advice::{PaymentAdvice, payment_advice, plan_for};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const NULL_ROD: &str = record!("2f83ca86-e23d-40f7-8085-6928d8cfef9b");
const DAMPING_MATRIX: &str = record!("10403a8c-2534-421e-8809-5fc019623452");
const ARREST: &str = record!("81728b98-8cf9-4734-a318-69184bb4d15c");
const CLARION_CONQUEROR: &str = record!("f1266a1b-bae6-4ded-b4d5-7586a5b6c5d0");
const LINVALA: &str = record!("88dadc31-dfac-41b3-bf2a-65fa89e3c16d");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");

fn visible<'a>(o: &'a Observation, name: &str) -> Vec<&'a VisibleObject> {
    o.view
        .objects
        .iter()
        .filter(|obj| {
            obj.zone == Zone::Battlefield
                && obj
                    .names
                    .as_ref()
                    .is_some_and(|ns| ns.iter().any(|n| n == name))
        })
        .collect()
}

fn planned(g: &Game, generic: u64, colored: Vec<Color>) -> Option<Vec<String>> {
    let o = g.observe_seat(0);
    let plan = plan_for(
        &g.prepared.catalog,
        &o.view,
        &ManaCost::new(Quantity::from_u64(generic), colored),
        None,
    )?;
    Some(
        plan.iter()
            .map(|s| {
                o.view
                    .objects
                    .iter()
                    .find(|obj| obj.handle == s.source)
                    .and_then(|obj| obj.names.as_ref()?.first().cloned())
                    .unwrap()
            })
            .collect(),
    )
}

#[test]
fn static_activation_bans_cover_priority_advice_planner_loyalty_and_aura_hosts() {
    mtg_witness::lower_tiers(LINVALA, Tiers::EXECUTES);
    mtg_witness::lower_tiers(CLARION_CONQUEROR, Tiers::EXECUTES);

    // Null Rod: blocks artifact mana in priority, payment sources, payment_advice, and planner; basic land unaffected.
    for (rod, src) in [(false, ""), (true, "; 1B Null Rod")] {
        let mut g = setup(
            &[NULL_ROD],
            &format!("profile=activation-bans; 0H Grizzly Bears; 0B Sol Ring; 0B Forest{src}"),
        );
        let ring = g.obj(1);
        assert_restorable(&g);
        assert_recoverable_pending(&g);
        check(
            &g,
            &format!("can_mana 1={}; can_mana 2=y", if rod { "n" } else { "y" }),
        );
        check(&g, &format!("stopped 0={}", if rod { "-/1" } else { "-" }));
        let o = g.observe_seat(0);
        assert_eq!(
            (
                visible(&o, "Sol Ring")[0].activation_ban,
                visible(&o, "Forest")[0].activation_ban
            ),
            (rod.then_some(VisibleActivationBan::All), None)
        );
        if rod {
            assert!(
                planned(&g, 2, vec![]).is_none()
                    && planned(&g, 1, vec![]) == Some(vec!["Forest".into()])
            );
        } else {
            assert!(
                planned(&g, 2, vec![])
                    .unwrap()
                    .iter()
                    .any(|n| n == "Sol Ring")
            );
        }
        exec(&mut g, "cast 0");
        let d = g.req();
        let Shape::Pay {
            step: PayStep::Produce { sources, .. },
            ..
        } = &d.shape
        else {
            panic!("pay")
        };
        assert_eq!(
            d.index(&Candidate::Action {
                action: Action::ActivateMana { object: ring }
            })
            .is_some_and(|i| sources.iter().any(|s| s.candidate == i)),
            !rod
        );
        assert_restorable(&g);
        assert_recoverable_pending(&g);
        let o = g.observe_seat(0);
        let ring_h = &visible(&o, "Sol Ring")[0].handle;
        match payment_advice(&g.prepared.catalog, &o) {
            Some(PaymentAdvice::Plan { activations, .. }) => {
                assert!(!rod && activations.iter().any(|s| &s.source == ring_h))
            }
            None => assert!(rod),
            o => panic!("unexpected {o:?}"),
        }
    }

    // Damping Matrix: leaves mana abilities (planner + activation), stops non-mana artifact/creature abilities.
    for (matrix, src) in [(false, ""), (true, "; 1B Damping Matrix")] {
        let mut g = setup(
            &[DAMPING_MATRIX],
            &format!(
                "profile=activation-bans; 0B Llanowar Elves; 0B Kamahl, Pit Fighter; 0B Icy Manipulator; 0B Sol Ring{src}"
            ),
        );
        assert_restorable(&g);
        assert_recoverable_pending(&g);
        let a = if matrix { "n" } else { "y" };
        check(
            &g,
            &format!("can_mana 0=y; can_mana 3=y; can_act 1={a}; can_act 2={a}"),
        );
        let stopped = if matrix { "-/1,2" } else { "-" };
        check(&g, &format!("stopped 0={stopped}"));
        let o = g.observe_seat(0);
        for name in ["Llanowar Elves", "Kamahl, Pit Fighter", "Sol Ring"] {
            assert_eq!(
                visible(&o, name)[0].activation_ban,
                matrix.then_some(VisibleActivationBan::NonMana)
            );
        }
        let mut plan = planned(&g, 2, vec![Color::G]).unwrap();
        plan.sort();
        assert_eq!(plan, ["Llanowar Elves", "Sol Ring"]);
        exec(
            &mut g,
            "mana 0; req; chk reason=Priority; chk mana 0=G:1; restore",
        );
        assert_recoverable_pending(&g);
    }

    // Clarion Conqueror: stops Jace loyalty abilities plus artifact/creature mana abilities.
    for (conq, src) in [(false, ""), (true, "; 1B Clarion Conqueror")] {
        let mut g = setup(
            &[CLARION_CONQUEROR, JACE],
            &format!(
                "any; profile=activation-bans; 0H Jace Beleren; 0B Island*3; 0B Sol Ring; 0B Llanowar Elves{src}"
            ),
        );
        exec(&mut g, "play 0 pay=1..=3; restore");
        assert_recoverable_pending(&g);
        let y = if conq { "n" } else { "y" };
        check(
            &g,
            &format!("can_act 0.0={y}; can_act 0.1={y}; can_mana 4={y}; can_mana 5={y}"),
        );
        let o = g.observe_seat(0);
        for name in ["Jace Beleren", "Sol Ring", "Llanowar Elves"] {
            assert_eq!(
                visible(&o, name)[0].activation_ban,
                conq.then_some(VisibleActivationBan::All)
            );
        }
        assert_eq!(planned(&g, 1, vec![]).is_some(), !conq);
    }

    // Arrest: stops enchanted creature's mana ability; second Llanowar Elves stays usable.
    let mut g = setup(
        &[ARREST],
        "profile=activation-bans; 0H Arrest; 0B Llanowar Elves*2; 0B Plains*3",
    );
    assert_eq!(
        planned(&g, 0, vec![Color::G, Color::G]).map(|p| p.len()),
        Some(2)
    );
    exec(
        &mut g,
        "play 0 t=1; restore; chk can_mana 1=n; chk can_mana 2=y",
    );
    assert_recoverable_pending(&g);
    let o = g.observe_seat(0);
    let mut bans: Vec<_> = visible(&o, "Llanowar Elves")
        .iter()
        .map(|e| e.activation_ban)
        .collect();
    bans.sort();
    assert!(
        bans == [None, Some(VisibleActivationBan::All)]
            && planned(&g, 0, vec![Color::G]) == Some(vec!["Llanowar Elves".into()])
            && planned(&g, 0, vec![Color::G, Color::G]).is_none()
    );
    exec(&mut g, "recover");
}
