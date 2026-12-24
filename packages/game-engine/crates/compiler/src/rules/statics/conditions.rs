//! Static conditions and their public counts (CR 604.1, 611.3a).
use super::*;

/// CR 604.1, 611.3a: a static ability's condition
/// ([`crate::compose::condition::lower`]); the static site admits it.
pub(super) fn condition(value: &ast::Condition) -> Result<Cond, Failure> {
    let site = crate::compose::condition::Site {
        you: PlayerExpr::static_controller(),
        resolved: None,
        event_pattern: None,
        set: &counted_set,
        amount: &|_, value| number(value),
        reject: &|what| gap(&format!("conditional:{what}")),
        object: None,
        at: crate::compose::condition::ReadAt::Source,
        leaf: Some(&static_leaf),
        vars: &crate::compose::vars::VarIds::default(),
    };
    crate::compose::condition::lower(&site, "", value)
}

/// CR 603.8: a state trigger's condition, read as a battlefield static
/// rule's is ([`condition`]) and admitted at that rule site.
pub(crate) fn state_trigger_condition(value: &ast::Condition) -> Result<Cond, Failure> {
    let cond = condition(value)?;
    kir::check_cond(kir::CondSite::Rule { source: true }, &cond)
        .map_err(|error| gap(&format!("state_trigger:{error}")))?;
    Ok(cond)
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

pub(super) fn static_leaf(path: &str, clause: &ast::Condition) -> Result<Option<Cond>, Failure> {
    match attached_to_source(path, clause)? {
        Some(cond) => Ok(Some(cond)),
        None => match host_status(clause) {
            Some(cond) => Ok(Some(cond)),
            None => source_filter(clause),
        },
    }
}

/// CR 301.5, 303.4, 611.3a: "as long as enchanted creature is untapped".
fn host_status(clause: &ast::Condition) -> Option<Cond> {
    let ast::Condition::Status(status) = clause else {
        return None;
    };
    let ast::ConditionStatus {
        what,
        status,
        time: None,
    } = status.as_ref()
    else {
        return None;
    };
    if crate::references::in_quoted() || !crate::references::names_attached_host(what) {
        return None;
    }
    Some(Cond::Satisfies {
        object: kir::Ref::AttachedTo,
        filter: Pred(vec![crate::compose::condition::status_atom(status)?]),
    })
}

/// CR 122.1, 301.5a, 611.3a: read the source's current counters
/// or attachment host whenever the static effect applies.
fn source_filter(clause: &ast::Condition) -> Result<Option<Cond>, Failure> {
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

/// CR 301.5a, 303.4b, 604.1: "as long as this creature is equipped" (or
/// "enchanted"): some Equipment (or Aura) is attached to the source now.
/// The creature requirement of "equipped" is CR 301.5c and 704.5n's, which
/// unattach an Equipment from anything else; the read is the attachment.
fn attached_to_source(_: &str, clause: &ast::Condition) -> Result<Option<Cond>, Failure> {
    let ast::Condition::Status(status) = clause else {
        return Ok(None);
    };
    let ast::ConditionStatus { what, status, time } = status.as_ref();
    let Some(kind) = crate::compose::attachment_status(status) else {
        return Ok(None);
    };
    // A quoted static's "this" would name the holder, a host no reader binds.
    if time.is_some() || crate::references::in_quoted() || !crate::references::names_source(what) {
        return Err(gap("conditional:status"));
    }
    Ok(Some(Cond::Exists {
        set: kir::SetExpr::battlefield(Pred(vec![
            kir::Atom::Subtype {
                subtype: crate::compose::attachment_subtype(kind).into(),
            },
            kir::Atom::AttachedTo {
                host: kir::Ref::Source,
            },
        ])),
    }))
}
