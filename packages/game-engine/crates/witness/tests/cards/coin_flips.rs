//! CR 705: coin flips settled by the match's seeded sampler, from exact
//! current-cut source on private boards. A won/lost outcome makes the flip a
//! called one (CR 705.2); each flip instruction is published to every seat as
//! one random outcome entry, kept for its turn and the next. Every board is
//! checked for state validity, an exact snapshot round trip and journal
//! recovery.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;
use mtg_core::{CoinFace, DecisionSourceKind, FlippedCoin, RandomOutcome};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}
const MANA_CRYPT: &str = record!("2c63e4e1-89d2-4bc6-a232-94e75c4b1c8a");
const BOOMPILE: &str = record!("85b8902f-2515-4ded-b28a-a83334f089f1");
const ODDS_ENDS: &str = record!("82922f3a-a444-49cf-b136-f30a3c85f791");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn board(seed: u8) -> Board {
    board_with(seed, false)
}

/// `uncalled`: Boompile's flip forged into an uncalled one (heads/tails),
/// whose printed outcome then reads heads. No frozen 5.5 consumer prints an
/// uncalled flip: Odds stays rejected.
fn board_with(seed: u8, uncalled: bool) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [MANA_CRYPT, BOOMPILE] {
        let r = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { mut definition } = r else {
            panic!("no lower {r:?}");
        };
        assert!(
            definition
                .capabilities
                .contains(&mtg_contracts::Capability::CoinFlipV1)
        );
        if uncalled && definition.name == "Boompile" {
            let text = serde_json::to_string(&*definition).unwrap();
            let called = r#""kind":{"value":"coin","called":true}"#;
            assert_eq!(text.matches(called).count(), 1);
            let text = text.replace(called, r#""kind":{"value":"coin","called":false}"#);
            *definition = serde_json::from_str(&text).unwrap();
        }
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "coin-flips")
        .step(TurnStep::PrecombatMain)
        .seed([seed; 32])
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

fn observation(g: &Game, seat: PlayerId) -> mtg_core::Observation {
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        g.player_session(seat).observe(Budget::unlimited())
    else {
        panic!("expected permitted observation");
    };
    observation
}

fn outcomes(g: &Game, seat: PlayerId) -> Vec<RandomOutcome> {
    observation(g, seat).view.random_outcomes
}

/// Pass priority, keeping no attackers or blockers, until `stop` holds.
fn drive(g: &mut Game, quantum: u64, mut stop: impl FnMut(&Game, &Decision<Rules>) -> bool) {
    for _ in 0..400 {
        let d = Driver::request(g, quantum);
        if stop(g, &d) {
            return;
        }
        let a = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, a).unwrap();
    }
    panic!("the stop condition never held");
}

fn settle(g: &mut Game, quantum: u64) {
    drive(g, quantum, |g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty()
    });
}

/// Boompile (0), a Forest (1) and seat 1's Grizzly Bears (2); Boompile's
/// "{T}: Flip a coin. If you win the flip, destroy all nonland
/// permanents." activated and resolved.
fn boompile(seed: u8, quantum: u64) -> Game {
    boompile_with(seed, quantum, false)
}

