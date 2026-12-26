//! Static damage prevention and redirection (CR 609.7a, 614.9, 615.1, 615.10, 616.1).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn damage_event(
    kind: ast::ReplacementEventDamageKind,
    by: Option<&ast::ObjectRef>,
    to: Option<&[ast::ConditionTargetsTarget]>,
    involving: Option<&ast::ObjectRef>,
    mut stated: impl Replacing,
) -> Result<kir::DamageEvent, Failure> {
    Ok(kir::DamageEvent {
        by: by.map(|by| stated.source(by)).transpose()?,
        to: to.map(|to| stated.recipients(to)).transpose()?,
        involving: involving.map(|what| stated.source(what)).transpose()?,
        ..kir::DamageEvent::new(super::verbs::damage_kind(kind))
    })
}

/// CR 615.5, 615.13: `event` as what else the effect does reads it: the
/// damage of each source, or to each recipient, apart where the text says
/// so and there can be more than one.
pub(in crate::rules) fn read_apart(
    mut event: kir::DamageEvent,
    scope: &ast::DamagePreventionEventScope,
) -> kir::DamageEvent {
    use ast::DamagePreventionEventScopeSources::Each;
    let one = |scope: &Scope| matches!(scope, Scope::Source) || scope.named().is_some();
    let one_recipient = match &event.to {
        Some(to) if to.announced().is_some() => true,
        Some(kir::EventRecipients {
            players: Some(player),
            permanents: None,
        }) => matches!(player, PlayerExpr::Is { .. }),
        Some(kir::EventRecipients {
            players: None,
            permanents: Some(to),
        }) => one(to),
        _ => false,
    };
    event.each_source = scope.sources == Each && !event.by.as_ref().is_some_and(one);
    event.each_recipient = scope.recipients == Each && !one_recipient;
    event
}

pub(super) fn threshold(
    test: Option<&ast::Comparison>,
) -> Result<Option<(kir::Cmp, Quantity)>, Failure> {
    test.map(|test| {
        let (cmp, n) = crate::operands::fixed_comparison(test, "damage", "incoming")?;
        Ok((cmp, Quantity::from(n)))
    })
    .transpose()
}

/// CR 615.7, 615.10: a budget is evaluated when created. A limit
/// on each event is evaluated at that event, with the rule's holder.
pub(in crate::rules) fn prevention_rule(
    p: &ast::DamagePrevention,
    by: &mut dyn Replacing,
) -> Result<kir::Replacement, Failure> {
    use ast::DamagePreventionBindingsItemWhen as When;
    use ast::DamagePreventionEventScopeSources::Each;
    use kir::{PreventionAmount as Limit, ReplacementUses as Uses};
    if p.condition.is_some() || p.optional.is_some() {
        return Err(gap("damage:conditional-prevention"));
    }
    let mut amount = |value: &ast::Amount, when| {
        let n = match p.bindings.as_deref() {
            Some([binding]) if binding.when == when && matches!(value, ast::Amount::X(_)) => {
                binding.value.as_ref()
            }
            None => value,
            _ => return Err(gap("damage:binding")),
        };
        crate::operands::lower_number(&mut *by.people(), n)
    };
    let (uses, prevent) = match &*p.shield {
        ast::DamagePreventionShield::DamageBudget(budget) if budget.allocation.is_none() => (
            Uses::Amount {
                amount: amount(&budget.amount, When::EffectCreated)?,
            },
            Limit::All,
        ),
        ast::DamagePreventionShield::Events(events) => {
            let separate = p.event_scope.sources == Each
                && (p.event_scope.recipients == Each
                    || matches!(p.to.as_deref(), Some([ast::ConditionTargetsTarget::PlayerRef(who)]) if matches!(**who, ast::PlayerRef::You(_))));
            let prevent = match &*events.prevent {
                ast::PreventionQuantity::All(_) if p.bindings.is_none() => Limit::All,
                ast::PreventionQuantity::Amount(x)
                    if separate && x.prevent == ast::PreventionQuantityAmountPrevent::UpTo =>
                {
                    Limit::UpTo {
                        amount: amount(&x.amount, When::EventApplication)?,
                    }
                }
                ast::PreventionQuantity::Amount(x)
                    if separate && x.prevent == ast::PreventionQuantityAmountPrevent::AllBut =>
                {
                    Limit::AllBut {
                        amount: amount(&x.amount, When::EventApplication)?,
                    }
                }
                ast::PreventionQuantity::Half(x) if separate && p.bindings.is_none() => {
                    Limit::Half {
                        round_up: x.round == ast::EffectTurnFaceFace::Up,
                    }
                }
                _ => return Err(gap("damage:prevention-amount")),
            };
            (
                by.uses(events.occurrence)
                    .ok_or_else(|| gap("damage:occurrence"))?,
                prevent,
            )
        }
        _ => return Err(gap("damage:allocation")),
    };
    let mut event = kir::DamageEvent {
        incoming: threshold(p.incoming_amount.as_deref())?,
        to: p.to.as_deref().map(|on| by.recipients(on)).transpose()?,
        involving: p.involving.as_deref().map(|on| by.source(on)).transpose()?,
        by: p
            .by
            .as_deref()
            .map(|source| by.dealer(source))
            .transpose()?,
        ..kir::DamageEvent::new(super::verbs::damage_kind(p.kind))
    };
    if event.incoming.is_some()
        && (p.event_scope.sources != Each || p.event_scope.recipients != Each)
    {
        return Err(gap("damage:group-threshold"));
    }
    if p.after.is_some() && uses != Uses::Next {
        event = read_apart(event, &p.event_scope);
    }
    let replacement = kir::Replacement {
        uses,
        ..kir::Replacement::each(
            kir::ReplacedEvent::Damage(event),
            kir::EventChange::Prevent { amount: prevent },
        )
    };
    match &p.after {
        Some(after) => by.body(replacement, after),
        None => Ok(replacement),
    }
}

