use super::*;
use mtg_contracts::StaticAbility;
use mtg_contracts::kir::{
    Atom, BlockingSubject, CombatRequirement, CounterKind, Pred, Scope, StaticEffect, StaticRule,
};

const SPEAKER: &str = record!("e4bacf1b-0a45-4c73-857d-dffadb7e6fa5");
const VITO: &str = record!("7336a541-3ae9-4ab2-acb8-f574c0a5b3a9");
const NIGHTHAWK: &str = record!("feb244f8-bcb1-44cf-9940-2719221a7309");
const FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
const AFFLICTION: &str = record!("411ba1a2-30bb-4618-b874-6be0d996f07d");
const HOUND: &str = record!("d40fd63b-f55d-49f6-b4e5-a8d00f22e8e1");

fn board_with_replacements(definitions: Vec<Definition>, step: TurnStep) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in definitions {
        catalog
            .definitions
            .retain(|entry| entry.oracle_id != definition.oracle_id);
        catalog.definitions.push(definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "trigger-occurrence-witness")
        .step(step)
        .seats(2)
}

fn witnessed_gain(witness: &TriggerEventWitness) -> (Quantity, &mtg_core::EventId) {
    let TriggerEventWitness::LifeGained { amount, member, .. } = witness else {
        panic!("expected a life gain: {witness:?}");
    };
    (amount.clone(), member)
}

