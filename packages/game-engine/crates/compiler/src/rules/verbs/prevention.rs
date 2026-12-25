//! CR 615.1, 615.7, 614.9, 611.2a: prevention and redirection effects
//! created by a resolving spell or ability, lasting this turn.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{DamageEvent, DamageKindFilter, EventRecipients, ReplacementUses, Scope};

/// The archived damage kind of a prevention or damage event.
pub(crate) fn damage_kind(kind: ast::ReplacementEventDamageKind) -> DamageKindFilter {
    match kind {
        ast::ReplacementEventDamageKind::All => DamageKindFilter::All,
        ast::ReplacementEventDamageKind::Combat => DamageKindFilter::Combat,
        ast::ReplacementEventDamageKind::Noncombat => DamageKindFilter::Noncombat,
    }
}

/// CR 611.2a: how long either kind of effect lasts; the checker admits it
/// (`Until::admits`).
fn until(cx: &mut StepCx<'_>, duration: &ast::Duration) -> Result<kir::Until, Failure> {
    continuous::until(cx, Some(duration), None)
        .ok_or_else(|| operand("duration", variant(duration)))
}

pub(super) fn each_or_next(
    occurrence: ast::EffectCreateDelayedTriggerOccurrence,
) -> ReplacementUses {
    match occurrence {
        ast::EffectCreateDelayedTriggerOccurrence::Each => ReplacementUses::Each,
        ast::EffectCreateDelayedTriggerOccurrence::Next => ReplacementUses::Next,
    }
}

/// "Prevent all [combat] damage that would be dealt this turn [to, by, or to
/// and by those]", "prevent the next N damage" and "the next time a source
/// of your choice would deal damage, prevent that damage", with what else
/// the effect does (CR 615.5). Conditions and incoming amounts reject.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    p: &ast::DamagePrevention,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    let reject = |detail: &str| step("prevent-damage", detail);
    let until = until(cx, duration)?;
    if p.incoming_amount.is_some()
        || p.condition.is_some()
        || p.optional.is_some()
        || p.bindings.is_some()
    {
        return Err(reject("qualifier"));
    }
    let uses = match &*p.shield {
        ast::DamagePreventionShield::Events(events)
            if matches!(*events.prevent, ast::PreventionQuantity::All(_)) =>
        {
            each_or_next(events.occurrence)
        }
        // CR 615.7, 107.3: a shield of the next X damage needs a budget
        // fixed when it is created; the shield holds a fixed quantity.
        ast::DamagePreventionShield::DamageBudget(budget)
            if matches!(*budget.amount, ast::Amount::X(_)) =>
        {
            return Err(reject("shield:x_budget"));
        }
        ast::DamagePreventionShield::DamageBudget(budget) if budget.allocation.is_none() => {
            ReplacementUses::Amount {
                amount: fixed_positive_amount(&budget.amount)?,
            }
        }
        _ => return Err(reject("shield")),
    };
    let mut event = DamageEvent {
        to: p
            .to
            .as_deref()
            .map(|to| recipients(cx, to, &reject))
            .transpose()?,
        involving: (p.involving.as_deref())
            .map(|what| objects(cx, what, &reject))
            .transpose()?,
        ..DamageEvent::new(damage_kind(p.kind))
    };
    event.by =
        p.by.as_deref()
            .map(|by| source(cx, by, &reject))
            .transpose()?;
    if p.after.is_some() && uses != ReplacementUses::Next {
        event = crate::rules::statics::read_apart(event, &p.event_scope);
    }
    let mut replacement = kir::Replacement {
        uses,
        ..kir::Replacement::each(
            kir::ReplacedEvent::Damage(event),
            kir::EventChange::Prevent {
                amount: kir::PreventionAmount::All,
            },
        )
    };
    if let Some(after) = &p.after {
        replacement = crate::rules::statics::with_body(
            replacement,
            after,
            cx.source_block,
            cx.vars,
            cx.spell_source,
        )?;
    }
    Ok(cx.act(Verb::InstallReplacement { replacement, until }))
}

