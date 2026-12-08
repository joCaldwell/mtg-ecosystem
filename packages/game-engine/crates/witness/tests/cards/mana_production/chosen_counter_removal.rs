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
fn rasputin_requires_a_nonnegative_minimum_for_chosen_counter_removal() {
    use mtg_contracts::kir::{ExecutionTier, definition_tiers};

    let result = mtg_witness::compile_pinned(RASPUTIN);
    let CompileResult::Lowered { mut definition } = result else {
        panic!("whole Rasputin must lower: {result:?}");
    };
    assert!(
        definition_tiers(&definition)
            .unwrap()
            .admits(ExecutionTier::Executes)
    );
    let cost = definition.mana_abilities[0]
        .costs
        .0
        .iter_mut()
        .find_map(|term| match term {
            CostTerm::RemoveSourceCounters { cost } => Some(cost),
            _ => None,
        })
        .expect("Rasputin's chosen removal cost");
    assert_eq!(cost.amount, CounterCostAmount::Chosen { minimum: 1.into() });
    cost.amount = CounterCostAmount::Chosen {
        minimum: (-1).into(),
    };
    assert!(definition_tiers(&definition).is_err());
}

fn dream() -> CounterKind {
    CounterKind::Named {
        name: "dream".into(),
    }
}

fn rasputin_entry() -> Game {
    let board = board(RASPUTIN, "Rasputin, the Oneiromancer")
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false);
    let mut game = Game::with_trace(with_libraries(board).prepare(), TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2, 3]);
    pass_round(&mut game);
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    assert!(matches!(
        &game.state.rules.stack[..],
        [entry] if matches!(entry.kind, StackKind::Triggered { .. })
    ));
    game
}

fn battlefield_tokens<'a>(game: &'a Game, name: &'a str) -> impl Iterator<Item = &'a Object> {
    game.state.rules.objects.values().filter(move |object| {
        object.zone == Zone::Battlefield
            && game.state.rules.tokens.contains_key(&object.id.card)
            && game
                .copiable_definition(object.id)
                .is_ok_and(|d| d.name == name)
    })
}

/// CR 111.2, 608.2h, 800.4a: determine the opponents and token creators
/// during resolution, including a departure with the trigger on the stack.
#[test]
fn rasputin_counts_opponents_and_creates_their_goblins_at_resolution() {
    let entered = rasputin_entry();
    let source = Driver::object(&entered, 0);
    for (concedes, opponents) in [
        (None, &[PlayerId(1), PlayerId(2), PlayerId(3)][..]),
        (Some(PlayerId(2)), &[PlayerId(1), PlayerId(3)][..]),
    ] {
        let mut game = entered.fork();
        if let Some(player) = concedes {
            game.concede(player).unwrap();
            assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
            assert_eq!(game.state.rules.stack.len(), 1);
        }
        assert_eq!(game.current(source).unwrap().zone, Zone::Battlefield);
        assert_eq!(
            game.current(source).unwrap().counter_count(&dream()),
            0.into()
        );
        assert!(battlefield_tokens(&game, "Goblin Token").next().is_none());
        assert_eq!(&game.live_players()[1..], opponents);
        pass_round(&mut game);
        assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
        assert!(game.state.rules.stack.is_empty());
        assert_eq!(
            game.current(source).unwrap().counter_count(&dream()),
            Quantity::from(opponents.len() as i64)
        );
        let mut goblins: Vec<_> = battlefield_tokens(&game, "Goblin Token")
            .map(|goblin| {
                let stats = game.characteristics(goblin.id).unwrap();
                assert_eq!(
                    (stats.power, stats.toughness),
                    (Some(1.into()), Some(1.into()))
                );
                assert_eq!(stats.colors, vec![Color::R]);
                (
                    game.state.rules.cards[&goblin.id.card].owner,
                    goblin.controller,
                )
            })
            .collect();
        goblins.sort_unstable();
        assert_eq!(
            goblins,
            opponents.iter().map(|&p| (p, p)).collect::<Vec<_>>()
        );
        assert_recoverable((&game).into());
    }
}

/// CR 302.6: wait until seat zero's next turn before testing either tap cost.
fn rasputin_ready() -> Game {
    let mut game = rasputin_entry();
    pass_round(&mut game);
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    let turn = game.turn().number;
    advance_round(&mut game, turn);
    game
}

