//! CR 400.7d, 603.4, 608.2c: an entry ability reads the mana paid for
//! the cast that became its source.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::{Color, canonical, digest, strict_read};
use mtg_core::{HistoryId, Snapshot};

const GROTESQUE: &str = record!("20c8b03c-303d-4e19-96ec-3fabae843352");
const PLAXMANTA: &str = record!("36780340-824d-420b-b41b-182f88d944de");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const STIFLE: &str = record!("b3b00911-ece7-4484-bc36-f211ce72b6cc");
const YOU: PlayerId = PlayerId(0);
const OPPONENT: PlayerId = PlayerId(1);
const GRAVEYARD: Zone = Zone::Graveyard { owner: YOU };

fn resolve_top(game: &mut Game) -> Decision<Rules> {
    for _ in 0..game.live_players().len() {
        Driver::pass(game);
    }
    Driver::request(game, 1)
}

fn pick(game: &mut Game, decision: &Decision<Rules>, candidate: Candidate<Rules>) {
    let answer = decision.pick_one(&candidate).unwrap();
    game.respond(decision.player, decision.id, answer).unwrap();
}

fn target_with(game: &mut Game, card: u32, object: ObjectId, land: u32) {
    Driver::cast(game, CardId(card));
    Driver::pick_object(game, object);
    Driver::pay(game, &[land]);
}

