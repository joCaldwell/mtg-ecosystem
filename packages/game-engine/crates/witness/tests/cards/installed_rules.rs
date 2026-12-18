//! CR 101.2, 120.3c, 514.2, 608.2c, 611.2a–c, 615.12: installed damage-cant-be-prevented & player rules.
use mtg_contracts::kir::{DamageKindFilter, PlayerAction};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const SKULLCRACK: &str = record!("a6fc0b0c-9ba2-47f2-ab92-26fd20d0f86d");
const WILD_SLASH: &str = record!("f76a0e5b-74c1-4ee8-b502-e8b988086de4");
const BLESSING: &str = record!("4ed55e9c-84ea-42a3-a32f-469da56b3eb5");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");

#[derive(Debug, PartialEq)]
enum Shown {
    Players(Vec<PlayerId>, PlayerAction),
    Unpreventable(DamageKindFilter),
}

fn shown(g: &Game) -> Vec<Shown> {
    g.observe_seat(0)
        .view
        .effects
        .into_iter()
        .filter_map(|e| match e {
            VisibleEffect::PlayerRestriction {
                players,
                action,
                duration,
                ..
            } => {
                assert!(matches!(duration, VisibleDuration::EndOfTurn { .. }));
                Some(Shown::Players(players, action))
            }
            VisibleEffect::DamageCantBePrevented { kind, duration, .. } => {
                assert!(matches!(duration, VisibleDuration::EndOfTurn { .. }));
                Some(Shown::Unpreventable(kind))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn skullcrack_and_wild_slash_bypass_earlier_prevention_shields() {
    for q in [1, u64::MAX] {
        for walker in [false, true] {
            for crack in [false, true] {
                let mut g = setup(
                    &[SKULLCRACK, BLESSING, JACE],
                    &format!(
                        "0B Plains; 0B Mountain*2; 0H Shieldmate's Blessing; 0H {}; 1B Jace Beleren",
                        if crack {
                            "Skullcrack"
                        } else {
                            "Lightning Bolt"
                        }
                    ),
                );
                g.checked_recoverable();
                let tgt = if walker {
                    TargetEntity::Object { object: g.obj(5) }
                } else {
                    TargetEntity::Player {
                        player: PlayerId(1),
                    }
                };
                for card in [3, 4] {
                    g.play_spell(card)
                        .quantum(q)
                        .targets(vec![tgt])
                        .resolve_checked();
                }
                check(
                    &g,
                    match (walker, crack) {
                        (true, true) => "life 1=40; zone 5=G1",
                        (true, false) => "life 1=40; zone 5=B",
                        (false, true) => "life 1=37",
                        (false, false) => "life 1=40",
                    },
                );
                assert_eq!(
                    shown(&g),
                    if crack {
                        vec![
                            Shown::Players((0..4).map(PlayerId).collect(), PlayerAction::GainLife),
                            Shown::Unpreventable(DamageKindFilter::All),
                        ]
                    } else {
                        vec![]
                    }
                );
            }
        }
    }

    for ferocious in [false, true] {
        let mut g = setup(
            &[WILD_SLASH, BLESSING],
            &format!(
                "0B Plains; 0B Mountain; 0H Shieldmate's Blessing; 0H Wild Slash; {}",
                if ferocious {
                    "0B Colossal Dreadmaw"
                } else {
                    ""
                }
            ),
        );
        exec(
            &mut g,
            "recover; play 2 t=p1 pay=0 check; play 3 t=p1 pay=1 check",
        );
        check(&g, if ferocious { "life 1=38" } else { "life 1=40" });
        assert_eq!(
            shown(&g),
            if ferocious {
                vec![Shown::Unpreventable(DamageKindFilter::All)]
            } else {
                vec![]
            }
        );
    }
}

/// CR 702.16c,e,j, 615.12, 119.7, 514.1. Protection and a fixed life total are independent.
#[test]
fn installed_player_qualities() {
    const TEFERI: &str = record!("0d4ecdb1-ec90-497f-a7a4-1c68092b8757");
    const RING: &str = record!("3aa83ed2-f48b-4ce6-a614-2c54ddf50538");
    const WISDOM: &str = record!("d9722ec3-aa5e-4c69-8ff0-cef1b1839fa4");
    const CURSE: &str = record!("c6f76fa7-095e-4bfe-a38c-5c4531880880");
    mtg_witness::run_cases(&[
        (
            "a Bolt loses its target, and three opponents must target someone else",
            &[TEFERI],
            "0H Teferi's Protection; 0B Plains*3; 0H Lightning Bolt; 0B Mountain; 1B Grizzly Bears; 2B Grizzly Bears; 3B Grizzly Bears; 1H Lightning Bolt; 1B Mountain; 2H Lightning Bolt; 2B Mountain; 3H Lightning Bolt; 3B Mountain; libs Forest*6",
            "play 4 t=p0 pay=5 prio; play 0 pay=1,2,3 prio; to_player_kw 0; restore; settle; chk life 0=40; chk player_kw 0=protection_from_everything; chk phased 1=y; recover; \
             to_main 1; cast 9; req; chk no_offer=p0; t p2; pay 10; settle; atk 6->0; to EndCombat; recover; \
             to_main 2; cast 11; req; chk no_offer=p0; t p3; pay 12; settle; atk 7->0; to EndCombat; restore; \
             to_main 3; cast 13; req; chk no_offer=p0; t p1; pay 14; settle; atk 8->0; to EndCombat; chk life 0=40; to_turn 0",
            "zone 0=E; player_kw 0=-; phased 1=n; life 1=37; life 2=37; life 3=37",
        ),
        (
            "a Curse on the protected player goes to its owner",
            &[TEFERI, CURSE],
            "any; 0H Curse of Verbosity; 0B Island*3; 1H Teferi's Protection; 1B Plains*3",
            "play 0 t=p1 pay=1,2,3; chk attach 0=p1; pass; play 4 pay=5,6,7 prio; to_player_kw 1; chk attach 0=p1; restore; settle",
            "zone 0=G0; player_kw 1=protection_from_everything",
        ),
        (
            "a hand above seven survives two cleanups",
            &[WISDOM],
            "0H Wisdom of Ages; 0B Island*7; 0G Lightning Bolt*8; libs Forest*6",
            "play 0 pay=1..=7; recover; to_turn 1; chk hand 0=8; to_main 0; restore; to_turn 1",
            "zone 0=E; hand 0=9",
        ),
    ]);
    for (card, name, mana, life) in [
        (TEFERI, "Teferi's Protection", "1,2,3", 40),
        (RING, "The One Ring", "1..=4", 38),
    ] {
        let g = mtg_witness::run(
            &[card, SKULLCRACK],
            &format!(
                "any; 0H {name}; 0B Plains*4; 1H Skullcrack; 1B Mountain*2; 1B! Isamaru, Hound of Konda; libs Forest*4"
            ),
            &format!(
                "play 0 pay={mana}; to_main 1; recover; play 5 t=p2 pay=6,7; atk 8->0; to EndCombat"
            ),
            &format!("life 0={life}; life 2=37; player_kw 0=protection_from_everything"),
        );
        assert_eq!(
            g.observe_seat(0).view.commanders[0].history.combat_damage[&PlayerId(0)],
            Quantity::from(2)
        );
    }
    // CR 616.1, 702.16e: under both grants a hit is prevented without asking
    // which (the run fails on any question it is not told to answer).
    mtg_witness::run(
        &[RING, TEFERI],
        "any; 0H The One Ring; 0H Teferi's Protection; 0B Plains*7; 1B! Isamaru, Hound of Konda; libs Forest*4",
        "play 0 pay=2..=5; play 1 pay=6,7,8; to_main 1; recover; atk 9->0; to EndCombat",
        "life 0=40",
    );
}
