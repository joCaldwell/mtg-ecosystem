//! current-cut witnesses for CR 603.4's two checkpoints.
use super::*;
use mtg_contracts::kir::{
    HistoryAggregate, HistoryCast, HistoryCombatRole, HistoryEvent, HistoryField, HistoryPlayer,
    HistoryWindow, HistoryZone, Pred,
};
use mtg_core::HistoryFact;

const AMBUSHER: &str = record!("4d67357c-5939-45c8-a656-aaf76728a5a6");
const JEM: &str = record!("5802aa98-a9b7-4b0d-9d7c-c3938701870d");
const BULETTE: &str = record!("4e690b82-9877-41f2-9dcd-cffdb6e3cd64");

#[test]
fn intervening_history_frozen_conditions_lower() {
    let creature = || {
        Pred(vec![mtg_contracts::kir::Atom::Type {
            kind: CardKind::Creature,
        }])
    };
    let death = || HistoryEvent::Move {
        from: HistoryZone::Battlefield,
        to: HistoryZone::Graveyard,
        object: creature(),
    };
    use HistoryPlayer::{Any, Controller};
    for (record, player, expected) in [
        (BULETTE, Any, death()),
        (
            record!("1b82312c-f748-4c36-8934-ecbcfc10cc7d"),
            Controller,
            death(),
        ),
        (
            record!("009a399b-c78e-475b-8bc3-7db2afc9d676"),
            Controller,
            HistoryEvent::Move {
                from: HistoryZone::Battlefield,
                to: HistoryZone::Any,
                object: Pred::default(),
            },
        ),
        (
            record!("f9ea5b9e-a23d-48cf-8601-56e79ca844f9"),
            Controller,
            HistoryEvent::CombatDeclaration {
                role: HistoryCombatRole::Attacker,
                participant: Pred::default(),
                defender: None,
                counterpart: None,
                candidate: false,
            },
        ),
        (
            record!("a177295e-3b58-4e46-a1cb-fc003a7a0848"),
            Controller,
            HistoryEvent::Life { gain: true },
        ),
        (
            JEM,
            Controller,
            HistoryEvent::Cast {
                filter: HistoryCast {
                    from: Some(HistoryZone::OwnHand),
                    ..Default::default()
                },
            },
        ),
        (
            record!("064a2f4a-ff3f-4622-8727-24b22965416d"),
            Controller,
            HistoryEvent::Cast {
                filter: HistoryCast {
                    spell: Pred(vec![mtg_contracts::kir::Atom::NotType {
                        kind: CardKind::Creature,
                    }]),
                    ..Default::default()
                },
            },
        ),
    ] {
        let definitions = compiled(&[record], false);
        let condition = definitions[0].triggered[0]
            .condition
            .intervening_if()
            .unwrap();
        assert!(matches!(condition,
            mtg_contracts::kir::Cond::Compare { left: mtg_contracts::kir::Amount::History { query }, .. }
                if query.window == HistoryWindow::Turn && query.player == player && query.event == expected
                    && (!matches!(expected, HistoryEvent::Life { .. })
                        || query.aggregate == (HistoryAggregate::Sum { field: HistoryField::Amount {} }))));
    }
}

