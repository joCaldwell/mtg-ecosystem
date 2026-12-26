//! Damage and life trigger patterns: deals damage, is dealt damage, damage prevented, and life gained or lost.

use crate::operands::Printed;
use mtg_contracts::kir::{self, EventAct};

use super::{event_alternative, only, subject, tiers, unbound};
use crate::ast;
use crate::compose::{Card, Context, EventPattern, Failure, PlayerExpr, trigger_field};
use crate::operands::one_filter as one;

/// CR 120.1, 603.2c: a source deals damage to a player or permanent, once for
/// each damaged one; "one or more" groups by the printed boundary, and a
/// source with no printed recipient by the source.
pub(super) fn deals_damage(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    damage: &ast::TriggerDealsDamage,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    let read = ["what", "combat", "to", "grouping", "recipients"];
    if let Some(field) = trigger.first_unread_field(&read) {
        return Err(trigger_field(name, field));
    }
    let (dealer, source) = damage_source(card, &damage.what)?;
    let kind = kind(damage.combat);
    let hit = EventAct::DealsDamage.of(source).damage(kind, dealer);
    let by = if damage.recipients.is_some() {
        Some(kir::EventGroupBy::Event)
    } else if damage.grouping.is_some() {
        Some(kir::EventGroupBy::Recipient)
    } else {
        None
    };
    let recipient = match damage.to.as_deref() {
        None => {
            return Ok(hit.together(kir::EventGroupBy::Source).into());
        }
        Some(ast::TriggerDealsDamageTo::Any) => PlayerExpr::EachPlayer,
        Some(ast::TriggerDealsDamageTo::PlayerRef(player)) => {
            crate::operands::event_player(player).ok_or_else(|| trigger_field(name, "to"))?
        }
        Some(ast::TriggerDealsDamageTo::ObjectRef(_)) if by.is_some() => {
            return Err(trigger_field(name, "grouped_permanent_recipient"));
        }
        Some(ast::TriggerDealsDamageTo::ObjectRef(to)) => {
            let Some(filter) = one(to) else {
                return Ok(hit.other(subject(card, to)?).into());
            };
            // CR 120.3, 603.2c: "a player or planeswalker" is either
            // recipient; each damaged one is its own occurrence.
            let to = crate::operands::recipients(filter, &mut Printed::event())?;
            let permanents = match to.permanents {
                Some(kir::Scope::Matching { filter, .. }) => Some(hit.clone().other(filter)),
                _ => None,
            };
            let players = to.players.map(|who| hit.to_player(who));
            return (players.into_iter().chain(permanents))
                .map(EventPattern::from)
                .reduce(event_alternative)
                .ok_or_else(|| trigger_field(name, "to"));
        }
    };
    Ok(kir::Happening {
        together: by,
        ..hit.to_player(recipient)
    }
    .into())
}

fn kind(combat: Option<bool>) -> kir::DamageKindFilter {
    match combat {
        None => kir::DamageKindFilter::All,
        Some(true) => kir::DamageKindFilter::Combat,
        Some(false) => kir::DamageKindFilter::Noncombat,
    }
}

/// CR 109.2, 120.2, 609.7: what deals the damage. "A source" is any object.
fn damage_source(
    card: &Card<'_>,
    what: &ast::ObjectRef,
) -> Result<(kir::DamageDealer, kir::Pred), Failure> {
    use ast::ObjectFilterCls::{Permanent, Source, Spell};
    let dealer = match one(what).and_then(|filter| filter.cls) {
        Some(Permanent) => kir::DamageDealer::Permanent,
        Some(Source) => kir::DamageDealer::Source,
        Some(Spell) => kir::DamageDealer::Spell,
        _ => return Ok((kir::DamageDealer::Permanent, subject(card, what)?)),
    };
    let ast::ObjectRef::Filter(filtered) = what else {
        return Ok((dealer, subject(card, what)?));
    };
    let mut plain = filtered.clone();
    plain.filter.cls = None;
    Ok((dealer, subject(card, &ast::ObjectRef::Filter(plain))?))
}

/// CR 120.3a, 603.2c: a player is dealt damage, once for all of it at once
/// ([`kir::EventGroupBy::Recipient`]); "one or more" players are one event.
pub(super) fn player_dealt_damage(
    trigger: &ast::Trigger,
    damaged: &ast::TriggerPlayerDealtDamage,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    if let Some(field) = trigger.first_unread_field(&["who", "combat", "grouping"]) {
        return Err(trigger_field(name, field));
    }
    let grouped = damaged.grouping.is_some();
    let recipient = match &*damaged.who {
        ast::PlayerRef::EachOpponent(_) if grouped => PlayerExpr::opponents(Context::Triggered),
        ast::PlayerRef::EachPlayer(_) if grouped => PlayerExpr::EachPlayer,
        who => crate::operands::event_player(who).ok_or_else(|| trigger_field(name, "who"))?,
    };
    Ok((EventAct::DealsDamage.of(kir::Pred::default()))
        .damage(kind(damaged.combat), kir::DamageDealer::Source)
        .to_player(recipient)
        .together(if grouped {
            kir::EventGroupBy::Event
        } else {
            kir::EventGroupBy::Recipient
        })
        .into())
}

/// CR 120.3, 603.2: a single occurrence against one opponent binds the
/// damaged player independently of the damage amount.
pub(in super::super) fn damage_to_opponent(damage: &ast::TriggerDealsDamage) -> bool {
    damage.grouping.is_none()
        && damage.recipients.is_none()
        && matches!(damage.to.as_deref(), Some(ast::TriggerDealsDamageTo::PlayerRef(to))
            if matches!(**to, ast::PlayerRef::AnOpponent(_)))
}

/// CR 120.3: this object is dealt damage.
pub(super) fn is_dealt_damage(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    damaged: &ast::TriggerIsDealtDamage,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["what", "combat"]) {
            return Ok(None);
        }
        let hit = EventAct::IsDealtDamage.of(subject(card, &damaged.what)?);
        let hit = hit.damage(kind(damaged.combat), kir::DamageDealer::Permanent);
        Ok(Some(hit.into()))
    })
}

/// CR 615.13: damage that would be dealt to a player is prevented.
pub(super) fn damage_to_player_prevented(
    trigger: &ast::Trigger,
    prevented: &ast::TriggerDamageToPlayerPrevented,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["who"]) {
            return Ok(None);
        }
        Ok(crate::operands::event_player(&prevented.who)
            .map(|player| EventAct::DamagePrevented.happens().to_player(player).into()))
    })
}

/// CR 119.2-3, 119.9: "you", "an opponent" or "a player" gains or loses life.
pub(super) fn life_changes(
    trigger: &ast::Trigger,
    who: &ast::PlayerRef,
    act: EventAct,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["who"]) {
            return Ok(None);
        }
        Ok(crate::operands::event_player(who).map(|who| act.by(who).into()))
    })
}
