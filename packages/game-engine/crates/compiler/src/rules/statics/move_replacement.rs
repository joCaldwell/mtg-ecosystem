//! Zone-move replacement statics (CR 400.6, 614.1a).
use super::*;

/// CR 601.2a, 614.12: "if [an object] would enter and it wasn't cast", with
/// nothing more said of the entry.
pub(crate) fn uncast_entry(
    replacement: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventMoveZone,
) -> bool {
    use ast::Condition as C;
    let uncast = matches!(replacement.condition.as_deref(), Some(C::Not(not))
        if matches!(&*not.of, C::WasCast(cast)
            if matches!(&**cast, ast::ConditionWasCast {
                what,
                by: None,
                from: None,
                not_from: None,
                when: None,
            } if matches!(&**what, ast::ObjectRef::ReplacementEventObject(_)))));
    uncast
        && event.from.is_none()
        && event.not_controlled_by_before.is_none()
        && event.resolving.is_none()
        && matches!(
            event.to.as_deref(),
            Some(ast::ZoneRef {
                zone: ast::Zone::Battlefield,
                position: None,
                depth: None,
                owner: None,
            })
        )
}

pub(super) fn move_replacement(
    replacement: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventMoveZone,
    site: &StaticSite<'_>,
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
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let uncast = uncast_entry(replacement, event);
    let to = Some(match to.as_deref() {
        _ if uncast => ZoneExpr::Battlefield,
        Some(ast::ZoneRef {
            zone: ast::Zone::Graveyard,
            position: None,
            depth: None,
            owner,
        }) => match owner.as_deref() {
            None | Some(Owner::Any) => ZoneExpr::Graveyards,
            // CR 404.2: a card goes only to its owner's graveyard.
            Some(Owner::AnOpponent) => ZoneExpr::Graveyard {
                of: PlayerExpr::opponents_of(PlayerExpr::static_controller()),
            },
            Some(Owner::Your) => ZoneExpr::Graveyard {
                of: PlayerExpr::static_controller(),
            },
            _ => return Err(reject("event_qualifier")),
        },
        None if matches!(from.as_deref(), Some(From::ZoneRef(zone)) if on_battlefield(zone)) => {
            ZoneExpr::Anywhere
        }
        _ => return Err(reject("event_qualifier")),
    })
    // CR 603.6c: "would leave the battlefield" names no destination.
    .filter(|to| *to != ZoneExpr::Anywhere);
    if replacement.optional.is_some()
        || replacement.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
    {
        return Err(reject("event_qualifier"));
    }
    let ast::ReplacementInstructionReplace::Effects(result) = replacement.replace.as_ref() else {
        return Err(reject("result"));
    };
    let steps = plain_steps(&result.effects).ok_or_else(|| reject("result"))?;
    let (affected, change, then) = destination(steps).ok_or_else(|| reject("result"))?;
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
        (ResolvedRef::Source(_), _)
            if crate::references::names_source(what)
                && matches!(from.as_deref(), Some(From::ZoneRef(zone)) if on_battlefield(zone)) =>
        {
            (
                FunctioningZone::Any,
                Scope::Source,
                Some(ZoneExpr::Battlefield),
            )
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
                Some(From::ZoneRef(zone)) if on_battlefield(zone) => true,
                None if uncast => false,
                None if selection.filter.cls == Some(ast::ObjectFilterCls::Permanent) => true,
                _ => return Err(reject("origin")),
            };
            // CR 603.10a: a permanent is read as it last existed on the
            // battlefield; a card moved from anywhere only by its own type.
            let filter = match move_subject(&selection.filter, battlefield) {
                Some(filter) => filter,
                None if battlefield => {
                    Printed::rule().describe(&selection.filter, Thing::Permanent)?
                }
                None => return Err(reject("subject")),
            };
            (
                FunctioningZone::Battlefield,
                Scope::matching(filter),
                battlefield.then_some(ZoneExpr::Battlefield),
            )
        }
        _ => return Err(reject("affected")),
    };
    let mut replacement_rule = kir::Replacement::each(
        kir::ReplacedEvent::Move {
            object: affects,
            from: origin,
            to,
            cause: uncast.then_some(kir::MoveCause::NotCast),
        },
        change,
    );
    match then {
        Then::Nothing => {}
        Then::Shuffle => {
            replacement_rule.then = Some(Box::new(kir::Node::Do(kir::Verb::Shuffle {
                player: PlayerExpr::OwnerOf {
                    object: Ref::Source,
                },
                except: None,
            })));
        }
        Then::Steps(steps) => {
            if let Some(body) = later_steps(steps) {
                replacement_rule =
                    with_body(replacement_rule, &body, site.block, site.vars, false)?;
            }
        }
    }
    Ok(rule(
        zone,
        StaticRule::Replacement {
            replacement: replacement_rule,
        },
        (replacement.condition.as_deref())
            .filter(|_| !uncast)
            .map(condition)
            .transpose()?,
    ))
}

