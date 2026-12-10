//! CR 120.3, 705.2: called & uncalled coin flips, per-seat published random outcomes, and trigger damage.
use mtg_contracts::Capability;
use mtg_core::testkit::*;
use mtg_core::{CoinFace, DecisionSourceKind, FlippedCoin, RandomOutcome};
use mtg_witness::{check, exec, record, setup};

const MANA_CRYPT: &str = record!("2c63e4e1-89d2-4bc6-a232-94e75c4b1c8a");
const BOOMPILE: &str = record!("85b8902f-2515-4ded-b28a-a83334f089f1");

fn the_coin(o: &RandomOutcome) -> FlippedCoin {
    let RandomOutcome::Coin { coins, .. } = o else {
        panic!("coin")
    };
    assert_eq!(coins.len(), 1);
    coins[0].clone()
}

#[test]
fn called_uncalled_and_triggered_coin_flips_publish_and_resolve() {
    for raw in [BOOMPILE, MANA_CRYPT] {
        assert!(
            mtg_witness::lower(raw)
                .capabilities
                .contains(&Capability::CoinFlipV1)
        );
    }

    // Boompile: called flip publishes identically across all 4 seats (minus viewer handle); won destroys nonlands.
    let mut seen = [false; 2];
    for seed in 0..32 {
        let mut g = setup(
            &[BOOMPILE],
            &format!(
                "profile=coin-flips; seed={seed}; 0B Boompile; 0B Forest; 1B Grizzly Bears; libs Forest*6"
            ),
        );
        exec(&mut g, "use 0");
        let [entry] = g.observe_seat(0).view.random_outcomes.try_into().unwrap();
        let strip = |mut o: RandomOutcome| {
            if let RandomOutcome::Coin { source, .. } = &mut o {
                source.object = None;
            }
            o
        };
        for s in 1..4 {
            assert_eq!(
                g.observe_seat(s)
                    .view
                    .random_outcomes
                    .into_iter()
                    .map(strip)
                    .collect::<Vec<_>>(),
                [strip(entry.clone())]
            );
        }
        let coin = the_coin(&entry);
        let (won, call) = (coin.won.unwrap(), coin.call.unwrap());
        assert_eq!(won, (call == CoinFace::Heads) == coin.heads);
        let RandomOutcome::Coin {
            id,
            turn,
            player,
            source,
            ..
        } = &entry
        else {
            panic!("coin")
        };
        assert!(
            (*id, *turn, *player) == (0, 1, PlayerId(0))
                && source.kind == DecisionSourceKind::Activated
                && source.oracle_id.as_deref() == Some("85b8902f-2515-4ded-b28a-a83334f089f1")
                && source.ability == Some(0)
                && source.object.is_some()
                && source.gone == won
        );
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
            break;
        }
    }
    assert_eq!(seen, [true; 2]);

    // Uncalled flip (synthetic Boompile called=false): no call or winner; heads destroys.
    let mut cat = mtg_witness::catalog_executes(&[BOOMPILE]);
    let def = cat
        .definitions
        .iter_mut()
        .find(|d| d.name == "Boompile")
        .unwrap();
    let txt = serde_json::to_string(def).unwrap();
    assert_eq!(
        txt.matches(r#""kind":{"value":"coin","called":true}"#)
            .count(),
        1
    );
    *def = serde_json::from_str(&txt.replace(
        r#""kind":{"value":"coin","called":true}"#,
        r#""kind":{"value":"coin","called":false}"#,
    ))
    .unwrap();
    let mut seen = [false; 2];
    for seed in 0..32 {
        let mut g = Board::from_catalog(cat.clone(), "coin-flips")
            .seed([seed; 32])
            .battlefield(0, "Boompile")
            .battlefield(0, "Forest")
            .battlefield(1, "Grizzly Bears")
            .libraries("Forest", 6)
            .game(TraceMode::Detailed);
        exec(&mut g, "use 0");
        let [entry] = g.observe_seat(0).view.random_outcomes.try_into().unwrap();
        let coin = the_coin(&entry);
        assert!(
            (coin.call, coin.won) == (None, None)
                && (g.card_zone(2) != Some(Zone::Battlefield)) == coin.heads
        );
        seen[usize::from(coin.heads)] = true;
        if seen == [true; 2] {
            g.checked_recoverable();
            break;
        }
    }
    assert_eq!(seen, [true; 2]);

    // Mana Crypt: upkeep trigger deals 3 damage only on loss.
    let mut seen = [false; 2];
    for seed in 0..32 {
        let mut g = setup(
            &[MANA_CRYPT],
            &format!("profile=coin-flips; seed={seed}; 1B Mana Crypt; libs Forest*12"),
        );
        exec(&mut g, "to_turn 1; chk step=Upkeep; chk stack=0");
        let [entry] = g.observe_seat(1).view.random_outcomes.try_into().unwrap();
        let RandomOutcome::Coin {
            id,
            turn,
            player,
            source,
            ..
        } = &entry
        else {
            panic!("coin")
        };
        assert!(
            (*id, *turn, *player) == (0, 2, PlayerId(1))
                && source.kind == DecisionSourceKind::Triggered
                && source.oracle_id.as_deref() == Some("2c63e4e1-89d2-4bc6-a232-94e75c4b1c8a")
                && source.object.is_some()
                && !source.gone
        );
        let won = the_coin(&entry).won.unwrap();
        check(&g, if won { "life 1=40" } else { "life 1=37" });
        seen[usize::from(won)] = true;
        if seen == [true; 2] {
            g.checked_recoverable();
            break;
        }
    }
    assert_eq!(seen, [true; 2]);
}
