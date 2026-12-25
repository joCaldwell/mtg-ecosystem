//! Combat trigger patterns: attacks, attack declarations, blocks, and blocking pairs.

use crate::operands::{Printed, Thing};
use mtg_contracts::kir;

use super::{only, subject, tiers, typed_fields, unbound};
use crate::ast;
use crate::compose::{
    Atom, Card, CardKind, Context, EventPattern, Failure, PlayerExpr, Pred, Ref, Subject,
    attacked_planeswalker, control, lower_attack_subject, trigger_field,
};
use crate::operands::one_filter as one;

/// CR 508.3a–e: the player test for a directly attacked seat.
pub(in super::super) fn attack_player(whom: &ast::PlayerRef) -> Option<kir::AttackPlayerTest> {
    use ast::PlayerRef as P;
    use kir::AttackPlayerTest as Test;
    let players = |who| Test::Player { who };
    match whom {
        P::Filtered(who) if who.random.is_none() && matches!(*who.base, P::APlayer(_)) => {
            match crate::operands::player_filter_fields(&who.filter).as_slice() {
                ["lifeTotal"]
                    if matches!(who.filter.life_total.as_deref(),
                    Some(ast::Comparison { op: ast::ComparisonOp::Eq, value })
                        if matches!(value.as_ref(), ast::Amount::LifeTotalExtremum(x)
                            if x.extremum == ast::ConditionStrictAttributeExtremumExtremum::Maximum
                            && matches!(*x.among, P::EachPlayer(_)))) =>
                {
                    Some(Test::MostLife)
                }
                _ => crate::operands::event_player(whom).map(players),
            }
        }
        _ => crate::operands::event_player(whom).map(players),
    }
}

fn attack_planeswalker(
    what: &ast::ObjectRef,
    player: Option<&kir::AttackPlayerTest>,
    trigger: &str,
    field: &str,
) -> Result<PlayerExpr, Failure> {
    let player = match player {
        Some(kir::AttackPlayerTest::Player { who }) => Some(who),
        _ => None,
    };
    let you = PlayerExpr::you(Context::Triggered);
    attacked_planeswalker(what, &you, player, |suffix| {
        trigger_field(trigger, &format!("{field}{suffix}"))
    })
}

fn creature_attack_defender(
    whom: &[ast::ConditionTargetsTarget],
) -> Result<kir::AttackDefenderTest, Failure> {
    use ast::ConditionTargetsTarget as Destination;
    let reject = || trigger_field("attacks", "whom");
    let mut result = kir::AttackDefenderTest::default();
    if whom.is_empty() {
        return Err(reject());
    }
    for entry in whom {
        match entry {
            Destination::PlayerRef(who) if result.player.is_none() => {
                result.player = Some(attack_player(who).ok_or_else(reject)?);
            }
            Destination::ObjectRef(what) if result.planeswalker_controller.is_none() => {
                result.planeswalker_controller = Some(attack_planeswalker(
                    what,
                    result.player.as_ref(),
                    "attacks",
                    "whom",
                )?);
            }
            _ => return Err(reject()),
        }
    }
    Ok(result)
}

pub(super) fn attacked(attack: &ast::TriggerIsAttacked) -> Result<EventPattern, Failure> {
    let player = attack_player(&attack.who).ok_or_else(|| trigger_field("is-attacked", "who"))?;
    Ok(EventPattern::AttackDeclaration {
        player: PlayerExpr::EachPlayer,
        attackers: Pred::default(),
        including: None,
        cmp: kir::Cmp::AtLeast,
        count: 1,
        defender: Some(kir::AttackDefenderTest {
            player: Some(player),
            planeswalker_controller: None,
        }),
        per_defender: true,
        unblocked: false,
    })
}

/// CR 508.1k/m, 603.2c: one or more matching members of the entire
/// declaration. The singular count belongs to the member filter.
pub(super) fn grouped_attackers(what: &ast::ObjectRef) -> Result<&ast::ObjectFilter, Failure> {
    if let ast::ObjectRef::Filter(subject) = what
        && let ast::ObjectRefFilter {
            filter,
            count,
            up_to: None,
            group_constraints: None,
            random: None,
        } = subject.as_ref()
        && crate::operands::fixed_count(count) == Some(1)
    {
        return Ok(filter);
    }
    Err(trigger_field("attacks", "what"))
}

