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
                assert_eq!(g.state.rules.effects.iter().any(|e| matches!(&e.kind, ResolvedEffectKind::PreventDamage { remaining: Some(left), .. } if *left == if crack { 3 } else { 0 }.into())), crack);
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
        let paths: Vec<_> = g
            .state
            .rules
            .effects
            .iter()
            .filter(|e| matches!(e.kind, ResolvedEffectKind::DamageCantBePrevented { .. }))
            .map(|e| e.origin.path.clone())
            .collect();
        assert!(
            paths == if ferocious { vec![vec![0]] } else { vec![] }
                && shown(&g)
                    == if ferocious {
                        vec![Shown::Unpreventable(DamageKindFilter::All)]
                    } else {
                        vec![]
                    }
        );
    }
}