/// CR 118.3, 601.2b/h, 602.2b, 605.3b: announce a payable count and
/// produce exactly the mana that the settled counter cost buys.
#[test]
fn rasputin_offers_and_pays_one_to_its_dream_counter_balance() {
    let mut game = rasputin_ready();
    let source = Driver::object(&game, 0);
    activate_mana(&mut game, Q, 0);
    let decision = Driver::request(&mut game, 1);
    assert_eq!(decision.player, P0);
    assert_eq!(
        decision.reason,
        Reason::CounterRemovalCost {
            source,
            counter: dream()
        }
    );
    let Shape::Number {
        min,
        max: Some(max),
    } = &decision.shape
    else {
        panic!("expected a bounded counter removal decision: {decision:?}");
    };
    let (min, max) = (
        i64::from(min.to_u32().unwrap()),
        i64::from(max.to_u32().unwrap()),
    );
    assert_eq!((min, max), (1, 3));

    game = restore_snapshot(&game, &game.snapshot().unwrap());
    assert_eq!(Driver::request(&mut game, 1), decision);
    let own = observation(&game, P0);
    let projected = own.decision.unwrap();
    assert_eq!(projected.shape, decision.shape);
    let context = own.decision_context.unwrap().source.unwrap();
    let Reason::CounterRemovalCost {
        source: visible_source,
        ..
    } = projected.reason
    else {
        panic!("expected the payer's projected counter removal decision");
    };
    assert_eq!(context.object, Some(visible_source));
    assert_eq!(context.oracle_id, "c16fd2b9-9147-43bc-aa08-6d1bddf1d3e8");
    assert_eq!(
        context.text,
        "{T}, Remove one or more dream counters from ~: Add that much {C}."
    );
    for player in [PlayerId(1), PlayerId(2), PlayerId(3)] {
        let other = observation(&game, player);
        assert!(other.decision.is_none());
        assert!(other.decision_context.is_none());
    }
    assert_recoverable_pending(&game);

    for value in [min - 1, max + 1] {
        assert!(
            game.respond(
                P0,
                decision.id,
                Answer::Number {
                    value: value.into()
                }
            )
            .is_err()
        );
    }
    for count in min..=max {
        let mut paid = game.fork();
        answer(&mut paid, &decision, count);
        let offer = order(&mut paid);
        pick_order(&mut paid, &offer, 0);
        assert_eq!(Driver::request(&mut paid, Q).reason, Reason::Priority);
        let rasputin = paid.current(source).unwrap();
        assert!(rasputin.tapped);
        assert_eq!(rasputin.counter_count(&dream()), (max - count).into());
        assert_eq!(mana(&paid, Color::C), count.into());
        assert_recoverable((&paid).into());

        if count == max {
            let turn = paid.turn().number;
            advance_round(&mut paid, turn);
            let rasputin = paid.current(source).unwrap();
            assert!(!rasputin.tapped);
            assert_eq!(rasputin.counter_count(&dream()), 0.into());
            let priority = Driver::request(&mut paid, Q);
            assert!(!priority.candidates.contains(&Candidate::Action {
                action: Action::ActivateMana { object: source },
            }));
            assert!(
                paid.respond(P0, priority.id, priority.activate_mana(source))
                    .is_err()
            );
        }
    }
}

#[test]
fn rasputin_pays_one_dream_counter_to_create_its_knight() {
    let mut game = rasputin_ready();
    let source = Driver::object(&game, 0);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    assert!(game.current(source).unwrap().tapped);
    assert_eq!(
        game.current(source).unwrap().counter_count(&dream()),
        2.into()
    );
    pass_round(&mut game);
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    let knights: Vec<_> = battlefield_tokens(&game, "Knight Token").collect();
    let [knight] = knights.as_slice() else {
        panic!("expected one Knight")
    };
    assert_eq!(game.state.rules.cards[&knight.id.card].owner, P0);
    assert_eq!(knight.controller, P0);
    let stats = game.characteristics(knight.id).unwrap();
    assert_eq!(
        (stats.power, stats.toughness),
        (Some(2.into()), Some(2.into()))
    );
    assert_eq!(stats.colors, vec![Color::W]);
    assert_recoverable((&game).into());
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
            assert!(change.placed_by.is_empty());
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
