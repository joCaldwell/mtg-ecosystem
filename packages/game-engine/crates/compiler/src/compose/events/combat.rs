//! Combat trigger patterns: attacks, attack declarations, blocks, and blocking pairs.

use crate::operands::{Printed, Thing};
use mtg_contracts::kir::{self, AttackDetail, Detail, EventAct, Much};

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
                            if x.extremum == ast::ComparedExtremumExtremum::Maximum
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
    let defender = kir::AttackDefenderTest {
        player: Some(player),
        planeswalker_controller: None,
    };
    Ok(declaration(
        PlayerExpr::EachPlayer,
        Pred::default(),
        Much::at_least(1),
        Some(defender),
        AttackDetail {
            per_defender: true,
            ..AttackDetail::default()
        },
    ))
}

/// CR 508.3b, d-e: how many matching creatures one player declared.
pub(super) fn declaration(
    player: PlayerExpr,
    attackers: Pred,
    much: Much,
    defender: Option<kir::AttackDefenderTest>,
    asked: AttackDetail,
) -> EventPattern {
    let event = (EventAct::DeclaresAttack.of(attackers))
        .who(player)
        .much(much)
        .attacking(defender);
    qualified(event, asked).into()
}

/// A plain attack has nothing to ask of its declaration.
fn qualified(event: kir::Happening, asked: AttackDetail) -> kir::Happening {
    match asked == AttackDetail::default() {
        true => event,
        false => event.detail(Detail::Attack(asked)),
    }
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
        return Ok((EventAct::Attacks.of(attackers)).attacking(defender).into());
    }
    if defender.is_none() && attack.whom_grouping.is_some() {
        return Err(reject("whomGrouping"));
    }
    let much = match attack.count.as_deref() {
        Some(comparison) => {
            let (cmp, value) = control::compare_fixed(comparison)?;
            let count = value
                .to_u32()
                .filter(|n| *n > 0)
                .ok_or_else(|| reject("count"))?;
            if cmp == kir::Cmp::AtMost {
                return Err(reject("count"));
            }
            Much::Is { cmp, count }
        }
        None => Much::at_least(1),
    };
    let asked = AttackDetail {
        per_defender: defender.is_some() && attack.whom_grouping.is_none(),
        ..AttackDetail::default()
    };
    Ok(declaration(player, attackers, much, defender, asked))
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
        return Ok(declaration(
            PlayerExpr::EachPlayer,
            attackers,
            Much::at_least(count),
            (attack.whom.as_deref())
                .map(creature_attack_defender)
                .transpose()?,
            AttackDetail {
                including,
                per_defender: attack.whom.is_some(),
                ..AttackDetail::default()
            },
        ));
    }
    let what = Subject::of(&attack.what).ok_or_else(|| trigger_field(name, "what"));
    let defender = attack
        .whom
        .as_deref()
        .map(creature_attack_defender)
        .transpose()?;
    // CR 506.5, 506.6: a qualified attack never falls back to an ordinary one.
    let event = |attacker| {
        let asked = AttackDetail {
            alone: attack.alone.is_some(),
            ..AttackDetail::default()
        };
        let event = EventAct::Attacks.of(attacker).attacking(defender.clone());
        EventPattern::from(qualified(event, asked))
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
        let asked = AttackDetail {
            per_defender: defender.is_some(),
            unblocked: true,
            ..AttackDetail::default()
        };
        return Ok(declaration(
            PlayerExpr::EachPlayer,
            Printed::event().describe(grouped_attackers(&attack.what)?, Thing::Permanent)?,
            Much::at_least(1),
            defender,
            asked,
        ));
    }
    let event = |attacker| {
        let event = EventAct::AttacksUnblocked.of(attacker);
        EventPattern::from(event.attacking(defender.clone()))
    };
    let typed = Subject::of(&attack.what)
        .ok_or_else(|| trigger_field(name, "what"))
        .and_then(|what| Ok(event(lower_attack_subject(card, &what)?)));
    tiers(trigger, None, typed, || {
        if !only(trigger, &["what", "whom"]) {
            return Ok(None);
        }
        Ok(Some(event(subject(card, &attack.what)?)))
    })
}

/// CR 509.3a, 509.3b: a block or a blocking pair.
pub(super) fn blocks(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    blocks: &ast::TriggerBlocks,
) -> Result<EventPattern, Failure> {
    let acts = [EventAct::Blocks, EventAct::BlocksCreature];
    let many = ["blockingGrouping", "blockingSize"];
    let size = blocks.blocking_size.as_deref();
    let other = blocks.blocking.as_ref().map(|other| (&**other, "blocking"));
    tiers(trigger, None, Err(unbound()), || {
        meets(card, trigger, acts, &blocks.what, other, (many, size))
    })
}

pub(super) fn becomes_blocked(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    blocked: &ast::TriggerBecomesBlocked,
) -> Result<EventPattern, Failure> {
    let acts = [EventAct::BecomesBlocked, EventAct::BecomesBlockedByCreature];
    let many = ["byGrouping", "bySize"];
    let size = blocked.by_size.as_deref();
    let other = blocked.by.as_ref().map(|other| (&**other, "by"));
    tiers(trigger, None, Err(unbound()), || {
        meets(card, trigger, acts, &blocked.what, other, (many, size))
    })
}

/// One side of a block: alone, once for each creature it meets, or once for
/// "one or more" of a kind (CR 509.3e).
fn meets(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    [once, each]: [EventAct; 2],
    what: &ast::ObjectRef,
    other: Option<(&ast::ObjectRef, &str)>,
    (many, size): ([&str; 2], Option<&ast::Comparison>),
) -> Result<Option<EventPattern>, Failure> {
    let Some((other, field)) = other else {
        return match only(trigger, &["what"]) {
            true => Ok(Some(once.of(subject(card, what)?).into())),
            false => Ok(None),
        };
    };
    if only(trigger, &["what", field]) {
        return Ok(blocking_pair(card, what, other)?
            .map(|(subject, other)| each.of(subject).other(other).into()));
    }
    if !only(trigger, &["what", field, many[0], many[1]]) {
        return Ok(None);
    }
    let count = size.map_or(Ok(1), |size| at_least(size, unbound))?;
    Ok(blocking_pair(card, what, other)?.map(|(subject, other)| {
        let event = once.of(subject).other(other);
        event.much(Much::at_least(count)).into()
    }))
}

/// CR 509.3b, 509.3d: "[this] blocks a [filtered] creature" (`blocks`) or
/// "[this] becomes blocked by a [filtered] creature": once per blocking
/// pair, each creature read as it was declared (CR 509.3f). "One or
/// more" is one trigger for all of them ([`meets`]).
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