/// CR 614.9: "all damage that would be dealt to those this turn is dealt to
/// this instead", or the next such damage of one source.
pub(super) fn redirect(
    cx: &mut StepCx<'_>,
    r: &ast::DamageRedirection,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    let reject = |detail: &str| step("redirect-damage", detail);
    let until = until(cx, duration)?;
    if r.optional.is_some() {
        return Err(reject("optional"));
    }
    let uses = match &*r.shield {
        ast::DamageRedirectionShield::Events(events) => each_or_next(events.occurrence),
        ast::DamageRedirectionShield::DamageBudget(_) => return Err(reject("shield")),
    };
    let watched = r.to.as_deref().ok_or_else(|| reject("any-recipient"))?;
    let mut event = DamageEvent {
        to: Some(recipients(cx, watched, &reject)?),
        ..DamageEvent::new(damage_kind(r.kind))
    };
    let to = match &*r.redirect_to {
        ast::AmountCounterCountOn::PlayerRef(who) if matches!(**who, ast::PlayerRef::You(_)) => {
            kir::Ref::controller(cx.context)
        }
        ast::AmountCounterCountOn::ObjectRef(what) => match any_target(cx, what)? {
            Some(slot) => kir::Ref::Target { slot, member: None },
            None => object(cx, what, &reject)?,
        },
        _ => return Err(reject("destination")),
    };
    event.by =
        r.by.as_deref()
            .map(|by| source(cx, by, &reject))
            .transpose()?;
    Ok(cx.act(Verb::InstallReplacement {
        replacement: kir::Replacement {
            uses,
            ..kir::Replacement::each(
                kir::ReplacedEvent::Damage(event),
                kir::EventChange::Redirect { to },
            )
        },
        until,
    }))
}

type Reject<'a> = &'a dyn Fn(&str) -> Failure;

/// CR 115.4: the slot of an unqualified "any target".
fn any_target(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Option<u32>, Failure> {
    let ast::ObjectRef::AnyTarget(target) = what else {
        return Ok(None);
    };
    if target.count.is_some()
        || target.up_to.is_some()
        || target.other.is_some()
        || target.random.is_some()
        || target.chosen_by.is_some()
        || target.excluding.is_some()
    {
        return Err(operand("target", "any_target:qualified"));
    }
    bind_target(
        cx.program,
        cx.slots,
        target.selection_id.as_deref().unwrap_or_default(),
        kir::TargetKind::any_target(),
    )
    .map(Some)
}

/// One object the effect names as it is created (CR 608.2h).
fn object(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    reject: Reject<'_>,
) -> Result<kir::Ref, Failure> {
    if let Some(host) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(host);
    }
    match what {
        ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
            if !crate::references::names_source(what) =>
        {
            Err(reject("source"))
        }
        ast::ObjectRef::SelfObject(_)
        | ast::ObjectRef::This(_)
        | ast::ObjectRef::It(_)
        | ast::ObjectRef::That(_)
        | ast::ObjectRef::Target(_) => pilot_object(cx, what),
        other => Err(reject(&format!("object:{}", variant(other)))),
    }
}

/// The objects damage is dealt by or to: one named as the effect is created,
/// or every one that matches as the damage would be dealt (CR 609.7b).
pub(super) fn objects(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    reject: Reject<'_>,
) -> Result<Scope, Failure> {
    let filter = match what {
        ast::ObjectRef::Each(each) => &each.filter,
        ast::ObjectRef::All(all) => &all.filter,
        ast::ObjectRef::Filter(one)
            if crate::operands::fixed_count(&one.count) == Some(1)
                && one.up_to.is_none()
                && one.group_constraints.is_none()
                && one.random.is_none() =>
        {
            &one.filter
        }
        one => return object(cx, one, reject).map(Scope::one),
    };
    let whose = filter.controlled_by.is_some()
        || filter.control == Some(ast::ObjectFilterControl::ThatPlayer);
    let filter = match whose {
        true => cx.permanents(filter, None)?,
        false => crate::rules::statics::source_filter(filter, false)?,
    };
    Ok(Scope::matching(filter))
}

