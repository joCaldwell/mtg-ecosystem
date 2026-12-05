use super::*;

const SPEAKER: &str = record!("e4bacf1b-0a45-4c73-857d-dffadb7e6fa5");
const VITO: &str = record!("7336a541-3ae9-4ab2-acb8-f574c0a5b3a9");
const NIGHTHAWK: &str = record!("feb244f8-bcb1-44cf-9940-2719221a7309");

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
fn simultaneous_occurrences_granted_damage_groups_keep_each_source() {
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
            ability: EffectiveTriggerAbility::Granted { .. },
            witness: TriggerEventWitness::Grouped { members, .. },
            ..
        } = &entry.kind
        else {
            panic!("expected a granted damage group");
        };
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

    settle(&mut g);
    assert_eq!(hand(&g, 1), hand_before + 2);
}
