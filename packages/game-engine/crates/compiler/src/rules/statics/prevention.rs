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

/// CR 614.9, 616.1: a mandatory whole-event redirect to the named
/// permanent. The printed account supplies its source or attached host.
pub(super) fn static_redirect(
    r: &ast::DamageRedirection,
    site: &StaticSite<'_>,
) -> Result<StaticAbility, Failure> {
    use crate::resolution::vocabulary::{RefEntry, ResolvedRef};
    use ast::DamagePreventionEventScopeSources::Simultaneous;
    if r.optional.is_some()
        || r.event_scope.sources != Simultaneous
        || r.event_scope.recipients != Simultaneous
        || !matches!(r.shield.as_ref(), ast::DamageRedirectionShield::Events(events)
            if events.occurrence == ast::EffectCreateDelayedTriggerOccurrence::Each)
    {
        return Err(gap("redirect-damage:whole-event"));
    }
    let by = match r.by.as_deref() {
        None => None,
        Some(ast::DamagePreventionBy::ObjectRef(what)) => Some(&**what),
        Some(_) => return Err(gap("redirect-damage:source-choice")),
    };
    let ast::ConditionTargetsTarget::ObjectRef(destination) = r.redirect_to.as_ref() else {
        return Err(gap("redirect-damage:destination"));
    };
    let to = if crate::references::names_source(destination) {
        kir::Ref::Source
    } else if crate::references::object(destination).is_some_and(|resolved| {
        matches!(resolved.entry, RefEntry::Ref(entry)
            if entry.scope.is_none() && matches!(*entry.r#ref, ResolvedRef::AttachedTo(_)))
    }) && scope(destination, false)?.attachment().is_some()
    {
        kir::Ref::AttachedTo
    } else {
        return Err(gap("redirect-damage:destination"));
    };
    let recipients = (r.to.as_deref()).ok_or_else(|| gap("redirect-damage:any-recipient"))?;
    Ok(replacement_rule(
        kir::ReplacedEvent::Damage(damage_event(r.kind, by, Some(recipients), None, site)?),
        kir::EventChange::Redirect { to },
    ))
}

/// CR 615.1, 615.10: "Prevent all [combat] damage that would be dealt
/// [to/by/to and by X]", "prevent N of that damage" and "prevent half that
/// damage", with what else the effect does (CR 615.5). Conditions, incoming
/// amounts and source choices reject.
pub(super) fn static_prevention(
    p: &ast::DamagePrevention,
    site: &StaticSite<'_>,
) -> Result<StaticAbility, Failure> {
    if p.incoming_amount.is_some()
        || p.condition.is_some()
        || p.optional.is_some()
        || p.bindings.is_some()
    {
        return Err(gap("prevent-damage:qualifier"));
    }
    use ast::DamagePreventionEventScopeSources::Each;
    let ast::DamagePreventionShield::Events(events) = &*p.shield else {
        return Err(gap("prevent-damage:shield"));
    };
    if events.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each {
        return Err(gap("prevent-damage:occurrence"));
    }
    // CR 615.10: an amount applies separately to each damage event.
    let separate = p.event_scope.sources == Each && p.event_scope.recipients == Each;
    let prevent = match &*events.prevent {
        ast::PreventionQuantity::All(_) => kir::PreventionAmount::All,
        ast::PreventionQuantity::Amount(x)
            if separate && x.prevent == ast::PreventionQuantityAmountPrevent::UpTo =>
        {
            kir::PreventionAmount::UpTo {
                amount: fixed_positive_amount(&x.amount)?,
            }
        }
        ast::PreventionQuantity::Half(x) if separate => kir::PreventionAmount::Half {
            round_up: x.round == ast::EffectTurnFaceFace::Up,
        },
        _ => return Err(gap("prevent-damage:amount")),
    };
    let by = match p.by.as_deref() {
        None => None,
        Some(ast::DamagePreventionBy::ObjectRef(what)) => Some(&**what),
        Some(_) => return Err(gap("prevent-damage:source-choice")),
    };
    let event = damage_event(p.kind, by, p.to.as_deref(), p.involving.as_deref(), site)?;
    let mut replacement = kir::Replacement::each(
        kir::ReplacedEvent::Damage(match &p.after {
            Some(_) => read_apart(event, &p.event_scope),
            None => event,
        }),
        kir::EventChange::Prevent { amount: prevent },
    );
    if let Some(after) = &p.after {
        replacement = with_body(replacement, after, site.block, site.vars, false)?;
    }
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::Replacement { replacement },
        None,
    ))
}