/// CR 508.3c–e and 603.2c: count matching members of a completed declaration,
/// together or by exact destination as printed. The singular attacker form
/// can instead fire independently for each matching attacker.
pub(super) fn attack_declaration(
    attack: &ast::TriggerPlayerAttacks,
) -> Result<EventPattern, Failure> {
    let trigger = "player-attacks";
    let reject = |field| trigger_field(trigger, field);
    let player = crate::operands::event_player(&attack.who).ok_or_else(|| reject("who"))?;
    let mut attackers = attack
        .with
        .as_deref()
        .map(|with| Printed::event().describe(with, Thing::Permanent))
        .transpose()?
        .unwrap_or_default();
    let direct = attack
        .whom
        .as_deref()
        .map(|whom| attack_player(whom).ok_or_else(|| reject("whom")))
        .transpose()?;
    let planeswalker = attack
        .whom_permanents
        .as_deref()
        .map(|what| attack_planeswalker(what, direct.as_ref(), trigger, "whomPermanents"))
        .transpose()?;
    let defender =
        (direct.is_some() || planeswalker.is_some()).then_some(kir::AttackDefenderTest {
            player: direct,
            planeswalker_controller: planeswalker,
        });
    if attack.per == ast::TriggerPlayerAttacksPer::Attacker {
        if attack.count.is_some() {
            return Err(reject("count"));
        }
        if attack.whom_grouping.is_some() {
            return Err(reject("whomGrouping"));
        }
        if attack.with.is_none() {
            return Err(reject("with"));
        }
        if player != PlayerExpr::EachPlayer {
            attackers.0.push(Atom::ControlledBy { player });
        }
        return Ok(EventPattern::Attacks {
            attacker: attackers,
            defender,
        });
    }
    if defender.is_none() && attack.whom_grouping.is_some() {
        return Err(reject("whomGrouping"));
    }
    let (cmp, count) = match attack.count.as_deref() {
        Some(comparison) => {
            let (cmp, value) = control::compare_fixed(comparison)?;
            let count = value
                .to_u32()
                .filter(|n| *n > 0)
                .ok_or_else(|| reject("count"))?;
            if cmp == kir::Cmp::AtMost {
                return Err(reject("count"));
            }
            (cmp, count)
        }
        None => (kir::Cmp::AtLeast, 1),
    };
    Ok(EventPattern::AttackDeclaration {
        player,
        attackers,
        including: None,
        cmp,
        count,
        per_defender: defender.is_some() && attack.whom_grouping.is_none(),
        unblocked: false,
        defender,
    })
}

pub(super) fn attacks(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    attack: &ast::TriggerAttacks,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    // CR 508.3a, 603.2c: one declaration across all destinations.
    // An explicitly required source is separate from the other attackers.
    if attack.grouping.is_some() || attack.alongside.is_some() {
        typed_fields(trigger)?;
        let (attackers, count, including) = if let Some(others) = &attack.alongside {
            // "[This] and at least two Zombies": it is none of the two.
            let mut attackers = Printed::event().describe(&others.filter, Thing::Permanent)?;
            let this = Atom::IsNot {
                object: Ref::Source,
            };
            if !attackers.0.contains(&this) {
                attackers.0.push(this);
            }
            let count = at_least(&others.count, || trigger_field(name, "alongside"))?;
            (attackers, count, Some(Pred::source()))
        } else {
            let filter = grouped_attackers(&attack.what)?;
            let count = match &attack.group_size {
                Some(size) => at_least(size, || trigger_field(name, "groupSize"))?,
                None => 1,
            };
            (
                Printed::event().describe(filter, Thing::Permanent)?,
                count,
                None,
            )
        };
        return Ok(EventPattern::AttackDeclaration {
            player: PlayerExpr::EachPlayer,
            attackers,
            including,
            cmp: kir::Cmp::AtLeast,
            count,
            per_defender: attack.whom.is_some(),
            unblocked: false,
            defender: attack
                .whom
                .as_deref()
                .map(creature_attack_defender)
                .transpose()?,
        });
    }
    let what = Subject::of(&attack.what).ok_or_else(|| trigger_field(name, "what"));
    let defender = attack
        .whom
        .as_deref()
        .map(creature_attack_defender)
        .transpose()?;
    // CR 506.5, 506.6: a qualified attack never falls back to an ordinary one.
    let event = |attacker| {
        let defender = defender.clone();
        if attack.alone.is_some() {
            EventPattern::AttacksAlone { attacker, defender }
        } else {
            EventPattern::Attacks { attacker, defender }
        }
    };
    let typed = what.and_then(|what| Ok(event(lower_attack_subject(card, &what)?)));
    tiers(trigger, None, typed, || {
        if !only(trigger, &["what", "whom", "alone"]) {
            return Ok(None);
        }
        Ok(Some(event(subject(card, &attack.what)?)))
    })
}

/// A printed minimum: "two or more", "at least one other".
fn at_least(size: &ast::Comparison, reject: impl Fn() -> Failure) -> Result<u32, Failure> {
    let (cmp, value) = control::compare_fixed(size)?;
    (value.to_u32())
        .filter(|n| *n > 0 && cmp == kir::Cmp::AtLeast)
        .ok_or_else(reject)
}

