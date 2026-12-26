//! CR 615.1, 615.7, 614.9, 611.2a: prevention and redirection effects
//! created by a resolving spell or ability, lasting this turn.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::rules::statics::Replacing;
use kir::{DamageKindFilter, ReplacementUses, Scope};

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
    let until = until(cx, duration)?;
    let replacement = crate::rules::statics::prevention_rule(p, cx)?;
    Ok(cx.act(Verb::InstallReplacement { replacement, until }))
}

/// CR 614.9: "all damage that would be dealt to those this turn is dealt to
/// this instead", or the next such damage of one source.
pub(super) fn redirect(
    cx: &mut StepCx<'_>,
    r: &ast::DamageRedirection,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    let until = until(cx, duration)?;
    let replacement = crate::rules::statics::redirect_rule(r, cx)?;
    Ok(cx.act(Verb::InstallReplacement { replacement, until }))
}

/// CR 115.4: the slot of an unqualified "any target".
pub(super) fn any_target(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<u32>, Failure> {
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
pub(super) fn object(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<kir::Ref, Failure> {
    if let Some(host) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(host);
    }
    match what {
        ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
            if !crate::references::names_source(what) =>
        {
            Err(operand("object", "source"))
        }
        ast::ObjectRef::SelfObject(_)
        | ast::ObjectRef::This(_)
        | ast::ObjectRef::It(_)
        | ast::ObjectRef::That(_)
        | ast::ObjectRef::Target(_) => pilot_object(cx, what),
        other => Err(operand("object", variant(other))),
    }
}

/// CR 609.7a: a source chosen as the effect is created, or the sources it
/// names. The shield checks a chosen source's description again as it would
/// deal damage (CR 609.7b).
pub(super) fn source(cx: &mut StepCx<'_>, by: &ast::DamagePreventionBy) -> Result<Scope, Failure> {
    let choice = match by {
        ast::DamagePreventionBy::ObjectRef(what) => {
            return match &**what {
                ast::ObjectRef::Target(_) => Ok(Scope::one(kir::Ref::Target {
                    slot: printed_target(cx, what, TargetRequirement::AdmittedCreature)?,
                    member: None,
                })),
                what => cx.source(what),
            };
        }
        ast::DamagePreventionBy::DamageSourceChoice(choice) => choice,
    };
    if !matches!(*choice.who, ast::PlayerRef::You(_)) || cx.choice.is_some() {
        return Err(step("prevent-damage", "by:chooser"));
    }
    let mut at = Printed::rule().lasting_if(false);
    let Scope::Matching {
        filter,
        zone: kir::ZoneExpr::Battlefield,
        ..
    } = crate::operands::sources(&choice.filter, &mut at)?
    else {
        return Err(step("prevent-damage", "by:spell"));
    };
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
