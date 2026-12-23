//! CR 603.2, 603.4: gated trigger conditions ("while ...") and intervening "if" clauses.

use mtg_contracts::kir;

use super::pattern;
use crate::ast;
use crate::compose::{
    Card, Context, EventPattern, Failure, PlayerExpr, VarIds, condition, unsupported,
};

pub(super) fn gate_reject(detail: &str) -> Failure {
    unsupported("compose.block", format!("trigger:event_gated:{detail}"))
}

/// CR 603.2: "[event] while [condition]" is one trigger event: the
/// ability triggers only if the condition holds as the event occurs, and the
/// condition is never checked again (unlike an intervening "if", CR 603.4).
/// It lowers to the event's pattern ([`pattern`]) and its `match_if`,
/// through the intervening "if" lowering ([`intervening`]) and admitted by
/// [`kir::check_trigger_gate`]: one reader, at the event. Each class it
/// doesn't admit rejects by name:
///
/// - `modifier`: a qualifier on the gated event;
/// - `subject_status:saddled` (CR 702.171b);
/// - `nested`: a gate inside another gate;
/// - `look_back`: a death, sacrifice or other leaves-the-battlefield event,
///   alone or in a "one or more" group, whose gate would be read before the
///   event (CR 603.10a);
/// - `cast`: the cast of a spell other than this one (CR 601.2i);
/// - `designation`, `source_state` and `predicate`: a player designation
///   such as the monarch (CR 726), the source's own status, counters or
///   zone, or any other condition the reader can't read at this event.
pub(super) fn gated(
    card: &Card<'_>,
    gated: &ast::TriggerEventGated,
) -> Result<(EventPattern, kir::Cond), Failure> {
    if gated.caused_by.is_some()
        || gated.controller.is_some()
        || gated.group_size.is_some()
        || gated.grouping.is_some()
        || gated.in_phase.is_some()
        || gated.not_occurrence.is_some()
        || gated.during.is_some()
        || gated.occurrence.is_some()
    {
        return Err(gate_reject("modifier"));
    }
    let clause = match &*gated.gate {
        ast::TriggerEventGate::Condition(gate) => &*gate.condition,
        ast::TriggerEventGate::SubjectStatus(_) => {
            return Err(gate_reject("subject_status:saddled"));
        }
    };
    let (pattern, inner) = pattern(card, &gated.event)?;
    if inner.is_some() {
        return Err(gate_reject("nested"));
    }
    if pattern.looks_back() {
        return Err(gate_reject("look_back"));
    }
    if pattern.observes_cast() && !pattern.casts_source() {
        return Err(gate_reject("cast"));
    }
    let source = |what: &ast::ObjectRef| {
        matches!(
            what,
            ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_) | ast::ObjectRef::It(_)
        )
    };
    let class = match clause {
        ast::Condition::Designation(_) => "designation",
        ast::Condition::IsFilter(state) if source(&state.what) => "source_state",
        ast::Condition::Status(state) if source(&state.what) => "source_state",
        _ => "predicate",
    };
    let cond = intervening(clause, &pattern, None).map_err(|_| gate_reject(class))?;
    kir::check_trigger_gate(&pattern, &cond).map_err(|_| gate_reject(class))?;
    Ok((pattern, cond))
}