fn boompile_with(seed: u8, quantum: u64, uncalled: bool) -> Game {
    let prepared = board_with(seed, uncalled)
        .permanent_or_hand("Boompile", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .libraries("Forest", 6)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::request(&mut g, quantum);
    let object = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    settle(&mut g, quantum);
    g
}

fn the_coin(outcome: &RandomOutcome) -> FlippedCoin {
    let RandomOutcome::Coin { coins, .. } = outcome else {
        panic!("a coin outcome");
    };
    assert_eq!(coins.len(), 1);
    coins[0].clone()
}

/// CR 705.2: Boompile's flip is called, so it is won or lost. Won, every
/// nonland permanent is destroyed (CR 701.8a), Boompile among them; lost,
/// nothing happens. Seeds reach both results; each is published to every
/// seat alike with the call, the face that landed and the winner, and
/// Boompile's handle is gone once it was destroyed.
#[test]
fn boompile_destroys_nonland_permanents_only_when_the_flip_is_won() {
    let mut seen = [false; 2];
    for seed in 0..32 {
        let g = boompile(seed, u64::MAX);
        let [entry] = outcomes(&g, P0).try_into().unwrap();
        // Every seat sees the same outcome; only the per-viewer object
        // handle differs.
        let unhandled = |mut outcome: RandomOutcome| {
            if let RandomOutcome::Coin { source, .. } = &mut outcome {
                source.object = None;
            }
            outcome
        };
        for seat in [P1, PlayerId(2), PlayerId(3)] {
            let seen: Vec<_> = outcomes(&g, seat).into_iter().map(unhandled).collect();
            assert_eq!(seen, [unhandled(entry.clone())]);
        }
        let coin = the_coin(&entry);
        let won = coin.won.expect("a called flip has a winner");
        let call = coin.call.expect("a won-or-lost outcome calls the flip");
        assert_eq!(won, (call == CoinFace::Heads) == coin.heads);
        let RandomOutcome::Coin {
            id,
            turn,
            player,
            source,
            ..
        } = &entry
        else {
            panic!("a coin outcome");
        };
        assert_eq!((*id, *turn, *player), (0, 1, P0));
        assert_eq!(source.kind, DecisionSourceKind::Activated);
        assert_eq!(
            source.oracle_id.as_deref(),
            Some("85b8902f-2515-4ded-b28a-a83334f089f1")
        );
        assert_eq!(source.ability, Some(0));
        assert!(source.object.is_some());
        assert_eq!(source.gone, won);
        let on_battlefield = |id| g.zone(Driver::object(&g, id)) == Some(Zone::Battlefield);
        assert_eq!(on_battlefield(0), !won);
        assert!(on_battlefield(1));
        assert_eq!(on_battlefield(2), !won);
        seen[usize::from(won)] = true;
        if seen == [true; 2] {
            checked(&g);
            return;
        }
    }
    panic!("seeds never reached both results: {seen:?}");
}

/// CR 705.2: an uncalled flip has no call and no winner; its outcome
/// reads the face that landed. Both faces publish without `call` or `won`.
#[test]
fn an_uncalled_flip_publishes_no_call_and_no_winner() {
    let mut seen = [false; 2];
    for seed in 0..32 {
        let g = boompile_with(seed, u64::MAX, true);
        let [entry] = outcomes(&g, P0).try_into().unwrap();
        let coin = the_coin(&entry);
        assert_eq!((coin.call, coin.won), (None, None));
        let destroyed = g.zone(Driver::object(&g, 2)) != Some(Zone::Battlefield);
        assert_eq!(destroyed, coin.heads);
        seen[usize::from(coin.heads)] = true;
        if seen == [true; 2] {
            checked(&g);
            return;
        }
    }
    panic!("seeds never reached both faces: {seen:?}");
}

/// Mana Crypt under seat 1's control: from seat 0's main phase through seat
/// 1's upkeep, where "At the beginning of your upkeep, flip a coin. If you
/// lose the flip, this artifact deals 3 damage to you." resolves.
fn mana_crypt(seed: u8, quantum: u64) -> Game {
    let prepared = board(seed)
        .permanent_or_hand("Mana Crypt", 1, 1, false)
        .libraries("Forest", 12)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    drive(&mut g, quantum, |g, d| {
        d.reason == Reason::Priority
            && g.state.rules.active == Some(P1)
            && g.state.rules.turn.step == TurnStep::Upkeep
            && g.state.rules.stack.is_empty()
    });
    g
}

/// CR 705.2, 120.3: Mana Crypt deals 3 damage to its controller exactly
/// when its controller loses the flip. Seeds reach both results.
#[test]
fn mana_crypt_deals_damage_only_when_the_flip_is_lost() {
    let mut seen = [false; 2];
    for seed in 0..32 {
        let g = mana_crypt(seed, u64::MAX);
        let [entry] = outcomes(&g, P1).try_into().unwrap();
        let RandomOutcome::Coin {
            id,
            turn,
            player,
            source,
            ..
        } = &entry
        else {
            panic!("a coin outcome");
        };
        assert_eq!((*id, *turn, *player), (0, 2, P1));
        assert_eq!(source.kind, DecisionSourceKind::Triggered);
        assert_eq!(
            source.oracle_id.as_deref(),
            Some("2c63e4e1-89d2-4bc6-a232-94e75c4b1c8a")
        );
        assert!(source.object.is_some() && !source.gone);
        let won = the_coin(&entry).won.expect("a called flip has a winner");
        let life = g.state.rules.players[1].life.clone();
        let start = g.state.rules.players[0].life.clone();
        let mut expected = start.clone();
        expected.subtract(&Quantity::from(if won { 0 } else { 3 }));
        assert_eq!(life, expected);
        seen[usize::from(won)] = true;
        if seen == [true; 2] {
            checked(&g);
            return;
        }
    }
    panic!("seeds never reached both results: {seen:?}");
}

/// The record outlives its turn by one: Mana Crypt's turn-2 flip is
/// published alike to every seat through turn 3 and dropped as turn 4
/// begins; seat 1's next flip, on turn 6, takes the next id.
#[test]
fn a_flip_is_published_for_its_turn_and_the_next() {
    let mut g = mana_crypt(0, u64::MAX);
    let seats = (0..4).map(PlayerId).collect::<Vec<_>>();
    // Every seat sees the same entries; only the handle is the seat's own.
    let unhandled = |g: &Game, seat| {
        let mut outcomes = outcomes(g, seat);
        for outcome in &mut outcomes {
            let RandomOutcome::Coin { source, .. } = outcome else {
                panic!("a coin outcome");
            };
            assert!(source.object.take().is_some());
        }
        outcomes
    };
    let first = unhandled(&g, P0);
    assert_eq!(first.len(), 1);
    for &seat in &seats {
        assert_eq!(unhandled(&g, seat), first);
    }
    let upkeep = |turn| {
        move |g: &Game, d: &Decision<Rules>| {
            d.reason == Reason::Priority
                && g.state.rules.turn.number == turn
                && g.state.rules.turn.step == TurnStep::Upkeep
                && g.state.rules.stack.is_empty()
        }
    };
    drive(&mut g, u64::MAX, upkeep(3));
    for &seat in &seats {
        assert_eq!(unhandled(&g, seat), first);
    }
    checked(&g);
    drive(&mut g, u64::MAX, upkeep(4));
    for &seat in &seats {
        assert!(outcomes(&g, seat).is_empty());
    }
    drive(&mut g, u64::MAX, upkeep(6));
    assert_eq!(g.state.rules.active, Some(P1));
    let [entry] = outcomes(&g, P1).try_into().unwrap();
    let RandomOutcome::Coin { id, turn, .. } = entry else {
        panic!("a coin outcome");
    };
    assert_eq!((id, turn), (1, 6));
    checked(&g);
}

/// The flip takes the same word of the same seeded stream however finely
/// the engine is stepped (CR 705: no flip is ever in flight).
#[test]
fn a_flip_replays_identically_at_every_quantum() {
    for seed in [0, 1, 2, 3] {
        let coarse = boompile(seed, u64::MAX);
        let fine = boompile(seed, 1);
        assert_eq!(outcomes(&coarse, P0), outcomes(&fine, P0));
        assert_eq!(coarse.state_digest().unwrap(), fine.state_digest().unwrap());
        let coarse = mana_crypt(seed, u64::MAX);
        let fine = mana_crypt(seed, 1);
        assert_eq!(coarse.state_digest().unwrap(), fine.state_digest().unwrap());
    }
}

/// Odds // Ends: Odds's heads/tails outcomes each announce a target, which
/// a flip's outcome may not do, so the card stays rejected.
#[test]
fn odds_stays_rejected() {
    let result = mtg_witness::compile_pinned(ODDS_ENDS);
    let mtg_compiler::CompileResult::Unsupported { reason, .. } = result else {
        panic!("Odds // Ends compiled: {result:?}");
    };
    assert_eq!(reason, "account:ref:copy-result");
}
