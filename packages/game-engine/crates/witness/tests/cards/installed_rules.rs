//! CR 611.2a-c: rules a resolving instruction installs until end of turn.
//! A player rule (CR 101.2) fixes its players as it resolves; "damage can't
//! be prevented" (CR 615.12) outlasts a prevention shield created earlier.
//! Both end in cleanup (CR 514.2).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{DamageKindFilter, PlayerAction};
use mtg_core::testkit::*;
use mtg_witness::record;

/// The installing spells, each executable.
const RULES: [&str; 4] = [
    record!("a6fc0b0c-9ba2-47f2-ab92-26fd20d0f86d"), // Skullcrack
    record!("ca54e14c-67ee-4de2-bc0f-19a5f9461d37"), // Call In a Professional
    record!("cad19ad2-3ea9-43f5-bb5a-b0793402fab0"), // Flaring Pain
    record!("f76a0e5b-74c1-4ee8-b502-e8b988086de4"), // Wild Slash
];

/// Neighbours outside the witness catalog.
const OTHERS: [&str; 4] = [
    record!("4ed55e9c-84ea-42a3-a32f-469da56b3eb5"), // Shieldmate's Blessing
    record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba"), // Jace Beleren
    record!("95e94dea-5ac0-4d6f-adec-ca147aee861f"), // Ajani's Pridemate
    record!("b1544f21-7e98-461b-aed5-e748b0168c52"), // Swords to Plowshares
];

const P1: PlayerId = PlayerId(1);
const SEATS: [PlayerId; 4] = [PlayerId(0), PlayerId(1), PlayerId(2), PlayerId(3)];

fn catalog() -> Catalog {
    let all: Vec<&str> = RULES.into_iter().chain(OTHERS).collect();
    mtg_witness::catalog_executes(&all)
}

/// Seat 0's main phase in a four-seat game. Each entry is (name,
/// controller, in hand); object ids follow the order.
fn game(cards: &[(&str, u8, bool)], adjust: impl FnOnce(Board) -> Board) -> Game {
    let mut board = Board::from_catalog(catalog(), "installed-rules");
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    let g = adjust(board.libraries("Island", 4)).start();
    g.checked_recoverable();
    g
}

fn player(player: PlayerId) -> TargetEntity {
    TargetEntity::Player { player }
}

fn object(g: &Game, id: u32) -> TargetEntity {
    TargetEntity::Object { object: g.obj(id) }
}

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
                let mut g = game(
                    &[
                        ("Plains", 0, false),
                        ("Mountain", 0, false),
                        ("Mountain", 0, false),
                        ("Shieldmate's Blessing", 0, true),
                        (spell, 0, true),
                        ("Jace Beleren", 1, false),
                    ],
                    |board| board,
                );
                let target = if walker { object(&g, 5) } else { player(P1) };
                let before = g.life(P1.0);
                g.play_spell(3)
                    .quantum(quantum)
                    .targets(vec![target])
                    .resolve_checked();
                g.play_spell(4)
                    .quantum(quantum)
                    .targets(vec![target])
                    .resolve_checked();
                let landed = if crack { -3 } else { 0 };
                if walker {
                    let jace = g.state.rules.objects[&CardId(5)].zone;
                    assert_eq!(jace == Zone::Battlefield, !crack, "{spell}");
                    assert_eq!(g.life(P1.0), before);
                } else {
                    assert_eq!(g.life(P1.0), plus(&before, landed), "{spell}");
                }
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
                            Shown::Players(SEATS.to_vec(), PlayerAction::GainLife),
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
        let mut cards = vec![
            ("Plains", 0, false),
            ("Mountain", 0, false),
            ("Shieldmate's Blessing", 0, true),
            ("Wild Slash", 0, true),
        ];
        if ferocious {
            cards.push(("Colossal Dreadmaw", 0, false));
        }
        let mut g = game(&cards, |board| board);
        let before = g.life(P1.0);
        g.play_spell(2)
            .quantum(u64::MAX)
            .targets(vec![player(P1)])
            .resolve_checked();
        g.play_spell(3)
            .quantum(u64::MAX)
            .targets(vec![player(P1)])
            .resolve_checked();
        assert_eq!(g.life(P1.0), plus(&before, if ferocious { -2 } else { 0 }));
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
