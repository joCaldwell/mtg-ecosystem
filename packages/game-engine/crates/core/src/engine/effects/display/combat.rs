//! CR 508-510, 611.2c: the words for a resolved effect's combat rules.
use super::phrases::listed;
use super::*;
use crate::engine::combat::{BoundPlayer, LiveRule};
use mtg_contracts::kir::CombatWanted;

/// What one resolved effect says of the creatures it affects; `None` when
/// the display has no words for it.
pub(super) fn combat_rules_text(
    txn: &RulesTxn,
    rules: &[LiveRule],
    plural: bool,
    (viewer, controller): (PlayerId, PlayerId),
    once: bool,
) -> Option<String> {
    let bans = CombatRule::restrictions(rules).map(|ban| {
        Some(
            match ban {
                CreatureRestriction::CantAttack => "can\u{2019}t attack",
                CreatureRestriction::CantBlock => "can\u{2019}t block",
                CreatureRestriction::CantAttackOrBlock => "can\u{2019}t attack or block",
                CreatureRestriction::CantBeBlocked => "can\u{2019}t be blocked",
            }
            .to_owned(),
        )
    });
    let others = rules
        .iter()
        .filter(|rule| rule.banned().is_none())
        .map(|rule| combat_rule_text(txn, rule, plural, (viewer, controller), once));
    let said: Vec<_> = bans.chain(others).collect::<Option<_>>()?;
    Some(said.join(" and "))
}

