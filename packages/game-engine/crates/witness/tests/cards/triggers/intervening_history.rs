//! current-cut witnesses for CR 603.4's two checkpoints.
use super::*;
use mtg_core::HistoryFact;

const JEM: &str = record!("5802aa98-a9b7-4b0d-9d7c-c3938701870d");
const BULETTE: &str = record!("4e690b82-9877-41f2-9dcd-cffdb6e3cd64");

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
