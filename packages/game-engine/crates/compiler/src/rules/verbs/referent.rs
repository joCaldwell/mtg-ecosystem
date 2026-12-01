//! The referent of an object or player pronoun, as the block account
//! resolved it (CR 608.2c), lowered to a KIR reference.
//!
//! The account (`compose/block_account.rs`) alone decides what "it", "that
//! <noun>" and "that player" name: noun agreement, scope, salience and
//! ambiguity are its rules. This module only converts its answer, and keeps
//! the checks that belong to the verb acting on the referent: a permanent
//! action never acts on a spell or card (CR 110.1), nor on an object an
//! earlier instruction moved (CR 400.7). A node the account did not resolve,
//! or a referent KIR cannot name here, rejects at a located operand code.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use crate::references::{self, Resolved};
use crate::resolution::vocabulary::{PlayerRelation, RefEntry, ResolvedRef};
#[cfg(test)]
use crate::reference_trace::{self, Bound};

/// CR 608.2c: the object `object` names.
pub(super) fn resolve(cx: &StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    let resolved = convert(cx, object, false)?;
    #[cfg(test)]
    record(cx, object, &resolved);
    Ok(resolved)
}

/// The permanent `object` names when a step acts on it. A cast spell, or a
/// card or spell target, is not a permanent (CR 110.1). An object an earlier
/// instruction of the mode moved is a new object, which the pronoun does not
/// name (CR 400.7).
pub(super) fn permanent(cx: &StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    let resolved = convert(cx, object, true)?;
    if let Ref::Target { slot } = resolved
        && !cx
            .program
            .targets
            .get(slot as usize)
            .is_some_and(|target| battlefield(target.domain))
    {
        return Err(operand("object", "pronoun:nonpermanent_target"));
    }
    if kir::references_moved_object(
        cx.program
            .instructions
            .get(cx.floor.instructions..)
            .unwrap_or_default(),
        resolved,
    ) {
        return Err(operand(
            "object",
            match resolved {
                Ref::Target { .. } => "pronoun:moved_target",
                _ => "pronoun:moved_object",
            },
        ));
    }
    #[cfg(test)]
    record(cx, object, &resolved);
    Ok(resolved)
}

/// The source of damage a pronoun names (CR 113.7a, 608.2h). The source
/// and a trigger's event object are read from last known information once
/// gone; an announced target must still be the permanent it was. The host
/// of the source has no retained last-known information, so it is not a
/// damage source here.
pub(super) fn damage_source(cx: &StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    match convert(cx, object, false)? {
        Ref::Target { .. } => permanent(cx, object),
        Ref::AttachedTo => Err(operand("object", "attached:damage_source")),
        resolved => {
            #[cfg(test)]
            record(cx, object, &resolved);
            Ok(resolved)
        }
    }
}

/// The announced target a pronoun names, for an operand that reads only
/// targets ("its controller" after an announced removal).
pub(super) fn target(cx: &StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    match resolve(cx, object)? {
        target @ Ref::Target { .. } => Ok(target),
        _ => Err(operand("player", "controller:unbound_target")),
    }
}

/// CR 608.2c, 608.2h: the player "that player" names when the account
/// resolved it to an announced target player, or to the controller or
/// owner of an announced target object (read from last known information
/// once it left). Other players ("that player" an event names) are bound by
/// the trigger's pattern; `None` leaves them to it.
pub(super) fn player(
    cx: &StepCx<'_>,
    who: &ast::PlayerRef,
) -> Result<Option<PlayerExpr>, Failure> {
    let Some(resolved) = references::player(who) else {
        return Ok(None);
    };
    Ok(match &resolved.entry {
        RefEntry::Ref(entry) => match &*entry.r#ref {
            ResolvedRef::Target(target) => Some(PlayerExpr::target(slot(cx, target.slot)?)),
            _ => None,
        },
        RefEntry::Derived(derived) => {
            let ResolvedRef::Target(target) = &*derived.derived.of else {
                return Ok(None);
            };
            let object = Ref::Target {
                slot: slot(cx, target.slot)?,
            };
            match derived.derived.relation {
                PlayerRelation::Controller => Some(PlayerExpr::ControllerOf { object }),
                PlayerRelation::Owner => Some(PlayerExpr::OwnerOf { object }),
                _ => return Err(operand("player", "derived:relation")),
            }
        }
        RefEntry::Evaluated(_) => None,
    })
}

