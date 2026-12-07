//! CR 107.1c, 601.2b/h, 602.2b, 608.2h: a stack activation binds a number
//! to its printed source-counter cost. The effect uses the paid quantity.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{CounterKind, ExecutionTier, definition_tiers};
use serde_json::{Value, json};

const RESERVOIR: &str =
    include_str!("../../../../../tests/fixtures/cards/143714b8-30ae-42c2-84d9-e58aed7dff5b.json");
const ANT_MAN: &str =
    include_str!("../../../../../tests/fixtures/cards/6c7e4e51-099a-4398-a4b7-e2f0ddd36429.json");
const DISENCHANT: &str =
    include_str!("../../../../../tests/fixtures/cards/a7e97fa9-4b72-4548-b854-5be5f18a6f1a.json");

fn board(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw)
        else {
            panic!("whole archived card must lower");
        };
        assert!(
            definition_tiers(&definition)
                .unwrap()
                .admits(ExecutionTier::Executes)
        );
        if !catalog
            .definitions
            .iter()
            .any(|card| card.oracle_id == definition.oracle_id)
        {
            catalog.definitions.push(*definition);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "chosen-counter-removal")
        .seats(4)
        .step(TurnStep::PrecombatMain)
}

fn four_libraries(mut board: Board) -> Board {
    for (seat, basic) in [(0, "Plains"), (1, "Island"), (2, "Swamp"), (3, "Mountain")] {
        for _ in 0..12 {
            board = board.library_card(basic, seat);
        }
    }
    board
}

fn stack_until(g: &mut Game, entries: usize) {
    let turn = (g.turn().number, g.active_player());
    for _ in 0..24 {
        let decision = Driver::request(g, u64::MAX);
        assert_eq!((g.turn().number, g.active_player()), turn);
        if decision.reason == Reason::OrderTriggers {
            let Shape::Order { items, .. } = decision.shape else {
                panic!("trigger order shape");
            };
            g.respond(decision.player, decision.id, Answer::Order { order: items })
                .unwrap();
            continue;
        }
        assert_eq!(decision.reason, Reason::Priority);
        if g.state.rules.stack.len() == entries {
            return;
        }
        Driver::pass(g);
    }
    panic!("stack did not settle to {entries} entries");
}

fn number(g: &mut Game, source: ObjectId, counter: CounterKind, max: i64) -> Decision<Rules> {
    let decision = Driver::request(g, 1);
    assert_eq!(decision.player, PlayerId(0));
    assert_eq!(
        decision.reason,
        Reason::CounterRemovalCost { source, counter }
    );
    assert_eq!(
        decision.shape,
        Shape::Number {
            min: Quantity::zero(),
            max: Some(max.into()),
        }
    );
    let QueryResult::Complete(QueryValue::Observation(own)) =
        g.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("payer observation");
    };
    assert_eq!(own.decision.as_ref().unwrap().reason.code(), 46);
    assert!(own.decision_context.as_ref().unwrap().source.is_some());
    for seat in 1..4 {
        let QueryResult::Complete(QueryValue::Observation(other)) =
            g.observe(PlayerId(seat), Budget::unlimited())
        else {
            panic!("other seat observation");
        };
        assert!(other.decision.is_none());
        assert!(other.decision_context.is_none());
    }
    assert_recoverable_pending(g);
    decision
}

fn reject_snapshot(g: &Game, mutate: impl FnOnce(&mut Value)) {
    assert!(
        restore_modified(g, |state| {
            mutate(state["stack"].as_array_mut().unwrap().last_mut().unwrap());
        })
        .is_err()
    );
}

fn restore_modified(g: &Game, mutate: impl FnOnce(&mut Value)) -> Result<Game, String> {
    let mut saved: Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    mutate(&mut saved["state"]);
    let state: State = serde_json::from_value(saved["state"].clone()).unwrap();
    saved["state_sha256"] = json!(mtg_contracts::digest(&state).unwrap());
    Game::restore(
        g.prepared.as_ref().clone(),
        &mtg_contracts::canonical(&saved).unwrap(),
    )
}

fn activation_entry(g: &Game) -> Value {
    serde_json::to_value(g.state.rules.stack.last().unwrap()).unwrap()
}

fn target_player(g: &mut Game, player: u8) {
    let d = Driver::request(g, u64::MAX);
    g.respond(
        d.player,
        d.id,
        d.entity_targets(vec![TargetEntity::Player {
            player: PlayerId(player),
        }]),
    )
    .unwrap();
}

fn choose_payment_order(g: &mut Game, positive: bool) {
    let d = Driver::request(g, u64::MAX);
    if d.reason == Reason::OrderCosts {
        assert!(positive);
        assert_recoverable_pending(g);
        g.respond(d.player, d.id, d.pick_one(&d.candidates[0]).unwrap())
            .unwrap();
    } else {
        assert_eq!(d.reason, Reason::Priority);
    }
}

