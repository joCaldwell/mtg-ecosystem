//! CR 301.7, 302.6, 702.122: Vehicles use the stack and retain their
//! printed power and toughness while animated by Crew.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec, setup};

const FERRY: &str = mtg_witness::record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");

#[test]
fn crew_checks_total_power_and_uses_the_stack() {
    let reason = Reason::ChosenObjectCost {
        action: CostChoiceAction::Tap,
    };
    for (crew, casts, count, ferry_lands, enough_power) in [
        (
            "0H Llanowar Elves",
            &["cast 1; pay 2; settle"][..],
            1,
            "3,4,5,6,7",
            false,
        ),
        (
            "0H Grizzly Bears",
            &["cast 1; pay 2,3; settle"][..],
            1,
            "4,5,6,7,8",
            true,
        ),
        (
            "0H Llanowar Elves*2",
            &["cast 1; pay 3; settle", "cast 2; pay 4; settle"][..],
            2,
            "5,6,7,8,9",
            true,
        ),
    ] {
        for sick in [false, true] {
            let zone = if sick { 'H' } else { 'B' };
            let mut g = setup(
                &[FERRY],
                &format!("0{zone} Skybox Ferry; {crew}; 0B Forest*7; libs Island*8"),
            );
            let members: Vec<_> = (1..=count)
                .zip(casts)
                .map(|(card, cast)| {
                    check(&g, &format!("can_cast {card}=y"));
                    exec(&mut g, cast);
                    let member = g.obj(card);
                    assert!(!g.current(member).unwrap().attack_ready);
                    member
                })
                .collect();
            if sick {
                check(&g, "pt 0=4/4");
                exec(&mut g, &format!("cast 0; pay {ferry_lands}; settle"));
            }
            check(
                &g,
                if enough_power {
                    "no_pt 0=y; can_act 0=y"
                } else {
                    "no_pt 0=y; can_act 0=n"
                },
            );
            if !enough_power {
                continue;
            }

            exec(&mut g, "act 0");
            for (index, &object) in members.iter().rev().enumerate() {
                let decision = g.expect_decision(0, reason.clone());
                assert_eq!(decision.objects_offered(), members[..members.len() - index]);
                assert!(
                    g.respond(
                        decision.player,
                        decision.id,
                        Answer::Pick {
                            picks: vec![vec![]]
                        }
                    )
                    .is_err()
                );
                Driver::pick_object(&mut g, object);
            }
            pick(&mut g, 0, reason.clone(), &[]);
            g.expect_decision(0, Reason::Priority);
            assert!(members.iter().all(|id| g.current(*id).unwrap().tapped));
            assert_eq!(g.characteristics(g.obj(0)).unwrap().power, None);
            exec(&mut g, "settle");
            check(&g, "has_type 0=Creature; has_type 0=Artifact; pt 0=4/4");

            exec(&mut g, "to Attackers");
            let vehicle = g.obj(0);
            assert_eq!(g.req().subjects().contains(&vehicle), !sick);
            exec(
                &mut g,
                if sick {
                    "atk -; next_turn; restore"
                } else {
                    "atk 0->1; blk -; next_turn; restore"
                },
            );
            assert!(g.state.rules.turn.number > 1);
            check(
                &g,
                if sick {
                    "life 1=40; no_pt 0=y"
                } else {
                    "life 1=36; no_pt 0=y"
                },
            );
            assert!(
                !g.characteristics(vehicle)
                    .unwrap()
                    .has_type(CardKind::Creature)
            );
        }
    }
}
