//! Zone-move replacement statics (CR 400.6, 614.1a).
use super::*;

pub(super) fn move_replacement(
    replacement: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventMoveZone,
) -> Result<StaticAbility, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef};
    use ast::ObjectFilterZoneChangeHistoryFrom as From;
    let reject = |reason| unsupported("static.replacement", format!("replacement:move:{reason}"));
    let ast::ReplacementEventMoveZone {
        what,
        from,
        to,
        not_controlled_by_before: None,
        resolving: None,
    } = event
    else {
        return Err(reject("event_qualifier"));
    };
    if !matches!(to.as_deref(), Some(ast::ZoneRef {
        zone: ast::Zone::Graveyard,
        position: None,
        depth: None,
        owner: Some(owner),
    }) if **owner == ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Any)
        || replacement.condition.is_some()
        || replacement.optional.is_some()
        || replacement.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
    {
        return Err(reject("event_qualifier"));
    }
    let ast::ReplacementInstructionReplace::Effects(result) = replacement.replace.as_ref() else {
        return Err(reject("result"));
    };
    let [
        ast::Sentence {
            steps,
            condition: None,
            condition_kind: None,
            condition_position: None,
            otherwise: None,
            bindings: None,
            after_conditional: None,
        },
    ] = result.effects.as_slice()
    else {
        return Err(reject("result"));
    };
    let [ast::Effect::Exile(exile)] = steps.as_slice() else {
        return Err(reject("result"));
    };
    let ast::EffectExile {
        what: affected,
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        from: None,
        who: None,
        face_down: None,
        counters: None,
        pile: None,
    } = exile.as_ref()
    else {
        return Err(reject("result"));
    };
    let Some(crate::references::Resolved {
        entry: RefEntry::Ref(row),
    }) = crate::references::object(affected)
    else {
        return Err(reject("affected"));
    };
    let (zone, affects, origin) = match (row.r#ref.as_ref(), what.as_ref()) {
        (ResolvedRef::Source(_), _)
            if crate::references::names_source(what)
                && from.as_deref() == Some(&From::Anywhere) =>
        {
            // CR 113.6, 702.146b: the affected face's own rule applies
            // whenever it would move to a graveyard.
            (FunctioningZone::Any, Scope::Source, None)
        }
        (ResolvedRef::BoundVar(bound), ast::ObjectRef::Filter(selection))
            if crate::references::path(what).as_deref() == Some(bound.id.as_str())
                && one(&selection.count)
                && selection.up_to.is_none()
                && selection.group_constraints.is_none()
                && selection.random.is_none() =>
        {
            let battlefield = match from.as_deref() {
                Some(From::Anywhere) => false,
                Some(From::ZoneRef(zone))
                    if zone.zone == ast::Zone::Battlefield
                        && zone.position.is_none()
                        && zone.depth.is_none()
                        && zone.owner.is_none() =>
                {
                    true
                }
                None if selection.filter.cls == Some(ast::ObjectFilterCls::Permanent) => true,
                _ => return Err(reject("origin")),
            };
            let filter =
                move_subject(&selection.filter, battlefield).ok_or_else(|| reject("subject"))?;
            (
                FunctioningZone::Battlefield,
                Scope::matching(filter),
                battlefield.then_some(ZoneExpr::Battlefield),
            )
        }
        _ => return Err(reject("affected")),
    };
    Ok(rule(
        zone,
        StaticRule::Replacement {
            replacement: kir::Replacement::each(
                kir::ReplacedEvent::Move {
                    object: affects,
                    from: origin,
                    to: ZoneExpr::Graveyards,
                    cause: None,
                },
                kir::EventChange::Destination {
                    to: kir::Destination::Exile { counters: vec![] },
                },
            ),
        },
        None,
    ))
}

/// The domain is physical cards and tokens. An explicit battlefield origin
/// further restricts it to permanents (CR 108.2, 110.1, 111.1, 707.10).
pub(crate) fn move_subject(filter: &ast::ObjectFilter, battlefield: bool) -> Option<Pred> {
    use ast::ObjectFilterCls as Class;
    if present_fields(filter)
        .into_iter()
        .any(|field| !matches!(field, "cls" | "types" | "all_of" | "any_of"))
    {
        return None;
    }
    let mut atoms = match filter.cls {
        Some(Class::Card) => vec![Atom::NotToken],
        Some(Class::Token) => vec![Atom::Token],
        Some(Class::Permanent) if battlefield => vec![],
        None => vec![],
        _ => return None,
    };
    if let Some(types) = &filter.types {
        if types.is_empty() {
            return None;
        }
        for kind in types {
            atoms.push(Atom::Type {
                kind: card_kind(kind, "replacement subject").ok()?,
            });
        }
    }
    if let Some(children) = &filter.all_of {
        if children.is_empty() {
            return None;
        }
        for child in children {
            atoms.extend(move_subject(child, battlefield)?.0);
        }
    }
    if let Some(children) = &filter.any_of {
        if children.is_empty() {
            return None;
        }
        let alternatives = children
            .iter()
            .map(|child| move_subject(child, battlefield))
            .collect::<Option<_>>()?;
        atoms.push(Atom::AnyOf { alternatives });
    }
    Some(Pred(atoms))
}
