//! CR 113.7a, 601.2i, 702.74a, 707.10: an own-cast trigger belongs to the
//! exact cast, survives its spell leaving, and is separate from evoke entry.
use super::*;
use mtg_contracts::{canonical, digest, strict_read};
use mtg_core::{ObjectHandle, Snapshot, StackId, TriggerEventWitness, TriggerOccurrenceId};

const TWIN: &str = record!("c0cb1f37-1679-42c7-a794-81e088157eeb");
const NULLDRIFTER: &str = record!("ef8d9c3a-5860-45bf-8205-14e2df9a6fc8");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const MEDDLER: &str = record!("bd9b3009-f389-4831-b250-80c4bb8f25e5");
const SAGE: &str = record!("cfc7cef7-0a95-49f8-970f-abff2cacd82d");

fn cast_at(game: &mut Game, card: u32, target: StackId, lands: &[u32]) -> StackId {
    Driver::cast(game, CardId(card));
    let decision = Driver::request(game, 1);
    let answer = decision
        .pick_one(&Candidate::Stack { stack: target })
        .unwrap();
    game.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(game, lands);
    assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
    game.state.rules.stack.last().unwrap().id
}

fn cast_trigger(game: &Game, source: ObjectId, cast_id: StackId) -> StackId {
    let mut triggers = game
        .state
        .rules
        .stack
        .iter()
        .filter(|entry| matches!(entry.kind, StackKind::Triggered { .. }));
    let entry = triggers.next().expect("one own-cast trigger");
    assert!(triggers.next().is_none());
    assert_eq!(entry.source, Some(source));
    let StackKind::Triggered {
        event: TriggerOccurrenceId::Cast(event),
        witness: TriggerEventWitness::SpellCast { cast },
        ..
    } = &entry.kind
    else {
        panic!("expected a cast witness");
    };
    assert_eq!(event.cast, cast_id);
    assert_eq!(cast.stack_id, cast_id);
    assert_eq!(cast.spell.object, source);
    entry.id
}

fn observe(game: &Game, seat: u8) -> Observation {
    match game.observe(PlayerId(seat), Budget::unlimited()) {
        QueryResult::Complete(QueryValue::Observation(view)) => view,
        _ => panic!("expected an observation"),
    }
}

fn source_handles(game: &Game, expected: Option<&[ObjectHandle; 2]>) -> [ObjectHandle; 2] {
    let restored =
        Game::restore(game.prepared.as_ref().clone(), &game.snapshot().unwrap()).unwrap();
    [0, 1].map(|seat| {
        let observation = observe(game, seat);
        assert_eq!(observation, observe(&restored, seat));
        let stack = &observation.view.stack;
        let source = stack
            .last()
            .unwrap()
            .triggered
            .as_ref()
            .unwrap()
            .source
            .as_ref()
            .unwrap();
        if let Some(expected) = expected {
            assert_eq!(stack.len(), 1);
            assert_eq!(source.announced, expected[usize::from(seat)]);
            assert_eq!(source.current, None);
        } else {
            assert_eq!(stack.len(), 2);
            assert_eq!(stack[0].spell.as_ref(), Some(&source.announced));
            assert_eq!(source.current.as_ref(), Some(&source.announced));
        }
        source.announced.clone()
    })
}

fn refuses_forgery(game: &Game, edit: impl FnOnce(&mut Snapshot), reason: &str) {
    let mut forged: Snapshot = strict_read(&game.snapshot().unwrap()).unwrap();
    edit(&mut forged);
    forged.state_sha256 = digest(&forged.state).unwrap();
    let error = Game::restore(game.prepared.as_ref().clone(), &canonical(&forged).unwrap())
        .err()
        .expect("restored a forged own-cast trigger");
    assert!(error.contains(reason), "{error}");
}

