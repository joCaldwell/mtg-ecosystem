//! CR 400.7d, 603.4, 702.33d, 707.10: an entry reads the cast that became
//! its source, and a cast trigger reads its triggering spell's paid costs.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::{BUYBACK_COST, KICKER_COST, canonical, digest, kir::CounterKind, strict_read};
use mtg_core::{Snapshot, StackId};

const HALLAR: &str = record!("04559759-1afd-4785-badc-c3416041f016");
const GOBLIN: &str = record!("ec17b9db-dd80-4b46-a1b5-215f26bf6498");
const CHALICE: &str = record!("0a79237e-0811-4a8a-bd4d-db3ca91bff22");
const WHISPERS: &str = record!("a4a8af4e-8686-45ba-94fd-ccf6cc8adaae");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const INAME: &str = record!("865e569b-6999-4a03-ad02-4bfd595d5820");
const ANGEL: &str = record!("8b1e6b7c-892d-4058-b183-9121cdd623f0");
const CYCLONE: &str = record!("2088e791-9ce5-4e97-a4ce-f51adaa3f42b");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const YOU: PlayerId = PlayerId(0);
const OPPONENT: PlayerId = PlayerId(1);

fn resolve_top(game: &mut Game) -> Decision<Rules> {
    for _ in game.live_players() {
        Driver::pass(game);
    }
    Driver::request(game, 1)
}

fn cast_at(game: &mut Game, card: u32, target: Candidate<Rules>, lands: &[u32]) {
    Driver::cast(game, CardId(card));
    let decision = Driver::request(game, 1);
    let answer = decision.pick_one(&target).unwrap();
    game.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(game, lands);
    assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
}

fn optional_cost(game: &mut Game, card: u32, identity: &str, times: usize, lands: &[u32]) {
    Driver::cast(game, CardId(card));
    let decision = Driver::request(game, 1);
    assert_eq!(decision.reason, Reason::AdditionalCosts);
    assert!(matches!(
        decision.candidates.as_slice(),
        [Candidate::AdditionalCost { id, .. }] if id == identity
    ));
    game.respond(
        decision.player,
        decision.id,
        Answer::Pick {
            picks: vec![vec![0; times]],
        },
    )
    .unwrap();
    Driver::pay(game, lands);
    assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
}

