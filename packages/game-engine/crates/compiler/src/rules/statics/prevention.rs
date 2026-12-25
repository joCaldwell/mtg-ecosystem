//! Static damage prevention and redirection (CR 609.7a, 614.9, 615.1, 615.10, 616.1).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 609.7a: the source of damage a static damage rule names: the static's
/// own permanent, the permanent it is attached to, or every matching source,
/// read from its damage-time facts. "Source" is no characteristic.
pub(super) fn damage_source_scope(what: &ast::ObjectRef) -> Result<Scope, Failure> {
    use ast::ObjectRef as R;
    match what {
        R::This(x) if x.noun != "spell" && crate::references::names_source(what) => {
            Ok(Scope::Source)
        }
        R::SelfObject(_) if !crate::references::in_quoted() => Ok(Scope::Source),
        R::Variant29(_) => scope(what, false),
        R::Filter(x)
            if one(&x.count)
                && x.up_to.is_none()
                && x.group_constraints.is_none()
                && x.random.is_none() =>
        {
            damage_source_filter(&x.filter)
        }
        R::Each(x) => damage_source_filter(&x.filter),
        R::All(x) => damage_source_filter(&x.filter),
        other => Err(gap(&format!("damage:source:{}", variant(other)))),
    }
}

fn damage_source_filter(filter: &ast::ObjectFilter) -> Result<Scope, Failure> {
    source_filter(filter).map(Scope::matching)
}

/// The damage-time facts a printed description of a source reads.
pub(in crate::rules) fn source_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let mut filter = filter.clone();
    if filter.cls == Some(ast::ObjectFilterCls::Source) {
        filter.cls = None;
    }
    let filter = lower_declaration_filter(&filter)
        .map_err(|e| gap(&format!("damage:source:{}", e.reason)))?;
    if !kir::damage_source_pred_valid(&filter.without_answers()) {
        return Err(gap("damage:source:filter"));
    }
    Ok(filter)
}

/// CR 120.1, 122.1: the players and permanents a static rule about damage or
/// counters names.
pub(super) fn event_recipients(
    to: &[ast::AmountCounterCountOn],
) -> Result<kir::EventRecipients, Failure> {
    let mut out = kir::EventRecipients {
        players: None,
        permanents: None,
    };
    for item in to {
        match item {
            ast::AmountCounterCountOn::PlayerRef(who) if out.players.is_none() => {
                out.players = Some(match &**who {
                    ast::PlayerRef::You(_) => PlayerExpr::static_controller(),
                    ast::PlayerRef::AnOpponent(_) | ast::PlayerRef::EachOpponent(_) => {
                        PlayerExpr::opponents_of(PlayerExpr::static_controller())
                    }
                    ast::PlayerRef::APlayer(_) | ast::PlayerRef::EachPlayer(_) => {
                        PlayerExpr::EachPlayer
                    }
                    other => return Err(gap(&format!("damage:recipient:{}", variant(other)))),
                });
            }
            ast::AmountCounterCountOn::ObjectRef(what) if out.permanents.is_none() => {
                out.permanents = Some(match &**what {
                    ast::ObjectRef::Filter(x)
                        if one(&x.count)
                            && x.up_to.is_none()
                            && x.group_constraints.is_none()
                            && x.random.is_none() =>
                    {
                        recipient_filter(&x.filter)?
                    }
                    ast::ObjectRef::Each(x) => recipient_filter(&x.filter)?,
                    ast::ObjectRef::All(x) => recipient_filter(&x.filter)?,
                    other => scope(other, false)?,
                });
            }
            _ => return Err(gap("damage:recipient:repeated")),
        }
    }
    Ok(out)
}

fn recipient_filter(filter: &ast::ObjectFilter) -> Result<Scope, Failure> {
    let filter = lower_declaration_filter(filter)
        .map_err(|e| gap(&format!("damage:recipient:{}", e.reason)))?;
    Ok(Scope::matching(filter))
}

pub(super) fn damage_event(
    kind: ast::ReplacementEventDamageKind,
    by: Option<&ast::ObjectRef>,
    to: Option<&[ast::AmountCounterCountOn]>,
    involving: Option<&ast::ObjectRef>,
) -> Result<kir::DamageEvent, Failure> {
    Ok(kir::DamageEvent {
        by: by.map(damage_source_scope).transpose()?,
        to: to.map(event_recipients).transpose()?,
        involving: involving.map(damage_source_scope).transpose()?,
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
pub(super) fn static_redirect(r: &ast::DamageRedirection) -> Result<StaticAbility, Failure> {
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
    let ast::AmountCounterCountOn::ObjectRef(destination) = r.redirect_to.as_ref() else {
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
        kir::ReplacedEvent::Damage(damage_event(r.kind, by, Some(recipients), None)?),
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
    let event = damage_event(p.kind, by, p.to.as_deref(), p.involving.as_deref())?;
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
