//! Static conditions and their public counts (CR 604.1, 611.3a).
use super::*;

/// CR 604.1, 611.3a: a static ability's condition
/// ([`crate::compose::condition::lower`]); the static site admits it.
pub(super) fn condition(value: &ast::Condition) -> Result<Cond, Failure> {
    lowered(value, "conditional", None)
}

/// CR 508.5, 509.1b: the defending players for whom a condition of theirs
/// holds, or doesn't.
pub(super) fn defenders(value: &ast::Condition, holds: bool) -> Result<PlayerExpr, Failure> {
    let vars = crate::compose::vars::VarIds::default();
    let member = vars.bind();
    let defending = PlayerExpr::Is {
        who: kir::Ref::BoundVar { id: member.id() },
    };
    let condition = asked(value, "conditional", None, &vars, Some(defending))?;
    // An ordinary guard requires no new player binding.
    if super::condition(value).is_ok() {
        return Err(gap("conditional:missing-defender"));
    }
    Ok(PlayerExpr::Where {
        players: Box::new(PlayerExpr::EachPlayer),
        var: member.id(),
        condition: Box::new(if holds {
            condition
        } else {
            Cond::Not {
                condition: Box::new(condition),
            }
        }),
    })
}

/// CR 603.8: a state trigger's condition, read as a battlefield static
/// rule's is ([`condition`]).
pub(crate) fn state_trigger_condition(value: &ast::Condition) -> Result<Cond, Failure> {
    lowered(value, "state_trigger", Some(kir::Asker::PERMANENT))
}

/// A condition of the source as it stands, refused under `kind`.
pub(super) fn lowered(
    value: &ast::Condition,
    kind: &str,
    asker: Option<kir::Asker<'_>>,
) -> Result<Cond, Failure> {
    asked(value, kind, asker, &Default::default(), None)
}

fn asked(
    value: &ast::Condition,
    kind: &str,
    asker: Option<kir::Asker<'_>>,
    vars: &crate::compose::vars::VarIds,
    defending: Option<PlayerExpr>,
) -> Result<Cond, Failure> {
    let site = crate::compose::condition::Site {
        you: PlayerExpr::static_controller(),
        resolved: None,
        event_pattern: None,
        set: &|of, controller| crate::operands::held(of, controller, Printed::rule()),
        amount: Some(&|_, value| Ok(number(value).ok())),
        reject: &|what| gap(&format!("{kind}:{what}")),
        object: Some(&|_, what, read| standing(what, read)),
        asker,
        leaf: None,
        vars,
        defending,
    };
    crate::compose::condition::lower(&site, "", value)
}

/// CR 201.5, 301.5, 303.4: what a mention names while the source stands:
/// the source, or what it is attached to. A quoted static's "this" would
/// name the holder, which no reader binds.
fn standing(
    what: &ast::ObjectRef,
    read: crate::compose::condition::Read,
) -> Result<kir::Ref, Failure> {
    use crate::compose::condition::Read;
    if crate::references::in_quoted() || read == Read::Was {
        return Err(gap("conditional:object"));
    }
    if names_source_subject(what) {
        Ok(kir::Ref::Source)
    } else if crate::references::names_attached_host(what) {
        Ok(kir::Ref::AttachedTo)
    } else {
        Err(gap("conditional:object"))
    }
}

/// "This creature", "this enchantment" or a node the account resolved to
/// the source.
pub(super) fn names_source_subject(what: &ast::ObjectRef) -> bool {
    matches!(
        what,
        ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_)
    ) || crate::references::names_source(what)
}

/// CR 113.6b, 604.2: only a required conjunct can establish the zone
/// where this static functions. Keep every other test for normal lowering.
pub(super) fn take_graveyard_guard<'a>(
    clause: &'a ast::Condition,
    remaining: &mut Vec<&'a ast::Condition>,
) -> bool {
    match clause {
        ast::Condition::Conditions(group)
            if group.condition == ast::ConditionConditionsCondition::AllOf
                && !group.conditions.is_empty() =>
        {
            let mut found = false;
            for part in &group.conditions {
                found |= take_graveyard_guard(part, remaining);
            }
            found
        }
        ast::Condition::IsFilter(is)
            if is.time.is_none()
                && matches!(&*is.what, ast::ObjectRef::This(this) if this.noun == "card")
                && crate::operands::present_fields(&is.filter) == ["zone"]
                && is.filter.zone.as_deref().is_some_and(|z| {
                    matches!(graveyard_zone(z), Ok(ZoneExpr::Graveyard { .. }))
                }) =>
        {
            true
        }
        _ => {
            remaining.push(clause);
            false
        }
    }
}
