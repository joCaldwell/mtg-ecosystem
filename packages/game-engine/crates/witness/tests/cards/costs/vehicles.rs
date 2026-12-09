//! CR 301.7, 302.6, 702.122: Vehicles use the stack and retain their
//! printed power and toughness while animated by Crew.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const FERRY: &str = mtg_witness::record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");

#[test]
fn crew_checks_total_power_and_uses_the_stack() {
    let reason = Reason::ChosenObjectCost {
        action: CostChoiceAction::Tap,
    };
    for crew in [
        &["Llanowar Elves"][..],
        &["Grizzly Bears"][..],
        &["Llanowar Elves", "Llanowar Elves"][..],
    ] {
        for sick_vehicle in [false, true] {
            let mut b = board(&[(FERRY, Some(Tiers::EXECUTES))]).permanent_or_hand(
                "Skybox Ferry",
                0,
                0,
                sick_vehicle,
            );
            for name in crew {
                b = b.hand(0, name);
            }
            let lands = crew.len() as u32 + 1;
            b = b.battlefield_n(0, "Forest", 7);
            let mut g = Game::new(b.libraries("Island", 8).prepare());
            let mut next_land = lands;
            let members: Vec<_> = crew
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    let card = index as u32 + 1;
                    let cost = if *name == "Grizzly Bears" { 2 } else { 1 };
                    let d = g.req();
                    assert!(
                        d.candidates.contains(&Candidate::Action {
                            action: Action::Cast { card: g.obj(card) }
                        }),
                        "{name} {card}: {d:?}"
                    );
                    Driver::cast(&mut g, CardId(card));
                    Driver::pay(&mut g, &(next_land..next_land + cost).collect::<Vec<_>>());
                    next_land += cost;
                    g.settle_and_recover();
                    let member = g.obj(card);
                    assert!(!g.current(member).unwrap().attack_ready);
                    member
                })
                .collect();
            if sick_vehicle {
                let printed = g.characteristics(g.obj(0)).unwrap();
                assert_eq!(
                    (printed.power, printed.toughness),
                    (Some(4.into()), Some(4.into()))
                );
                g.play_spell(0)
                    .pay(&(next_land..next_land + 5).collect::<Vec<_>>())
                    .to_priority();
                g.settle_and_recover();
            }
            let vehicle = g.obj(0);
            let uncrewed = g.characteristics(vehicle).unwrap();
            assert_eq!((uncrewed.power, uncrewed.toughness), (None, None));
            let activation = Action::ActivateAbility {
                object: vehicle,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            };
            let offered = g.priority_actions();
            if crew == ["Llanowar Elves"] {
                assert!(!offered.contains(&activation));
                continue;
            }
            assert!(offered.contains(&activation));
            Driver::action(&mut g, activation);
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
            assert_eq!(g.characteristics(vehicle).unwrap().power, None);
            g.settle_and_recover();
            let c = g.characteristics(vehicle).unwrap();
            assert!(c.has_type(CardKind::Creature) && c.has_type(CardKind::Artifact));
            assert_eq!((c.power, c.toughness), (Some(4.into()), Some(4.into())));

            for _ in 0..64 {
                let d = g.req();
                if g.state.rules.turn.number > 1 {
                    break;
                }
                let answer = match d.reason {
                    Reason::Priority => default_answer(&d),
                    Reason::Attackers => {
                        assert_eq!(d.subjects().contains(&vehicle), !sick_vehicle);
                        let attackers = if sick_vehicle {
                            vec![]
                        } else {
                            vec![(vehicle, PlayerId(1))]
                        };
                        d.attack(attackers)
                    }
                    Reason::Blockers => d.block(vec![]),
                    other => panic!("unexpected decision {other:?}"),
                };
                g.reply(&d, answer);
            }
            assert!(g.state.rules.turn.number > 1);
            assert_eq!(g.life(1), if sick_vehicle { 40.into() } else { 36.into() });
            let c = g.characteristics(vehicle).unwrap();
            assert!(!c.has_type(CardKind::Creature));
            assert_eq!((c.power, c.toughness), (None, None));
            assert_restorable(&g);
        }
    }
}
