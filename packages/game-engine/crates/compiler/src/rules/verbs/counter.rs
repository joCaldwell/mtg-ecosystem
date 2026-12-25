//! CR 115.1, 202.3, 601.2c, 701.6: counter one announced stack object.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    counter: &ast::EffectCounter,
) -> Result<Instruction, Failure> {
    let what = stack_reference(cx, &counter.what)?;
    let (to, only) = match counter.countered.as_deref() {
        Some(instead) => countered(cx, instead)?,
        None => (None, None),
    };
    Ok(cx.act(Verb::Counter { what, to, only }))
}

/// CR 614.6, 701.6a: "if that spell is countered this way, exile it instead of
/// putting it into its owner's graveyard".
fn countered(
    cx: &mut StepCx<'_>,
    instead: &ast::CounteredSpellDestination,
) -> Result<(Option<Destination>, Option<kir::Pred>), Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition as Position;
    use kir::LibraryPlace as Place;
    let ast::CounteredSpellDestination {
        to,
        only,
        controller: None,
        counters: None,
    } = instead
    else {
        return Err(step("counter", "countered:entry"));
    };
    let its = ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ItsOwner;
    let to = match () {
        () if library::zone_is(to, ast::Zone::Exile, None, None) => Destination::exile(),
        () if library::zone_is(to, ast::Zone::Hand, Some(&its), None) => Destination::OwnerHand,
        () if library::zone_is(to, ast::Zone::Library, Some(&its), Some(Position::Top)) => {
            Destination::library(Place::Top)
        }
        () if library::zone_is(to, ast::Zone::Library, Some(&its), Some(Position::Bottom)) => {
            Destination::library(Place::Bottom)
        }
        () => return Err(step("counter", "countered:to")),
    };
    let only = match only {
        None => None,
        Some(only) => {
            let reads = super::targets::target_reads(cx, only, None);
            match crate::operands::stack_kinds(only, &reads)?.as_slice() {
                [
                    kir::TargetKind {
                        place:
                            kir::Place::Stack {
                                holds: kir::StackPlace::SPELLS,
                            },
                        is,
                    },
                ] => Some(is.clone()),
                _ => return Err(step("counter", "countered:only")),
            }
        }
    };
    Ok((Some(to), only))
}

/// CR 201.5, 112.1, 115.1: a spell's self reference names its own
/// invocation; a cast-event antecedent names the spell in the event.
pub(super) fn stack_reference(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Ref, Failure> {
    if matches!(what, ast::ObjectRef::Target(_)) {
        return Ok(Ref::Target {
            slot: bind_stack_target(cx, what)?,
            member: None,
        });
    }
    if matches!(what, ast::ObjectRef::This(this) if this.noun == "spell")
        && cx.context == Context::Spell
    {
        return Ok(Ref::Source);
    }
    match referent::resolve(cx, what)? {
        Ref::EventObject {
            role: kir::EventObjectRole::CastSpell,
        }
        | Ref::EventStackObject => Ok(Ref::EventStackObject),
        reference @ Ref::Target { slot, .. }
            if cx
                .program
                .targets
                .get(slot as usize)
                .is_some_and(|target| target.stack().is_some()) =>
        {
            Ok(reference)
        }
        _ => Err(operand("stack-object", "unproved_reference")),
    }
}

pub(super) fn bind_stack_target(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<u32, Failure> {
    let occurrence = || step("counter", "target occurrence");
    let ast::ObjectRef::Target(target) = what else {
        return Err(occurrence());
    };
    let ast::ObjectRefTarget {
        filter,
        count,
        up_to: None,
        group_constraints: None,
        random: None,
        chosen_by: None,
        selection_id: Some(selection_id),
    } = &**target
    else {
        return Err(occurrence());
    };
    if fixed_count(count) != Some(1) {
        return Err(occurrence());
    }
    let things =
        crate::operands::stack_kinds(filter, &super::targets::target_reads(cx, filter, None))?;
    bind_target(cx.program, cx.slots, selection_id, things)
}