fn reservoir() -> Game {
    Game::with_trace(
        four_libraries(
            board(&[RESERVOIR, DISENCHANT])
                .permanent_or_hand("Geistflame Reservoir", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Yavimaya Coast", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Disenchant", 1, 1, true)
                .permanent_or_hand("Plains", 1, 1, false)
                .permanent_or_hand("Plains", 1, 1, false),
        )
        .prepare(),
        TraceMode::Detailed,
    )
}

#[test]
fn reservoir_count_survives_disenchant_and_restore() {
    let mut g = reservoir();
    let reservoir = Driver::object(&g, 0);
    assert_eq!(g.active_player(), Some(PlayerId(0)));
    let turn = g.turn().number;
    let charge = CounterKind::Named {
        name: "charge".into(),
    };
    for (index, bolt) in (1..=3).enumerate() {
        Driver::cast(&mut g, CardId(bolt));
        target_player(&mut g, 3);
        Driver::pay(&mut g, &[bolt + 3]);
        stack_until(&mut g, 0);
        assert_eq!(
            g.current(reservoir).unwrap().counter_count(&charge),
            (index as i64 + 1).into()
        );
    }

    Driver::action(&mut g, activate(reservoir, 0));
    let d = number(&mut g, reservoir, charge, 3);
    reject_snapshot(&g, |entry| entry["counter_removal"] = json!({"count":"2"}));
    for outside in [-1, 4] {
        assert!(
            g.respond(
                d.player,
                d.id,
                Answer::Number {
                    value: outside.into()
                }
            )
            .is_err()
        );
    }
    assert!(
        g.respond(d.player, d.id + 1, Answer::Number { value: 2.into() })
            .is_err()
    );
    g.respond(d.player, d.id, Answer::Number { value: 2.into() })
        .unwrap();
    let forged = restore_modified(&g, |state| {
        state["pending"]["decision"]["reason"]["counter"] = json!(CounterKind::Lore);
    });
    assert!(matches!(forged, Err(error) if error.contains("counter removal offer changed")));
    let target = Driver::request(&mut g, 1);
    assert!(matches!(target.reason, Reason::Targets { .. }));
    assert_recoverable_pending(&g);
    reject_snapshot(&g, |entry| {
        entry.as_object_mut().unwrap().remove("counter_removal");
    });
    reject_snapshot(&g, |entry| {
        entry["counter_removal"]["paid"] = entry["source_facts"].clone();
    });
    // Bound the outer activation's cost, then take a checkpoint inside a
    // mana activation before the parent resumes its payment.
    target_player(&mut g, 2);
    let mana = Driver::request(&mut g, 1);
    assert!(matches!(mana.reason, Reason::Mana { .. }));
    assert_restorable(&g);
    let land = Driver::object(&g, 7);
    let source = mana
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: land },
        })
        .unwrap();
    g.respond(
        mana.player,
        mana.id,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    )
    .unwrap();
    let ability = Driver::request(&mut g, 1);
    assert!(matches!(ability.reason, Reason::ManaAbility { .. }));
    let answer = ability
        .pick_one(&Candidate::ManaAbility {
            ability: ManaAbilityIdentity::Printed { index: 1 },
        })
        .unwrap();
    g.respond(ability.player, ability.id, answer).unwrap();
    let color = Driver::request(&mut g, 1);
    assert!(matches!(color.reason, Reason::ManaColor { .. }));
    assert!(matches!(g.state.rules.frame, Frame::ManaAbility { .. }));
    assert_recoverable_pending(&g);
    g.respond(
        color.player,
        color.id,
        color
            .pick_one(&Candidate::Color { color: Color::G })
            .unwrap(),
    )
    .unwrap();
    let mut drift = g.fork();
    assert!(matches!(
        Driver::request(&mut drift, 1).reason,
        Reason::Mana { .. }
    ));
    // Inject one changed live fact during the open mana window. The locked
    // count stays at two and the engine must reverse the incomplete payment.
    let mut state = serde_json::to_value(&drift.state).unwrap();
    state["objects"]["0"]["counters"][0]["count"] = json!("1");
    drift.state = serde_json::from_value(state).unwrap();
    Driver::pay(&mut drift, &[8]);
    assert_eq!(Driver::request(&mut drift, 1).reason, Reason::Priority);
    assert!(drift.state.rules.stack.is_empty());
    assert!(!drift.current(reservoir).unwrap().tapped);
    let charge = CounterKind::Named {
        name: "charge".into(),
    };
    assert_eq!(
        drift.current(reservoir).unwrap().counter_count(&charge),
        1.into()
    );

    Driver::pay(&mut g, &[8]);
    choose_payment_order(&mut g, true);
    let d = Driver::request(&mut g, 1);
    assert_eq!((d.player, d.reason), (PlayerId(0), Reason::Priority));
    assert_eq!(activation_entry(&g)["counter_removal"]["count"], "2");
    assert_restorable(&g);

    Driver::pass(&mut g);
    assert_eq!(Driver::request(&mut g, 1).player, PlayerId(1));
    Driver::cast(&mut g, CardId(9));
    Driver::pick_object(&mut g, reservoir);
    Driver::pay(&mut g, &[10, 11]);
    reject_snapshot(&g, |entry| entry["counter_removal"] = json!({"count":"2"}));
    stack_until(&mut g, 1);
    assert!(g.current(reservoir).is_err());
    let entry = activation_entry(&g);
    assert_eq!(
        entry["counter_removal"]["paid"]["counters"][0]["count"],
        "3"
    );
    assert_eq!(entry["source_facts"]["counters"][0]["count"], "1");
    assert_eq!(entry["source_facts"]["object"], json!(reservoir));
    assert_eq!(entry["source_facts"]["tapped"], true);
    assert_eq!(entry["counter_removal"]["count"], "2");
    for tamper in [
        "excess",
        "incarnation",
        "controller",
        "kind",
        "missing",
        "zero",
    ] {
        reject_snapshot(&g, |entry| {
            let payment = &mut entry["counter_removal"];
            match tamper {
                "excess" => payment["count"] = json!("4"),
                "incarnation" => payment["paid"]["object"]["incarnation"] = json!(99),
                "controller" => payment["paid"]["controller"] = json!(PlayerId(1)),
                "kind" => payment["paid"]["counters"][0]["kind"] = json!(CounterKind::Lore),
                "missing" => {
                    payment.as_object_mut().unwrap().remove("paid");
                }
                "zero" => payment["count"] = json!("0"),
                _ => unreachable!(),
            }
        });
    }
    let mut expected = g.state.rules.players[2].life.clone();
    expected.subtract(&2.into());
    assert_recoverable((&g).into());
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    stack_until(&mut g, 0);
    assert_eq!(g.state.rules.players[2].life, expected);
    assert!(g.trace().occurrences().any(|occurrence| {
        occurrence
            .before
            .damage_sources
            .iter()
            .any(|fact| fact.object == reservoir)
    }));
    assert_eq!(
        (g.turn().number, g.active_player()),
        (turn, Some(PlayerId(0)))
    );
    assert_recoverable((&g).into());
}