#[test]
fn cast_facts_multikicker_counts_once_and_survives_countering() {
    let mut setup = board_with(
        compiled(&[HALLAR, GOBLIN, CHALICE, COUNTERSPELL], false),
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("Hallar, the Firefletcher", 0, 0, false)
    .permanent_or_hand("Bloodstone Goblin", 0, 0, false)
    .permanent_or_hand("Everflowing Chalice", 0, 0, true)
    .permanent_or_hand("Counterspell", 1, 1, true);
    for seat in [0, 0, 0, 0, 1, 1] {
        setup = setup.permanent_or_hand("Island", seat, seat, false);
    }
    let mut game = Game::with_trace(prepare(setup), TraceMode::Detailed);
    // Both abilities see the one cast regardless of how many times the cost was paid.
    Driver::cast(&mut game, CardId(2));
    let decision = Driver::request(&mut game, 1);
    assert_eq!(decision.reason, Reason::AdditionalCosts);
    assert!(matches!(
        decision.candidates.as_slice(),
        [Candidate::AdditionalCost { id, .. }] if id == KICKER_COST
    ));
    game.respond(
        decision.player,
        decision.id,
        Answer::Pick {
            picks: vec![vec![0, 0]],
        },
    )
    .unwrap();
    Driver::pay(&mut game, &[4, 5, 6, 7]);
    let order = Driver::request(&mut game, 1);
    assert_eq!(order.reason, Reason::OrderTriggers);
    assert_eq!(order.candidates.len(), 2);
    game.respond(order.player, order.id, Answer::Order { order: vec![0, 1] })
        .unwrap();
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let spell = game.state.rules.stack[0].id;
    let hallar = Driver::object(&game, 0);
    let goblin = Driver::object(&game, 1);
    assert_eq!(intervening(&game, hallar), [(true, true)]);
    assert_eq!(intervening(&game, goblin), [(true, true)]);
    Driver::pass(&mut game);
    cast_at(&mut game, 3, Candidate::Stack { stack: spell }, &[8, 9]);
    assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
    assert_eq!(
        game.zone(Driver::object(&game, 2)),
        Some(Zone::Graveyard { owner: YOU })
    );
    assert_eq!(game.state.rules.stack.len(), 2);
    assert_recoverable((&game).into());
    let mut game = restore_snapshot(&game, &game.snapshot().unwrap());
    let before = life(&game, 1);
    settle(&mut game);
    assert_eq!(intervening(&game, hallar), [(true, true), (false, true)]);
    assert_eq!(intervening(&game, goblin), [(true, true), (false, true)]);
    assert_eq!(
        game.current(hallar)
            .unwrap()
            .counter_count(&CounterKind::PlusOnePlusOne),
        1.into()
    );
    assert_eq!(life(&game, 1), plus(&before, -1));
    assert_recoverable((&game).into());
}

#[test]
fn cast_facts_unpaid_kicker_and_paid_buyback_do_not_trigger() {
    for (spell, raw, identity, times, lands) in [
        ("Everflowing Chalice", CHALICE, KICKER_COST, 0, &[][..]),
        (
            "Whispers of the Muse",
            WHISPERS,
            BUYBACK_COST,
            1,
            &[2, 3, 4, 5, 6, 7],
        ),
    ] {
        let mut setup = board_with(compiled(&[HALLAR, raw], false), TurnStep::PrecombatMain)
            .permanent_or_hand("Hallar, the Firefletcher", 0, 0, false)
            .permanent_or_hand(spell, 0, 0, true);
        for _ in lands {
            setup = setup.permanent_or_hand("Island", 0, 0, false);
        }
        let mut game = Game::with_trace(prepare(setup), TraceMode::Detailed);
        optional_cost(&mut game, 1, identity, times, lands);
        assert_eq!(game.state.rules.stack.len(), 1);
        assert_eq!(
            intervening(&game, Driver::object(&game, 0)),
            [(true, false)]
        );
        settle(&mut game);
        assert_recoverable((&game).into());
    }
}

#[test]
fn cast_facts_iname_requires_your_hand() {
    for zone in [Zone::Hand { owner: YOU }, Zone::Command { owner: YOU }] {
        let mut setup = board(&[INAME], TurnStep::PrecombatMain)
            .card("Iname as One", 0, 0, zone)
            .commander(CardId(0));
        for land in ["Swamp", "Swamp", "Forest", "Forest"] {
            setup = setup.permanent_or_hand(land, 0, 0, false);
        }
        for _ in 0..4 {
            setup = setup.permanent_or_hand("Sol Ring", 0, 0, false);
        }
        let mut game = Game::new(prepare(setup));
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        assert_eq!(game.state.rules.stack.len(), 1);
        let expected = matches!(zone, Zone::Hand { .. });
        assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
        assert_eq!(game.zone(Driver::object(&game, 0)), Some(Zone::Battlefield));
        assert_eq!(triggered(&game), expected);
        assert_recoverable((&game).into());
    }
}

#[test]
fn cast_facts_flash_attacking_and_blinked_entry() {
    for blink in [false, true] {
        let setup = board_with(
            compiled(&[ANGEL, CLOUDSHIFT], false),
            TurnStep::BeginningCombat,
        )
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Angel of the Dire Hour", 1, 1, !blink)
        .permanent_or_hand("Cloudshift", 1, 1, true)
        .permanent_or_hand("Plains", 1, 1, false)
        .permanent_or_hand("Plains", 1, 1, false)
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Island", 1, 1, false);
        let mut game = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let attacker = Driver::object(&game, 0);
        drive(&mut game, &[attacker], |game| {
            game.state.rules.turn.step == TurnStep::DeclareAttackers
                && matches!(game.state.rules.frame, Frame::Priority)
        });
        Driver::pass(&mut game);
        if blink {
            let original = Driver::object(&game, 1);
            cast_at(&mut game, 2, Candidate::Object { object: original }, &[3]);
            assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
            assert_ne!(Driver::object(&game, 1), original);
        } else {
            Driver::cast(&mut game, CardId(1));
            Driver::pay(&mut game, &[3, 4, 5, 6, 7]);
            assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
            assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
        }
        let source = Driver::object(&game, 1);
        assert_eq!(game.zone(source), Some(Zone::Battlefield));
        assert_eq!(intervening(&game, source), [(true, !blink)]);
        assert_eq!(triggered(&game), !blink);
        assert_recoverable((&game).into());
        if !blink {
            game = restore_snapshot(&game, &game.snapshot().unwrap());
            assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
            assert_eq!(intervening(&game, source), [(true, true), (false, true)]);
            assert_eq!(game.zone(Driver::object(&game, 0)), Some(Zone::Exile));
        } else {
            assert_eq!(game.zone(attacker), Some(Zone::Battlefield));
        }
        assert_recoverable((&game).into());
    }
}

#[test]
fn cast_facts_permanent_spell_copy_does_not_inherit_origin() {
    let mut definitions = compiled(&[CYCLONE, TWINCAST], false);
    // As in the own-cast witness, widen the copier's target for this fixture.
    // Cyclone Summoner and its origin condition come from the frozen source.
    definitions[1].spell.as_mut().unwrap().targets[0].domain =
        mtg_contracts::TargetDomain::stack_spells();
    definitions[1].capabilities = definitions[1].requirements();
    let mut setup = board_with(definitions, TurnStep::PrecombatMain)
        .permanent_or_hand("Cyclone Summoner", 0, 0, true)
        .permanent_or_hand("Twincast", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    for _ in 0..5 {
        setup = setup.permanent_or_hand("Island", 0, 0, false);
    }
    for _ in 0..2 {
        setup = setup.permanent_or_hand("Sol Ring", 0, 0, false);
    }
    let mut game = Game::new(prepare(setup));
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[3, 4, 5, 8, 9]);
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let spell = game.state.rules.stack[0].id;
    cast_at(&mut game, 1, Candidate::Stack { stack: spell }, &[6, 7]);
    assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
    assert_eq!(game.state.rules.stack.len(), 2);
    assert_ne!(game.state.rules.stack[1].id, spell);
    assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_eq!(game.state.rules.tokens.len(), 1);
    assert_eq!(game.zone(Driver::object(&game, 2)), Some(Zone::Battlefield));
    assert_recoverable((&game).into());
    assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
    assert!(triggered(&game));
    assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
    assert_eq!(
        game.zone(Driver::object(&game, 2)),
        Some(Zone::Hand { owner: OPPONENT })
    );
    assert_recoverable((&game).into());
}

#[test]
fn cast_facts_restore_refuses_forged_entry_join() {
    let setup = board_with(compiled(&[CYCLONE], false), TurnStep::PrecombatMain)
        .permanent_or_hand("Cyclone Summoner", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Sol Ring", 0, 0, true)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false);
    let mut game = Game::new(prepare(setup));
    Driver::cast(&mut game, CardId(2));
    Driver::pay(&mut game, &[3]);
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let other = game.state.rules.stack[0].id;
    assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[4, 2, 5, 6, 7]);
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let cast = game.state.rules.stack[0].id;
    assert_eq!(resolve_top(&mut game).reason, Reason::Priority);
    assert!(triggered(&game));
    assert_recoverable((&game).into());
    assert_bad_join(&game, cast, other);
}

fn assert_bad_join(game: &Game, cast: StackId, other: StackId) {
    let mut snapshot: Snapshot = strict_read(&game.snapshot().unwrap()).unwrap();
    let join = snapshot
        .state
        .rules
        .history
        .records
        .iter_mut()
        .find_map(|row| match &mut row.fact {
            HistoryFact::Moved { completed_cast, .. } if *completed_cast == Some(cast) => {
                Some(completed_cast)
            }
            _ => None,
        })
        .expect("the committed cast's battlefield arrival");
    *join = Some(other);
    snapshot.state_sha256 = digest(&snapshot.state).unwrap();
    let error = Game::restore(
        game.prepared.as_ref().clone(),
        &canonical(&snapshot).unwrap(),
    )
    .err()
    .expect("forged cast supplied an origin");
    assert!(
        error.contains("snapshot history") || error.contains("snapshot is not reachable"),
        "{error}"
    );
}
