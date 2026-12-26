//! CR 603.2, 603.4: gated trigger conditions ("while ...") and intervening "if" clauses.

use mtg_contracts::kir;

use crate::ast;
use crate::compose::{Context, EventPattern, Failure, PlayerExpr, VarIds, condition, unsupported};

/// CR 603.2: "[event] while [condition]": the ability triggers only if the
/// condition holds as the event occurs, and never checks it again (unlike an
/// intervening "if", CR 603.4). It is read as that "if" is ([`intervening`]).
/// What the reader can't read at this event rejects by its sort.
pub(super) fn circumstance(
    one: &kir::Happening,
    clause: &ast::Condition,
) -> Result<kir::Cond, Failure> {
    let source = |what: &ast::ObjectRef| {
        matches!(
            what,
            ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_) | ast::ObjectRef::It(_)
        )
    };
    // CR 702.171b: "while saddled" says it of what the event names.
    if let ast::Condition::Status(state) = clause
        && state.status == "saddled"
        && source(&state.what)
        && one.is_own(kir::EventAct::Attacks)
    {
        return Ok(kir::Cond::Satisfies {
            object: kir::Ref::Source,
            filter: kir::Pred(vec![kir::Atom::Marked {
                name: kir::MarkName::Saddled,
                is: None,
            }]),
        });
    }
    let sort = match clause {
        ast::Condition::Designation(_) => "designation",
        ast::Condition::IsFilter(state) if source(&state.what) => "source_state",
        ast::Condition::Status(state) if source(&state.what) => "source_state",
        _ => "predicate",
    };
    let reject = || unsupported("compose.block", format!("trigger:when:{sort}"));
    let when = intervening(clause, &one.clone().into(), None).map_err(|_| reject())?;
    let asked = kir::EventPattern::Happens(one.clone().when(when.clone()));
    // CR 603.10a: an event that looks back would read it too early.
    if asked.looks_back() && !matches!(when, kir::Cond::CurrentPhase { .. }) {
        return Err(reject());
    }
    Ok(when)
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
    let vars = VarIds::default();
    let set = |filter: &ast::ObjectFilter, controller: Option<PlayerExpr>| {
        condition::public_set(filter, &you, controller, &vars)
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
        if crate::references::names_attached_host(what) {
            return Ok(kir::Ref::AttachedTo);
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
        // CR 108.2, 111.1: the card-filter lowerer assumes a card. A
        // departing permanent can also be a token, so it cannot use that
        // lowerer to test whether it was a card.
        if let ast::Condition::IsFilter(is) = clause
            && is.time.is_some()
            && is.filter.cls == Some(ast::ObjectFilterCls::Card)
        {
            return Err(reject("is_filter:departure_card"));
        }
        Ok(None)
    };
    let site = condition::Site {
        you: you.clone(),
        resolved: None,
        event_pattern: Some(pattern),
        set: &set,
        amount: None,
        reject: &reject,
        object: Some(&object),
        asker: Some(kir::Asker::trigger(pattern)),
        leaf: Some(&trigger_leaf),
        vars: &vars,
        defending: None,
    };
    condition::lower(&site, "/condition", clause)
}
