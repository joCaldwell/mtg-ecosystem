//! Static conditions and their public counts (CR 604.1, 611.3a).
use super::*;

/// CR 604.1, 611.3a: a static ability's condition
/// ([`crate::compose::condition::lower`]); the static site admits it.
pub(super) fn condition(value: &ast::Condition) -> Result<Cond, Failure> {
    lowered(value, "conditional", None)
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
    let site = crate::compose::condition::Site {
        you: PlayerExpr::static_controller(),
        resolved: None,
        event_pattern: None,
        set: &counted_set,
        amount: &|_, value| number(value),
        reject: &|what| gap(&format!("{kind}:{what}")),
        object: Some(&|_, what, read| standing(what, read)),
        asker,
        leaf: Some(&source_filter),
        vars: &crate::compose::vars::VarIds::default(),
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

/// CR 122.1, 301.5a, 611.3a: read the source's current counters
/// or attachment host whenever the static effect applies.
fn source_filter(_: &str, clause: &ast::Condition) -> Result<Option<Cond>, Failure> {
    // A quoted static's "this" would name the holder, a host no reader binds.
    if let ast::Condition::Status(status) = clause
        && crate::references::in_quoted()
        && crate::compose::attachment_status(&status.status).is_some()
    {
        return Err(gap("conditional:status"));
    }
    let ast::Condition::IsFilter(is) = clause else {
        return Ok(None);
    };
    if !names_source_subject(&is.what) {
        return Ok(None);
    }
    // A quoted static's "this" would name the holder, a host no reader binds.
    if crate::references::in_quoted() {
        return Err(gap("conditional:is_filter:source"));
    }
    if is.time.is_some() {
        return Err(gap("conditional:is_filter:time"));
    }
    // CR 301.5a: the source has a host matching the printed quality.
    if present_fields(&is.filter) == ["attached_to"]
        && let Some(ast::DamageHistoryPredicateSourceTo::ObjectRef(node)) =
            is.filter.attached_to.as_deref()
        && let Some(host) = crate::operands::one_filter(node)
    {
        let mut pred = static_filter(host)?;
        pred.0.push(Atom::Is {
            object: kir::Ref::AttachedTo,
        });
        return Ok(Some(Cond::Exists {
            set: SetExpr::battlefield(pred),
        }));
    }
    let Some(constraint) = crate::compose::condition::counter_comparison(is) else {
        let fields = crate::operands::present_fields(&is.filter).join("+");
        return Err(gap(&format!("conditional:is_filter:source:{fields}")));
    };
    let (counter, cmp, value) = crate::operands::lower_counter_comparison(constraint, "condition")?;
    // CR 122.1: "a counter on it" sums every kind, which no reader admits.
    let Some(kind) = counter else {
        return Err(gap("conditional:is_filter:source:all_kinds"));
    };
    if !kind.admitted() || kind == kir::CounterKind::Loyalty {
        return Err(gap("conditional:is_filter:source:counter_kind"));
    }
    Ok(Some(Cond::Compare {
        left: kir::Amount::CountersOn {
            object: kir::Ref::Source,
            counter: Some(kind),
        },
        cmp,
        right: kir::Amount::fixed(value),
    }))
}
