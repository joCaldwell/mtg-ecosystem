//! CR 306.5b, 606.3–4, 508.1b, 120.3c and 704.5i–j.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::evasion::{checked, game, until};
use mtg_core::testkit::*;

pub(super) const JACE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/cards/cc2b6e58-2d6f-495e-95f3-9496105c4cba.json"
));

fn view(g: &Game, player: u8) -> PermittedView {
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        g.observe(PlayerId(player), Budget::new(u64::MAX))
    else {
        panic!("expected permitted observation");
    };
    observation.view
}

fn resolve(g: &mut Game) -> Decision<Rules> {
    for _ in 0..12 {
        let decision = Driver::request(g, u64::MAX);
        if decision.reason != Reason::Priority || g.state.rules.stack.is_empty() {
            return decision;
        }
        Driver::pass(g);
    }
    panic!("stack did not resolve");
}

fn jace_loyalty(g: &Game, controller: u8) -> Quantity {
    view(g, controller)
        .objects
        .iter()
        .find(|o| {
            o.oracle_id == "cc2b6e58-2d6f-495e-95f3-9496105c4cba" && o.zone == Zone::Battlefield
        })
        .unwrap()
        .loyalty_counters
        .clone()
}

#[test]
fn planeswalker_loyalty_timing_cost_limit_and_restore() {
    let mut g = game(
        &[JACE],
        &[
            ("Jace Beleren", 0, Zone::Hand { owner: PlayerId(0) }),
            ("Island", 0, Zone::Battlefield),
            ("Island", 0, Zone::Battlefield),
            ("Island", 0, Zone::Battlefield),
        ],
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    let d = resolve(&mut g);
    assert_eq!(jace_loyalty(&g, 0), 3.into());
    let object = Driver::object(&g, 0);
    let action = |ability| Candidate::Action {
        action: Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: ability },
        },
    };
    assert!(d.index(&action(0)).is_some());
    assert!(d.index(&action(1)).is_some());
    assert!(d.index(&action(2)).is_none());
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 1 },
        },
    );
    let d = Driver::request(&mut g, u64::MAX);
    let answer = d
        .pick_one(&Candidate::Player {
            player: PlayerId(0),
        })
        .unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    let d = resolve(&mut g);
    assert_eq!(jace_loyalty(&g, 0), 2.into());
    assert!(d.index(&action(0)).is_none());
    assert!(d.index(&action(1)).is_none());
    checked(&g);
}

#[test]
fn planeswalker_defender_loses_loyalty_and_dies() {
    let mut g = game(
        &[JACE],
        &[
            ("Grizzly Bears", 0, Zone::Battlefield),
            ("Grizzly Bears", 0, Zone::Battlefield),
            ("Jace Beleren", 1, Zone::Battlefield),
        ],
    );
    let jace = Driver::object(&g, 2);
    let d = until(&mut g, &Reason::Attackers);
    let target = d
        .index(&Candidate::Object {
            object: Driver::object(&g, 2),
        })
        .unwrap();
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![target], vec![target]],
        },
    )
    .unwrap();
    let d = until(&mut g, &Reason::Blockers);
    g.respond(d.player, d.id, d.block(vec![])).unwrap();
    for _ in 0..16 {
        let d = Driver::request(&mut g, u64::MAX);
        let view = view(&g, 1);
        if view.objects.iter().any(|o| {
            o.oracle_id == "cc2b6e58-2d6f-495e-95f3-9496105c4cba"
                && o.zone == (Zone::Graveyard { owner: PlayerId(1) })
        }) {
            let cause = g
                .trace()
                .records
                .iter()
                .find_map(|record| {
                    let EvidenceRecord::Batch { batch } = &record.record else {
                        return None;
                    };
                    batch.occurrences.iter().find_map(|occurrence| {
                        matches!(
                            occurrence.actual,
                            EventFacts {
                                damage: Some(DamageSettlement { .. }),
                                ..
                            }
                        )
                        .then(|| {
                            occurrence.counter_changes.iter().find(|change| {
                                change.holder
                                    == (CounterHolder::Permanent {
                                        object: jace,
                                        controller: PlayerId(1),
                                    })
                            })
                        })
                        .flatten()
                    })
                })
                .expect("combat damage loyalty removal");
            assert_eq!(cause.counter, mtg_contracts::kir::CounterKind::Loyalty);
            assert_eq!(
                (cause.previous.clone(), cause.current.clone()),
                (3.into(), 0.into())
            );
            assert_eq!(view.players[1].life, 40.into());
            checked(&g);
            return;
        }
        g.respond(
            d.player,
            d.id,
            d.select(Candidate::Action {
                action: Action::Pass,
            }),
        )
        .unwrap();
    }
    panic!("combat did not put the planeswalker into its owner's graveyard");
}