/// CR 614.12, 701.9c: "If a spell or ability an opponent controls causes you
/// to discard this card, put it onto the battlefield [with counters] instead
/// of putting it into your graveyard."
pub(super) fn discard_replacement(
    replacement: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventDiscard,
) -> Result<StaticAbility, Failure> {
    let reject = |reason| {
        unsupported(
            "static.replacement",
            format!("replacement:discard:{reason}"),
        )
    };
    if !matches!(&*event.who, ast::PlayerRef::You(_))
        || !crate::references::names_source(&event.what)
        || !opponents_effect(&event.cause)
        || replacement.optional.is_some()
        || replacement.condition.is_some()
        || replacement.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
    {
        return Err(reject("event_qualifier"));
    }
    let ast::ReplacementInstructionReplace::Effects(result) = replacement.replace.as_ref() else {
        return Err(reject("result"));
    };
    let Some([ast::Effect::MoveZone(entry)]) = plain_steps(&result.effects) else {
        return Err(reject("result"));
    };
    let ast::EffectMoveZone {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        what,
        to,
        from: None,
        tapped: None,
        controller: None,
        order: None,
        who: None,
        entry,
    } = entry.as_ref()
    else {
        return Err(reject("result"));
    };
    let its_own = matches!(crate::references::object(what), Some(crate::references::Resolved {
        entry: crate::resolution::RefEntry::Ref(row),
    }) if matches!(row.r#ref.as_ref(), crate::resolution::ResolvedRef::Source(_)));
    let battlefield = ast::ZoneRef {
        zone: ast::Zone::Battlefield,
        position: None,
        depth: None,
        owner: None,
    };
    if !its_own || **to != battlefield {
        return Err(reject("result"));
    }
    let counters = match entry.as_deref() {
        None => vec![],
        Some(ast::BattlefieldEntryModifiers {
            counters: Some(counters),
            attacking: None,
            blocking: None,
            attached_to: None,
            face: None,
            face_down: None,
        }) => crate::rules::verbs::fixed_entry_counters(counters)?,
        Some(_) => return Err(reject("result")),
    };
    let you = PlayerExpr::static_controller();
    Ok(rule(
        FunctioningZone::Hand,
        StaticRule::Replacement {
            replacement: kir::Replacement::each(
                kir::ReplacedEvent::Move {
                    object: Scope::Source,
                    from: None,
                    to: Some(ZoneExpr::Graveyards),
                    cause: Some(kir::MoveCause::Discard {
                        by: Some(PlayerExpr::opponents_of(you.clone())),
                    }),
                },
                kir::EventChange::Destination {
                    to: kir::Destination::Battlefield {
                        controller: you,
                        tapped: false,
                        counters,
                        attacking: None,
                        face: kir::EntryFace::Front,
                        attached: None,
                        changes: vec![],
                    },
                    reveal: false,
                },
            ),
        },
        None,
    ))
}

/// "a spell or ability an opponent controls"
fn opponents_effect(cause: &ast::ObjectRef) -> bool {
    use ast::ObjectFilterCls as Class;
    let ast::ObjectRef::Filter(selection) = cause else {
        return false;
    };
    let filter = &selection.filter;
    let class = |filter: &ast::ObjectFilter, class| {
        filter.cls == Some(class) && present_fields(filter) == ["cls"]
    };
    let spell_or_ability = matches!(filter.all_of.as_deref(), Some([both])
        if present_fields(both) == ["any_of"]
            && matches!(both.any_of.as_deref(), Some([spell, ability])
                if class(spell, Class::Spell) && class(ability, Class::Ability)));
    let mut fields = present_fields(filter);
    fields.sort_unstable();
    one(&selection.count)
        && selection.up_to.is_none()
        && selection.group_constraints.is_none()
        && selection.random.is_none()
        && spell_or_ability
        && fields == ["all_of", "control"]
        && filter.control == Some(ast::ObjectFilterControl::Opponent)
}

/// What a replaced move's result does once the object is where it says.
enum Then<'a> {
    Nothing,
    Shuffle,
    Steps(&'a [ast::Effect]),
}

/// The affected object, where it goes instead, and what follows: "exile it
/// [and ...]" or "reveal it and shuffle it into its owner's library".
fn destination(steps: &[ast::Effect]) -> Option<(&ast::ObjectRef, kir::EventChange, Then<'_>)> {
    match steps {
        [ast::Effect::Exile(exile), rest @ ..] => {
            let ast::EffectExile {
                what,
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
                return None;
            };
            let change = kir::EventChange::Destination {
                to: kir::Destination::exile(),
                reveal: false,
            };
            let then = if rest.is_empty() {
                Then::Nothing
            } else {
                Then::Steps(rest)
            };
            Some((what, change, then))
        }
        // CR 614.6, 701.24a: the card joins its owner's library as the
        // event, and the shuffle follows it.
        [
            ast::Effect::Reveal(reveal),
            ast::Effect::ShuffleIntoLibrary(shuffle),
        ] => {
            let ast::EffectReveal {
                what,
                who,
                optional: None,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
            } = reveal.as_ref()
            else {
                return None;
            };
            let ast::EffectShuffleIntoLibrary {
                what: shuffled,
                who: shuffler,
                library,
                optional: None,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
            } = shuffle.as_ref()
            else {
                return None;
            };
            let its_owners = matches!(library.as_ref(), ast::ZoneRef {
                zone: ast::Zone::Library,
                position: None,
                depth: None,
                owner: Some(owner),
            } if **owner == ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ItsOwner);
            let you = |who: &ast::PlayerRef| matches!(who, ast::PlayerRef::You(_));
            // Both steps name the one affected object, which is the source.
            (its_owners
                && you(who)
                && you(shuffler)
                && matches!(shuffled.as_slice(), [one]
                    if one == what.as_ref() && crate::references::names_source(one)))
            .then_some((
                what.as_ref(),
                kir::EventChange::Destination {
                    to: kir::Destination::library(kir::LibraryPlace::Top),
                    reveal: true,
                },
                Then::Shuffle,
            ))
        }
        [ast::Effect::ReturnToHand(back)] => {
            let ast::EffectReturnToHand {
                what,
                to: ast::EffectReturnToHandTo::Owner,
                optional: None,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
                who: None,
                from: None,
            } = back.as_ref()
            else {
                return None;
            };
            let to = kir::Destination::OwnerHand;
            Some((
                what,
                kir::EventChange::Destination { to, reveal: false },
                Then::Nothing,
            ))
        }
        [ast::Effect::MoveZone(entry)] => {
            use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ItsOwner;
            let ast::EffectMoveZone {
                optional: None,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
                what,
                to,
                from: None,
                tapped: None,
                controller: None,
                order: None,
                who: None,
                entry: None,
            } = entry.as_ref()
            else {
                return None;
            };
            let top = matches!(to.as_ref(), ast::ZoneRef {
                zone: ast::Zone::Library,
                position: Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top),
                depth: None,
                owner: Some(owner),
            } if **owner == ItsOwner);
            let to = kir::Destination::library(kir::LibraryPlace::Top);
            top.then_some((
                what.as_ref(),
                kir::EventChange::Destination { to, reveal: false },
                Then::Nothing,
            ))
        }
        _ => None,
    }
}

/// The domain is physical cards and tokens. An explicit battlefield origin
/// further restricts it to permanents (CR 108.2, 110.1, 111.1, 707.10).
pub(crate) fn move_subject(filter: &ast::ObjectFilter, battlefield: bool) -> Option<Pred> {
    use ast::ObjectFilterCls as Class;
    if present_fields(filter)
        .into_iter()
        .any(|field| !matches!(field, "cls" | "types" | "all_of" | "any_of" | "non_token"))
    {
        return None;
    }
    let mut atoms = match filter.cls {
        Some(Class::Card) => vec![Atom::isnt(Atom::Token)],
        Some(Class::Token) => vec![Atom::Token],
        Some(Class::Permanent) if battlefield => vec![],
        None => vec![],
        _ => return None,
    };
    match filter.non_token {
        None => {}
        Some(true) => atoms.push(Atom::isnt(Atom::Token)),
        Some(false) => return None,
    }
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

/// CR 614.12a, 614.13: "if this would enter, [give something] instead. If
/// you do, put it onto the battlefield. If you don't, put it into its
/// owner's graveyard": what is given, as a cost, and whether it is a "may".
pub(crate) fn entry_gift(replacement: &ast::ReplacementInstruction) -> Option<(ast::Cost, bool)> {
    let ast::ReplacementEvent::MoveZone(event) = &*replacement.event else {
        return None;
    };
    let plain = |zone: &ast::ZoneRef| zone.position.is_none() && zone.depth.is_none();
    let own = matches!(&*event.what, ast::ObjectRef::This(_))
        && event.from.is_none()
        && event.not_controlled_by_before.is_none()
        && event.resolving.is_none()
        && event
            .to
            .as_deref()
            .is_some_and(|to| to.zone == ast::Zone::Battlefield && plain(to) && to.owner.is_none());
    let ast::ReplacementInstructionReplace::Effects(result) = &*replacement.replace else {
        return None;
    };
    let [gift, done, declined] = result.effects.as_slice() else {
        return None;
    };
    let lands = |sentence: &ast::Sentence, performed: bool| {
        let ast::Sentence {
            condition: Some(condition),
            condition_kind: Some(ast::SentenceConditionKind::If),
            condition_position: None,
            otherwise: None,
            bindings: None,
            after_conditional: None,
            steps,
        } = sentence
        else {
            return false;
        };
        let [ast::Effect::MoveZone(step)] = steps.as_slice() else {
            return false;
        };
        let to = &step.to;
        let place = if performed {
            matches!(&**condition, ast::Condition::YouDo(_))
                && to.zone == ast::Zone::Battlefield
                && to.owner.is_none()
        } else {
            use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
            matches!(&**condition, ast::Condition::YouDont(_))
                && to.zone == ast::Zone::Graveyard
                && to.owner.as_deref() == Some(&Owner::ItsOwner)
        };
        let expected = ast::EffectMoveZone {
            what: step.what.clone(),
            to: step.to.clone(),
            optional: None,
            decided_by: None,
            starting_with: None,
            for_each: None,
            for_each_beyond: None,
            for_each_vote: None,
            duration: None,
            from: None,
            tapped: None,
            controller: None,
            order: None,
            who: None,
            entry: None,
        };
        place
            && plain(to)
            && matches!(&*step.what, ast::ObjectRef::ReplacementEventObject(affected)
                if affected.role == ast::ObjectRefReplacementEventObjectRole::Affected)
            && **step == expected
    };
    if !own
        || replacement.condition.is_some()
        || replacement.optional.is_some()
        || replacement.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || !lands(done, true)
        || !lands(declined, false)
    {
        return None;
    }
    let [step] = plain_steps(std::slice::from_ref(gift))? else {
        return None;
    };
    match step {
        ast::Effect::Sacrifice(step) => {
            let ast::EffectSacrifice {
                optional,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
                who,
                what,
                chosen_by: None,
            } = &**step
            else {
                return None;
            };
            let what = what.clone();
            let cost = ast::Cost::Sacrifice(Box::new(ast::CostSacrifice { what }));
            matches!(**who, ast::PlayerRef::You(_)).then_some((cost, optional.is_some()))
        }
        ast::Effect::Discard(step) => {
            let ast::EffectDiscard {
                optional,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
                who,
                what,
                random,
            } = &**step
            else {
                return None;
            };
            let cost = ast::CostDiscard {
                what: what.clone(),
                random: *random,
            };
            let cost = ast::Cost::Discard(Box::new(cost));
            matches!(**who, ast::PlayerRef::You(_)).then_some((cost, optional.is_some()))
        }
        _ => None,
    }
}

fn on_battlefield(zone: &ast::ObjectFilterZoneChangeHistoryFromZoneRef) -> bool {
    zone.zone == ast::Zone::Battlefield
        && zone.position.is_none()
        && zone.depth.is_none()
        && zone.owner.is_none()
}
