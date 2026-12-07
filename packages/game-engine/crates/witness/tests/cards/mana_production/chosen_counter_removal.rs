//! CR 601.2b/h, 602.2b, 605.3, 106.12a, 733.1: pay an announced
//! counter count during a mana activation and read the settled cost.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::CounterKind;
use serde_json::{Value, json};

const FOUNTAIN: &str =
    include_str!("../../../../../tests/fixtures/cards/0799df10-b489-4f79-bf98-7a0c500b46a1.json");
const WHITE_KNIGHT: &str =
    include_str!("../../../../../tests/fixtures/cards/ddb021df-ae4a-4ac1-8353-d0b375761714.json");
const RASPUTIN: &str =
    include_str!("../../../../../tests/fixtures/cards/c16fd2b9-9147-43bc-aa08-6d1bddf1d3e8.json");

#[test]
fn chosen_mana_counter_removal_requires_the_zero_based_cost() {
    use mtg_contracts::{CostTerm, CounterCostAmount, kir::definition_tiers};

    let CompileResult::Unsupported { reason, .. } = mtg_witness::compile_pinned(RASPUTIN) else {
        panic!("whole Rasputin must remain unsupported");
    };
    assert_eq!(reason, "operand:amount:chosen_counter_removal_minimum");
    let CompileResult::Lowered { mut definition } = mtg_witness::compile_pinned(FOUNTAIN) else {
        panic!("whole Fountain must lower");
    };
    for cost in &mut definition.mana_abilities[0].costs.0 {
        if let CostTerm::RemoveSourceCounters { cost } = cost {
            cost.amount = CounterCostAmount::Chosen { minimum: 1.into() };
        }
    }
    assert!(definition_tiers(&definition).is_err());
}

fn storage() -> CounterKind {
    CounterKind::Named {
        name: "storage".into(),
    }
}

fn with_libraries(mut board: Board) -> Board {
    for (seat, name) in ["Plains", "Island", "Swamp", "Mountain"]
        .into_iter()
        .enumerate()
    {
        for _ in 0..12 {
            board = board.library_card(name, seat as u8);
        }
    }
    board
}

fn advance_round(game: &mut Game, current: u64) {
    let mut turn = current;
    let mut seat = 0;
    for _ in 0..160 {
        let decision = Driver::request(game, Q);
        if game.turn().number != turn {
            turn += 1;
            seat = (seat + 1) % 4;
            assert_eq!(game.turn().number, turn);
        }
        assert_eq!(game.active_player(), Some(PlayerId(seat)));
        if turn == current + 4 && game.turn().step == TurnStep::PrecombatMain {
            assert_eq!(decision.reason, Reason::Priority);
            return;
        }
        let answer = match decision.reason {
            Reason::Priority => decision.pass(),
            Reason::Attackers => decision.attack(vec![]),
            Reason::Discard => decision.pick_one(&decision.candidates[0]).unwrap(),
            other => panic!("unexpected decision advancing round: {other:?}"),
        };
        game.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("did not reach seat zero's next main phase");
}

fn fountain(count: i64, aura: bool, floating_white: bool) -> Game {
    let mut board = board_with(&[FOUNTAIN, WHITE_KNIGHT, WILD_GROWTH])
        .permanent_or_hand("Fountain of Cho", 0, 0, true)
        .permanent_or_hand("White Knight", 0, 0, true)
        .permanent_or_hand("Wild Growth", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false);
    if floating_white {
        board = board.permanent_or_hand("Plains", 0, 0, false);
    }
    let mut game = Game::with_trace(with_libraries(board).prepare(), TraceMode::Detailed);
    let land = Driver::object(&game, 0);
    Driver::action(&mut game, Action::PlayLand { object: land });
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    let land = Driver::object(&game, 0);
    assert!(game.current(land).unwrap().tapped);
    assert_eq!(
        game.current(land).unwrap().counter_count(&storage()),
        0.into()
    );
    let turn = game.turn().number;
    advance_round(&mut game, turn);
    for n in 1..=count {
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: land,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        pass_round(&mut game);
        assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
        assert_eq!(
            game.current(land).unwrap().counter_count(&storage()),
            n.into()
        );
        let turn = game.turn().number;
        advance_round(&mut game, turn);
    }
    if aura {
        put_aura_on_land(&mut game, 2, 0, &[3]);
    }
    assert_eq!(mana(&game, Color::W), 0.into());
    assert_eq!(mana(&game, Color::G), 0.into());
    assert!(!game.current(land).unwrap().tapped);
    if floating_white {
        activate_mana(&mut game, Q, 4);
        assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
        assert_eq!(mana(&game, Color::W), 1.into());
    }
    game
}

fn observation(game: &Game, player: PlayerId) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(value)) =
        game.observe(player, Budget::unlimited())
    else {
        panic!("expected observation");
    };
    value
}

