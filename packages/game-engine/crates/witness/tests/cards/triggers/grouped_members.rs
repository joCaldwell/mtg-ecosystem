//! Grouped combat damage preserves each settled hit (CR 510.2, 510.4, 603.2c).
use super::*;
use mtg_contracts::kir::CounterKind;

const HEROES: &str = record!("9f2f12cc-0adb-482d-bbce-05e4ce8850c4");
const VULTURE: &str = record!("c598d97f-fec6-4238-8eed-8051e9541d31");
const SKIRMISHER: &str = record!("0c07d09e-e127-4573-b827-6c50246f7a31");
const JUMP: &str = record!("f7518456-45ed-41d4-bd3c-5aacea28eb35");
const AUTOMATON: &str = record!("d50b1d2e-1825-432a-ab73-068fdc356f50");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const ENSOUL_ARTIFACT: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");

fn advance(
    g: &mut Game,
    quantum: u64,
    attacks: &[(ObjectId, Candidate<Rules>)],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) {
    for _ in 0..256 {
        let d = Driver::request(g, quantum);
        if stop(g, &d) {
            return;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => {
                let Shape::Pick { slots, .. } = &d.shape else {
                    panic!("{d:?}");
                };
                let picks = slots
                    .iter()
                    .map(|slot| {
                        attacks
                            .iter()
                            .find(|(attacker, _)| {
                                slot.subject == d.index(&Candidate::Object { object: *attacker })
                            })
                            .map_or_else(Vec::new, |(_, target)| vec![d.index(target).unwrap()])
                    })
                    .collect();
                Answer::Pick { picks }
            }
            Reason::Blockers => d.block(vec![]),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            _ => panic!("unexpected decision {d:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("combat never reached its stop");
}

fn stack_is_clear(g: &Game, d: &Decision<Rules>) -> bool {
    d.reason == Reason::Priority
        && g.state.rules.stack.is_empty()
        && g.state.rules.pending_triggers.is_empty()
}

fn player(seat: u8) -> Candidate<Rules> {
    Candidate::Player {
        player: PlayerId(seat),
    }
}

fn card(id: ObjectId) -> Candidate<Rules> {
    Candidate::Object { object: id }
}

fn hits(witness: &TriggerEventWitness, seat: u8) -> Vec<(ObjectId, Quantity)> {
    let TriggerEventWitness::Grouped { player, members } = witness else {
        panic!("{witness:?}");
    };
    assert_eq!(*player, Some(PlayerId(seat)));
    members
        .iter()
        .map(|member| {
            let TriggerEventWitness::DamageDealt { damage, .. } = &member.witness else {
                panic!("{member:?}");
            };
            assert_eq!(
                damage.recipient,
                DamageRecipient::Player {
                    player: PlayerId(seat)
                }
            );
            (damage.source.object, damage.amount.clone())
        })
        .collect()
}

fn stacked_hits(g: &Game, source: ObjectId, seat: u8) -> Vec<(ObjectId, Quantity)> {
    let row = g
        .state
        .rules
        .stack
        .iter()
        .find(|row| {
            row.source == Some(source)
                && matches!(&row.kind, StackKind::Triggered {
                    witness: TriggerEventWitness::Grouped { player, .. }, ..
                } if *player == Some(PlayerId(seat)))
        })
        .expect("the grouped trigger on the stack");
    let StackKind::Triggered { witness, .. } = &row.kind else {
        unreachable!();
    };
    hits(witness, seat)
}

fn counters(g: &Game, id: ObjectId) -> Quantity {
    g.current(id)
        .unwrap()
        .counter_count(&CounterKind::PlusOnePlusOne)
}

fn restored(g: &Game) -> Game {
    Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap()
}

/// Exercise invalid event keys and otherwise coherent histories at both
/// positions. A valid shape still needs the accepted-input replay proof.
fn reject_forged_hits(g: &Game, pending: bool) {
    for lie in ["key", "facts", "amount", "omit"] {
        let mut json: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        let rows = if pending {
            &mut json["state"]["pending_triggers"]
        } else {
            &mut json["state"]["stack"]
        };
        let triggered = rows
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find_map(|row| {
                let triggered = if pending { row } else { &mut row["kind"] };
                (triggered["witness"]["members"].as_array()?.len() == 2).then_some(triggered)
            })
            .unwrap();
        let members = triggered["witness"]["members"].as_array_mut().unwrap();
        match lie {
            "key" => members[1]["id"] = members[0]["id"].clone(),
            "facts" => {
                let first = members[0]["witness"].clone();
                members[1]["witness"]["match_source"] = first["match_source"].clone();
                members[1]["witness"]["damage"]["source"] = first["damage"]["source"].clone();
            }
            "amount" => {
                members[1]["witness"]["damage"]["amount"] =
                    serde_json::to_value(Quantity::from(7)).unwrap();
            }
            "omit" => {
                members.pop();
            }
            _ => unreachable!(),
        }
        // Keep the existing occurrence amount binding coherent with the
        // forged witness so accepted-input replay must catch the edit.
        let mut total = Quantity::zero();
        for member in members {
            let amount = serde_json::from_value(member["witness"]["damage"]["amount"].clone())
                .expect("each hit has a quantity");
            total.add(&amount);
        }
        triggered["binding"]["amounts"]["occurrence"] = serde_json::to_value(total).unwrap();
        let decoded: Snapshot = serde_json::from_value(json.clone()).unwrap();
        let mut structural = g.fork();
        structural.state = decoded.state;
        if lie == "key" || (pending && matches!(lie, "facts" | "omit")) {
            assert!(
                structural.validate_trigger_state().is_err(),
                "pending={pending}, lie={lie}"
            );
        } else {
            structural
                .validate_trigger_state()
                .unwrap_or_else(|err| panic!("pending={pending}, lie={lie}: {err}"));
        }
        json["state_sha256"] = structural.state_digest().unwrap().into();
        assert!(
            Game::restore(g.prepared.as_ref().clone(), &json.to_string()).is_err(),
            "pending={pending}, lie={lie}"
        );
        if !pending && lie == "facts" {
            // Both hit rows have their own occurrence identity. The set
            // gives the shared object one counter, even in this test fork.
            let expected = stacked_hits(&structural, Driver::object(g, 0), 1);
            assert_eq!(expected.len(), 2);
            assert_eq!(expected[0].0, expected[1].0);
            advance(&mut structural, 1, &[], stack_is_clear);
            assert_eq!(counters(&structural, expected[0].0), 1.into());
        }
    }
}

#[test]
fn grouped_members_heroes_keep_each_recipient_and_hit_through_restore() {
    for quantum in [1, u64::MAX] {
        let mut g = Game::with_trace(
            prepare(
                board_with(
                    compiled(&[HEROES, AUTOMATON, JACE], false),
                    TurnStep::BeginningCombat,
                )
                .seats(3)
                .permanent_or_hand("Heroes in a Half Shell", 0, 0, false)
                .permanent_or_hand("Universal Automaton", 0, 0, false)
                .permanent_or_hand("Universal Automaton", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Universal Automaton", 0, 0, false)
                .permanent_or_hand("Jace Beleren", 1, 1, false),
            ),
            TraceMode::Detailed,
        );
        let [heroes, first, second, bears, walkers_hit, walker] =
            [0, 1, 2, 3, 4, 5].map(|id| Driver::object(&g, id));
        let attacks = [
            (heroes, player(1)),
            (first, player(1)),
            (second, player(2)),
            (bears, player(2)),
            (walkers_hit, card(walker)),
        ];
        advance(&mut g, quantum, &attacks, |g, d| {
            d.reason == Reason::OrderTriggers && g.state.rules.pending_triggers.len() == 2
        });
        let pending = &g.state.rules.pending_triggers;
        assert_eq!(
            hits(&pending[0].witness, 1),
            [(heroes, 5.into()), (first, 1.into())]
        );
        assert_eq!(hits(&pending[1].witness, 2), [(second, 1.into())]);
        let mtg_core::QueryResult::Complete(mtg_core::QueryValue::Observation(obs)) =
            g.observe(PlayerId(0), mtg_core::Budget::unlimited())
        else {
            panic!("expected the grouped trigger options");
        };
        let mut sizes = Vec::new();
        for label in &obs.decision_context.unwrap().candidates {
            let members = label
                .event_reads
                .iter()
                .filter_map(|read| match read {
                    mtg_core::TriggerEventRead::Object {
                        role: mtg_contracts::kir::EventObjectRole::DealtDamage,
                        object,
                        gone: false,
                    } => Some(object.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(members.windows(2).all(|pair| pair[0] < pair[1]));
            sizes.push(members.len());
        }
        sizes.sort_unstable();
        assert_eq!(sizes, [1, 2]);
        let frozen = pending.clone();
        assert_recoverable_pending(&g);
        reject_forged_hits(&g, true);
        g = restored(&g);
        assert_eq!(g.state.rules.pending_triggers, frozen);
        advance(&mut g, quantum, &[], |g, d| {
            d.reason == Reason::Priority && g.state.rules.stack.len() == 2
        });
        assert_eq!(
            stacked_hits(&g, heroes, 1),
            [(heroes, 5.into()), (first, 1.into())]
        );
        assert_eq!(stacked_hits(&g, heroes, 2), [(second, 1.into())]);
        assert_recoverable_pending(&g);
        reject_forged_hits(&g, false);
        g = restored(&g);
        assert_eq!(
            stacked_hits(&g, heroes, 1),
            [(heroes, 5.into()), (first, 1.into())]
        );
        assert_eq!(stacked_hits(&g, heroes, 2), [(second, 1.into())]);
        advance(&mut g, quantum, &[], stack_is_clear);
        assert_eq!(hand(&g, 0), 2);
        for object in [heroes, first, second] {
            assert_eq!(counters(&g, object), 1.into());
        }
        for object in [bears, walkers_hit] {
            assert_eq!(counters(&g, object), 0.into());
        }
        assert_eq!(life(&g, 1), 34.into());
        assert_eq!(life(&g, 2), 37.into());
        assert_recoverable((&g).into());
    }
}

#[test]
fn grouped_members_double_strike_produces_separate_groups() {
    for quantum in [1, u64::MAX] {
        let mut g = Game::with_trace(
            prepare(
                board_with(
                    compiled(&[VULTURE, SKIRMISHER], false),
                    TurnStep::BeginningCombat,
                )
                .permanent_or_hand("Vulture, Feathered Fiend", 0, 0, false)
                .permanent_or_hand("Skyhunter Skirmisher", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let [vulture, skyhunter] = [0, 1].map(|id| Driver::object(&g, id));
        let attacks = [(skyhunter, player(1))];
        for amount in [1, 2] {
            advance(&mut g, quantum, &attacks, |g, d| {
                d.reason == Reason::Priority && triggered(g)
            });
            assert_eq!(stacked_hits(&g, vulture, 1), [(skyhunter, amount.into())]);
            assert_recoverable_pending(&g);
            advance(&mut g, quantum, &[], stack_is_clear);
            assert_eq!(counters(&g, skyhunter), amount.into());
            assert_eq!(hand(&g, 0), usize::try_from(amount).unwrap());
        }
        assert_eq!(life(&g, 1), 37.into());
        assert_recoverable((&g).into());
    }
}

#[test]
fn grouped_members_draw_even_if_every_member_leaves() {
    for quantum in [1, u64::MAX] {
        for blink_crow in [false, true] {
            let mut g = Game::with_trace(
                prepare(
                    board_with(
                        compiled(&[VULTURE, CLOUDSHIFT], false),
                        TurnStep::BeginningCombat,
                    )
                    .permanent_or_hand("Vulture, Feathered Fiend", 0, 0, false)
                    .permanent_or_hand("Storm Crow", 0, 0, false)
                    .permanent_or_hand("Cloudshift", 0, 0, true)
                    .permanent_or_hand("Cloudshift", 0, 0, true)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Plains", 0, 0, false),
                ),
                TraceMode::Detailed,
            );
            let [vulture, crow] = [0, 1].map(|id| Driver::object(&g, id));
            advance(
                &mut g,
                quantum,
                &[(vulture, player(1)), (crow, player(1))],
                |g, d| d.reason == Reason::Priority && triggered(g),
            );
            let original = g.top().unwrap().id;
            for (spell, target, land) in [(2, vulture, 4), (3, crow, 5)] {
                if target == crow && !blink_crow {
                    break;
                }
                Driver::cast(&mut g, CardId(spell));
                Driver::pick_object(&mut g, target);
                Driver::pay(&mut g, &[land]);
                advance(&mut g, quantum, &[], |g, _| {
                    g.top().is_ok_and(|entry| entry.id == original)
                });
                assert!(g.current(target).is_err());
                assert_ne!(Driver::object(&g, target.card.0), target);
            }
            let before = hand(&g, 0);
            assert_recoverable_pending(&g);
            g = restored(&g);
            advance(&mut g, quantum, &[], stack_is_clear);
            assert_eq!(hand(&g, 0), before + 1);
            assert_eq!(counters(&g, Driver::object(&g, 0)), 0.into());
            assert_eq!(
                counters(&g, Driver::object(&g, 1)),
                i64::from(!blink_crow).into()
            );
            assert_recoverable((&g).into());
        }
    }
}

#[test]
fn grouped_members_keep_an_unanimated_artifact_in_the_set() {
    for quantum in [1, u64::MAX] {
        let mut g = Game::with_trace(
            prepare(
                board_with(
                    compiled(&[VULTURE, JUMP, ENSOUL_ARTIFACT, DISENCHANT], false),
                    TurnStep::PrecombatMain,
                )
                .permanent_or_hand("Vulture, Feathered Fiend", 0, 0, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand("Ensoul Artifact", 0, 0, true)
                .permanent_or_hand("Jump", 0, 0, true)
                .permanent_or_hand("Disenchant", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let [vulture, ring] = [0, 1].map(|id| Driver::object(&g, id));
        for (spell, lands) in [(2, &[5, 6][..]), (3, &[7][..])] {
            Driver::cast(&mut g, CardId(spell));
            Driver::pick_object(&mut g, ring);
            Driver::pay(&mut g, lands);
            advance(&mut g, quantum, &[], stack_is_clear);
        }
        assert_eq!(g.characteristics(ring).unwrap().power, Some(5.into()));
        advance(
            &mut g,
            quantum,
            &[(ring, player(1)), (vulture, player(1))],
            |g, d| d.reason == Reason::Priority && triggered(g),
        );
        let original = g.top().unwrap().id;
        let ensoul = Driver::object(&g, 2);
        Driver::cast(&mut g, CardId(4));
        Driver::pick_object(&mut g, ensoul);
        Driver::pay(&mut g, &[8, 9]);
        advance(&mut g, quantum, &[], |g, _| {
            g.top().is_ok_and(|entry| entry.id == original)
        });
        assert_eq!(Driver::object(&g, 1), ring);
        assert_eq!(g.characteristics(ring).unwrap().power, None);
        assert_recoverable_pending(&g);
        g = restored(&g);
        advance(&mut g, quantum, &[], stack_is_clear);
        assert_eq!(g.characteristics(ring).unwrap().power, None);
        assert_eq!(counters(&g, ring), 1.into());
        assert_eq!(counters(&g, vulture), 1.into());
        assert_eq!(hand(&g, 0), 1);
        assert_recoverable((&g).into());
    }
}
