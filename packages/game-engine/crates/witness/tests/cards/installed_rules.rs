//! CR 611.2a-c: rules a resolving instruction installs until end of turn.
//! A player rule (CR 101.2) fixes its players as it resolves; "damage can't
//! be prevented" (CR 615.12) outlasts a prevention shield created earlier.
//! Both end in cleanup (CR 514.2).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{DamageKindFilter, PlayerAction};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const SKULLCRACK: &str = record!("a6fc0b0c-9ba2-47f2-ab92-26fd20d0f86d");
const WILD_SLASH: &str = record!("f76a0e5b-74c1-4ee8-b502-e8b988086de4");
const BLESSING: &str = record!("4ed55e9c-84ea-42a3-a32f-469da56b3eb5");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");

/// The installed rules seat 0's view shows, without handles and origins.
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
        .filter_map(|effect| match effect {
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

/// Skullcrack: "Damage can't be prevented this turn." Shieldmate's
/// Blessing first shields the target from the next 3 damage; Skullcrack's
/// 3 damage still lands, on a player and on Jace Beleren (loyalty 3, CR
/// 120.3c), and the shield is left unused. Lightning Bolt, which installs
/// nothing, is prevented. Each case runs at quanta 1 and `u64::MAX`.
#[test]
fn skullcrack_damage_lands_through_an_earlier_shield() {
    for quantum in [1, u64::MAX] {
        for walker in [false, true] {
            for crack in [false, true] {
                let spell = if crack {
                    "Skullcrack"
                } else {
                    "Lightning Bolt"
                };
                let mut g = setup(
                    &[SKULLCRACK, BLESSING, JACE],
                    &format!(
                        "0B Plains; 0B Mountain*2; 0H Shieldmate's Blessing; 0H {spell}; 1B Jace Beleren"
                    ),
                );
                g.checked_recoverable();
                let target = if walker {
                    TargetEntity::Object { object: g.obj(5) }
                } else {
                    TargetEntity::Player {
                        player: PlayerId(1),
                    }
                };
                for card in [3, 4] {
                    g.play_spell(card)
                        .quantum(quantum)
                        .targets(vec![target])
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
                // CR 615.12: the shield prevented nothing and stays whole.
                assert!(
                    g.state.rules.effects.iter().any(|effect| matches!(
                        &effect.kind,
                        ResolvedEffectKind::PreventDamage { remaining: Some(left), .. }
                            if *left == if crack { 3 } else { 0 }.into()
                    )) == crack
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
}

/// Wild Slash: "Ferocious — If you control a creature with power 4 or
/// greater, damage can't be prevented this turn." The rule is installed
/// only with Colossal Dreadmaw out; only then do its 2 damage pass seat 1's
/// shield.
#[test]
fn wild_slash_installs_its_rule_only_when_ferocious() {
    for ferocious in [false, true] {
        let creature = if ferocious {
            "0B Colossal Dreadmaw"
        } else {
            ""
        };
        let mut g = setup(
            &[WILD_SLASH, BLESSING],
            &format!("0B Plains; 0B Mountain; 0H Shieldmate's Blessing; 0H Wild Slash; {creature}"),
        );
        exec(
            &mut g,
            "recover; play 2 t=p1 pay=0 check; play 3 t=p1 pay=1 check",
        );
        check(&g, if ferocious { "life 1=38" } else { "life 1=40" });
        // The conditional installs from a nested address (CR 608.2c).
        assert_eq!(
            g.state
                .rules
                .effects
                .iter()
                .filter(|e| matches!(e.kind, ResolvedEffectKind::DamageCantBePrevented { .. }))
                .map(|e| e.origin.path.clone())
                .collect::<Vec<_>>(),
            if ferocious { vec![vec![0]] } else { vec![] }
        );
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