fn announce(game: &mut Game, max: i64) -> Decision<Rules> {
    activate_mana(game, Q, 0);
    let number = Driver::request(game, 1);
    assert_eq!(number.player, P0);
    assert_eq!(
        number.reason,
        Reason::CounterRemovalCost {
            source: Driver::object(game, 0),
            counter: storage(),
        }
    );
    assert_eq!(
        number.shape,
        Shape::Number {
            min: 0.into(),
            max: Some(max.into())
        }
    );
    let own = observation(game, P0);
    let context = own.decision_context.unwrap().source.unwrap();
    let Reason::CounterRemovalCost { source, .. } = own.decision.unwrap().reason else {
        panic!("projected reason must name the source");
    };
    assert_eq!(context.object, Some(source));
    assert_eq!(context.oracle_id, "0799df10-b489-4f79-bf98-7a0c500b46a1");
    assert_eq!(
        context.text,
        "{T}, Remove any number of storage counters from this land: Add {W} for each storage counter removed this way."
    );
    assert!(
        mtg_core::mana_advice::payment_advice(&game.prepared.catalog, &observation(game, P0))
            .is_none()
    );
    for player in [PlayerId(1), PlayerId(2), PlayerId(3)] {
        let other = observation(game, player);
        assert!(other.decision.is_none());
        assert!(other.decision_context.is_none());
    }
    number
}

fn answer(game: &mut Game, number: &Decision<Rules>, count: i64) {
    game.respond(
        number.player,
        number.id,
        Answer::Number {
            value: count.into(),
        },
    )
    .unwrap();
}

fn order(game: &mut Game) -> Decision<Rules> {
    let order = Driver::request(game, 1);
    assert_eq!(order.reason, Reason::OrderCosts);
    assert_eq!(order.candidates.len(), 2);
    order
}

fn pick_order(game: &mut Game, offer: &Decision<Rules>, index: usize) {
    game.respond(
        offer.player,
        offer.id,
        offer.pick_one(&offer.candidates[index]).unwrap(),
    )
    .unwrap();
}

#[test]
fn fountain_defines_white_while_it_has_no_counters() {
    let mut game = Game::new(
        with_libraries(
            board_with(&[FOUNTAIN])
                .permanent_or_hand("Exotic Orchard", 0, 0, false)
                .permanent_or_hand("Fountain of Cho", 1, 1, false),
        )
        .prepare(),
    );
    let fountain = Driver::object(&game, 1);
    assert_eq!(
        game.current(fountain).unwrap().counter_count(&storage()),
        0.into()
    );
    activate_mana(&mut game, Q, 0);
    let offer = Driver::request(&mut game, Q);
    assert!(matches!(offer.reason, Reason::ManaColor { .. }));
    assert_eq!(offer.candidates, [Candidate::Color { color: Color::W }]);
    pick_color(&mut game, Q, Color::W);
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    assert_eq!(mana(&game, Color::W), 1.into());
    assert_recoverable((&game).into());
}

#[test]
fn fountain_cannot_pay_with_an_unrelated_counter_kind() {
    use mtg_contracts::{FunctioningZone, StaticAbility, StaticEffect};

    let charge = CounterKind::Named {
        name: "charge".into(),
    };
    let mut catalog = catalog_with(&[FOUNTAIN]);
    let fountain = catalog
        .definitions
        .iter_mut()
        .find(|definition| definition.name == "Fountain of Cho")
        .unwrap();
    fountain.source_labels = None;
    fountain.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::EntersWithCounters {
            kind: charge.clone(),
            count: 3.into(),
            per: None,
        },
    });
    fountain.capabilities = fountain.requirements();
    let mut game = Game::new(
        with_libraries(
            Board::new(catalog, "mana-counter-kind")
                .step(TurnStep::PrecombatMain)
                .permanent_or_hand("Fountain of Cho", 0, 0, true),
        )
        .prepare(),
    );
    let land = Driver::object(&game, 0);
    Driver::action(&mut game, Action::PlayLand { object: land });
    loop {
        let offer = Driver::request(&mut game, Q);
        if offer.reason == Reason::Priority {
            break;
        }
        assert!(matches!(offer.reason, Reason::Replacement { .. }));
        game.respond(P0, offer.id, offer.pick_one(&offer.candidates[0]).unwrap())
            .unwrap();
    }
    let land = Driver::object(&game, 0);
    assert_eq!(game.current(land).unwrap().counter_count(&charge), 3.into());
    let turn = game.turn().number;
    advance_round(&mut game, turn);
    activate_mana(&mut game, Q, 0);
    let number = Driver::request(&mut game, Q);
    assert_eq!(
        number.reason,
        Reason::CounterRemovalCost {
            source: land,
            counter: storage(),
        }
    );
    assert_eq!(
        number.shape,
        Shape::Number {
            min: 0.into(),
            max: Some(0.into()),
        }
    );
    answer(&mut game, &number, 0);
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    assert_eq!(game.current(land).unwrap().counter_count(&charge), 3.into());
    assert_eq!(mana(&game, Color::W), 0.into());
}

