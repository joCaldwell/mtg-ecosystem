//! Damage and life trigger patterns: deals damage, is dealt damage, damage prevented, and life gained or lost.

use crate::operands::{Printed, Thing};
use mtg_contracts::kir;

use super::{only, player_match, subject, tiers, unbound};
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
    let hit = |recipient, permanent_recipient| EventPattern::DealsDamage {
        source: source.clone(),
        dealer,
        kind,
        recipient,
        permanent_recipient,
    };
    let by = if damage.recipients.is_some() {
        Some(kir::EventGroupBy::Event)
    } else if damage.grouping.is_some() {
        Some(kir::EventGroupBy::Recipient)
    } else {
        None
    };
    let recipient = match damage.to.as_deref() {
        None => {
            return Ok(EventPattern::Grouped {
                pattern: Box::new(hit(None, None)),
                by: kir::EventGroupBy::Source,
            });
        }
        Some(ast::TriggerDealsDamageTo::Any) => PlayerExpr::EachPlayer,
        Some(ast::TriggerDealsDamageTo::PlayerRef(player)) => {
            player_match(player).ok_or_else(|| trigger_field(name, "to"))?
        }
        Some(ast::TriggerDealsDamageTo::ObjectRef(_)) if by.is_some() => {
            return Err(trigger_field(name, "grouped_permanent_recipient"));
        }
        Some(ast::TriggerDealsDamageTo::ObjectRef(to)) => {
            let Some(filter) = one(to) else {
                return Ok(hit(None, Some(subject(card, to)?)));
            };
            // CR 120.3, 603.2c: "a player or planeswalker" is either
            // recipient; each damaged one is its own occurrence. Other
            // `or_player` filters keep their refusal.
            let mut walker = filter.clone();
            walker.or_player = None;
            if filter.or_player == Some(true)
                && crate::operands::present_fields(&walker) == ["types"]
                && matches!(walker.types.as_deref(), Some([kind]) if kind == "planeswalker")
            {
                let first = Box::new(hit(Some(PlayerExpr::EachPlayer), None));
                let second = Box::new(hit(
                    None,
                    Some(Printed::event().describe(&walker, Thing::Permanent)?),
                ));
                return Ok(EventPattern::AnyOf { first, second });
            }
            return Ok(hit(
                None,
                Some(Printed::event().describe(filter, Thing::Permanent)?),
            ));
        }
    };
    let pattern = hit(Some(recipient), None);
    Ok(match by {
        Some(by) => EventPattern::Grouped {
            pattern: Box::new(pattern),
            by,
        },
        None => pattern,
    })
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
        who => player_match(who).ok_or_else(|| trigger_field(name, "who"))?,
    };
    Ok(EventPattern::Grouped {
        pattern: Box::new(EventPattern::DealsDamage {
            source: kir::Pred::default(),
            dealer: kir::DamageDealer::Source,
            kind: kind(damaged.combat),
            recipient: Some(recipient),
            permanent_recipient: None,
        }),
        by: if grouped {
            kir::EventGroupBy::Event
        } else {
            kir::EventGroupBy::Recipient
        },
    })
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
        Ok(Some(EventPattern::IsDealtDamage {
            object: subject(card, &damaged.what)?,
            kind: kind(damaged.combat),
        }))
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
        Ok(
            player_match(&prevented.who).map(|player| EventPattern::DamagePrevented {
                source: None,
                recipient: Some(player),
                permanent_recipient: None,
            }),
        )
    })
}

/// CR 119.2-3, 119.9: "you", "an opponent" or "a player" gains or loses life.
pub(super) fn life_changes(
    trigger: &ast::Trigger,
    who: &ast::PlayerRef,
    event: impl FnOnce(PlayerExpr) -> EventPattern,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["who"]) {
            return Ok(None);
        }
        Ok(player_match(who).map(event))
    })
}