#[test]
fn reservoir_zero_and_unpayable_price_have_no_removal() {
    let mut g = reservoir();
    let source = Driver::object(&g, 0);
    let mut other_ability = g.fork();
    Driver::action(&mut other_ability, activate(source, 1));
    Driver::pay(&mut other_ability, &[4, 5]);
    assert_eq!(
        Driver::request(&mut other_ability, 1).reason,
        Reason::Priority
    );
    assert_eq!(other_ability.state.rules.stack.len(), 1);
    reject_snapshot(&other_ability, |entry| {
        entry["counter_removal"] = json!({"count":"0"});
    });
    let charge = CounterKind::Named {
        name: "charge".into(),
    };
    Driver::action(&mut g, activate(source, 0));
    let d = number(&mut g, source, charge.clone(), 0);
    g.respond(
        d.player,
        d.id,
        Answer::Number {
            value: Quantity::zero(),
        },
    )
    .unwrap();
    target_player(&mut g, 2);
    let mut failed = g.fork();
    Driver::pay(&mut failed, &[4]);
    assert_eq!(Driver::request(&mut failed, 1).reason, Reason::Priority);
    assert!(failed.state.rules.stack.is_empty());
    assert!(!failed.current(source).unwrap().tapped);
    assert!(!failed.current(Driver::object(&failed, 4)).unwrap().tapped);
    assert_eq!(
        failed.current(source).unwrap().counter_count(&charge),
        Quantity::zero()
    );
    assert_recoverable((&failed).into());

    Driver::pay(&mut g, &[4, 5]);
    choose_payment_order(&mut g, false);
    assert_eq!(
        activation_entry(&g)["counter_removal"],
        json!({"count":"0"})
    );
    let before = g.state.rules.players[2].life.clone();
    stack_until(&mut g, 0);
    assert_eq!(g.state.rules.players[2].life, before);
    assert!(g.current(source).unwrap().tapped);
    assert!(!g.trace().occurrences().any(|occurrence| {
        matches!(occurrence.proposed, ProposedEvent::PayCounterCost { .. })
            || !occurrence.before.damage_sources.is_empty()
    }));
    assert_recoverable((&g).into());
}