#[test]
fn own_cast_twin_alternates_sources_and_survives_copy_and_counter() {
    let mut definitions = compiled(&[TWIN, TWINCAST, COUNTERSPELL], true);
    // Extend the test copier to permanent spells. Desolation Twin itself
    // comes straight from the frozen definition.
    definitions[1].spell.as_mut().unwrap().targets[0].domain =
        mtg_contracts::TargetDomain::stack_spells();
    let mut setup = board_with(definitions, TurnStep::PrecombatMain)
        .permanent_or_hand("Desolation Twin", 0, 0, true)
        .permanent_or_hand("Desolation Twin", 0, 0, true)
        .permanent_or_hand("Twincast", 0, 0, true)
        .permanent_or_hand("Counterspell", 1, 1, true);
    for _ in 0..10 {
        setup = setup.permanent_or_hand("Sol Ring", 0, 0, false);
    }
    for seat in [0, 0, 1, 1] {
        setup = setup.permanent_or_hand("Island", seat, seat, false);
    }
    let mut game = Game::new(prepare(setup));
    Driver::cast(&mut game, CardId(1));
    Driver::pay(&mut game, &[4, 5, 6, 7, 8]);
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let spell = game.state.rules.stack[0].id;
    let source = Driver::object(&game, 1);
    let trigger = cast_trigger(&game, source, spell);
    assert_recoverable((&game).into());
    let announced = source_handles(&game, None);

    let copier = cast_at(&mut game, 2, spell, &[14, 15]);
    assert_eq!(cast_trigger(&game, source, spell), trigger);
    drive(&mut game, &[], |g| {
        g.state
            .rules
            .stack
            .last()
            .is_some_and(|entry| matches!(entry.kind, StackKind::Spell) && entry.id != copier)
    });
    assert_eq!(game.state.rules.stack.len(), 3);
    let copy = game.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, spell);
    assert!(copy.paid.is_none());
    assert_eq!(cast_trigger(&game, source, spell), trigger);
    assert_recoverable((&game).into());
    drive(&mut game, &[], |g| g.state.rules.stack.len() == 2);
    assert_eq!(game.state.rules.tokens.len(), 1);

    Driver::pass(&mut game);
    let counter = cast_at(&mut game, 3, spell, &[16, 17]);
    drive(&mut game, &[], |g| {
        g.zone(Driver::object(g, 1)) == Some(Zone::Graveyard { owner: PlayerId(0) })
    });
    assert_eq!(cast_trigger(&game, source, spell), trigger);
    assert_recoverable((&game).into());
    source_handles(&game, Some(&announced));

    let wrong_source = Driver::object(&game, 0);
    refuses_forgery(
        &game,
        |forged| forged.state.rules.stack[0].source = Some(wrong_source),
        "snapshot trigger source invariant",
    );
    refuses_forgery(
        &game,
        |forged| {
            let StackKind::Triggered {
                event: TriggerOccurrenceId::Cast(event),
                witness: TriggerEventWitness::SpellCast { cast },
                ..
            } = &mut forged.state.rules.stack[0].kind
            else {
                unreachable!()
            };
            event.cast = counter;
            cast.stack_id = counter;
        },
        "snapshot trigger event witness invariant",
    );

    let copy_objects = game.state.rules.tokens.clone();
    settle(&mut game);
    assert_eq!(game.state.rules.tokens.len(), 2);
    let created = game
        .state
        .rules
        .tokens
        .keys()
        .find(|id| !copy_objects.contains_key(id))
        .unwrap();
    let characteristics = game
        .characteristics(Driver::object(&game, created.0))
        .unwrap();
    assert_eq!(characteristics.power, Some(10.into()));
    assert_eq!(characteristics.toughness, Some(10.into()));

    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[9, 10, 11, 12, 13]);
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let next_spell = game.state.rules.stack[0].id;
    assert_ne!(next_spell, spell);
    cast_trigger(&game, Driver::object(&game, 0), next_spell);
    assert_recoverable((&game).into());
    settle(&mut game);
    assert_eq!(game.state.rules.tokens.len(), 3);
}

#[test]
fn own_cast_nulldrifter_draws_before_entry_or_after_countering() {
    for countered in [false, true] {
        let mut setup = board(&[NULLDRIFTER, COUNTERSPELL], TurnStep::PrecombatMain)
            .permanent_or_hand("Nulldrifter", 0, 0, true)
            .permanent_or_hand("Counterspell", 1, 1, true);
        for seat in [0, 0, 0, 1, 1] {
            setup = setup.permanent_or_hand("Island", seat, seat, false);
        }
        let mut game = Game::new(prepare(setup));
        Driver::cast(&mut game, CardId(0));
        let evoke = Driver::request(&mut game, 1);
        assert_eq!(evoke.reason, Reason::AdditionalCosts);
        assert!(matches!(
            evoke.candidates.as_slice(),
            [Candidate::AdditionalCost { id, mana }]
                if id == mtg_contracts::EVOKE_COST && mana.generic == 2.into()
        ));
        game.respond(
            evoke.player,
            evoke.id,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        )
        .unwrap();
        Driver::pay(&mut game, &[2, 3, 4]);
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        let source = Driver::object(&game, 0);
        let spell = game.state.rules.stack[0].id;
        let trigger = cast_trigger(&game, source, spell);
        assert_eq!(hand(&game, 0), 0);
        assert_recoverable((&game).into());

        if countered {
            Driver::pass(&mut game);
            cast_at(&mut game, 1, spell, &[5, 6]);
            drive(&mut game, &[], |g| {
                g.zone(Driver::object(g, 0)) == Some(Zone::Graveyard { owner: PlayerId(0) })
            });
            assert_eq!(cast_trigger(&game, source, spell), trigger);
            assert_eq!(hand(&game, 0), 0);
        } else {
            drive(&mut game, &[], |g| g.state.rules.stack.len() == 1);
            assert_eq!(game.zone(source), Some(Zone::Stack));
            assert_eq!(hand(&game, 0), 2);
            drive(&mut game, &[], |g| {
                g.zone(Driver::object(g, 0)) == Some(Zone::Battlefield)
            });
            assert_eq!(game.state.rules.stack.len(), 1);
            let entry = &game.state.rules.stack[0];
            assert!(matches!(entry.kind, StackKind::Triggered { .. }));
            assert_eq!(entry.source, Some(Driver::object(&game, 0)));
            assert_ne!(entry.source, Some(source));
            assert_ne!(entry.id, trigger);
        }
        assert_recoverable((&game).into());
        settle(&mut game);
        assert_eq!(hand(&game, 0), 2);
        assert_eq!(
            game.zone(Driver::object(&game, 0)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
        assert_recoverable((&game).into());
    }
}

#[test]
fn own_cast_refuses_target_announcement_and_original_spell_reads() {
    for (raw, expected) in [
        (MEDDLER, "cell:trigger:self-cast-announcement"),
        (SAGE, "trigger:cast:source_read"),
    ] {
        let result = mtg_witness::compile_pinned(raw);
        assert!(
            matches!(&result, mtg_compiler::CompileResult::Unsupported { reason, .. } if reason == expected),
            "{result:?}"
        );
    }
}