#[test]
fn planeswalker_legend_choice_keeps_one_copy() {
    let mut g = game(
        &[JACE],
        &[
            ("Jace Beleren", 0, Zone::Battlefield),
            ("Jace Beleren", 0, Zone::Hand { owner: PlayerId(0) }),
            ("Island", 0, Zone::Battlefield),
            ("Island", 0, Zone::Battlefield),
            ("Island", 0, Zone::Battlefield),
        ],
    );
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3, 4]);
    let d = resolve(&mut g);
    assert!(matches!(d.reason, Reason::LegendRule { .. }));
    let keep = Driver::object(&g, 1);
    Driver::pick_object(&mut g, keep);
    Driver::request(&mut g, u64::MAX);
    assert_eq!(jace_loyalty(&g, 0), 3.into());
    checked(&g);
}

const RESCUE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/cards/f0ae687a-7222-4521-a514-ba10373fed7e.json"
));

fn attack_planeswalker(g: &mut Game, card: u32) {
    let d = until(g, &Reason::Attackers);
    let target = d
        .index(&Candidate::Object {
            object: Driver::object(g, card),
        })
        .unwrap();
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![target]],
        },
    )
    .unwrap();
}

fn priority_at(g: &mut Game, step: TurnStep) {
    for _ in 0..16 {
        let d = Driver::request(g, u64::MAX);
        assert_eq!(d.reason, Reason::Priority);
        if g.state.rules.turn.step == step {
            return;
        }
        Driver::pass(g);
    }
    panic!("no priority at {step:?}");
}

fn rescue(g: &mut Game, spell: u32, target: u32, land: u32) {
    Driver::cast(g, CardId(spell));
    let target = Driver::object(g, target);
    Driver::pick_object(g, target);
    Driver::pay(g, &[land]);
    resolve(g);
}

// CR 509.3g, 506.4c: removal of the attacked permanent doesn't undo the
// attack or change the defending player who discards at resolution.
// CR 702.19b, 506.4c: a legal blocker receives lethal before excess reaches the
// attacked planeswalker. Its departure gives no excess to the defending player.
#[test]
fn planeswalker_trample_excess_follows_the_attacked_permanent() {
    for removed in [false, true] {
        let mut g = game(
            &[JACE, RESCUE],
            &[
                ("Colossal Dreadmaw", 0, Zone::Battlefield),
                ("Jace Beleren", 1, Zone::Battlefield),
                ("Grizzly Bears", 1, Zone::Battlefield),
                ("Rescue", 1, Zone::Hand { owner: PlayerId(1) }),
                ("Island", 1, Zone::Battlefield),
            ],
        );
        attack_planeswalker(&mut g, 1);
        let d = until(&mut g, &Reason::Blockers);
        let attacker = Driver::object(&g, 0);
        let defender = Driver::object(&g, 1);
        let blocker = Driver::object(&g, 2);
        g.respond(d.player, d.id, d.block(vec![(blocker, attacker)]))
            .unwrap();
        if removed {
            Driver::pass(&mut g);
            rescue(&mut g, 3, 1, 4);
        } else {
            let d = until(
                &mut g,
                &Reason::CombatDamage {
                    source: attacker,
                    power: 6.into(),
                },
            );
            assert!(
                d.candidates
                    .iter()
                    .all(|c| matches!(c, Candidate::Object { .. }))
            );
            assert!(
                g.respond(
                    d.player,
                    d.id,
                    d.damage_to(vec![(blocker, 1.into()), (defender, 5.into())])
                )
                .is_err()
            );
            g.respond(
                d.player,
                d.id,
                d.damage_to(vec![(blocker, 4.into()), (defender, 2.into())]),
            )
            .unwrap();
        }
        priority_at(&mut g, TurnStep::CombatDamage);
        assert_eq!(view(&g, 1).players[1].life, 40.into());
        assert_eq!(
            g.state.rules.objects[&CardId(2)].zone,
            Zone::Graveyard { owner: PlayerId(1) }
        );
        if !removed {
            assert_eq!(jace_loyalty(&g, 1), 1.into());
        }
        checked(&g);
    }
}

// CR 701.34a: loyalty is one of the counter kinds proliferate can add.
#[test]
fn planeswalker_loyalty_is_proliferated_once() {
    let plan = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/cards/2fc6de19-9d04-422b-90bc-eee2f9f8c84c.json"
    ));
    let mut g = game(
        &[JACE, plan],
        &[
            ("Jace Beleren", 0, Zone::Battlefield),
            ("Contentious Plan", 0, Zone::Hand { owner: PlayerId(0) }),
            ("Island", 0, Zone::Battlefield),
            ("Island", 0, Zone::Battlefield),
        ],
    );
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3]);
    let jace = Driver::object(&g, 0);
    crate::proliferate(&mut g, 0, &[(jace, true)], None);
    resolve(&mut g);
    assert_eq!(jace_loyalty(&g, 0), 4.into());
    assert!(view(&g, 0).objects.iter().all(|o| {
        o.counters
            .iter()
            .all(|counter| counter.kind != mtg_contracts::kir::CounterKind::Loyalty)
    }));
    checked(&g);
}

// CR 702.105a: a planeswalker's controller is a defending player, but an
// attack on their planeswalker does not trigger dethrone.
