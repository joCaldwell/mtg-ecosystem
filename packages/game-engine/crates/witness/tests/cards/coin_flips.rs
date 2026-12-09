//! CR 705: coin flips settled by the match's seeded sampler, from exact
//! current-cut source on private boards. A won/lost outcome makes the flip a
//! called one (CR 705.2); each flip instruction is published to every seat as
//! one random outcome entry, kept for its turn and the next. Every board is
//! checked for state validity, an exact snapshot round trip and journal
//! recovery.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_core::{CoinFace, DecisionSourceKind, FlippedCoin, RandomOutcome};

use mtg_witness::{check, exec, record, setup};
const MANA_CRYPT: &str = record!("2c63e4e1-89d2-4bc6-a232-94e75c4b1c8a");
const BOOMPILE: &str = record!("85b8902f-2515-4ded-b28a-a83334f089f1");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn uncalled_boompile(seed: u8) -> Game {
    let mut catalog = mtg_witness::catalog_executes(&[BOOMPILE]);
    let definition = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Boompile")
        .unwrap();
    let text = serde_json::to_string(definition).unwrap();
    let called = r#""kind":{"value":"coin","called":true}"#;
    assert_eq!(text.matches(called).count(), 1);
    *definition =
        serde_json::from_str(&text.replace(called, r#""kind":{"value":"coin","called":false}"#))
            .unwrap();
    Board::from_catalog(catalog, "coin-flips")
        .seed([seed; 32])
        .battlefield(0, "Boompile")
        .battlefield(0, "Forest")
        .battlefield(1, "Grizzly Bears")
        .libraries("Forest", 6)
        .game(TraceMode::Detailed)
}

fn outcomes(g: &Game, seat: PlayerId) -> Vec<RandomOutcome> {
    g.observe_seat(seat.0).view.random_outcomes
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
        let mut g = setup(
            &[BOOMPILE],
            &format!(
                "profile=coin-flips; seed={seed}; 0B Boompile; 0B Forest; 1B Grizzly Bears; libs Forest*6",
            ),
        );
        exec(&mut g, "use 0");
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
        check(
            &g,
            if won {
                "zone 0=G0; zone 1=B; zone 2=G1"
            } else {
                "zone 0=B; zone 1=B; zone 2=B"
            },
        );
        seen[usize::from(won)] = true;
        if seen == [true; 2] {
            g.checked_recoverable();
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
        let mut g = uncalled_boompile(seed);
        exec(&mut g, "use 0");
        let [entry] = outcomes(&g, P0).try_into().unwrap();
        let coin = the_coin(&entry);
        assert_eq!((coin.call, coin.won), (None, None));
        let destroyed = g.card_zone(2) != Some(Zone::Battlefield);
        assert_eq!(destroyed, coin.heads);
        seen[usize::from(coin.heads)] = true;
        if seen == [true; 2] {
            g.checked_recoverable();
            return;
        }
    }
    panic!("seeds never reached both faces: {seen:?}");
}

/// CR 705.2, 120.3: Mana Crypt deals 3 damage to its controller exactly
/// when its controller loses the flip. Seeds reach both results.
#[test]
fn mana_crypt_deals_damage_only_when_the_flip_is_lost() {
    for raw in [BOOMPILE, MANA_CRYPT] {
        let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw)
        else {
            panic!("coin fixture did not lower");
        };
        assert!(
            definition
                .capabilities
                .contains(&mtg_contracts::Capability::CoinFlipV1)
        );
    }
    let mut seen = [false; 2];
    for seed in 0..32 {
        let mut g = setup(
            &[MANA_CRYPT],
            &format!("profile=coin-flips; seed={seed}; 1B Mana Crypt; libs Forest*12",),
        );
        exec(&mut g, "to_turn 1");
        check(&g, "step=Upkeep; stack=0");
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
        check(&g, if won { "life 1=40" } else { "life 1=37" });
        seen[usize::from(won)] = true;
        if seen == [true; 2] {
            g.checked_recoverable();
            return;
        }
    }
    panic!("seeds never reached both results: {seen:?}");
}
