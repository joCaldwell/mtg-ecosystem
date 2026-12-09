//! CR 601.2g–h, 605.3: a preview of the offered spell payment is read-only.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::HybridPayment;
use mtg_core::mana_advice::{
    ActivationAdvice, PaymentAdvice, payment_advice, payment_advice_with_limit,
};
use mtg_core::testkit::*;

macro_rules! records {
    ($($id:literal),+ $(,)?) => {
        [$(include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))),+]
    };
}

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records![
        "2dbe8aaa-2e34-4552-8da7-cf8ecbbaa7b6",
        "9a02a9a7-39d9-4763-85d3-747a0540b60b",
        "94fac5fe-97d5-4c12-a80c-8efff9d853ae",
        "7190debf-708b-4f41-9714-0d0a5bd5a74e",
        "69d2e5f3-2f4d-4a36-bcd5-181164ecd894",
        "7a5dae5f-29ab-4996-b236-c754de8769bc",
        "043f869d-b11c-4c0d-9591-2bf0df7bde55",
        "ed7bdb3e-5c51-4547-9266-76a791e0b2b0",
        "a3a8a044-283d-443e-bc40-c2f826d70c22",
        "97159138-c34b-416e-b079-5c952383a243",
        "046f5783-cc7b-416a-8cf6-2bcef9c2cc1a",
        "dc974eb4-72b9-4213-887b-8ee684b93420",
        "c61ab8e1-ef23-465d-bcd3-f771434988b2",
        "ca204b66-8d0c-431a-8d34-282f7c2d17da",
        "3f48f6a7-906d-4287-8440-06bfabc93b89",
        "bbf9fd47-10e1-4749-b06f-4fe72200afc7",
        "0f1afedd-c60f-454f-b84a-c8117aec0128",
    ] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("payment witness failed to compile: {result:?}");
        };
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

fn board_with(catalog: Catalog) -> Board {
    Board::new(catalog, "payment-advice").step(TurnStep::PrecombatMain)
}

fn board() -> Board {
    board_with(catalog())
}

fn observe(game: &Game, seat: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(view)) = game
        .player_session(PlayerId(seat))
        .observe(Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    view
}

fn read(game: &mut Game, seat: u8) -> Observation {
    Driver::request(game, u64::MAX);
    observe(game, seat)
}

fn advice(game: &Game, view: &Observation) -> Option<PaymentAdvice> {
    payment_advice(&game.prepared.catalog, view)
}

pub(super) fn assert_no_advice(game: &Game, seat: PlayerId) {
    let view = observe(game, seat.0);
    assert!(matches!(
        view.decision.as_ref().unwrap().shape,
        Shape::Pay { .. }
    ));
    assert_eq!(advice(game, &view), None);
}

fn answer(game: &mut Game, view: &Observation, answer: Answer) {
    let query = game.player_session(view.view.viewer).check_response(
        view.decision.as_ref().unwrap().id.clone(),
        answer,
        Budget::unlimited(),
    );
    let QueryResult::Complete(QueryValue::Validated(receipt)) = query else {
        panic!("public answer was refused");
    };
    game.submit(receipt).unwrap();
}

fn mutation(game: &mut Game, card: u32, x: i64, colors: [Color; 2]) {
    Driver::cast(game, CardId(card));
    let decision = Driver::request(game, u64::MAX);
    assert_eq!(decision.reason, Reason::ManaCostChoices);
    let picks = colors
        .map(|color| {
            vec![
                decision
                    .index(&Candidate::HybridPayment {
                        payment: HybridPayment::Mana(color),
                    })
                    .unwrap(),
            ]
        })
        .into();
    Driver::answer(game, u64::MAX, Answer::Pick { picks });
    let decision = Driver::request(game, u64::MAX);
    assert_eq!(decision.reason, Reason::AnnounceX);
    Driver::answer(game, u64::MAX, Answer::Number { value: x.into() });
}

fn source_index(decision: &Decision<Viewer>, source: &ObjectHandle) -> Option<u32> {
    let Shape::Pay {
        step: PayStep::Produce { sources },
        ..
    } = &decision.shape
    else {
        return None;
    };
    let index = decision.index(&Candidate::Action {
        action: Action::ActivateMana {
            object: source.clone(),
        },
    })?;
    sources.contains(&index).then_some(index)
}

fn source_named(view: &Observation, name: &str) -> ObjectHandle {
    view.view
        .objects
        .iter()
        .find(|object| {
            object
                .names
                .as_ref()
                .is_some_and(|names| names.iter().any(|n| n == name))
                && source_index(view.decision.as_ref().unwrap(), &object.handle).is_some()
        })
        .unwrap_or_else(|| panic!("{name} must be offered"))
        .handle
        .clone()
}