fn convert(cx: &StepCx<'_>, object: &ast::ObjectRef, acting: bool) -> Result<Ref, Failure> {
    let Some(resolved) = references::object(object) else {
        return Err(operand("object", "unresolved"));
    };
    let reference = referent(&resolved)?;
    Ok(match reference {
        ResolvedRef::Source(_) => Ref::Source,
        ResolvedRef::Target(target) => Ref::Target {
            slot: slot(cx, target.slot)?,
        },
        ResolvedRef::AttachedTo(_) => Ref::AttachedTo,
        ResolvedRef::EventObject(_) => {
            let role = cx
                .player_binding
                .event_object_role()
                .ok_or_else(|| operand("object", "event_object:unbound"))?;
            // CR 110.1: a permanent action never acts on a spell.
            if acting && role == kir::EventObjectRole::CastSpell {
                return Err(operand("object", "pronoun:nonpermanent_event"));
            }
            Ref::EventObject { role }
        }
        ResolvedRef::StepResult(_) => return Err(operand("object", "step_result")),
        ResolvedRef::Controller(_)
        | ResolvedRef::EventPlayer(_)
        | ResolvedRef::BoundVar(_)
        | ResolvedRef::LinkedResult(_)
        | ResolvedRef::AnnouncedX(_) => return Err(operand("object", "referent")),
    })
}

fn referent(resolved: &Resolved) -> Result<&ResolvedRef, Failure> {
    match &resolved.entry {
        RefEntry::Ref(entry) => Ok(&entry.r#ref),
        RefEntry::Derived(_) => Err(operand("object", "derived")),
        RefEntry::Evaluated(_) => Err(operand("object", "evaluated")),
    }
}

/// The program slot of the account's block-local target `slot`: the one
/// its selection was bound to (CR 601.2c).
fn slot(cx: &StepCx<'_>, slot: i64) -> Result<u32, Failure> {
    references::selection_of(slot)
        .and_then(|selection| cx.slots.get(&selection).copied())
        .filter(|slot| (*slot as usize) >= cx.floor.targets)
        .ok_or_else(|| operand("object", "target:unbound"))
}

/// CR 110.1: a target in this domain is a permanent.
fn battlefield(domain: TargetDomain) -> bool {
    matches!(
        domain,
        TargetDomain::BattlefieldPermanent
            | TargetDomain::ControlledBattlefieldPermanent
            | TargetDomain::BattlefieldCreature
            | TargetDomain::ControlledBattlefieldCreature
            | TargetDomain::BlockingBattlefieldCreature
            | TargetDomain::CreatureOrPlaneswalker
    )
}

/// Record a bound pronoun for a tracing witness (test builds only).
#[cfg(test)]
pub(super) fn record(cx: &StepCx<'_>, object: &ast::ObjectRef, resolved: &Ref) {
    reference_trace::record(|| Bound {
        block: cx.source_block,
        word: if matches!(object, ast::ObjectRef::It(_)) {
            "it"
        } else {
            "that"
        },
        resolved: match *resolved {
            Ref::Target { slot } => reference_trace::Resolved::Target {
                selection: cx
                    .program
                    .targets
                    .get(slot as usize)
                    .map(|target| target.selection_id.clone())
                    .unwrap_or_default(),
            },
            Ref::EventObject { role } => reference_trace::Resolved::EventObject {
                role: format!("{role:?}"),
                is_source: cx.event_is_source,
            },
            Ref::Source => reference_trace::Resolved::Source,
            other => reference_trace::Resolved::Other {
                reference: format!("{other:?}"),
            },
        },
    });
}