fn combat_rule_text(
    txn: &RulesTxn,
    rule: &LiveRule,
    plural: bool,
    (viewer, controller): (PlayerId, PlayerId),
    once: bool,
) -> Option<String> {
    let number = |one: &str, many: &str| if plural { many } else { one }.to_owned();
    let (act, other, says) = match rule {
        CombatRule::Declare { act, other, says } => (*act, other, says),
        CombatRule::Assign { damage } => {
            return Some(match damage {
                DamageAssignment::AsThoughUnblocked => number(
                    "may assign combat damage as though it weren\u{2019}t blocked",
                    "may assign combat damage as though they weren\u{2019}t blocked",
                ),
                DamageAssignment::WithToughness => number(
                    "assigns combat damage equal to its toughness rather than its power",
                    "assign combat damage equal to their toughness rather than their power",
                ),
                DamageAssignment::Nothing => {
                    number("assigns no combat damage", "assign no combat damage")
                }
            });
        }
    };
    let each_combat = if once { "" } else { " each combat" };
    let it = if plural { "them" } else { "it" };
    let creatures = |n: u32| match n {
        1 => "1 creature".to_owned(),
        n => format!("{n} creatures"),
    };
    let described = |filter| listed(filter, "creature", viewer, controller);
    let does = match act {
        CombatAct::Attack => number("attacks", "attack"),
        CombatAct::Block => number("blocks", "block"),
        CombatAct::BeBlocked => "must be blocked".into(),
    };
    let only = |except: bool| if except { " except" } else { "" };
    Some(match (act, other, says) {
        (
            _,
            CombatOther::Any,
            CombatSays::Must {
                wanted: CombatWanted::One,
            },
        ) => format!("{does}{each_combat} if able"),
        (
            _,
            CombatOther::Any,
            CombatSays::Must {
                wanted: CombatWanted::Every,
            },
        ) => format!("{does} by all creatures able to block {it}"),
        (
            _,
            CombatOther::Creatures {
                filter,
                except: false,
            },
            CombatSays::Must {
                wanted: CombatWanted::One,
            },
        ) => format!(
            "{does} by at least one of the {} if able",
            described(filter)?
        ),
        (
            _,
            CombatOther::Any,
            CombatSays::Must {
                wanted: CombatWanted::AtLeast { creatures: n },
            },
        ) => format!("{does} by at least {} if able", creatures(*n)),
        (
            _,
            CombatOther::Creatures {
                filter,
                except: false,
            },
            CombatSays::Must { .. },
        ) => format!("{does} by all {} able to block {it}", described(filter)?),
        (
            _,
            CombatOther::Any,
            CombatSays::Must {
                wanted: CombatWanted::Exactly { creatures: n },
            },
        ) => format!("{does} by exactly {} if able", creatures(*n)),
        (_, CombatOther::Creature { object }, CombatSays::Must { .. }) => {
            format!(
                "{does} {} if able",
                viewer_object_name(txn, viewer, *object)?
            )
        }
        (CombatAct::Block, CombatOther::Creature { object }, CombatSays::Cant) => format!(
            "can\u{2019}t block {}",
            viewer_object_name(txn, viewer, *object)?
        ),
        (CombatAct::Block, CombatOther::Creatures { filter, except }, CombatSays::Cant) => {
            let verb = if *except {
                "can block only"
            } else {
                "can\u{2019}t block"
            };
            format!("{verb} {}", described(filter)?)
        }
        (CombatAct::BeBlocked, CombatOther::Creatures { filter, except }, CombatSays::Cant) => {
            format!(
                "can\u{2019}t be blocked{} by {}",
                only(*except),
                described(filter)?
            )
        }
        (_, CombatOther::Any, CombatSays::Count { least, most }) => {
            let least = least.map(|n| format!("except by {n} or more creatures"));
            let most = most.map(|n| format!("by more than {}", creatures(n)));
            let said: Vec<_> = least.into_iter().chain(most).collect();
            format!("can\u{2019}t be blocked {}", said.join(" or "))
        }
        (_, CombatOther::Any, CombatSays::Company { others }) => {
            let verb = match act {
                CombatAct::Attack => "attack",
                _ => "block",
            };
            match others {
                1 => format!("can\u{2019}t {verb} alone"),
                n => format!("can\u{2019}t {verb} unless at least {n} other creatures do"),
            }
        }
        (
            CombatAct::Attack,
            CombatOther::Defender {
                player: Some(who),
                walkers_of: None,
            },
            CombatSays::Must { .. },
        ) => match who {
            BoundPlayer::Is(player) => {
                format!("{does} {} if able", player_inside(viewer, *player))
            }
            BoundPlayer::AllBut(player) => format!(
                "{does} a player other than {} if able",
                player_inside(viewer, *player)
            ),
        },
        (
            CombatAct::Attack,
            CombatOther::Defender {
                player: Some(BoundPlayer::Is(player)),
                walkers_of,
            },
            CombatSays::Cant,
        ) => {
            let who = player_inside(viewer, *player);
            let theirs = if *player == viewer {
                "planeswalkers you control"
            } else {
                "their planeswalkers"
            };
            match walkers_of {
                None => format!("can\u{2019}t attack {who}"),
                Some(of) if *of == BoundPlayer::Is(*player) => {
                    format!("can\u{2019}t attack {who} or {theirs}")
                }
                Some(_) => return None,
            }
        }
        (
            CombatAct::BeBlocked,
            _,
            CombatSays::Despite {
                obstacle: CombatObstacle::Landwalk { keyword },
            },
        ) => format!("can be blocked ignoring {}", keyword.name()),
        (
            CombatAct::Block,
            _,
            CombatSays::Despite {
                obstacle: CombatObstacle::Tapped,
            },
        ) => "can block while tapped".into(),
        (CombatAct::Block, other, CombatSays::Despite { obstacle }) => {
            let what = match other {
                CombatOther::Creatures { filter, .. } => described(filter)?,
                _ => "creatures".into(),
            };
            let keyword = match obstacle {
                CombatObstacle::Reach => "reach",
                CombatObstacle::Shadow => "shadow",
                _ => return None,
            };
            format!("can block {what} as though {it} had {keyword}")
        }
        (
            CombatAct::Attack,
            CombatOther::Any,
            CombatSays::Despite {
                obstacle: CombatObstacle::Defender,
            },
        ) => number(
            "can attack as though it didn\u{2019}t have defender",
            "can attack as though they didn\u{2019}t have defender",
        ),
        (
            CombatAct::Attack,
            CombatOther::Any,
            CombatSays::Despite {
                obstacle: CombatObstacle::SummoningSickness,
            },
        ) => number(
            "can attack as though it had haste",
            "can attack as though they had haste",
        ),
        (
            CombatAct::Block,
            CombatOther::Any,
            CombatSays::Together {
                most: Some(most),
                wanted: false,
            },
        ) => format!(
            "can block with only {} per player{each_combat}",
            creatures(*most)
        ),
        (
            _,
            _,
            CombatSays::Price {
                mana,
                hybrid_mana,
                multiplier: None,
            },
        ) => {
            // The ban this price lifts, then the price.
            let ban = match act {
                CombatAct::Block => CombatRule::cant(act),
                _ => CombatRule::Declare {
                    act,
                    other: other.clone(),
                    says: CombatSays::Cant,
                },
            };
            let cant = combat_rules_text(txn, &[ban], plural, (viewer, controller), once)?;
            let price = decision_context::mana_symbols(mana);
            if price.is_empty() || !hybrid_mana.is_empty() {
                return None;
            }
            let (payer, each) = if plural {
                ("their", " for each of them")
            } else {
                ("its", "")
            };
            format!("{cant} unless {payer} controller pays {price}{each}")
        }
        (CombatAct::Block, CombatOther::Any, CombatSays::More { creatures }) => match creatures {
            None => "can block any number of creatures".into(),
            Some(1) => "can block an additional creature each combat".into(),
            Some(n) => format!("can block {n} additional creatures each combat"),
        },
        _ => return None,
    })
}

/// Whether an effect's first combat rule helps or hinders its creatures.
pub(super) fn combat_mark(rules: &[LiveRule]) -> EffectMark {
    use CombatSays::{Cant, Company, Count, Despite, More, Must, Optional, Price, Together};
    let (icon, tone) = match rules.first() {
        Some(CombatRule::Assign {
            damage: DamageAssignment::WithToughness,
        }) => (EffectMarkIcon::Shift, EffectMarkTone::Neutral),
        Some(CombatRule::Assign {
            damage: DamageAssignment::Nothing,
        }) => (EffectMarkIcon::Ban, EffectMarkTone::Bad),
        Some(CombatRule::Declare { act, says, .. }) => match (act, says) {
            (_, Must { .. }) => (EffectMarkIcon::Attack, EffectMarkTone::Bad),
            (CombatAct::BeBlocked, Cant | Count { .. })
            | (_, Despite { .. } | More { .. } | Optional { .. }) => {
                (EffectMarkIcon::Attack, EffectMarkTone::Good)
            }
            (_, Cant | Count { .. } | Company { .. } | Together { .. } | Price { .. }) => {
                (EffectMarkIcon::Ban, EffectMarkTone::Bad)
            }
        },
        _ => (EffectMarkIcon::Attack, EffectMarkTone::Good),
    };
    EffectMark::new(icon, tone)
}