fn current_quote<'a>(
    view: &'a Observation,
    stack: &StackHandle,
) -> Option<(&'a ManaCost, &'a ManaPool)> {
    let entry = view.view.stack.last()?;
    if entry.handle.as_ref() != Some(stack) || entry.cast_complete {
        return None;
    }
    let decision = view.decision.as_ref()?;
    let Shape::Pay { cost, pool, step } = &decision.shape else {
        return None;
    };
    matches!(
        (&decision.reason, step),
        (Reason::Mana { source: None }, PayStep::Produce { .. })
            | (Reason::SpendMana { source: None }, PayStep::Spend)
    )
    .then_some((cost, pool))
}

fn checked_pick(decision: &Decision<Viewer>, candidate: &Candidate<Viewer>) -> Option<Answer> {
    (decision
        .candidates
        .iter()
        .filter(|row| *row == candidate)
        .count()
        == 1)
        .then(|| decision.pick_one(candidate).ok())
        .flatten()
}

fn activate(game: &mut Game, mut view: Observation, step: &ActivationAdvice) -> Observation {
    let decision = view.decision.as_ref().unwrap();
    let source = source_index(decision, &step.source).unwrap();
    answer(
        game,
        &view,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
    view = read(game, view.view.viewer.0);
    if let Reason::ManaAbility { source } = &view.decision.as_ref().unwrap().reason {
        assert_eq!(source, &step.source);
        let pick = checked_pick(
            view.decision.as_ref().unwrap(),
            &Candidate::ManaAbility {
                ability: step.ability.clone(),
            },
        )
        .unwrap();
        answer(game, &view, pick);
        view = read(game, view.view.viewer.0);
    }
    if let Some(color) = step.color {
        assert_eq!(
            view.decision.as_ref().unwrap().reason,
            Reason::ManaColor {
                source: Some(step.source.clone()),
            }
        );
        let pick =
            checked_pick(view.decision.as_ref().unwrap(), &Candidate::Color { color }).unwrap();
        answer(game, &view, pick);
        view = read(game, view.view.viewer.0);
    }
    view
}

#[test]
fn confirmed_payment_advice_uses_fresh_offers_until_the_same_spell_is_paid() {
    let mut game = Game::new(
        board()
            .permanent_or_hand("Biomass Mutation", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Gilded Lotus", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let priority = read(&mut game, 0);
    assert_eq!(advice(&game, &priority), None);
    mutation(&mut game, 0, 4, [Color::G, Color::U]);
    let mut view = read(&mut game, 0);
    let Some(PaymentAdvice::Plan { stack, activations }) = advice(&game, &view) else {
        panic!("expected an affordable preview: {:?}", view.decision);
    };
    let (quote, _) = current_quote(&view, &stack).unwrap();
    let quote = quote.clone();
    assert_eq!(quote.generic, 4.into());
    assert_eq!(quote.colored, [Color::G, Color::U]);
    let lotus = source_named(&view, "Gilded Lotus");
    assert_eq!(activations.len(), 4);
    assert!(activations.iter().any(|step| step.source == lotus
        && step.color.is_some()
        && step.ability == ManaAbilityIdentity::Printed { index: 0 }));
    assert_recoverable_pending(&game);
    for step in &activations {
        let old = view.decision.as_ref().unwrap().id.clone();
        view = activate(&mut game, view, step);
        assert_eq!(
            current_quote(&view, &stack),
            Some((&quote, &step.pool_after))
        );
        assert!(matches!(
            game.player_session(PlayerId(0)).check_response(
                old,
                Answer::Pay {
                    pay: PayAnswer::Finish {
                        undo_on_failure: true
                    }
                },
                Budget::unlimited(),
            ),
            QueryResult::Rejected(_)
        ));
    }
    for expected_step in ["finish", "spend"] {
        let Some(PaymentAdvice::Answer {
            stack: bound,
            answer: next,
        }) = advice(&game, &view)
        else {
            panic!("expected exact {expected_step} answer");
        };
        assert_eq!(bound, stack);
        assert!(match &next {
            Answer::Pay {
                pay:
                    PayAnswer::Finish {
                        undo_on_failure: true,
                    },
            } => expected_step == "finish",
            Answer::Pay {
                pay: PayAnswer::Spend { .. },
            } => expected_step == "spend",
            _ => false,
        });
        assert_eq!(current_quote(&view, &stack).unwrap().0, &quote);
        answer(&mut game, &view, next);
        view = read(&mut game, 0);
    }
    assert!(
        view.view
            .stack
            .iter()
            .any(|row| row.handle.as_ref() == Some(&stack) && row.cast_complete)
    );
    assert_eq!(advice(&game, &view), None);
    assert_recoverable((&game).into());
}

#[test]
fn advice_ignores_unseen_hand_library_and_face_down_identities() {
    let observations = [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ]
    .map(|(hand, order, morph)| {
        let (first, second) = if order {
            ("Forest", "Island")
        } else {
            ("Island", "Forest")
        };
        let mut game = Game::new(
            board()
                .permanent_or_hand(
                    if morph {
                        "Ainok Survivalist"
                    } else {
                        "Thelonite Hermit"
                    },
                    0,
                    0,
                    true,
                )
                .permanent_or_hand(if hand { "Mana Reflection" } else { "Swamp" }, 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Biomass Mutation", 1, 1, true)
                .permanent_or_hand("Forest", 1, 1, false)
                .permanent_or_hand("Island", 1, 1, false)
                .library_card(first, 0)
                .library_card(second, 0)
                .empty_libraries()
                .prepare(),
        );
        let card = Driver::object(&game, 0);
        Driver::action(&mut game, Action::CastFaceDown { card });
        Driver::pay(&mut game, &[2, 3, 4]);
        resolve_stack(&mut game);
        Driver::pass(&mut game);
        mutation(&mut game, 5, 0, [Color::G, Color::U]);
        let view = read(&mut game, 1);
        let before = game.snapshot().unwrap();
        let Some(PaymentAdvice::Plan { stack, activations }) = advice(&game, &view) else {
            panic!("privacy must compare actual activation previews");
        };
        let rows: Vec<_> = activations
            .into_iter()
            .map(|step| (step.source, step.ability, step.color, step.pool_after))
            .collect();
        let exhausted = payment_advice_with_limit(&game.prepared.catalog, &view, 40);
        assert_eq!(exhausted, None);
        assert_eq!(game.snapshot().unwrap(), before);
        (
            serde_json::to_vec(&view).unwrap(),
            serde_json::to_vec(&(stack, rows)).unwrap(),
            serde_json::to_vec(&exhausted.is_none()).unwrap(),
        )
    });
    for other in &observations[1..] {
        assert_eq!(other, &observations[0]);
    }
}

#[test]
fn advice_declines_offered_land_under_blood_moon() {
    let mut game = Game::new(
        board()
            .permanent_or_hand("Biomass Mutation", 0, 0, true)
            .permanent_or_hand("Crumbling Necropolis", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Blood Moon", 1, 1, false)
            .empty_libraries()
            .prepare(),
    );
    mutation(&mut game, 0, 1, [Color::G, Color::U]);
    let view = read(&mut game, 0);
    source_named(&view, "Crumbling Necropolis");
    assert_eq!(advice(&game, &view), None);
    Driver::pay(&mut game, &[1, 2, 3]);
    assert!(read(&mut game, 0).view.stack.last().unwrap().cast_complete);
}

fn resolve_stack(game: &mut Game) {
    while !game.state.rules.stack.is_empty() {
        Driver::pass(game);
        Driver::request(game, u64::MAX);
    }
}

#[test]
fn payment_advice_spends_eligible_restricted_mana() {
    let mut game = Game::new(
        board()
            .permanent_or_hand("Dragon Hatchling", 0, 0, true)
            .permanent_or_hand("Lapis Orb of Dragonkind", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let view = read(&mut game, 0);
    let land = source_named(&view, "Lapis Orb of Dragonkind");
    assert_eq!(advice(&game, &view), None);
    answer(
        &mut game,
        &view,
        Answer::Pay {
            pay: PayAnswer::Activate {
                source: source_index(view.decision.as_ref().unwrap(), &land).unwrap(),
            },
        },
    );
    let view = read(&mut game, 0);
    let mountain = source_named(&view, "Mountain");
    answer(
        &mut game,
        &view,
        Answer::Pay {
            pay: PayAnswer::Activate {
                source: source_index(view.decision.as_ref().unwrap(), &mountain).unwrap(),
            },
        },
    );
    let view = read(&mut game, 0);
    let Some(PaymentAdvice::Answer { answer: finish, .. }) = advice(&game, &view) else {
        panic!("expected funded payment");
    };
    answer(&mut game, &view, finish);
    let view = read(&mut game, 0);
    let Some(PaymentAdvice::Answer {
        stack,
        answer: spend,
    }) = advice(&game, &view)
    else {
        panic!("expected an allocation of the eligible restricted mana");
    };
    assert!(
        matches!(&spend, Answer::Pay { pay: PayAnswer::SpendRestricted { restricted, .. } } if restricted.len() == 1)
    );
    answer(&mut game, &view, spend);
    let view = read(&mut game, 0);
    let entry = view
        .view
        .stack
        .iter()
        .find(|entry| entry.handle.as_ref() == Some(&stack))
        .unwrap();
    assert!(entry.cast_complete);
    assert_recoverable((&game).into());
}