fn age_ant_man(g: &mut Game) {
    let first = g.turn().number;
    let mut turns = vec![];
    for _ in 0..320 {
        let d = Driver::request(g, 1);
        let turn = g.turn().number;
        if turn > first && turns.last().is_none_or(|(previous, _)| *previous != turn) {
            turns.push((turn, g.active_player().unwrap()));
        }
        if turn == first + 4
            && g.turn().step == TurnStep::PrecombatMain
            && d.reason == Reason::Priority
            && g.state.rules.stack.is_empty()
        {
            assert_eq!(
                turns,
                [
                    (first + 1, PlayerId(1)),
                    (first + 2, PlayerId(2)),
                    (first + 3, PlayerId(3)),
                    (first + 4, PlayerId(0)),
                ]
            );
            return;
        }
        let answer = match d.reason {
            Reason::Priority => d
                .pick_one(&Candidate::Action {
                    action: Action::Pass,
                })
                .unwrap(),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision while aging Ant-Man: {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("Ant-Man did not reach the next turn of its controller");
}

#[test]
fn ant_man_announces_without_targets_and_creates_only_paid_insects() {
    let mut g = Game::with_trace(
        four_libraries(
            board(&[ANT_MAN])
                .permanent_or_hand("The Astonishing Ant-Man", 0, 0, true)
                .permanent_or_hand("Sign in Blood", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false),
        )
        .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[7, 8]);
    reject_snapshot(&g, |entry| entry["counter_removal"] = json!({"count":"0"}));
    stack_until(&mut g, 0);
    let source = Driver::object(&g, 0);
    let before = Driver::request(&mut g, 1);
    assert!(!g.current(source).unwrap().attack_ready);
    assert!(!before.candidates.contains(&Candidate::Action {
        action: activate(source, 0)
    }));
    age_ant_man(&mut g);
    assert!(g.current(source).unwrap().attack_ready);
    Driver::cast(&mut g, CardId(1));
    let d = Driver::request(&mut g, 1);
    g.respond(d.player, d.id, d.player_targets(vec![PlayerId(0)]))
        .unwrap();
    Driver::pay(&mut g, &[2, 3]);
    stack_until(&mut g, 0);
    assert_eq!(
        g.current(source)
            .unwrap()
            .counter_count(&CounterKind::PlusOnePlusOne),
        3.into()
    );
    Driver::action(&mut g, activate(source, 0));
    let d = number(&mut g, source, CounterKind::PlusOnePlusOne, 3);
    for count in [0_i64, 1, 3] {
        let mut branch = g.fork();
        branch
            .respond(
                d.player,
                d.id,
                Answer::Number {
                    value: count.into(),
                },
            )
            .unwrap();
        assert!(matches!(
            Driver::request(&mut branch, 1).reason,
            Reason::Mana { .. }
        ));
        Driver::pay(&mut branch, &[4, 5, 6]);
        choose_payment_order(&mut branch, count > 0);
        stack_until(&mut branch, 0);
        assert!(branch.current(source).unwrap().tapped);
        assert_eq!(
            branch
                .current(source)
                .unwrap()
                .counter_count(&CounterKind::PlusOnePlusOne),
            (3 - count).into()
        );
        let removals = branch.trace().occurrences().filter(|event| {
            matches!(event.proposed, ProposedEvent::PayCounterCost { object, .. } if object == source)
        }).count();
        assert_eq!(removals, usize::from(count > 0));
        let creations = branch.trace().occurrences().filter(|event| {
            matches!(event.proposed, ProposedEvent::CreateTokens { source: creator, .. } if creator == source)
        }).count();
        assert_eq!(creations, usize::from(count > 0));
        let QueryResult::Complete(QueryValue::Observation(o)) =
            branch.observe(PlayerId(0), Budget::unlimited())
        else {
            panic!("token observation");
        };
        let insects: Vec<_> = o
            .view
            .objects
            .iter()
            .filter(|object| {
                object.zone == Zone::Battlefield
                    && object
                        .characteristics
                        .as_ref()
                        .is_some_and(|c| c.subtypes == ["Insect"])
            })
            .collect();
        assert_eq!(insects.len() as i64, count);
        for insect in insects {
            let c = insect.characteristics.as_ref().unwrap();
            assert_eq!(insect.controller, PlayerId(0));
            assert_eq!(c.colors, [Color::G]);
            assert!(c.has_type(CardKind::Creature));
            assert_eq!(c.power, Some(1.into()));
            assert_eq!(c.toughness, Some(1.into()));
        }
        assert_recoverable((&branch).into());
    }
}