#[test]
fn decision_labels_do_not_follow_a_trigger_source_to_hand() {
    let setup = board_with(
        compiled(&[PLAXMANTA, STIFLE], false),
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("Plaxmanta", 0, 0, true)
    .permanent_or_hand("Unsummon", 0, 0, true)
    .permanent_or_hand("Stifle", 1, 1, true)
    .permanent_or_hand("Island", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Island", 0, 0, false)
    .permanent_or_hand("Island", 1, 1, false);
    let mut game = Game::new(prepare(setup));
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[3, 4]);
    let order = resolve_top(&mut game);
    let source = Driver::object(&game, 0);
    put_sacrifice_above_shroud(&mut game, order, source);
    assert_eq!(game.state.rules.stack.last().unwrap().source, Some(source));
    target_with(&mut game, 1, source, 5);
    assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
    assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
    let successor = Driver::object(&game, 0);
    assert_ne!(source, successor);
    assert_eq!(game.zone(successor), Some(Zone::Hand { owner: YOU }));
    assert!(game.handle_for(OPPONENT, successor).is_err());
    Driver::pass(&mut game);
    Driver::cast(&mut game, CardId(2));
    let choice = Driver::request(&mut game, 1);
    let [candidate @ Candidate::Stack { .. }] = choice.candidates.as_slice() else {
        panic!("{choice:?}");
    };
    let observation = |game: &Game| match game.observe(OPPONENT, Budget::unlimited()) {
        QueryResult::Complete(QueryValue::Observation(seen)) => seen,
        _ => panic!("opponent observation unavailable"),
    };
    let seen = observation(&game);
    let [label] = seen
        .decision_context
        .as_ref()
        .unwrap()
        .candidates
        .as_slice()
    else {
        panic!("expected a label for the sole ability target");
    };
    assert_eq!(label.text, "Ability on the stack");
    assert_eq!(label.source, None);
    assert_recoverable((&game).into());
    game = restore_snapshot(&game, &game.snapshot().unwrap());
    assert_eq!(observation(&game), seen);
    assert_eq!(Driver::request(&mut game, 1), choice);
    game.respond(
        choice.player,
        choice.id,
        choice.pick_one(candidate).unwrap(),
    )
    .unwrap();
    Driver::pay(&mut game, &[6]);
    settle(&mut game);
    assert_eq!(game.zone(successor), Some(Zone::Hand { owner: YOU }));
}

#[test]
fn grotesque_checks_its_black_payment_at_both_checkpoints() {
    for (cast, black, blink) in [
        (true, true, false),
        (true, true, true),
        (true, false, false),
        (false, false, false),
    ] {
        let zone = if cast {
            Zone::Hand { owner: YOU }
        } else {
            GRAVEYARD
        };
        let setup = board_with(
            compiled(&[GROTESQUE, CLOUDSHIFT, REANIMATE], false),
            TurnStep::PrecombatMain,
        )
        .card("Shrieking Grotesque", 0, 0, zone)
        .permanent_or_hand("Cloudshift", 0, 0, true)
        .permanent_or_hand("Reanimate", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 1, 1, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false);
        let mut game = Game::with_trace(prepare(setup), TraceMode::Detailed);
        if cast {
            Driver::cast(&mut game, CardId(0));
            Driver::pay(&mut game, &[4, 5, if black { 8 } else { 6 }]);
        } else {
            let card = Driver::object(&game, 0);
            target_with(&mut game, 2, card, 8);
        }
        let decision = resolve_top(&mut game);
        let source = Driver::object(&game, 0);
        assert_eq!(game.zone(source), Some(Zone::Battlefield));
        if black {
            assert!(matches!(decision.reason, Reason::Targets { .. }));
            pick(&mut game, &decision, Candidate::Player { player: OPPONENT });
            assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
            assert_eq!(game.state.rules.stack.last().unwrap().source, Some(source));
            assert_recoverable((&game).into());
            game = restore_snapshot(&game, &game.snapshot().unwrap());
            if blink {
                target_with(&mut game, 1, source, 7);
                assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
                assert_ne!(Driver::object(&game, 0), source);
                assert_eq!(game.state.rules.stack.len(), 1);
            }
            let discard = resolve_top(&mut game);
            assert_eq!(
                (discard.player, discard.reason.clone()),
                (OPPONENT, Reason::ResolveDiscard)
            );
            let bear = Driver::object(&game, 3);
            pick(&mut game, &discard, Candidate::Object { object: bear });
            settle(&mut game);
            assert_eq!(intervening(&game, source), [(true, true), (false, true)]);
            assert_eq!(hand(&game, 1), 0);
        } else {
            assert_eq!(decision.reason, Reason::Priority);
            assert!(game.state.rules.stack.is_empty());
            assert_eq!(hand(&game, 1), 1);
            assert_eq!(intervening(&game, source), [(true, false)]);
        }
        assert_recoverable((&game).into());
    }
}

fn plaxmanta_board(zone: Zone) -> Board {
    board_with(
        compiled(&[PLAXMANTA, CLOUDSHIFT, REANIMATE, STIFLE], false),
        TurnStep::PrecombatMain,
    )
    .card("Plaxmanta", 0, 0, zone)
    .permanent_or_hand("Cloudshift", 0, 0, true)
    .permanent_or_hand("Reanimate", 0, 0, true)
    .permanent_or_hand("Stifle", 0, 0, true)
    .permanent_or_hand("Island", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Plains", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Island", 0, 0, false)
    .permanent_or_hand("Sol Ring", 0, 0, true)
    .permanent_or_hand("Plains", 0, 0, false)
}

fn put_sacrifice_above_shroud(
    game: &mut Game,
    decision: Decision<Rules>,
    source: ObjectId,
) -> StackId {
    assert_eq!(decision.reason, Reason::OrderTriggers);
    assert_eq!(decision.candidates.len(), 2);
    let sacrifice = game
        .state
        .rules
        .pending_triggers
        .iter()
        .find(|trigger| {
            trigger.source == Some(source)
                && trigger.ability == EffectiveTriggerAbility::Intrinsic { index: 1 }
        })
        .unwrap();
    let sacrifice = decision
        .index(&Candidate::Trigger {
            trigger: sacrifice.id,
        })
        .unwrap();
    game.respond(
        decision.player,
        decision.id,
        Answer::Order {
            order: vec![1 - sacrifice, sacrifice],
        },
    )
    .unwrap();
    assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
    let top = game.state.rules.stack.last().unwrap();
    assert_eq!(top.source, Some(source));
    assert!(matches!(
        top.kind,
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Intrinsic { index: 1 },
            ..
        }
    ));
    top.id
}

#[test]
fn plaxmanta_checks_green_only_as_its_sacrifice_trigger_resolves() {
    for (cast, green) in [(true, true), (true, false), (false, false)] {
        let zone = if cast {
            Zone::Hand { owner: YOU }
        } else {
            GRAVEYARD
        };
        let mut game = Game::new(prepare(plaxmanta_board(zone)));
        if cast {
            Driver::cast(&mut game, CardId(0));
            Driver::pay(&mut game, &[4, if green { 5 } else { 6 }]);
        } else {
            let source = Driver::object(&game, 0);
            target_with(&mut game, 2, source, 7);
        }
        let decision = resolve_top(&mut game);
        let source = Driver::object(&game, 0);
        put_sacrifice_above_shroud(&mut game, decision, source);
        assert_recoverable((&game).into());
        let mut game = restore_snapshot(&game, &game.snapshot().unwrap());
        settle(&mut game);
        assert_eq!(
            game.zone(Driver::object(&game, 0)),
            Some(if green { Zone::Battlefield } else { GRAVEYARD })
        );
        assert_eq!(game.zone(source), green.then_some(Zone::Battlefield));
        assert_recoverable((&game).into());
    }
}