pub(super) fn attacks_unblocked(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    attack: &ast::TriggerAttacksAndIsntBlocked,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    let defender = (attack.whom.as_deref())
        .map(creature_attack_defender)
        .transpose()?;
    // CR 603.2c, 802.4: one event for each player or planeswalker attacked.
    if attack.grouping.is_some() {
        typed_fields(trigger)?;
        return Ok(EventPattern::AttackDeclaration {
            player: PlayerExpr::EachPlayer,
            attackers: Printed::event()
                .describe(grouped_attackers(&attack.what)?, Thing::Permanent)?,
            including: None,
            cmp: kir::Cmp::AtLeast,
            count: 1,
            per_defender: defender.is_some(),
            defender,
            unblocked: true,
        });
    }
    let typed = Subject::of(&attack.what)
        .ok_or_else(|| trigger_field(name, "what"))
        .and_then(|what| {
            Ok(EventPattern::AttacksUnblocked {
                attacker: lower_attack_subject(card, &what)?,
                defender: defender.clone(),
            })
        });
    tiers(trigger, None, typed, || {
        if !only(trigger, &["what", "whom"]) {
            return Ok(None);
        }
        Ok(Some(EventPattern::AttacksUnblocked {
            attacker: subject(card, &attack.what)?,
            defender,
        }))
    })
}

/// CR 509.3a, 509.3b: a block or a blocking pair.
pub(super) fn blocks(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    blocks: &ast::TriggerBlocks,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        lower_blocks(card, trigger, blocks)
    })
}

fn lower_blocks(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    blocks: &ast::TriggerBlocks,
) -> Result<Option<EventPattern>, Failure> {
    if let Some(other) = &blocks.blocking
        && trigger.first_unread_field(&["what", "blocking"]).is_none()
    {
        return Ok(
            blocking_pair(card, &blocks.what, other)?.map(|(blocker, attacker)| {
                EventPattern::BlockingPair {
                    subject: kir::BlockingSubject::Blocker,
                    attacker,
                    blocker,
                }
            }),
        );
    }
    // CR 509.3e: "blocks one or more black creatures".
    if let Some(other) = &blocks.blocking
        && only(
            trigger,
            &["what", "blocking", "blockingGrouping", "blockingSize"],
        )
    {
        let size = blocks.blocking_size.as_deref();
        return Ok(
            opposing(card, &blocks.what, other, size)?.map(|(blocker, attackers)| {
                EventPattern::Blocks {
                    blocker,
                    attackers: Some(attackers),
                }
            }),
        );
    }
    if trigger.first_unread_field(&["what"]).is_some() {
        return Ok(None);
    }
    Ok(Some(EventPattern::Blocks {
        blocker: subject(card, &blocks.what)?,
        attackers: None,
    }))
}

pub(super) fn becomes_blocked(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    blocked: &ast::TriggerBecomesBlocked,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if let Some(other) = &blocked.by
            && only(trigger, &["what", "by"])
        {
            return Ok(
                blocking_pair(card, &blocked.what, other)?.map(|(attacker, blocker)| {
                    EventPattern::BlockingPair {
                        subject: kir::BlockingSubject::Attacker,
                        attacker,
                        blocker,
                    }
                }),
            );
        }
        if let Some(other) = &blocked.by
            && only(trigger, &["what", "by", "byGrouping", "bySize"])
        {
            let size = blocked.by_size.as_deref();
            return Ok(
                opposing(card, &blocked.what, other, size)?.map(|(attacker, blockers)| {
                    EventPattern::BecomesBlocked {
                        attacker,
                        blockers: Some(blockers),
                    }
                }),
            );
        }
        if !only(trigger, &["what"]) {
            return Ok(None);
        }
        Ok(Some(EventPattern::BecomesBlocked {
            attacker: subject(card, &blocked.what)?,
            blockers: None,
        }))
    })
}

/// CR 509.3e: a creature and how many of a kind it meets in one block.
fn opposing(
    card: &Card<'_>,
    what: &ast::ObjectRef,
    other: &ast::ObjectRef,
    size: Option<&ast::Comparison>,
) -> Result<Option<(Pred, kir::OpposingCreatures)>, Failure> {
    let at_least = match size {
        Some(size) => at_least(size, unbound)?,
        None => 1,
    };
    Ok(blocking_pair(card, what, other)?
        .map(|(subject, creature)| (subject, kir::OpposingCreatures { creature, at_least })))
}

/// CR 509.3b, 509.3d: "[this] blocks a [filtered] creature" (`blocks`) or
/// "[this] becomes blocked by a [filtered] creature": once per blocking
/// pair, each creature read as it was declared (CR 509.3f). "One or
/// more" is one trigger for all of them ([`opposing`]).
fn blocking_pair(
    card: &Card<'_>,
    what: &ast::ObjectRef,
    other: &ast::ObjectRef,
) -> Result<Option<(Pred, Pred)>, Failure> {
    let source = subject(card, what)?;
    let Some(other) = one(other) else {
        return Ok(None);
    };
    let mut other = Printed::event().describe(other, Thing::Permanent)?;
    // CR 509.1a: only creatures block or attack.
    let kind = Atom::Type {
        kind: CardKind::Creature,
    };
    if !other.0.contains(&kind) {
        other.0.push(kind);
    }
    Ok(Some((source, other)))
}