/// CR 603.4: the intervening "if" clause of a trigger whose event is
/// `pattern` ([`condition::lower`]), admitted against that event. CR 109.5:
/// "you" is the frozen ability controller; "that player" is the event's
/// player. A graveyard count reads only cards in that player's own
/// graveyard (CR 404).
pub(in super::super) fn intervening(
    clause: &ast::Condition,
    pattern: &EventPattern,
    leaf: Option<&condition::LeafAt<'_>>,
) -> Result<kir::Cond, Failure> {
    let reject = |what: &str| {
        // CR 707.10: a copy keeps its additional costs but has no cast row.
        let what = if what == "kicked" && *pattern == EventPattern::self_enters() {
            "kicked:own_entry"
        } else {
            what
        };
        unsupported("abilities.condition", format!("intervening_if:{what}"))
    };
    let you = PlayerExpr::you(Context::Triggered);
    let set = |filter: &ast::ObjectFilter, controller: Option<PlayerExpr>| {
        condition::public_set(filter, &you, controller, || reject("counted_set"))
    };
    let event_role = condition::event_role;
    let roles = crate::operands::EventRoles::of(pattern);
    let source = |what: &ast::ObjectRef| condition::names_own_source(what, roles);
    // CR 603.4, 603.10a, 608.2h: present tense can read the battlefield
    // source, including an event pronoun proved to name that source in every
    // alternative, or the permanent the event binds. Past tense can read the
    // accounted object's departure facts.
    let object = |_: &str, what: &ast::ObjectRef, read: condition::Read| {
        if read == condition::Read::Was {
            return event_role(what)
                .map(|role| kir::Ref::EventObject { role })
                .ok_or_else(|| reject("is_filter:event_object"));
        }
        if !source(what) {
            return event_role(what)
                .filter(|&role| pattern.supplies_battlefield_object(role))
                .map(|role| kir::Ref::EventObject { role })
                .ok_or_else(|| reject("is_filter"));
        }
        if pattern.functioning_zone() != Some(mtg_contracts::FunctioningZone::Battlefield) {
            return Err(reject("source_zone"));
        }
        Ok(kir::Ref::Source)
    };
    let trigger_leaf = |path: &str, clause: &ast::Condition| {
        if let Some(leaf) = leaf
            && let Some(cond) = leaf(path, clause)?
        {
            return Ok(Some(cond));
        }
        // CR 122.1–2, 603.4: a standalone counter comparison measures the
        // object this condition binds, including its past appearance.
        if let ast::Condition::IsFilter(is) = clause
            && let Some(constraint) = condition::counter_comparison(is)
        {
            let object = object(&format!("{path}/what"), &is.what, condition::Read::of(is))?;
            let (counter, cmp, value) =
                crate::operands::lower_counter_comparison(constraint, "intervening_if")
                    .map_err(|_| reject("counter_comparison"))?;
            return Ok(Some(kir::Cond::Compare {
                left: kir::Amount::CountersOn { object, counter },
                cmp,
                right: kir::Amount::fixed(value),
            }));
        }
        // CR 108.2, 111.1: the card-filter lowerer assumes a card. A
        // departing permanent can also be a token, so it cannot use that
        // lowerer to test whether it was a card.
        if let ast::Condition::IsFilter(is) = clause
            && is.time.is_some()
            && is.filter.cls == Some(ast::ObjectFilterCls::Card)
        {
            return Err(reject("is_filter:departure_card"));
        }
        // CR 603.4, 603.10a, 608.2h: negate the characteristic of
        // the bound object, never the existence of the object itself.
        if let ast::Condition::Not(negated) = clause
            && let ast::Condition::IsFilter(is) = negated.of.as_ref()
            && is.filter.cls != Some(ast::ObjectFilterCls::Card)
            && (is.time.is_some() && is.filter.with_ability.is_some()
                || is.time.is_none() && source(&is.what))
        {
            let filter = crate::operands::lower_object_filter(&is.filter, you.clone())?;
            let atom = match (is.time.is_some(), filter.0.as_slice()) {
                (false, [kir::Atom::Type { kind }]) => kir::Atom::NotType { kind: *kind },
                (true, [kir::Atom::Keyword { keyword }]) => {
                    kir::Atom::NotKeyword { keyword: *keyword }
                }
                _ => return Ok(None),
            };
            return Ok(Some(kir::Cond::Satisfies {
                object: object(
                    &format!("{path}/of/what"),
                    &is.what,
                    condition::Read::of(is),
                )?,
                filter: kir::Pred(vec![atom]),
            }));
        }
        Ok(None)
    };
    let site = condition::Site {
        you: you.clone(),
        resolved: None,
        event_pattern: Some(pattern),
        set: &set,
        amount: &|_, _| Err(reject("amount")),
        reject: &reject,
        object: Some(&object),
        at: condition::ReadAt::Source,
        leaf: Some(&trigger_leaf),
        vars: &VarIds::default(),
    };
    condition::lower_checked(
        &site,
        "/condition",
        clause,
        kir::CondSite::Trigger { pattern },
    )
}