fn reject(game: &Game, mutate: impl FnOnce(&mut Value)) {
    let mut saved: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    mutate(&mut saved["state"]);
    let state: State = serde_json::from_value(saved["state"].clone()).unwrap();
    saved["state_sha256"] = json!(mtg_contracts::digest(&state).unwrap());
    assert!(
        Game::restore(
            game.prepared.as_ref().clone(),
            &mtg_contracts::canonical(&saved).unwrap()
        )
        .is_err()
    );
}

#[test]
fn fountain_zero_and_positive_mana_at_priority() {
    for (balance, count) in [(0, 0), (3, 0), (3, 1), (3, 3)] {
        let mut game = fountain(balance, true, false);
        let land = Driver::object(&game, 0);
        let start = game.trace().occurrences().count();
        let turn = game.turn().number;
        let number = announce(&mut game, balance);
        assert_eq!(game.quote_mana_counter_removal(P0).unwrap(), None);
        for (id, value) in [
            (number.id + 1, 0),
            (number.id, -1),
            (number.id, balance + 1),
        ] {
            assert!(
                game.respond(
                    P0,
                    id,
                    Answer::Number {
                        value: value.into()
                    }
                )
                .is_err()
            );
        }
        answer(&mut game, &number, count);
        if count > 0 {
            let offer = order(&mut game);
            pick_order(&mut game, &offer, (count == balance) as usize);
        }
        assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
        assert_eq!((game.turn().number, game.active_player()), (turn, Some(P0)));
        assert!(game.current(land).unwrap().tapped);
        assert_eq!(
            game.current(land).unwrap().counter_count(&storage()),
            (balance - count).into()
        );
        assert_eq!(mana(&game, Color::W), count.into());
        assert_eq!(mana(&game, Color::G), i64::from(count > 0).into());
        let changes: Vec<_> = game
            .trace()
            .occurrences()
            .skip(start)
            .flat_map(|row| &row.counter_changes)
            .collect();
        assert_eq!(changes.len(), usize::from(count > 0));
        if let [change] = changes.as_slice() {
            assert_eq!(change.counter, storage());
            assert_eq!(change.previous, balance.into());
            assert_eq!(change.current, (balance - count).into());
            assert!(change.placed_by.is_none());
        }
        assert_recoverable((&game).into());
    }
}

#[test]
fn fountain_policy_uses_the_enclosing_payable_deficit() {
    use mtg_sim::policy::{Policy, PolicyMemory};

    for (balance, white, paying, quote, expected) in [
        (3, false, false, None, 0),
        (3, true, true, Some(1), 1),
        (1, false, true, Some(2), 1),
        (0, false, true, Some(2), 0),
    ] {
        let mut game = fountain(balance, false, white);
        if paying {
            Driver::cast(&mut game, CardId(1));
            assert!(matches!(
                Driver::request(&mut game, Q).shape,
                Shape::Pay { .. }
            ));
        }
        announce(&mut game, balance);
        assert_eq!(
            game.quote_mana_counter_removal(P0).unwrap(),
            quote.map(Into::into)
        );
        let answer = PolicyMemory::default()
            .choose_with_game(
                &game.prepared.catalog,
                Policy::Develop,
                &observation(&game, P0),
                &game,
            )
            .unwrap();
        assert!(matches!(answer, Answer::Number { value } if value == expected.into()));
    }
}

