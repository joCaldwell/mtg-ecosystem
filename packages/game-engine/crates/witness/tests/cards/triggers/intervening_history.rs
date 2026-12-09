//! current-cut witnesses for CR 603.4's two checkpoints.
use super::*;
use mtg_core::HistoryFact;

const JEM: &str = record!("5802aa98-a9b7-4b0d-9d7c-c3938701870d");
const BULETTE: &str = record!("4e690b82-9877-41f2-9dcd-cffdb6e3cd64");

#[test]
fn intervening_history_cast_can_prevent_collection_or_resolution() {
    for cast_before_trigger in [false, true] {
        let mut game = mtg_witness::board_defs(compiled(&[JEM], false))
            .step(TurnStep::PrecombatMain)
            .battlefield(0, "Jem Lightfoote, Sky Explorer")
            .hand(0, "Giant Growth")
            .battlefield(0, "Forest")
            .libraries("Island", 6)
            .game(TraceMode::Detailed);
        let jem = game.obj(0);
        let cast = |game: &mut Game| {
            game.play_spell(1).target_obj(jem).pay(&[2]).to_priority();
        };
        if cast_before_trigger {
            cast(&mut game);
            settle(&mut game);
        }
        drive(&mut game, &[], |g| g.state.rules.turn.step == TurnStep::End);
        assert_eq!(triggered(&game), !cast_before_trigger);
        if !cast_before_trigger {
            assert_restorable(&game);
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
        assert_restorable(&game);
    }
}

#[test]
fn intervening_history_creature_death_uses_its_pre_move_controller() {
    let mut game = mtg_witness::board_defs(compiled(&[BULETTE], false))
        .step(TurnStep::PrecombatMain)
        .battlefield(0, "Bulette")
        .battlefield(1, "Grizzly Bears")
        .hand(0, "Lightning Bolt")
        .battlefield(0, "Mountain")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let victim = game.obj(1);
    game.play_spell(2)
        .target_obj(victim)
        .pay(&[3])
        .to_priority();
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
    assert_restorable(&game);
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
        game.current(game.obj(0)).unwrap().plus_one_counters,
        1.into()
    );
    assert_recoverable((&game).into());
}

#[test]
fn intervening_history_entries_count_current_types_through_turn_boundary() {
    const MALCATOR: &str = record!("0d1c6a82-943a-46bd-97ed-6055226ef2ab");
    const LADY: &str = record!("356a85d9-2570-448c-a455-f4ce915a604f");
    const GARGOYLES: &str = record!("6d24fc3e-eaa9-4ac8-b271-7dc83b812acf");
    let mut game = mtg_witness::board_defs(compiled(&[MALCATOR, LADY, GARGOYLES], false))
        .step(TurnStep::PrecombatMain)
        .hand(0, "Malcator, Purity Overseer")
        .battlefield(0, "Lady of Laughter")
        .battlefield(0, "Gargoyle Flock")
        .battlefield(0, "Island")
        .battlefield(0, "Plains")
        .battlefield(0, "Island")
        .hand(0, "Island")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let land = game.obj(6);
    Driver::action(&mut game, Action::PlayLand { object: land });
    game.play_spell(0).pay(&[3, 4, 5]).to_priority();
    settle(&mut game);

    let entries = |game: &Game, rule: fn(&Characteristics) -> bool| {
        turn_history(game, 0).filter(|fact| matches!(fact,
            HistoryFact::Moved { to: Some(Zone::Battlefield), appearance, .. } if rule(&appearance.characteristics)
        )).count()
    };
    assert_eq!(entries(&game, |c| c.has_type(CardKind::Artifact)), 1);
    assert_eq!(entries(&game, |c| c.has_type(CardKind::Creature)), 2);
    assert_eq!(entries(&game, |c| !c.has_type(CardKind::Land)), 2);
    assert_restorable(&game);
    let mut forged: Snapshot = strict_read(&game.snapshot().unwrap()).unwrap();
    let duplicate = forged.state.rules.history.records.last().unwrap().clone();
    forged.state.rules.history.records.push(duplicate);
    assert_forgery_rejected(&game, forged, "snapshot history occurrence invariant");
    let malcator = game.obj(0);
    let lady = game.obj(1);
    let gargoyles = game.obj(2);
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
    assert_restorable(&game);
}