/// CR 614.9: distinguish the effect's source from a role of the incoming hit.
pub(in crate::rules) fn redirect_rule(
    r: &ast::DamageRedirection,
    by: &mut dyn Replacing,
) -> Result<kir::Replacement, Failure> {
    use kir::{DestinationOfHit as Destination, EventObjectRole as Role, HitRole};
    let ast::DamageRedirectionShield::Events(events) = &*r.shield else {
        return Err(gap("redirect:allocation"));
    };
    let uses = by
        .uses(events.occurrence)
        .ok_or_else(|| gap("redirect:occurrence"))?;
    if r.optional.is_some() {
        return Err(gap("redirect:optional"));
    }
    let on =
        r.to.as_deref()
            .ok_or_else(|| gap("redirect:any-recipient"))?;
    let mut event = kir::DamageEvent {
        to: Some(by.recipients(on)?),
        ..kir::DamageEvent::new(super::verbs::damage_kind(r.kind))
    };
    // "It" of an enclosing trigger isn't a part of the hit.
    let role = |what: &ast::ObjectRef| {
        if !matches!(what, ast::ObjectRef::ReplacementEventObject(_)) {
            return None;
        }
        match crate::references::object(what)?.event_object_role()? {
            Role::Subject => Some(HitRole::Source),
            Role::Other => Some(HitRole::Recipient),
            _ => None,
        }
    };
    let to = match &*r.redirect_to {
        ast::ConditionTargetsTarget::PlayerRef(who)
            if let ast::PlayerRef::Controller(c) = &**who =>
        {
            Destination::Controller(role(&c.of).ok_or_else(|| gap("redirect:controller"))?)
        }
        ast::ConditionTargetsTarget::ObjectRef(object) if let Some(role) = role(object) => {
            Destination::Object(role)
        }
        to => Destination::Bound(by.destination(to)?),
    };
    event.by =
        r.by.as_deref()
            .map(|source| by.dealer(source))
            .transpose()?;
    event = read_apart(event, &r.event_scope);
    Ok(kir::Replacement {
        uses,
        ..kir::Replacement::each(
            kir::ReplacedEvent::Damage(event),
            kir::EventChange::Redirect { to },
        )
    })
}
