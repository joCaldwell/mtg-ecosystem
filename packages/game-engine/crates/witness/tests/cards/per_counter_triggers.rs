//! CR 122.6, 603.2c, 603.3d: one trigger and independent targets per
//! counter actually placed, including simultaneous and replaced placements.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Amount, Node, Verb};
use mtg_core::RuleFault;

const HOPLITE: &str = record!("b1f441ce-7619-4ab5-ab36-724ed0a76728");
const BATTLEGROWTH: &str = record!("650bf82e-7f83-470c-bf4a-34281bfe9341");
const HARDENED_SCALES: &str = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");

fn hoplite_board(extra: &[(&str, Option<Tiers>)]) -> Board {
    let mut cards = vec![
        (HOPLITE, Some(Tiers::EXECUTES)),
        (BATTLEGROWTH, Some(Tiers::HOSTING)),
    ];
    cards.extend_from_slice(extra);
    board(&cards)
        .permanent_or_hand("Bloodcrazed Hoplite", 0, 0, false)
        .permanent_or_hand("Battlegrowth", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
}

fn cast_on_hoplite(g: &mut Game) {
    let hoplite = Driver::object(g, 0);
    Driver::cast(g, CardId(1));
    Driver::pick_object(g, hoplite);
    Driver::pay(g, &[2]);
}

#[test]
fn hoplite_orders_and_targets_each_settled_counter_independently() {
    let mut board = hoplite_board(&[(HARDENED_SCALES, Some(Tiers::EXECUTES))]).permanent_or_hand(
        "Hardened Scales",
        0,
        0,
        false,
    );
    for seat in 1..=3 {
        board = board.permanent_or_hand("Grizzly Bears", seat, seat, false);
    }
    for _ in 0..3 {
        board = board
            .permanent_or_hand("Battlegrowth", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false);
    }
    let prepared = board.libraries("Forest", 2).prepare();
    let mut game = Game::new(prepared);
    let opponents = [4, 5, 6].map(|card| Driver::object(&game, card));
    for (index, object) in (0..3).zip(opponents) {
        let spell = 7 + index * 2;
        Driver::cast(&mut game, CardId(spell));
        Driver::pick_object(&mut game, object);
        Driver::pay(&mut game, &[spell + 1]);
        settle(&mut game);
        assert_eq!(game.current(object).unwrap().plus_one_counters, 1.into());
    }
    cast_on_hoplite(&mut game);
    for pair in [[0, 1], [2, 0]] {
        let order = expect(&mut game, 0, &Reason::OrderTriggers);
        assert_eq!(order.candidates.len(), 2);
        assert_recoverable_pending(&game);
        game.respond(order.player, order.id, Answer::Order { order: vec![1, 0] })
            .unwrap();
        for choice in pair {
            let target = targets(&mut game, 0);
            assert_eq!(target.candidates.len(), 3);
            for object in opponents {
                assert!(target.index(&Candidate::Object { object }).is_some());
            }
            answer(
                &mut game,
                &target,
                &[Candidate::Object {
                    object: opponents[choice],
                }],
            );
        }
    }
    settle(&mut game);
    let plus = |object| {
        game.current(object)
            .unwrap()
            .counter_count(&CounterKind::PlusOnePlusOne)
    };
    assert_eq!(plus(Driver::object(&game, 0)), 4.into());
    assert_eq!(opponents.map(plus), [0.into(), 0.into(), 0.into()]);
}

#[test]
fn flourishing_defenses_reads_settled_counters_on_each_creature() {
    let mut game = zenith_game(FLOURISHING_DEFENSES, "Flourishing Defenses", 3);
    cast_zenith(&mut game, 1);
    pending_placements(&mut game, 3);
    assert_recoverable_pending(&game);
    let mut units = Vec::new();
    for trigger in &game.state.rules.pending_triggers {
        let TriggerEventWitness::CounterChanged {
            holder,
            ordinal: Some(unit),
            ..
        } = &trigger.witness
        else {
            panic!("missing per-counter witness");
        };
        units.push((holder.object.card.0, *unit));
    }
    units.sort_unstable();
    assert_eq!(units, [(6, 0), (6, 1), (7, 0)]);

    let snapshot: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    for bad_ordinal in [None, Some(0), Some(2)] {
        let mut tampered = snapshot.clone();
        let witness = tampered["state"]["pending_triggers"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .map(|trigger| &mut trigger["witness"])
            .find(|witness| witness["ordinal"] == 1)
            .unwrap();
        if let Some(bad) = bad_ordinal {
            witness["ordinal"] = bad.into();
        } else {
            witness.as_object_mut().unwrap().remove("ordinal");
        }
        let forged: Snapshot = serde_json::from_value(tampered).unwrap();
        let mut branch = game.fork();
        branch.state = forged.state;
        assert!(
            branch.validate_state().is_err(),
            "accepted ordinal {bad_ordinal:?}"
        );
    }

    let order = expect(&mut game, 3, &Reason::OrderTriggers);
    game.respond(
        order.player,
        order.id,
        Answer::Order {
            order: vec![2, 0, 1],
        },
    )
    .unwrap();
    for flag in [Flag::Accept, Flag::Decline, Flag::Accept] {
        let choice = expect(&mut game, 3, &Reason::OptionalEffect);
        answer(&mut game, &choice, &[Candidate::Flag { flag }]);
    }
    settle(&mut game);
    assert_eq!(token_counts(&game), [1, 1]);

    let mut zero = zenith_game(FLOURISHING_DEFENSES, "Flourishing Defenses", 3);
    cast_zenith(&mut zero, 0);
    settle(&mut zero);
    assert!(token_counts(&zero).is_empty());
}

#[test]
fn oversized_counter_placement_faults_atomically() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [HOPLITE, BATTLEGROWTH] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { mut definition } = result else {
            panic!("capacity fixture failed to lower: {result:?}");
        };
        if definition.name == "Bloodcrazed Hoplite" {
            let Instruction::Kernel {
                node: Node::Do(Verb::PutCounters { parts }),
                ..
            } = &mut definition.triggered[0].program.instructions[0]
            else {
                panic!("heroic does not place counters");
            };
            parts[0].amount = Amount::fixed(Quantity::from_u64(u64::MAX));
            definition.source_labels = None;
            definition.capabilities = definition.requirements();
        }
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let prepared = Board::new(catalog, "oversized-counter-trigger")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Bloodcrazed Hoplite", 0, 0, false)
        .permanent_or_hand("Battlegrowth", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .libraries("Forest", 2)
        .prepare();
    for trace in [
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
        TraceMode::Detailed,
    ] {
        let mut game = Game::with_trace(prepared.clone(), trace);
        cast_on_hoplite(&mut game);
        let before = (0..64)
            .find_map(|_| {
                let before = game.fork();
                match game.advance(Budget::new(1)) {
                    Advance::Suspended { .. } => (),
                    Advance::AwaitingDecision(decision) => {
                        assert_eq!(decision.reason, Reason::Priority);
                        Driver::pass(&mut game);
                    }
                    Advance::Fault(fault) => {
                        assert_eq!(fault, "stack capacity exceeded");
                        return Some(before);
                    }
                    other => panic!("unexpected placement boundary {other:?}"),
                }
                None
            })
            .expect("heroic did not reach the placement capacity fault");
        assert_recoverable((&before).into());
        let fault = Some(RuleFault::StackCapacityExceeded {
            capacity: 262_144,
            requested: usize::MAX,
        });
        let mut expected = before.state.clone();
        expected.rules.typed_fault = fault;
        expected.rules.frames.clear();
        expected.rules.frame = Frame::Fault {
            reason: "stack capacity exceeded".into(),
        };
        for quantum in [1, u64::MAX] {
            let mut branch = before.fork();
            assert_eq!(
                branch.advance(Budget::new(quantum)),
                Advance::Fault("stack capacity exceeded".into())
            );
            assert!(
                branch.state == expected,
                "placement changed state before faulting"
            );
            assert_eq!(branch.trace, before.trace);
            assert_restorable(&branch);
        }
    }
}