#[test]
fn intervening_history_cast_can_prevent_collection_or_resolution() {
    for cast_before_trigger in [false, true] {
        let mut game = Game::with_trace(
            prepare(
                board_with(compiled(&[JEM], false), TurnStep::PrecombatMain)
                    .permanent_or_hand("Jem Lightfoote, Sky Explorer", 0, 0, false)
                    .permanent_or_hand("Giant Growth", 0, 0, true)
                    .permanent_or_hand("Forest", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let jem = Driver::object(&game, 0);
        let cast = |game: &mut Game| {
            Driver::cast(game, CardId(1));
            Driver::pick_object(game, jem);
            Driver::pay(game, &[2]);
        };
        if cast_before_trigger {
            cast(&mut game);
            settle(&mut game);
        }
        drive(&mut game, &[], |g| g.state.rules.turn.step == TurnStep::End);
        assert_eq!(triggered(&game), !cast_before_trigger);
        if !cast_before_trigger {
            checked(&game);
            cast(&mut game);
            assert_eq!(u32::try_from(turn_history(&game, 0).filter(|fact| matches!(fact, HistoryFact::Cast { cast } if matches!(cast.from, Zone::Hand { .. }))).count()).unwrap(), 1);
            settle(&mut game);
        }
        assert_eq!(
            u32::try_from(
                turn_history(&game, 0)
                    .filter(|fact| matches!(fact, HistoryFact::Drew {}))
                    .count()
            )
            .unwrap(),
            0
        );
        checked(&game);
    }
}

#[test]
fn intervening_history_creature_death_uses_its_pre_move_controller() {
    let mut game = Game::with_trace(
        prepare(
            board_with(compiled(&[BULETTE], false), TurnStep::PrecombatMain)
                .permanent_or_hand("Bulette", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let victim = Driver::object(&game, 1);
    Driver::cast(&mut game, CardId(2));
    Driver::pick_object(&mut game, victim);
    Driver::pay(&mut game, &[3]);
    settle(&mut game);
    assert!(!turn_history(&game, 0).any(|fact| matches!(fact, HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. } if appearance.characteristics.has_type(CardKind::Creature))));
    assert!(turn_history(&game, 1).any(|fact| matches!(fact, HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. } if appearance.characteristics.has_type(CardKind::Creature))));
    assert!(turn_history(&game, 1).any(|fact| matches!(
        fact,
        HistoryFact::Moved {
            from: Some(Zone::Battlefield),
            ..
        }
    )));
    checked(&game);
    drive(&mut game, &[], triggered);
    let mut forged = game.fork();
    let StackKind::Triggered {
        match_condition: Some(check),
        ..
    } = &mut forged.state.rules.stack.last_mut().unwrap().kind
    else {
        panic!("missing Bulette trigger condition evidence");
    };
    assert_eq!(check.observed, [Observed::Value(1.into())]);
    check.observed[0] = Observed::Value(2.into());
    assert!(
        forged
            .validate_state()
            .unwrap_err()
            .contains("invalid trigger match condition proof")
    );
    settle(&mut game);
    assert_eq!(
        game.current(Driver::object(&game, 0))
            .unwrap()
            .plus_one_counters,
        1.into()
    );
    assert_recoverable((&game).into());
}

/// Nightpack Ambusher's "Other Wolves and Werewolves you control get +1/+1"
/// is a creature scope over a union of creature subtypes (CR 613.4c).
#[test]
fn intervening_history_preserves_nightpack_scope() {
    let result = mtg_witness::compile_pinned(AMBUSHER);
    let mtg_compiler::CompileResult::Lowered { definition } = &result else {
        panic!("Nightpack Ambusher lowers: {result:?}");
    };
    assert!(
        definition
            .static_abilities
            .iter()
            .any(|a| matches!(&a.effect,
        mtg_contracts::StaticEffect::Continuous {
            affects: mtg_contracts::kir::Scope::Matching { filter, .. }, ..
        } if filter.0.iter().any(|atom| matches!(atom, mtg_contracts::kir::Atom::AnyOf { .. }))))
    );
}

#[test]
fn intervening_history_toymaker_excludes_its_source() {
    use mtg_contracts::kir::{Amount, Atom, Cmp, Cond, Ref};

    let definitions = compiled(&[record!("0f208cd3-7673-4380-9cb8-5b6f09966ebd")], false);
    let trigger = &definitions[0].triggered[0];
    assert!(matches!(
        trigger.condition.intervening_if(),
        Some(Cond::Compare {
            left: Amount::History { query },
            cmp: Cmp::AtLeast,
            right: Amount::Fixed { value },
        }) if query.window == HistoryWindow::Turn
            && query.player == HistoryPlayer::Controller
            && matches!(query.event, HistoryEvent::Draw {})
            && matches!(query.aggregate, HistoryAggregate::Count {})
            && *value == 2.into()
    ));
    let [target] = trigger.program.targets.as_slice() else {
        panic!("Toymaker announces one target for both effects");
    };
    assert!(
        target
            .filter
            .as_ref()
            .and_then(|filter| filter.predicate.as_ref())
            .is_some_and(|pred| pred.0.contains(&Atom::IsNot {
                object: Ref::Source
            }))
    );
}

#[test]
fn intervening_history_attack_is_attributed_and_resets() {
    let mut game = Game::with_trace(
        prepare(
            board_with(vec![], TurnStep::BeginningCombat).permanent_or_hand(
                "Grizzly Bears",
                0,
                0,
                false,
            ),
        ),
        TraceMode::Detailed,
    );
    let attacker = Driver::object(&game, 0);
    drive(&mut game, &[attacker], |g| {
        g.state.rules.turn.step == TurnStep::EndCombat
    });
    assert!(turn_history(&game, 0).any(|fact| matches!(
        fact,
        HistoryFact::Declared {
            role: mtg_contracts::kir::HistoryCombatRole::Attacker,
            ..
        }
    )));
    assert!(!turn_history(&game, 1).any(|fact| matches!(
        fact,
        HistoryFact::Declared {
            role: mtg_contracts::kir::HistoryCombatRole::Attacker,
            ..
        }
    )));
    checked(&game);
    drive(&mut game, &[], |g| g.state.rules.turn.number == 2);
    assert!(!turn_history(&game, 0).any(|fact| matches!(fact, HistoryFact::Declared { .. })));
    checked(&game);
}

#[test]
fn intervening_history_entries_count_current_types_through_turn_boundary() {
    const MALCATOR: &str = record!("0d1c6a82-943a-46bd-97ed-6055226ef2ab");
    const LADY: &str = record!("356a85d9-2570-448c-a455-f4ce915a604f");
    const GARGOYLES: &str = record!("6d24fc3e-eaa9-4ac8-b271-7dc83b812acf");
    let mut game = Game::with_trace(
        prepare(
            board_with(
                compiled(&[MALCATOR, LADY, GARGOYLES], false),
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Malcator, Purity Overseer", 0, 0, true)
            .permanent_or_hand("Lady of Laughter", 0, 0, false)
            .permanent_or_hand("Gargoyle Flock", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, true),
        ),
        TraceMode::Detailed,
    );
    let land = Driver::object(&game, 6);
    Driver::action(&mut game, Action::PlayLand { object: land });
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[3, 4, 5]);
    settle(&mut game);

    let entries = |game: &Game, rule: fn(&Characteristics) -> bool| {
        turn_history(game, 0).filter(|fact| matches!(fact,
            HistoryFact::Moved { to: Some(Zone::Battlefield), appearance, .. } if rule(&appearance.characteristics)
        )).count()
    };
    assert_eq!(entries(&game, |c| c.has_type(CardKind::Artifact)), 1);
    assert_eq!(entries(&game, |c| c.has_type(CardKind::Creature)), 2);
    assert_eq!(entries(&game, |c| !c.has_type(CardKind::Land)), 2);
    checked(&game);
    let mut forged: Snapshot = strict_read(&game.snapshot().unwrap()).unwrap();
    let duplicate = forged.state.rules.history.records.last().unwrap().clone();
    forged.state.rules.history.records.push(duplicate);
    assert_forgery_rejected(&game, forged, "snapshot history occurrence invariant");
    let malcator = Driver::object(&game, 0);
    let lady = Driver::object(&game, 1);
    let gargoyles = Driver::object(&game, 2);
    drive(&mut game, &[], |g| g.state.rules.turn.step == TurnStep::End);
    settle(&mut game);
    assert_eq!(intervening(&game, malcator), [(true, false)]);
    assert_eq!(intervening(&game, lady), [(true, true), (false, true)]);
    assert_eq!(intervening(&game, gargoyles), [(true, true), (false, true)]);
    assert_eq!(
        u32::try_from(
            turn_history(&game, 0)
                .filter(|fact| matches!(fact, HistoryFact::Drew {}))
                .count()
        )
        .unwrap(),
        1
    );

    let turn = game.state.rules.turn.number;
    drive(&mut game, &[], |g| g.state.rules.turn.number > turn);
    assert_eq!(entries(&game, |_| true), 0);
    checked(&game);
}

#[test]
fn intervening_history_lictors_own_entry_does_not_count_as_an_opponents_entry() {
    const LICTOR: &str = record!("3fdf064d-a5be-4925-87b1-3547997f0840");
    for opponent_entered in [false, true] {
        let mut game = Game::with_trace(
            prepare(
                board_with(compiled(&[LICTOR], false), TurnStep::PrecombatMain)
                    .permanent_or_hand("Lictor", 1, 1, true)
                    .permanent_or_hand("Grizzly Bears", 0, 0, true)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Forest", 1, 1, false)
                    .permanent_or_hand("Forest", 1, 1, false)
                    .permanent_or_hand("Forest", 1, 1, false)
                    .permanent_or_hand("Forest", 1, 1, false),
            ),
            TraceMode::Detailed,
        );
        if opponent_entered {
            Driver::cast(&mut game, CardId(1));
            Driver::pay(&mut game, &[2, 3]);
            settle(&mut game);
        }
        drive(&mut game, &[], |g| {
            g.state.rules.priority == PlayerId(1) && matches!(g.state.rules.frame, Frame::Priority)
        });
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[4, 5, 6, 7]);
        settle(&mut game);
        let lictor = Driver::object(&game, 0);
        assert_eq!(
            intervening(&game, lictor),
            if opponent_entered {
                vec![(true, true), (false, true)]
            } else {
                vec![(true, false)]
            }
        );
        assert_eq!(game.state.rules.tokens.len(), usize::from(opponent_entered));
    }
}

/// CR 603.4 and 111.2: only tokens created by this ability's controller
/// qualify for the end-step trigger.
#[test]
fn intervening_history_tokens_belong_to_the_ability_controller() {
    const BENNIE: &str = record!("17bd7ef7-8b4b-4a2d-a667-c751e10e2a47");
    const ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
    for controller in [0, 1] {
        let mut game = Game::with_trace(
            prepare(
                board_with(compiled(&[BENNIE, ALARM], false), TurnStep::PrecombatMain)
                    .permanent_or_hand("Bennie Bracks, Zoologist", controller, controller, false)
                    .permanent_or_hand("Raise the Alarm", 0, 0, true)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Plains", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        Driver::cast(&mut game, CardId(1));
        Driver::pay(&mut game, &[2, 3]);
        settle(&mut game);
        assert_eq!(
            u32::try_from(
                turn_history(&game, 0)
                    .filter(|fact| matches!(fact, HistoryFact::CreatedToken {}))
                    .count()
            )
            .unwrap(),
            2
        );
        assert_eq!(
            u32::try_from(
                turn_history(&game, 1)
                    .filter(|fact| matches!(fact, HistoryFact::CreatedToken {}))
                    .count()
            )
            .unwrap(),
            0
        );

        drive(&mut game, &[], |g| g.state.rules.turn.step == TurnStep::End);
        assert_eq!(triggered(&game), controller == 0);
        settle(&mut game);
        assert_eq!(hand(&game, controller), usize::from(controller == 0));
        assert_recoverable((&game).into());
    }
}
