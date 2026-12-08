//! CR 601.2g–h, 605.3: a preview of the offered spell payment is read-only.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::HybridPayment;
use mtg_core::mana_advice::{
    ActivationAdvice, PaymentAdvice, payment_advice, payment_advice_with_limit,
};
use mtg_core::testkit::*;
use std::collections::BTreeMap;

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
fn payment_advice_declines_mana_grants_after_ability_loss_and_on_face_down_objects() {
    for face_down in [false, true] {
        let fixture = board()
            .permanent_or_hand("Biomass Mutation", 0, 0, true)
            .permanent_or_hand("Cryptolith Rite", 0, 0, !face_down)
            .permanent_or_hand(
                if face_down {
                    "Thelonite Hermit"
                } else {
                    "Grizzly Bears"
                },
                0,
                0,
                face_down,
            )
            .permanent_or_hand(
                if face_down {
                    "Lightning Greaves"
                } else {
                    "Humility"
                },
                0,
                0,
                false,
            )
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false);
        let mut game = Game::new(fixture.empty_libraries().prepare());
        let subject = if face_down {
            let card = Driver::object(&game, 2);
            Driver::action(&mut game, Action::CastFaceDown { card });
            Driver::pay(&mut game, &[4, 5, 6]);
            resolve_stack(&mut game);
            let subject = Driver::object(&game, 2);
            let greaves = Driver::object(&game, 3);
            Driver::action(
                &mut game,
                Action::ActivateAbility {
                    object: greaves,
                    ability: ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            Driver::pick_object(&mut game, subject);
            resolve_stack(&mut game);
            subject
        } else {
            Driver::cast(&mut game, CardId(1));
            Driver::pay(&mut game, &[4, 5]);
            resolve_stack(&mut game);
            Driver::object(&game, 2)
        };
        mutation(&mut game, 0, 1, [Color::G, Color::U]);
        let view = read(&mut game, 0);
        let handle = game.handle_for(PlayerId(0), subject).unwrap();
        let object = view
            .view
            .objects
            .iter()
            .find(|row| row.handle == handle)
            .unwrap();
        assert_eq!(object.face_down, face_down);
        assert!(!object.granted_abilities.is_empty());
        assert!(source_index(view.decision.as_ref().unwrap(), &handle).is_some());
        assert_eq!(advice(&game, &view), None);
        assert_recoverable_pending(&game);
    }
}

#[test]
fn payment_advice_declines_a_copy_with_a_public_oracle_id() {
    let mut game = Game::new(
        board()
            .permanent_or_hand("Biomass Mutation", 0, 0, true)
            .permanent_or_hand("Gilded Lotus", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    // The private projection fixture is a token copy that exposes printed identity.
    let lotus = Driver::object(&game, 1);
    let definition = game.copiable_definition(lotus).unwrap().clone();
    std::sync::Arc::make_mut(&mut game.state.rules.tokens).insert(
        lotus.card,
        tokens::TokenIdentity {
            origin: None,
            source: lotus,
            spec: tokens::TokenTemplate::SpellCopy {
                original: lotus,
                stack_id: StackId(0),
                original_face_down: false,
                copied_oracle_id: None,
            },
            definition,
        },
    );
    mutation(&mut game, 0, 1, [Color::G, Color::U]);
    let mut view = read(&mut game, 0);
    let token = view
        .view
        .objects
        .iter_mut()
        .find(|row| row.token.is_some())
        .unwrap();
    // Core leaves a token row's `oracle_id` empty; advice must still decline
    // a token row that names a printed card there.
    assert_eq!(token.oracle_id, "");
    token.oracle_id = oracle_id(&game.prepared.catalog, "Gilded Lotus").to_owned();
    let handle = token.handle.clone();
    assert!(source_index(view.decision.as_ref().unwrap(), &handle).is_some());
    assert_eq!(advice(&game, &view), None);
}

#[test]
fn payment_advice_declines_multiplication_and_an_opponents_child() {
    for (name, controller, expected) in [("Mana Reflection", 0, 4), ("Mana Flare", 1, 3)] {
        let mut game = Game::new(
            board()
                .permanent_or_hand("Biomass Mutation", 0, 0, true)
                .permanent_or_hand("Simic Growth Chamber", 0, 0, false)
                .permanent_or_hand(name, controller, controller, false)
                .empty_libraries()
                .prepare(),
        );
        mutation(&mut game, 0, 1, [Color::G, Color::U]);
        let view = read(&mut game, 0);
        let land = source_named(&view, "Simic Growth Chamber");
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
        let mut view = read(&mut game, 0);
        if name == "Mana Flare" {
            let decision = view.decision.as_ref().unwrap();
            assert!(matches!(decision.reason, Reason::ManaColor { .. }));
            assert_eq!(
                decision.candidates,
                [
                    Candidate::Color { color: Color::U },
                    Candidate::Color { color: Color::G }
                ]
            );
            assert_eq!(advice(&game, &view), None);
            answer(
                &mut game,
                &view,
                checked_pick(decision, &Candidate::Color { color: Color::G }).unwrap(),
            );
            view = read(&mut game, 0);
        }
        let Shape::Pay { pool, .. } = &view.decision.as_ref().unwrap().shape else {
            panic!("expected return to payment");
        };
        assert_eq!(pool.unrestricted[&Color::G], 2.into());
        assert_eq!(pool.unrestricted[&Color::U], (expected - 2).into());
        for _ in 0..2 {
            let Some(PaymentAdvice::Answer { answer: next, .. }) = advice(&game, &view) else {
                panic!("funded payment must have an exact next answer");
            };
            answer(&mut game, &view, next);
            view = read(&mut game, 0);
        }
        assert!(view.view.stack.last().unwrap().cast_complete);
        assert_recoverable((&game).into());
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

#[test]
fn nested_filter_payment_stays_manual_and_unwinding_does_not_pay_the_spell() {
    let mut game = Game::new(
        board()
            .permanent_or_hand("Biomass Mutation", 0, 0, true)
            .permanent_or_hand("Flooded Grove", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    mutation(&mut game, 0, 1, [Color::G, Color::U]);
    let view = read(&mut game, 0);
    let stack = view.view.stack.last().unwrap().handle.clone().unwrap();
    let grove = source_named(&view, "Flooded Grove");
    assert_eq!(advice(&game, &view), None);
    answer(
        &mut game,
        &view,
        Answer::Pay {
            pay: PayAnswer::Activate {
                source: source_index(view.decision.as_ref().unwrap(), &grove).unwrap(),
            },
        },
    );
    let view = read(&mut game, 0);
    let decision = view.decision.as_ref().unwrap();
    assert_eq!(
        decision.reason,
        Reason::ManaAbility {
            source: grove.clone()
        }
    );
    assert!(
        checked_pick(
            decision,
            &Candidate::ManaAbility {
                ability: ManaAbilityIdentity::Intrinsic { color: Color::C },
            },
        )
        .is_none()
    );
    let filter = checked_pick(
        decision,
        &Candidate::ManaAbility {
            ability: ManaAbilityIdentity::Printed { index: 1 },
        },
    )
    .unwrap();
    assert!(current_quote(&view, &stack).is_none());
    answer(&mut game, &view, filter);
    let view = read(&mut game, 0);
    let choice = checked_pick(
        view.decision.as_ref().unwrap(),
        &Candidate::HybridPayment {
            payment: HybridPayment::Mana(Color::G),
        },
    )
    .unwrap();
    answer(&mut game, &view, choice);
    let view = read(&mut game, 0);
    assert_eq!(
        view.decision.as_ref().unwrap().reason,
        Reason::Mana {
            source: Some(grove.clone())
        }
    );
    assert_eq!(advice(&game, &view), None);
    assert!(current_quote(&view, &stack).is_none());
    let forest = source_named(&view, "Forest");
    answer(
        &mut game,
        &view,
        Answer::Pay {
            pay: PayAnswer::Activate {
                source: source_index(view.decision.as_ref().unwrap(), &forest).unwrap(),
            },
        },
    );
    let finish = Answer::Pay {
        pay: PayAnswer::Finish {
            undo_on_failure: true,
        },
    };
    let view = read(&mut game, 0);
    answer(&mut game, &view, finish.clone());
    let view = read(&mut game, 0);
    answer(
        &mut game,
        &view,
        Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: BTreeMap::from([(Color::G, 1.into())]),
            },
        },
    );
    let view = read(&mut game, 0);
    let decision = view.decision.as_ref().unwrap();
    assert_eq!(
        decision.reason,
        Reason::ManaColor {
            source: Some(grove.clone())
        }
    );
    assert!(checked_pick(decision, &Candidate::Color { color: Color::R }).is_none());
    let bundle = checked_pick(
        decision,
        &Candidate::ManaBundle {
            symbols: vec![Color::U, Color::U],
        },
    )
    .unwrap();
    answer(&mut game, &view, bundle);
    let view = read(&mut game, 0);
    assert_eq!(
        current_quote(&view, &stack).unwrap().1.unrestricted[&Color::U],
        2.into()
    );
    assert_eq!(advice(&game, &view), None);
    answer(&mut game, &view, finish);
    let view = read(&mut game, 0);
    assert_eq!(view.decision.as_ref().unwrap().reason, Reason::Priority);
    assert!(
        view.view
            .stack
            .iter()
            .all(|entry| entry.handle.as_ref() != Some(&stack))
    );
    for handle in [forest, grove] {
        assert!(
            !view
                .view
                .objects
                .iter()
                .find(|object| object.handle == handle)
                .unwrap()
                .tapped
        );
    }
    assert_recoverable((&game).into());
}

#[test]
fn activation_payment_has_no_unfinished_spell_join() {
    let mut game = Game::new(
        board()
            .permanent_or_hand("Azure Mage", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let view = read(&mut game, 0);
    let decision = view.decision.as_ref().unwrap();
    let candidate = decision
        .candidates
        .iter()
        .find(|candidate| {
            matches!(
                candidate,
                Candidate::Action {
                    action: Action::ActivateAbility { .. }
                }
            )
        })
        .unwrap();
    answer(&mut game, &view, checked_pick(decision, candidate).unwrap());
    let view = read(&mut game, 0);
    assert!(matches!(
        view.decision.as_ref().unwrap().shape,
        Shape::Pay { .. }
    ));
    assert_eq!(advice(&game, &view), None);
}

#[test]
fn other_seats_battlefield_rules_are_screened_but_off_board_rules_do_not_function() {
    for name in ["Manabarbs", "Mana Reflection"] {
        for zone in [
            Zone::Battlefield,
            Zone::Graveyard { owner: PlayerId(1) },
            Zone::Command { owner: PlayerId(1) },
        ] {
            let mut game = Game::new(
                board()
                    .permanent_or_hand("Biomass Mutation", 0, 0, true)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Island", 0, 0, false)
                    .card(name, 1, 1, zone)
                    .empty_libraries()
                    .prepare(),
            );
            mutation(&mut game, 0, 0, [Color::G, Color::U]);
            let view = read(&mut game, 0);
            source_named(&view, "Forest");
            assert_eq!(
                matches!(advice(&game, &view), Some(PaymentAdvice::Plan { .. })),
                zone != Zone::Battlefield,
                "{name} in {zone:?}",
            );
        }
    }
}

#[test]
fn other_seats_public_granted_tap_trigger_prevents_a_preview() {
    use mtg_contracts::StaticEffect;
    use mtg_contracts::kir::{Change, GrantedAbility, Tiers, definition_tiers};

    let mut catalog = catalog();
    let ability = catalog
        .definitions
        .iter()
        .find(|d| d.name == "Manabarbs")
        .unwrap()
        .triggered[0]
        .clone();
    let rite = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Cryptolith Rite")
        .unwrap();
    let StaticEffect::Continuous { changes, .. } = &mut rite.static_abilities[0].effect else {
        panic!("expected a static grant");
    };
    *changes = vec![Change::GrantAbility {
        ability: GrantedAbility::Triggered(ability),
    }];
    rite.capabilities = rite.requirements();
    assert_eq!(definition_tiers(rite).unwrap(), Tiers::EXECUTES);

    let mut game = Game::new(
        board_with(catalog)
            .permanent_or_hand("Biomass Mutation", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Cryptolith Rite", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .empty_libraries()
            .prepare(),
    );
    mutation(&mut game, 0, 0, [Color::G, Color::U]);
    let view = read(&mut game, 0);
    source_named(&view, "Forest");
    assert!(view.view.objects.iter().any(|object| {
        object.controller == PlayerId(1)
            && object
                .granted_abilities
                .iter()
                .any(|grant| matches!(grant.ability, GrantedAbility::Triggered(_)))
    }));
    assert_eq!(advice(&game, &view), None);
}
