//! CR 301.7, 302.6, 702.122: Vehicles crew total power, stack timing, summoning sickness, and cleanup reversion.
use super::*;
use mtg_witness::{check, exec, record, setup};

const FERRY: &str = record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");

#[test]
fn crew_checks_total_power_uses_stack_and_obeys_summoning_sickness() {
    let reason = Reason::ChosenObjectCost {
        action: CostChoiceAction::Tap,
    };
    for (crew, casts, count, ferry_lands, enough) in [
        (
            "0H Llanowar Elves",
            &["cast 1; pay 2; settle"][..],
            1,
            "3..=7",
            false,
        ),
        (
            "0H Grizzly Bears",
            &["cast 1; pay 2..=3; settle"],
            1,
            "4..=8",
            true,
        ),
        (
            "0H Llanowar Elves*2",
            &["cast 1; pay 3; settle", "cast 2; pay 4; settle"],
            2,
            "5..=9",
            true,
        ),
    ] {
        for sick in [false, true] {
            let mut g = setup(
                &[FERRY],
                &format!(
                    "0{} Skybox Ferry; {crew}; 0B Forest*7; libs Island*8",
                    if sick { 'H' } else { 'B' }
                ),
            );
            let members: Vec<_> = (1..=count)
                .zip(casts)
                .map(|(c, step)| {
                    check(&g, &format!("can_cast {c}=y"));
                    exec(&mut g, step);
                    let m = g.obj(c);
                    assert!(!g.current(m).unwrap().attack_ready);
                    m
                })
                .collect();
            if sick {
                exec(
                    &mut g,
                    &format!("chk pt 0=4/4; cast 0; pay {ferry_lands}; settle"),
                );
            }
            check(
                &g,
                if enough {
                    "no_pt 0=y; can_act 0=y"
                } else {
                    "no_pt 0=y; can_act 0=n"
                },
            );
            if !enough {
                continue;
            }
            exec(&mut g, "act 0");
            for (idx, &obj) in members.iter().rev().enumerate() {
                let d = g.expect_decision(0, reason.clone());
                assert!(
                    d.objects_offered() == members[..members.len() - idx]
                        && g.respond(
                            d.player,
                            d.id,
                            Answer::Pick {
                                picks: vec![vec![]]
                            }
                        )
                        .is_err()
                );
                Driver::pick_object(&mut g, obj);
            }
            pick(&mut g, 0, reason.clone(), &[]);
            g.expect_decision(0, Reason::Priority);
            assert!(
                members.iter().all(|id| g.current(*id).unwrap().tapped)
                    && g.characteristics(g.obj(0)).unwrap().power.is_none()
            );
            exec(
                &mut g,
                "settle; chk has_type 0=Creature; chk has_type 0=Artifact; chk pt 0=4/4; to Attackers",
            );
            let vehicle = g.obj(0);
            assert_eq!(g.req().subjects().contains(&vehicle), !sick);
            exec(
                &mut g,
                if sick {
                    "atk -; next_turn; restore; chk life 1=40; chk no_pt 0=y"
                } else {
                    "atk 0->1; blk -; next_turn; restore; chk life 1=36; chk no_pt 0=y"
                },
            );
            assert!(
                g.turn().number > 1
                    && !g
                        .characteristics(vehicle)
                        .unwrap()
                        .has_type(CardKind::Creature)
            );
        }
    }
}