/// CR 119.9, 120.3f, 510.2, 702.15e: simultaneous lifelink gains are
/// separate by source, even when they have the same amount.
#[test]
fn simultaneous_occurrences_lifelink_keeps_both_triggers() {
    let opponent = PlayerId(1);
    for (second, second_power) in [("Vampire Nighthawk", 2), ("Speaker of the Heavens", 1)] {
        let mut g = Game::with_trace(
            prepare(
                board(&[VITO, SPEAKER], TurnStep::BeginningCombat)
                    .permanent_or_hand("Speaker of the Heavens", 0, 0, false)
                    .permanent_or_hand(second, 0, 0, false)
                    .permanent_or_hand("Vito, Thorn of the Dusk Rose", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let attackers = [0, 1].map(|card| Driver::object(&g, card));
        let opening_life = life(&g, 1);
        let starting_life = life(&g, 0);
        drive(&mut g, &attackers, |game| {
            matches!(game.state.rules.frame, Frame::TriggerOrder { .. })
        });
        let order = Driver::request(&mut g, u64::MAX);
        assert_eq!(order.reason, Reason::OrderTriggers);
        assert_eq!(order.candidates.len(), 2);
        let [first, second] = g.state.rules.pending_triggers.as_slice() else {
            panic!("one trigger for each source");
        };
        let (first_gain, first_member) = witnessed_gain(&first.witness);
        let (second_gain, second_member) = witnessed_gain(&second.witness);
        assert_eq!(first_member.occurrence, second_member.occurrence);
        assert_ne!(first_member, second_member);
        let ordered_members = [first_member.clone(), second_member.clone()];
        let mut gains = [first_gain, second_gain];
        gains.sort();
        assert_eq!(gains, [1.into(), second_power.into()]);
        checked(&g);
        assert_recoverable_pending(&g);

        let combat_damage = 1 + second_power;
        assert_eq!(life(&g, 0), plus(&starting_life, combat_damage));
        assert_eq!(life(&g, 1), plus(&opening_life, -combat_damage));
        g.respond(order.player, order.id, Answer::Order { order: vec![0, 1] })
            .unwrap();
        for _ in 0..2 {
            let target = Driver::request(&mut g, u64::MAX);
            let answer = target
                .pick_one(&Candidate::Player { player: opponent })
                .unwrap();
            g.respond(target.player, target.id, answer).unwrap();
        }
        assert_eq!(Driver::request(&mut g, u64::MAX).reason, Reason::Priority);
        let [first, second] = g.state.rules.stack.as_slice() else {
            panic!("both Vito triggers should be stacked");
        };
        for (entry, expected_member) in [first, second].into_iter().zip(&ordered_members) {
            let StackKind::Triggered { witness, .. } = &entry.kind else {
                panic!("expected a Vito trigger");
            };
            assert_eq!(witnessed_gain(witness).1, expected_member);
        }
        checked(&g);
        assert_recoverable_pending(&g);

        for (unknown_member, error) in [
            (false, "duplicate trigger occurrence"),
            (true, "triggered invocation invariant"),
        ] {
            let mut forged: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
            let mut copy = forged.state.rules.stack[0].clone();
            let StackKind::Triggered {
                trigger_id,
                witness: TriggerEventWitness::LifeGained { member, .. },
                ..
            } = &mut copy.kind
            else {
                unreachable!();
            };
            trigger_id.0 = forged.state.rules.next_trigger_id;
            copy.id.0 = forged.state.rules.next_stack_id;
            forged.state.rules.next_trigger_id += 1;
            forged.state.rules.next_stack_id += 1;
            if unknown_member {
                member.member = u32::MAX;
            }
            forged.state.rules.stack.push(copy);
            assert_forgery_rejected(&g, forged, error);
        }

        settle(&mut g);
        assert_eq!(life(&g, 0), plus(&starting_life, combat_damage));
        assert_eq!(life(&g, 1), plus(&opening_life, -2 * combat_damage));
        assert_recoverable((&g).into());
    }
}

#[test]
fn simultaneous_occurrences_counts_gains_for_distinct_players_and_honors_a_turn_limit() {
    use mtg_contracts::kir::PlayerExpr;

    let player = PlayerId(0);
    let opponent = PlayerId(1);
    for limited in [false, true] {
        let mut definitions = compiled(&[VITO, SPEAKER, NIGHTHAWK], false);
        let observer = &mut definitions[0];
        let TriggerCondition::Event {
            pattern,
            once_each_turn,
            ..
        } = &mut observer.triggered[0].condition;
        *pattern = EventPattern::GainsLife {
            player: PlayerExpr::EachPlayer,
        };
        *once_each_turn = limited;
        observer.source_labels = None;
        observer.capabilities = observer.requirements();
        assert_eq!(definition_tiers(observer).unwrap(), Tiers::EXECUTES);
        definitions[1].keywords.push(KeywordAbility::Flying);
        definitions[1].capabilities = definitions[1].requirements();
        definitions[2].keywords.push(KeywordAbility::Trample);
        definitions[2].capabilities = definitions[2].requirements();
        let mut g = Game::with_trace(
            prepare(
                board_with_replacements(definitions, TurnStep::BeginningCombat)
                    .permanent_or_hand("Vampire Nighthawk", 0, 0, false)
                    .permanent_or_hand("Speaker of the Heavens", 1, 1, false)
                    .permanent_or_hand("Vito, Thorn of the Dusk Rose", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let attacker = Driver::object(&g, 0);
        let blocker = Driver::object(&g, 1);
        let starting_life = [life(&g, 0), life(&g, 1)];
        let mut offered_order = false;
        let mut targets = 0;
        for _ in 0..64 {
            let d = Driver::request(&mut g, 1);
            let answer = match &d.reason {
                Reason::Priority if targets > 0 => break,
                Reason::Priority => mtg_witness::temporary::pass(&d),
                Reason::Attackers => d.attack(vec![(attacker, opponent)]),
                Reason::Blockers => d.block(vec![(blocker, attacker)]),
                Reason::CombatDamage { .. } => {
                    assert_eq!(d.candidates.len(), 2);
                    Answer::Distribute {
                        amounts: vec![1.into(), 1.into()],
                    }
                }
                Reason::OrderTriggers => {
                    offered_order = true;
                    assert_eq!(d.candidates.len(), 2);
                    let players: Vec<_> = g
                        .state
                        .rules
                        .pending_triggers
                        .iter()
                        .map(|trigger| match &trigger.witness {
                            TriggerEventWitness::LifeGained { player, amount, .. } => {
                                (*player, amount.clone())
                            }
                            witness => panic!("expected a life gain: {witness:?}"),
                        })
                        .collect();
                    assert_eq!(players, [(player, 2.into()), (opponent, 1.into())]);
                    Answer::Order { order: vec![0, 1] }
                }
                Reason::Targets { .. } => {
                    targets += 1;
                    d.pick_one(&Candidate::Player { player: opponent }).unwrap()
                }
                other => panic!("unexpected decision {other:?}"),
            };
            g.respond(d.player, d.id, answer).unwrap();
        }
        let expected = if limited { 1 } else { 2 };
        assert_eq!(g.state.rules.stack.len(), expected as usize);
        assert_eq!(targets, expected);
        assert_eq!(offered_order, !limited);
        let attacker_life = life(&g, 0);
        let blocker_life = life(&g, 1);
        assert_eq!(attacker_life, plus(&starting_life[0], 2));
        assert_eq!(blocker_life, starting_life[1]);
        settle(&mut g);
        assert_eq!(life(&g, 0), attacker_life);
        assert_eq!(life(&g, 1), plus(&blocker_life, -1 - expected));
        assert_recoverable((&g).into());
    }
}

#[test]
fn simultaneous_occurrences_damage_groups_keep_each_source_and_member() {
    for granted in [false, true] {
        check_damage_groups(granted);
    }
}

fn check_damage_groups(granted: bool) {
    use mtg_contracts::kir::{Change, EventGroupBy, GrantedAbility, Pred, StaticEffect};
    const DORMANT: &str = record!("2bc3d5b2-076f-4e01-87be-28d7eb70a2db");
    // Use a checked grant with broader wording than the frozen card.
    let mut definitions = compiled(&[DORMANT], false);
    let grantor = &mut definitions[0];
    let StaticEffect::Continuous { changes, .. } = &mut grantor.static_abilities[1].effect else {
        panic!("expected Dormant Sliver's static grant");
    };
    let ability = changes
        .iter_mut()
        .find_map(|change| match change {
            Change::GrantAbility {
                ability: GrantedAbility::Triggered(ability),
            } => Some(ability),
            _ => None,
        })
        .expect("the granted draw");
    ability.condition = TriggerCondition::on(EventPattern::Grouped {
        by: EventGroupBy::Source,
        pattern: Box::new(EventPattern::DealsDamage {
            source: Pred::default(),
            combat: true,
            recipient: None,
            permanent_recipient: None,
        }),
    });
    if !granted {
        let printed = ability.clone();
        grantor.static_abilities.remove(1);
        grantor.triggered.push(printed);
    }
    grantor.source_labels = None;
    grantor.capabilities = grantor.requirements();
    assert_eq!(definition_tiers(grantor).unwrap(), Tiers::EXECUTES);
    let mut g = Game::new(prepare(
        board_with_replacements(definitions, TurnStep::BeginningCombat)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Dormant Sliver", 1, 1, false),
    ));
    let attackers = [0, 1].map(|n| Driver::object(&g, n));
    drive(&mut g, &attackers, |g| {
        matches!(g.state.rules.frame, Frame::TriggerOrder { .. })
    });

    let order = Driver::request(&mut g, u64::MAX);
    assert_eq!(order.reason, Reason::OrderTriggers);
    assert_eq!(order.candidates.len(), 2);
    assert_recoverable_pending(&g);

    let hand_before = hand(&g, 1);
    g.respond(order.player, order.id, Answer::Order { order: vec![0, 1] })
        .unwrap();
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    let mut sources = Vec::new();
    for entry in &g.state.rules.stack {
        let StackKind::Triggered {
            ability,
            witness: TriggerEventWitness::Grouped { members, .. },
            ..
        } = &entry.kind
        else {
            panic!("expected a damage group");
        };
        assert_eq!(
            matches!(ability, EffectiveTriggerAbility::Granted { .. }),
            granted
        );
        let [member] = members.as_slice() else {
            panic!("one hit for each attacker");
        };
        let TriggerEventWitness::DamageDealt { damage, .. } = &member.witness else {
            panic!("expected combat damage");
        };
        sources.push(damage.source.object);
    }
    sources.sort();
    assert_eq!(sources, attackers);
    assert_recoverable_pending(&g);
    let duplicate = duplicate_first_trigger(&g);
    assert_forgery_rejected(&g, duplicate, "duplicate trigger occurrence");

    // Keep both groups' sources and hits, but claim the second group's hit
    // used the same committed member as the first group's.
    let mut forged: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    let [first, second] = forged.state.rules.stack.as_mut_slice() else {
        unreachable!();
    };
    let (
        StackKind::Triggered {
            witness: TriggerEventWitness::Grouped { members: first, .. },
            ..
        },
        StackKind::Triggered {
            witness:
                TriggerEventWitness::Grouped {
                    members: second, ..
                },
            ..
        },
    ) = (&first.kind, &mut second.kind)
    else {
        unreachable!();
    };
    assert_eq!(first[0].id.occurrence, second[0].id.occurrence);
    assert_ne!(first[0].id, second[0].id);
    second[0].id = first[0].id.clone();
    assert_forgery_rejected(&g, forged, "duplicate committed trigger member");

    settle(&mut g);
    assert_eq!(hand(&g, 1), hand_before + 2);
}

fn duplicate_first_trigger(g: &Game) -> Snapshot {
    let mut snapshot: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    let mut copy = snapshot.state.rules.stack[0].clone();
    let StackKind::Triggered { trigger_id, .. } = &mut copy.kind else {
        panic!("expected a trigger");
    };
    trigger_id.0 = snapshot.state.rules.next_trigger_id;
    copy.id.0 = snapshot.state.rules.next_stack_id;
    snapshot.state.rules.next_trigger_id += 1;
    snapshot.state.rules.next_stack_id += 1;
    snapshot.state.rules.stack.push(copy);
    snapshot
}

fn checked_observer(definition: &mut Definition, pattern: EventPattern) {
    definition.triggered[0].condition = TriggerCondition::on(pattern);
    definition.source_labels = None;
    definition.capabilities = definition.requirements();
    assert_eq!(definition_tiers(definition).unwrap(), Tiers::EXECUTES);
}

fn order_and_restore(g: &mut Game, count: usize) {
    let order = Driver::request(g, u64::MAX);
    assert_eq!(order.reason, Reason::OrderTriggers);
    assert_eq!(order.candidates.len(), count);
    assert_eq!(g.state.rules.pending_triggers.len(), count);
    assert_recoverable_pending(g);
    let indices = (0..u32::try_from(count).unwrap()).collect();
    g.respond(order.player, order.id, Answer::Order { order: indices })
        .unwrap();
    assert_eq!(Driver::request(g, u64::MAX).reason, Reason::Priority);
    assert_eq!(g.state.rules.stack.len(), count);
    assert_recoverable_pending(g);
    assert_forgery_rejected(
        g,
        duplicate_first_trigger(g),
        "duplicate trigger occurrence",
    );
}

fn counter_placement(counter: CounterKind) -> EventPattern {
    EventPattern::CountersPlaced {
        object: Pred::default(),
        counter,
        placer: None,
    }
}

fn alternative(first: EventPattern, second: EventPattern) -> EventPattern {
    EventPattern::AnyOf {
        first: Box::new(first),
        second: Box::new(second),
    }
}

fn counter_observer_game(pattern: EventPattern, observes_entry: bool) -> Game {
    let mut definitions = compiled(&[IMPACT_TREMORS, FEEDER, AFFLICTION], false);
    checked_observer(&mut definitions[0], pattern);
    let mut g = Game::new(prepare(
        board_with_replacements(definitions, TurnStep::PrecombatMain)
            .permanent_or_hand("Spike Feeder", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Grim Affliction", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Impact Tremors", 0, 0, !observes_entry)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false),
    ));
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    g
}

fn proliferate_feeder(g: &mut Game) {
    settle(g);
    Driver::cast(g, CardId(8));
    Driver::pay(g, &[9, 10]);
    settle(g);
    let feeder = Driver::object(g, 0);
    Driver::cast(g, CardId(4));
    Driver::pick_object(g, feeder);
    Driver::pay(g, &[5, 6, 7]);
    crate::proliferate(g, 0, &[(feeder, true)], None);
}

/// Checked observers watch both kinds that Grim Affliction proliferates
/// and the two balance changes when state-based actions remove the pair.
#[test]
fn simultaneous_occurrences_counters_keep_each_kind() {
    use CounterKind::{MinusOneMinusOne, PlusOnePlusOne};
    let falling = |counter| EventPattern::CounterThreshold {
        object: Pred::default(),
        counter,
        threshold: 2,
        increasing: false,
    };
    for increasing in [true, false] {
        let pattern = if increasing {
            alternative(
                counter_placement(PlusOnePlusOne),
                counter_placement(MinusOneMinusOne),
            )
        } else {
            alternative(falling(PlusOnePlusOne), falling(MinusOneMinusOne))
        };
        let mut g = counter_observer_game(pattern, false);
        proliferate_feeder(&mut g);
        let count = if increasing { 3 } else { 2 };
        order_and_restore(&mut g, count);
        let rows: Vec<_> = g
            .state
            .rules
            .stack
            .iter()
            .map(|entry| {
                let StackKind::Triggered {
                    witness: TriggerEventWitness::CounterChanged { member, change, .. },
                    ..
                } = &entry.kind
                else {
                    panic!("expected a counter balance change");
                };
                (member, change)
            })
            .collect();
        let plus_kind = rows
            .iter()
            .find(|(_, change)| change.counter == PlusOnePlusOne)
            .unwrap();
        let minus = rows
            .iter()
            .find(|(member, change)| {
                member.occurrence == plus_kind.0.occurrence && change.counter == MinusOneMinusOne
            })
            .unwrap();
        assert_ne!(plus_kind.0, minus.0);
        let balances =
            |change: &mtg_core::CounterChange| (change.previous.clone(), change.current.clone());
        if increasing {
            assert_eq!(balances(plus_kind.1), (2.into(), 3.into()));
            assert_eq!(balances(minus.1), (1.into(), 2.into()));
        } else {
            assert_eq!(balances(plus_kind.1), (3.into(), 1.into()));
            assert_eq!(balances(minus.1), (2.into(), 0.into()));
            let mut forged = duplicate_first_trigger(&g);
            // Keep the other kind absent, so only the shared member can
            // catch this copy of a valid decrease.
            forged.state.rules.stack.remove(1);
            let StackKind::Triggered {
                witness: TriggerEventWitness::CounterChanged { change, .. },
                ..
            } = &mut forged.state.rules.stack[1].kind
            else {
                unreachable!();
            };
            change.counter = if change.counter == PlusOnePlusOne {
                MinusOneMinusOne
            } else {
                PlusOnePlusOne
            };
            assert_forgery_rejected(&g, forged, "duplicate committed trigger member");
        }
        let opponent_life = life(&g, 1);
        settle(&mut g);
        assert_eq!(life(&g, 1), plus(&opponent_life, -(count as i64)));
    }
}

#[test]
fn simultaneous_occurrences_entry_and_placement_share_one_member() {
    let mut g = counter_observer_game(
        alternative(
            EventPattern::Enters { object: creature() },
            counter_placement(CounterKind::PlusOnePlusOne),
        ),
        true,
    );
    drive(&mut g, &[], triggered);
    assert_eq!(g.state.rules.stack.len(), 1);
    assert_recoverable_pending(&g);

    let mut forged = duplicate_first_trigger(&g);
    let StackKind::Triggered {
        witness: TriggerEventWitness::Entered { entrant, .. },
        ..
    } = &forged.state.rules.stack[0].kind
    else {
        panic!("expected one refined entry witness");
    };
    let (member, change, holder) = forged
        .state
        .rules
        .history
        .records
        .iter()
        .find_map(|row| match (&row.id, &row.fact) {
            (
                mtg_core::HistoryId::Actual(member),
                HistoryFact::CountersPlaced {
                    change,
                    holder: Some(holder),
                    ..
                },
            ) if holder.object == entrant.object && change.with_entry.is_some() => {
                Some((member.clone(), change.clone(), holder.clone()))
            }
            _ => None,
        })
        .expect("the genuine placement attached to this entry");
    let StackKind::Triggered {
        witness, binding, ..
    } = &mut forged.state.rules.stack[1].kind
    else {
        unreachable!();
    };
    *binding = serde_json::from_value(serde_json::json!({
        "players": { "controller_of_event_object": holder.controller },
        "amounts": { "occurrence": change.delta() }
    }))
    .unwrap();
    *witness = TriggerEventWitness::CounterChanged {
        member,
        change,
        holder,
    };
    assert_forgery_rejected(&g, forged, "duplicate committed trigger member");
}

fn creature() -> Pred {
    Pred(vec![Atom::Type {
        kind: CardKind::Creature,
    }])
}

/// A checked observer outside combat sees two declarations sharing a
/// blocker. Each declaration still triggers once if it matches both sides.
#[test]
fn simultaneous_occurrences_block_pairs_keep_both_creatures() {
    let block = |subject| EventPattern::BlockingPair {
        subject,
        attacker: creature(),
        blocker: creature(),
    };
    for both_sides in [false, true] {
        let mut definitions = compiled(&[IMPACT_TREMORS, HOUND], false);
        let pattern = if both_sides {
            alternative(
                block(BlockingSubject::Attacker),
                block(BlockingSubject::Blocker),
            )
        } else {
            block(BlockingSubject::Attacker)
        };
        checked_observer(&mut definitions[0], pattern);
        let hound = &mut definitions[1];
        hound.triggered.clear();
        hound.static_abilities.push(StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: StaticEffect::Rule {
                condition: None,
                rule: StaticRule::Combat {
                    affects: Scope::Source,
                    requirement: CombatRequirement::UnlimitedBlocks,
                },
            },
        });
        hound.source_labels = None;
        hound.capabilities = hound.requirements();
        let mut g = Game::new(prepare(
            board_with_replacements(definitions, TurnStep::BeginningCombat)
                .permanent_or_hand("Impact Tremors", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Ashmouth Hound", 1, 1, false),
        ));
        let [a, b, blocker_id] = [1, 2, 3].map(|n| Driver::object(&g, n));
        drive(&mut g, &[a, b], |g| {
            matches!(g.state.rules.frame, Frame::Blockers { .. })
        });
        let d = Driver::request(&mut g, u64::MAX);
        assert_eq!(d.reason, Reason::Blockers);
        let answer = d.block(vec![(blocker_id, a), (blocker_id, b)]);
        g.respond(d.player, d.id, answer).unwrap();
        order_and_restore(&mut g, 2);
        let mut attackers: Vec<_> = g
            .state
            .rules
            .stack
            .iter()
            .map(|entry| match &entry.kind {
                StackKind::Triggered {
                    witness:
                        TriggerEventWitness::BlockedCreature {
                            blocker, attacker, ..
                        }
                        | TriggerEventWitness::BlockedByCreature {
                            blocker, attacker, ..
                        },
                    ..
                } => {
                    assert_eq!(blocker.object, blocker_id);
                    attacker.object
                }
                _ => panic!("expected a block pair"),
            })
            .collect();
        attackers.sort();
        assert_eq!(attackers, [a, b]);

        if both_sides {
            let mut forged = duplicate_first_trigger(&g);
            let StackKind::Triggered {
                witness, binding, ..
            } = &mut forged.state.rules.stack[2].kind
            else {
                unreachable!();
            };
            let TriggerEventWitness::BlockedCreature {
                blocker,
                attacker,
                controller_at_match,
            } = witness
            else {
                panic!("collection starts with the blocker's side");
            };
            let mut wire = serde_json::to_value(&*binding).unwrap();
            wire["players"]["controller_of_event_object"] =
                serde_json::to_value(blocker.controller).unwrap();
            wire["objects"]["combat_counterpart"]["facts"] =
                serde_json::to_value(&*blocker).unwrap();
            *binding = serde_json::from_value(wire).unwrap();
            *witness = TriggerEventWitness::BlockedByCreature {
                blocker: blocker.clone(),
                attacker: attacker.clone(),
                controller_at_match: *controller_at_match,
            };
            assert_forgery_rejected(&g, forged, "duplicate trigger occurrence");
        }
    }
}

#[test]
fn cor14_private_library_amounts_order_public_trigger_options() {
    use mtg_contracts::Instruction;
    use mtg_contracts::kir::{
        Amount, Context, Domain, InspectSource, InspectVisibility, Node, PlayerExpr, Pred, Ref,
        SetExpr, Stat, Verb,
    };
    use mtg_core::{Budget, QueryResult, QueryValue, TriggerEventRead};

    const NOURISH: &str = record!("9d5e82d3-79ac-4dbe-80e8-1db6dd6c8767");
    const TALISMAN: &str = record!("1b3d7fce-e9fe-4176-9d9a-472415826cdd");
    let mut definitions = compiled(&[VITO, NOURISH, TALISMAN], false);
    let observer = &mut definitions[0];
    observer.triggered[0].condition = TriggerCondition::on(EventPattern::GainsLife {
        player: PlayerExpr::EachPlayer,
    });
    observer.source_labels = None;
    observer.capabilities = observer.requirements();
    assert_eq!(definition_tiers(observer).unwrap(), Tiers::EXECUTES);
    let spell = &mut definitions[1];
    let caster = PlayerExpr::you(Context::Spell);
    spell.spell.as_mut().unwrap().instructions = vec![Instruction::Kernel {
        source_block: 0,
        node: Node::Inspect {
            var: 0,
            viewer: caster.clone(),
            visibility: InspectVisibility::Private,
            source: InspectSource::LibraryTop {
                player: caster.clone(),
                count: 2,
                until: None,
            },
            body: Box::new(Node::ForEach {
                var: 1,
                over: Domain::Objects {
                    set: SetExpr::Revealed {
                        var: 0,
                        filter: Pred::default(),
                        except: None,
                    },
                },
                body: Box::new(Node::Do(Verb::GainLife {
                    player: caster,
                    amount: Amount::StatOf {
                        object: Ref::BoundVar { id: 1 },
                        stat: Stat::ManaValue,
                    },
                })),
            }),
        },
    }];
    spell.source_labels = None;
    spell.capabilities = spell.requirements();
    assert_eq!(definition_tiers(spell).unwrap(), Tiers::EXECUTES);
    let chooser = PlayerId(1);
    let mut results = Vec::new();
    for (top, next) in [
        ("Grizzly Bears", "Pristine Talisman"),
        ("Pristine Talisman", "Grizzly Bears"),
    ] {
        let mut g = Game::new(prepare(
            board_with_replacements(definitions.clone(), TurnStep::PrecombatMain)
                .seats(3)
                .permanent_or_hand("Nourish", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Vito, Thorn of the Dusk Rose", 1, 1, false)
                .library_card(top, 0)
                .library_card(next, 0),
        ));
        let before = life(&g, 0);
        let mut observations = Vec::new();
        let mut observe = |g: &mut Game| {
            let QueryResult::Complete(QueryValue::Observation(obs)) =
                g.observe(chooser, Budget::unlimited())
            else {
                panic!()
            };
            observations.push(serde_json::to_vec(&obs).unwrap());
        };
        observe(&mut g);
        Driver::cast(&mut g, CardId(0));
        observe(&mut g);
        Driver::pay(&mut g, &[1, 2]);
        observe(&mut g);
        let request = loop {
            let d = Driver::request(&mut g, 1);
            observe(&mut g);
            if d.reason == Reason::OrderTriggers {
                break d;
            }
            assert_eq!(d.reason, Reason::Priority);
            Driver::pass(&mut g);
        };
        assert_eq!(request.player, chooser);
        assert_eq!(request.candidates.len(), 2);
        assert_eq!(life(&g, 0), plus(&before, 5));
        let amounts = request
            .candidates
            .iter()
            .map(|candidate| {
                let Candidate::Trigger { trigger } = candidate else {
                    panic!()
                };
                let row = g
                    .state
                    .rules
                    .pending_triggers
                    .iter()
                    .find(|row| row.id == *trigger)
                    .unwrap();
                witnessed_gain(&row.witness).0
            })
            .collect::<Vec<_>>();
        let QueryResult::Complete(QueryValue::Observation(obs)) =
            g.observe(chooser, Budget::unlimited())
        else {
            panic!("missing chooser observation");
        };
        let labels = obs.decision_context.unwrap().candidates;
        assert_eq!(labels.len(), 2);
        for (label, amount) in labels.iter().zip(&amounts) {
            assert!(label.event_reads.contains(&TriggerEventRead::Amount {
                amount: amount.clone()
            }));
        }
        assert_recoverable_pending(&g);
        let before_losses = [life(&g, 0), life(&g, 2)];
        g.respond(
            request.player,
            request.id,
            Answer::Order { order: vec![0, 1] },
        )
        .unwrap();
        for opponent in [PlayerId(0), PlayerId(2)] {
            let d = Driver::request(&mut g, 1);
            observe(&mut g);
            let answer = d.pick_one(&Candidate::Player { player: opponent }).unwrap();
            g.respond(d.player, d.id, answer).unwrap();
        }
        loop {
            let d = Driver::request(&mut g, 1);
            observe(&mut g);
            assert_eq!(d.reason, Reason::Priority);
            if g.state.rules.stack.is_empty() {
                break;
            }
            Driver::pass(&mut g);
        }
        let losses = [life(&g, 0), life(&g, 2)];
        assert_eq!(
            losses,
            [plus(&before_losses[0], -2), plus(&before_losses[1], -3)]
        );
        results.push((observations, amounts));
    }
    assert_eq!(results[0].0, results[1].0);
    assert_eq!(results[0].1, [2.into(), 3.into()]);
    assert_eq!(results[1].1, [2.into(), 3.into()]);
}

/// Damage to a visible recipient is known even when CR 119.8 prevents
/// the recipient's life total from changing.
#[test]
fn cor14_combat_amount_is_known_when_life_cannot_change() {
    use mtg_core::{Budget, QueryResult, QueryValue, TriggerEventRead};

    const EMPERION: &str = record!("bcd2f70c-36c2-44b2-9d4b-1000e9bb62b6");
    let mut definitions = compiled(&[VITO, EMPERION], false);
    let observer = &mut definitions[0];
    observer.triggered[0].condition = TriggerCondition::on(EventPattern::DealsDamage {
        source: Pred::default(),
        combat: true,
        recipient: Some(PlayerExpr::EachPlayer),
        permanent_recipient: None,
    });
    observer.source_labels = None;
    observer.capabilities = observer.requirements();
    let mut game = Game::new(prepare(
        board_with_replacements(definitions, TurnStep::BeginningCombat)
            .seats(3)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
            .permanent_or_hand("Platinum Emperion", 1, 1, false)
            .permanent_or_hand("Vito, Thorn of the Dusk Rose", 2, 2, false),
    ));
    let before = life(&game, 1);
    let attackers = [0, 1].map(|card| Driver::object(&game, card));
    drive(&mut game, &attackers, |g| {
        matches!(g.state.rules.frame, Frame::TriggerOrder { .. })
    });
    let decision = Driver::request(&mut game, 1);
    assert_eq!(decision.player, PlayerId(2));
    assert_eq!(life(&game, 1), before);
    let QueryResult::Complete(QueryValue::Observation(obs)) =
        game.observe(decision.player, Budget::unlimited())
    else {
        panic!("expected observation");
    };
    let amounts = obs
        .decision_context
        .unwrap()
        .candidates
        .into_iter()
        .flat_map(|label| label.event_reads)
        .filter_map(|read| match read {
            TriggerEventRead::Amount { amount } => Some(amount),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(amounts, [2.into(), 6.into()]);
    assert_recoverable_pending(&game);
}

/// The dying objects' published identities survive the move to the
/// graveyard. Neither successor's new handle can replace the event role.
#[test]
fn cor14_two_deaths_keep_the_disclosed_former_handles() {
    use mtg_contracts::Instruction;
    use mtg_contracts::kir::{Amount, Context, EventObjectRole, Ref, Stat, Verb};
    use mtg_core::{Budget, QueryResult, QueryValue, TriggerEventRead};

    const ARTIST: &str = record!("310f141c-7f37-4729-aed6-dd9c09db448d");
    const DAY_OF_JUDGMENT: &str = record!("d057289d-5e28-43d5-8ff3-4a1bc723477d");
    let mut definitions = compiled(&[ARTIST, DAY_OF_JUDGMENT], false);
    let artist = &mut definitions[0];
    let trigger = &mut artist.triggered[0];
    trigger.program.targets.clear();
    trigger.program.instructions = vec![Instruction::act(
        Verb::GainLife {
            player: PlayerExpr::you(Context::Triggered),
            amount: Amount::StatOf {
                object: Ref::EventObject {
                    role: EventObjectRole::Died,
                },
                stat: Stat::ManaValue,
            },
        },
        0,
    )];
    artist.source_labels = None;
    artist.capabilities = artist.requirements();
    let mut board = board_with_replacements(definitions, TurnStep::PrecombatMain)
        .seats(3)
        .permanent_or_hand("Day of Judgment", 0, 0, true)
        .permanent_or_hand("Blood Artist", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    for _ in 0..4 {
        board = board.permanent_or_hand("Plains", 0, 0, false);
    }
    let mut game = Game::new(prepare(board));
    let chooser = PlayerId(1);
    let old = [1, 2].map(|id| game.handle_for(chooser, Driver::object(&game, id)).unwrap());
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[3, 4, 5, 6]);
    drive(&mut game, &[], |g| {
        matches!(g.state.rules.frame, Frame::TriggerOrder { .. })
    });
    let request = Driver::request(&mut game, 1);
    assert_eq!(request.player, chooser);
    let QueryResult::Complete(QueryValue::Observation(obs)) =
        game.observe(chooser, Budget::unlimited())
    else {
        panic!("expected the deaths' order");
    };
    let mut disclosed = obs
        .decision_context
        .unwrap()
        .candidates
        .into_iter()
        .map(|label| {
            let [
                TriggerEventRead::Object {
                    role: EventObjectRole::Died,
                    object,
                    gone: true,
                },
            ] = label.event_reads.as_slice()
            else {
                panic!("expected the exact departed object: {label:?}");
            };
            assert!(obs.view.objects.iter().all(|row| &row.handle != object));
            object.clone()
        })
        .collect::<Vec<_>>();
    disclosed.sort_unstable();
    let mut expected = old;
    expected.sort_unstable();
    assert_eq!(disclosed, expected);
    assert_recoverable_pending(&game);
    game.respond(
        request.player,
        request.id,
        Answer::Order { order: vec![0, 1] },
    )
    .unwrap();
    settle(&mut game);
}
