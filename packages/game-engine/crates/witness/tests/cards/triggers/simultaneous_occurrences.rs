use super::*;

const SPEAKER: &str = record!("e4bacf1b-0a45-4c73-857d-dffadb7e6fa5");
const VITO: &str = record!("7336a541-3ae9-4ab2-acb8-f574c0a5b3a9");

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
        let mut definitions = compiled(&[VITO, SPEAKER], true);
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
        let mut g = Game::with_trace(
            prepare(
                board_with(definitions, TurnStep::BeginningCombat)
                    .permanent_or_hand("Speaker of the Heavens", 0, 0, false)
                    .permanent_or_hand("Speaker of the Heavens", 1, 1, false)
                    .permanent_or_hand("Vito, Thorn of the Dusk Rose", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let attacker = Driver::object(&g, 0);
        let blocker = Driver::object(&g, 1);
        let mut offered_order = false;
        let mut targets = 0;
        for _ in 0..64 {
            let d = Driver::request(&mut g, 1);
            let answer = match &d.reason {
                Reason::Priority if targets > 0 => break,
                Reason::Priority => mtg_witness::temporary::pass(&d),
                Reason::Attackers => d.attack(vec![(attacker, opponent)]),
                Reason::Blockers => d.block(vec![(blocker, attacker)]),
                Reason::OrderTriggers => {
                    offered_order = true;
                    assert_eq!(d.candidates.len(), 2);
                    let players: Vec<_> = g
                        .state
                        .rules
                        .pending_triggers
                        .iter()
                        .map(|trigger| match trigger.witness {
                            TriggerEventWitness::LifeGained { player, .. } => player,
                            ref witness => panic!("expected a life gain: {witness:?}"),
                        })
                        .collect();
                    assert_eq!(players, [player, opponent]);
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
        settle(&mut g);
        assert_eq!(life(&g, 0), attacker_life);
        assert_eq!(life(&g, 1), plus(&blocker_life, -expected));
        assert_recoverable((&g).into());
    }
}