#[test]
fn fountain_white_knight_payment_restores_and_reverses() {
    let mut game = fountain(3, true, false);
    let land = Driver::object(&game, 0);
    let turn = game.turn().number;
    let old_history = game.state.rules.history.clone();
    Driver::cast(&mut game, CardId(1));
    let payment = Driver::request(&mut game, Q);
    assert!(matches!(payment.shape, Shape::Pay { .. }));
    assert!(
        mtg_core::mana_advice::payment_advice(&game.prepared.catalog, &observation(&game, P0))
            .is_none()
    );
    let number = announce(&mut game, 3);
    assert_eq!(game.quote_mana_counter_removal(P0).unwrap(), Some(2.into()));
    game = restore_snapshot(&game, &game.snapshot().unwrap());
    assert_recoverable_pending(&game);
    assert_eq!(game.quote_mana_counter_removal(P0).unwrap(), Some(2.into()));
    reject(&game, |state| {
        state["frame"]["activation"]["stage"] = json!("payment")
    });
    let mut zero = game.fork();
    answer(&mut zero, &number, 0);
    assert!(matches!(
        Driver::request(&mut zero, 1).shape,
        Shape::Pay { .. }
    ));
    let zero_state: Value = serde_json::from_str(&zero.snapshot().unwrap()).unwrap();
    let receipt = &zero_state["state"]["frame"]["cast"]["mana_activations"][0];
    assert_eq!(
        receipt["counter_removal"],
        json!({"count": "0", "event": null})
    );
    assert_eq!(receipt["cost_events"].as_array().unwrap().len(), 1);
    assert_eq!(receipt["credits"], json!([]));
    assert_recoverable((&zero).into());
    zero = restore_snapshot(&zero, &zero.snapshot().unwrap());
    Driver::pay(&mut zero, &[]);
    assert_eq!(Driver::request(&mut zero, Q).reason, Reason::Priority);
    assert_eq!(zero.state.rules.history, old_history);
    assert!(!zero.current(land).unwrap().tapped);
    assert_eq!(
        zero.current(land).unwrap().counter_count(&storage()),
        3.into()
    );
    let mut underpaid = game.fork();
    for (branch, count) in [(&mut underpaid, 1), (&mut game, 2)] {
        answer(branch, &number, count);
        let offer = order(branch);
        assert_recoverable_pending(branch);
        *branch = restore_snapshot(branch, &branch.snapshot().unwrap());
        for changed in [json!("0"), json!("4"), Value::Null] {
            reject(branch, |state| {
                state["frame"]["activation"]["order"]["counter_count"] = changed
            });
        }
        pick_order(branch, &offer, 0);
        assert!(matches!(
            Driver::request(branch, 1).shape,
            Shape::Pay { .. }
        ));
        assert_eq!(mana(branch, Color::W), count.into());
        assert_eq!(mana(branch, Color::G), 1.into());
        assert_recoverable((&*branch).into());
        *branch = restore_snapshot(branch, &branch.snapshot().unwrap());
        reject(branch, |state| {
            state["frame"]["cast"]["mana_activations"][0]["counter_removal"]["count"] = json!("3");
        });
        reject(branch, |state| {
            state["frame"]["cast"]["mana_activations"][0]["counter_removal"]["event"] = Value::Null;
        });
        reject(branch, |state| {
            let receipt = &mut state["frame"]["cast"]["mana_activations"][0];
            receipt["counter_removal"]["event"] = receipt["own_tap"].clone();
        });
        reject(branch, |state| {
            state["frame"]["cast"]["mana_activations"][0]["source"]["controller"] = json!(3);
        });
        reject(branch, |state| {
            state["frame"]["cast"]["mana_activations"][0]["source"]["object"] = json!(land);
            state["frame"]["cast"]["mana_activations"][0]["source"]["object"]["incarnation"] =
                json!(0);
        });
        reject(branch, |state| {
            state["frame"]["cast"]["mana_activations"][0]["ability"]["index"] = json!(2);
        });
        reject(branch, |state| {
            state["frame"]["cast"]["mana_activations"][0]["credits"][0]["buckets"][0]["amount"] =
                json!("7");
        });
        Driver::pay(branch, &[]);
        assert_eq!(Driver::request(branch, Q).reason, Reason::Priority);
        assert_eq!(
            (branch.turn().number, branch.active_player()),
            (turn, Some(P0))
        );
    }
    assert_eq!(game.state.rules.stack.len(), 1);
    pass_round(&mut game);
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    assert_eq!(
        game.current(Driver::object(&game, 1)).unwrap().zone,
        Zone::Battlefield
    );
    assert_eq!(
        game.current(land).unwrap().counter_count(&storage()),
        1.into()
    );
    assert_eq!(mana(&game, Color::W), 0.into());
    assert_eq!(mana(&game, Color::G), 1.into());

    assert!(underpaid.state.rules.stack.is_empty());
    assert_eq!(
        underpaid
            .current(Driver::object(&underpaid, 1))
            .unwrap()
            .zone,
        Zone::Hand { owner: P0 }
    );
    assert!(!underpaid.current(land).unwrap().tapped);
    assert_eq!(
        underpaid.current(land).unwrap().counter_count(&storage()),
        3.into()
    );
    assert_eq!(mana(&underpaid, Color::W), 0.into());
    assert_eq!(mana(&underpaid, Color::G), 0.into());
    assert_eq!(underpaid.state.rules.history, old_history);
    assert!(underpaid.state.rules.pending_triggers.is_empty());
    assert_recoverable((&underpaid).into());
}
