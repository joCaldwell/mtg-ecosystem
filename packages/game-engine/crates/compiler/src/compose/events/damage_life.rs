//! Damage and life trigger patterns: deals damage, is dealt damage, damage prevented, and life gain.

use mtg_contracts::kir;

use super::{only, player_match, subject, tiers, unbound};
use crate::ast;
use crate::compose::{
    Card, Context, EventPattern, Failure, PlayerExpr, Shape, Subject, lower_damage_subject,
    lower_event_filter, trigger_field,
};
use crate::operands::one_filter as one;

pub(super) fn deals_damage(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    damage: &ast::TriggerDealsDamage,
) -> Result<EventPattern, Failure> {
    let name = trigger.tag();
    if (damage.grouping.is_some() || damage.recipients.is_some())
        && only(trigger, &["what", "combat", "to", "grouping", "recipients"])
        && damage.combat != Some(false)
    {
        return grouped_damage(
            card,
            damage,
            if damage.recipients.is_some() {
                kir::EventGroupBy::Event
            } else {
                kir::EventGroupBy::Recipient
            },
        );
    }
    if damage.to.is_none() && damage.combat != Some(false) && only(trigger, &["what", "combat"]) {
        return grouped_damage(card, damage, kir::EventGroupBy::Source);
    }
    if only(trigger, &["what", "combat", "to"])
        && damage.combat != Some(false)
        && let Some(ast::TriggerDealsDamageTo::ObjectRef(to)) = damage.to.as_deref()
    {
        let to = one(to).ok_or_else(|| trigger_field("deals-damage", "to"))?;
        let source = subject(card, &damage.what)?;
        let combat = damage.combat == Some(true);
        // CR 120.3, 603.2c: "a player or planeswalker" is either recipient;
        // each damaged recipient is its own occurrence. Other `or_player`
        // filters (battle, extra fields) keep their refusal below.
        let mut walker = to.clone();
        walker.or_player = None;
        if to.or_player == Some(true)
            && crate::operands::present_fields(&walker) == ["types"]
            && matches!(walker.types.as_deref(), Some([kind]) if kind == "planeswalker")
        {
            let damage = |recipient, permanent_recipient| EventPattern::DealsDamage {
                source: source.clone(),
                combat,
                recipient,
                permanent_recipient,
            };
            let first = Box::new(damage(Some(PlayerExpr::EachPlayer), None));
            let second = Box::new(damage(None, Some(lower_event_filter(&walker)?)));
            return Ok(EventPattern::AnyOf { first, second });
        }
        return Ok(EventPattern::DealsDamage {
            source,
            combat,
            recipient: None,
            permanent_recipient: Some(lower_event_filter(to)?),
        });
    }
    if let Some(ast::TriggerDealsDamageTo::PlayerRef(player)) = damage.to.as_deref()
        && matches!(**player, ast::PlayerRef::EnchantedPlayer(_))
        && only(trigger, &["what", "combat", "to"])
        && damage.combat != Some(false)
    {
        let recipient = player_match(player).ok_or_else(|| trigger_field(name, "to"))?;
        return Ok(EventPattern::DealsDamage {
            source: subject(card, &damage.what)?,
            combat: damage.combat == Some(true),
            recipient: Some(recipient),
            permanent_recipient: None,
        });
    }
    let to_any = matches!(damage.to.as_deref(), Some(ast::TriggerDealsDamageTo::Any));
    let to_opponent = damage_to_opponent(damage);
    let to_one_player = to_any && damage.grouping.is_none() && damage.recipients.is_none();
    let combat_any = damage.combat == Some(true) && to_one_player;
    let what = Subject::of(&damage.what, Shape::Damage).ok_or_else(|| trigger_field(name, "what"));
    // CR 120.3a, 603.2: a source dealing damage to a player
    // supplies that player and the recorded damage amount.
    let source_damage =
        damage.combat.is_none() && to_one_player && matches!(what, Ok(Subject::Source));
    let typed = if combat_any || source_damage || to_opponent {
        what.and_then(|what| {
            Ok(EventPattern::DealsDamage {
                source: lower_damage_subject(
                    card,
                    &what,
                    to_opponent && damage.combat == Some(true),
                )?,
                combat: damage.combat == Some(true),
                recipient: Some(if to_opponent {
                    PlayerExpr::opponents(Context::Triggered)
                } else {
                    PlayerExpr::EachPlayer
                }),
                permanent_recipient: None,
            })
        })
    } else {
        Err(unbound())
    };
    tiers(trigger, None, typed, || {
        // CR 120.3: one filtered object deals combat damage.
        if !(only(trigger, &["what", "combat", "to"])
            && damage.combat == Some(true)
            && to_any
            && matches!(&*damage.what, ast::ObjectRef::Filter(_)))
        {
            return Ok(None);
        }
        Ok(Some(EventPattern::DealsDamage {
            source: subject(card, &damage.what)?,
            combat: true,
            recipient: Some(PlayerExpr::EachPlayer),
            permanent_recipient: None,
        }))
    })
}

/// CR 120.3, 603.2: a single occurrence against one opponent binds the
/// damaged player independently of the damage amount.
pub(in super::super) fn damage_to_opponent(damage: &ast::TriggerDealsDamage) -> bool {
    damage.combat != Some(false)
        && damage.grouping.is_none()
        && damage.recipients.is_none()
        && matches!(damage.to.as_deref(), Some(ast::TriggerDealsDamageTo::PlayerRef(to))
            if matches!(**to, ast::PlayerRef::AnOpponent(_)))
}

fn grouped_damage(
    card: &Card<'_>,
    damage: &ast::TriggerDealsDamage,
    by: kir::EventGroupBy,
) -> Result<EventPattern, Failure> {
    let recipient = match damage.to.as_deref() {
        Some(ast::TriggerDealsDamageTo::Any) => Some(PlayerExpr::EachPlayer),
        Some(ast::TriggerDealsDamageTo::PlayerRef(player)) => player_match(player),
        Some(ast::TriggerDealsDamageTo::ObjectRef(_)) => {
            return Err(trigger_field("deals-damage", "grouped_permanent_recipient"));
        }
        None => None,
    };
    if recipient.is_none() && by != kir::EventGroupBy::Source {
        return Err(trigger_field("deals-damage", "to"));
    }
    Ok(EventPattern::Grouped {
        pattern: Box::new(EventPattern::DealsDamage {
            source: subject(card, &damage.what)?,
            combat: damage.combat == Some(true),
            recipient,
            permanent_recipient: None,
        }),
        by,
    })
}

/// CR 120.3: this object is dealt damage, optionally combat damage.
pub(super) fn is_dealt_damage(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    damaged: &ast::TriggerIsDealtDamage,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["what", "combat"]) || damaged.combat == Some(false) {
            return Ok(None);
        }
        Ok(Some(EventPattern::IsDealtDamage {
            object: subject(card, &damaged.what)?,
            combat: damaged.combat.is_some(),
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

/// CR 119.9: "you", "an opponent" or "a player" gains life.
pub(super) fn gains_life(
    trigger: &ast::Trigger,
    gains: &ast::TriggerGainsLife,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["who"]) {
            return Ok(None);
        }
        Ok(player_match(&gains.who).map(|player| EventPattern::GainsLife { player }))
    })
}