/// CR 609.7a: a source chosen as the effect is created, or the sources it
/// names. The shield checks a chosen source's description again as it would
/// deal damage (CR 609.7b).
fn source(
    cx: &mut StepCx<'_>,
    by: &ast::DamagePreventionBy,
    reject: Reject<'_>,
) -> Result<Scope, Failure> {
    let choice = match by {
        ast::DamagePreventionBy::ObjectRef(what) => {
            return match &**what {
                ast::ObjectRef::Target(_) => Ok(Scope::one(kir::Ref::Target {
                    slot: printed_target(cx, what, TargetRequirement::AdmittedCreature)?,
                    member: None,
                })),
                what => objects(cx, what, reject),
            };
        }
        ast::DamagePreventionBy::DamageSourceChoice(choice) => choice,
    };
    if !matches!(*choice.who, ast::PlayerRef::You(_)) || cx.choice.is_some() {
        return Err(reject("by:chooser"));
    }
    let filter = crate::rules::statics::source_filter(&choice.filter, false)?;
    let var = cx.vars.bind().hold();
    let mut chosen = Scope::one(kir::Ref::BoundVar { id: var });
    if let Scope::Matching { filter: facts, .. } = &mut chosen {
        facts.0.extend(filter.0.iter().cloned());
    }
    cx.choice = Some((
        var,
        PlayerExpr::you(cx.context),
        kir::ChoiceDomain::Objects {
            set: SetExpr::DamageSources { filter },
            minimum: Amount::fixed(1),
            maximum: Amount::fixed(1),
            together: None,
        },
    ));
    Ok(chosen)
}

/// The players whose event the effect watches.
pub(super) fn watched_player(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    reject: Reject<'_>,
) -> Result<PlayerExpr, Failure> {
    Ok(match who {
        ast::PlayerRef::You(_) => PlayerExpr::you(cx.context),
        ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::AnOpponent(_) | ast::PlayerRef::EachOpponent(_) => {
            PlayerExpr::opponents(cx.context)
        }
        ast::PlayerRef::TargetPlayer(_)
        | ast::PlayerRef::TargetOpponent(_)
        | ast::PlayerRef::ThatPlayer(_) => pilot_player(cx, who)?,
        other => return Err(reject(&format!("to:{}", variant(other)))),
    })
}

/// CR 120.1: the players and permanents damage would be dealt to.
pub(super) fn recipients(
    cx: &mut StepCx<'_>,
    to: &[ast::AmountCounterCountOn],
    reject: Reject<'_>,
) -> Result<EventRecipients, Failure> {
    // CR 115.4: one announced player or permanent.
    if let [ast::AmountCounterCountOn::ObjectRef(what)] = to {
        let slot = match &**what {
            ast::ObjectRef::Target(target) => {
                let requirement = if target.filter.or_player == Some(true)
                    || target.filter.or_opponent == Some(true)
                {
                    TargetRequirement::DamageRecipient
                } else {
                    TargetRequirement::Permanent
                };
                Some(printed_target(cx, what, requirement)?)
            }
            what => any_target(cx, what)?,
        };
        if let Some(slot) = slot {
            return Ok(EventRecipients::target(
                slot,
                &cx.program.targets[slot as usize],
            ));
        }
    }
    let mut out = EventRecipients {
        players: None,
        permanents: None,
    };
    for item in to {
        match item {
            ast::AmountCounterCountOn::PlayerRef(who) if out.players.is_none() => {
                out.players = Some(watched_player(cx, who, reject)?);
            }
            ast::AmountCounterCountOn::ObjectRef(what) if out.permanents.is_none() => {
                out.permanents = Some(objects(cx, what, reject)?);
            }
            _ => return Err(reject("to:repeated")),
        }
    }
    Ok(out)
}