#[test]
fn plaxmanta_blink_keeps_each_trigger_on_its_own_entry() {
    for green in [true, false] {
        let mut game = Game::new(prepare(plaxmanta_board(Zone::Hand { owner: YOU })));
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[4, if green { 5 } else { 7 }]);
        let decision = resolve_top(&mut game);
        let first = Driver::object(&game, 0);
        let original_trigger = put_sacrifice_above_shroud(&mut game, decision, first);
        target_with(&mut game, 1, first, 6);
        let decision = resolve_top(&mut game);
        let returned = Driver::object(&game, 0);
        assert_ne!(first, returned);
        let return_trigger = put_sacrifice_above_shroud(&mut game, decision, returned);
        assert_recoverable((&game).into());
        let mut survives = game.fork();
        Driver::cast(&mut survives, CardId(3));
        let decision = Driver::request(&mut survives, 1);
        pick(
            &mut survives,
            &decision,
            Candidate::Stack {
                stack: return_trigger,
            },
        );
        Driver::pay(&mut survives, &[8]);
        settle(&mut survives);
        assert_eq!(survives.zone(returned), Some(Zone::Battlefield));
        assert_recoverable((&survives).into());

        assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
        assert_eq!(game.zone(returned), None);
        assert_eq!(game.zone(Driver::object(&game, 0)), Some(GRAVEYARD));
        assert!(
            game.state
                .rules
                .stack
                .iter()
                .any(|entry| entry.id == original_trigger && entry.source == Some(first))
        );
        settle(&mut game);
        assert_recoverable((&game).into());
    }
}

#[test]
fn plaxmanta_restore_refuses_forged_entry_cast_joins_and_spend() {
    let mut game = Game::new(prepare(plaxmanta_board(Zone::Hand { owner: YOU })));
    Driver::cast(&mut game, CardId(9));
    Driver::pay(&mut game, &[10]);
    let other_cast = game.state.rules.stack.last().unwrap().id;
    settle(&mut game);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[4, 5]);
    let cast = game.state.rules.stack.last().unwrap().id;
    let decision = resolve_top(&mut game);
    let source = Driver::object(&game, 0);
    put_sacrifice_above_shroud(&mut game, decision, source);
    assert_recoverable((&game).into());
    let snapshot = game.snapshot().unwrap();
    for forged_join in [None, Some(other_cast)] {
        let mut forged: Snapshot = strict_read(&snapshot).unwrap();
        let join = forged
            .state
            .rules
            .history
            .records
            .iter_mut()
            .find_map(|row| match &mut row.fact {
                HistoryFact::Moved {
                    appearance,
                    completed_cast,
                    ..
                } if appearance.object == Some(source) && *completed_cast == Some(cast) => {
                    Some(completed_cast)
                }
                _ => None,
            })
            .unwrap();
        *join = forged_join;
        assert_forged(&game, forged);
    }
    let mut forged: Snapshot = strict_read(&snapshot).unwrap();
    let row = forged
        .state
        .rules
        .history
        .records
        .iter_mut()
        .find(|row| row.id == HistoryId::Cast(cast))
        .unwrap();
    let HistoryFact::Cast { cast } = &mut row.fact else {
        panic!("cast receipt")
    };
    let units = cast.spent.remove(&Color::G).unwrap();
    assert!(cast.spent.insert(Color::R, units).is_none());
    assert_forged(&game, forged);
}

fn assert_forged(game: &Game, mut forged: Snapshot) {
    forged.state_sha256 = digest(&forged.state).unwrap();
    let error = Game::restore(game.prepared.as_ref().clone(), &canonical(&forged).unwrap())
        .err()
        .expect("forged cast fact reached the entry trigger");
    assert!(
        error.contains("snapshot history") || error.contains("snapshot is not reachable"),
        "{error}"
    );
}
