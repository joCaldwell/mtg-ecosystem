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
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::named::Referent;
use super::*;
use crate::compose::resolution_triggers::Watched;
use crate::compose::takes::Source;
use crate::references::{self, Resolved};
use crate::resolution::vocabulary::{PlayerRelation, RefEntry, ResolvedRef};

/// CR 400.7d, 702.51c: "each creature that convoked this spell" or, as the
/// spell's own permanent enters, "that convoked it". Any other term leaves
/// the operand to the plain filters.
pub(super) fn tapped_for(cx: &StepCx<'_>, object: &ast::ObjectRef) -> Option<SetExpr> {
    let ast::ObjectRef::Each(each) = object else {
        return None;
    };
    let filter = &each.filter;
    let Some(ast::ObjectRelation::TappedForCost(relation)) = filter.relation.as_deref() else {
        return None;
    };
    let ast::ObjectRelationTappedForCost {
        period: None,
        who: None,
        action: ast::ObjectRelationTappedForCostAction::Convoke,
        of,
    } = relation.as_ref()
    else {
        return None;
    };
    let entered = cx.event_is_source
        && references::object(of).and_then(|of| of.event_object_role())
            == Some(kir::EventObjectRole::Entered);
    let creatures = crate::operands::present_fields(filter).len() == 2
        && filter
            .types
            .as_deref()
            .is_some_and(|types| types == ["creature"]);
    (creatures && !references::in_quoted() && (entered || references::names_source(of))).then_some(
        SetExpr::TappedFor {
            cost: kir::TapCost::Convoke,
        },
    )
}

/// CR 301.5, 303.4, 608.2c: a battlefield "all"/"each" set whose printed
/// "attached to it" names the permanent the account resolved the pronoun
/// to, read as the set is. Any other set lowers unchanged.
pub(super) fn board_set(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    // CR 608.2c: "those creatures" of an enclosing choice.
    if let Some(chosen) = crate::operands::chosen_objects(what) {
        return Ok(chosen);
    }
    if let Some(set) = named::live(cx, what)? {
        return Ok(set);
    }
    let filter = match what {
        ast::ObjectRef::All(set) => Some(&set.filter),
        ast::ObjectRef::Each(set) => Some(&set.filter),
        _ => None,
    };
    if let Some(filter) = filter {
        if filter.characteristic_relations.is_some() {
            return super::pilot_board_set(cx, what, None);
        }
        if super::names_controller(filter) {
            return Ok(SetExpr::battlefield(super::named_board_filter(cx, filter)?));
        }
    }
    let mut plain = what.clone();
    let measured = match (what, &mut plain) {
        (ast::ObjectRef::All(printed), ast::ObjectRef::All(set)) => {
            super::measured_properties(cx, &printed.filter, &mut set.filter, None)?
        }
        (ast::ObjectRef::Each(printed), ast::ObjectRef::Each(set)) => {
            super::measured_properties(cx, &printed.filter, &mut set.filter, None)?
        }
        _ => vec![],
    };
    let excluded = match (what, &mut plain) {
        (ast::ObjectRef::All(printed), ast::ObjectRef::All(set)) => {
            excluded_other(cx, &printed.filter, &mut set.filter)?
        }
        (ast::ObjectRef::Each(printed), ast::ObjectRef::Each(set)) => {
            excluded_other(cx, &printed.filter, &mut set.filter)?
        }
        _ => None,
    };
    Ok(match unmeasured_board_set(cx, what, &plain)? {
        SetExpr::Matching { zone, mut filter } => {
            filter.0.extend(measured);
            filter
                .0
                .extend(excluded.map(|object| Atom::IsNot { object }));
            SetExpr::Matching { zone, filter }
        }
        set => set,
    })
}

/// The antecedent `printed`'s "other" excludes (the account is keyed by
/// the printed node), taken out of the copy `plain` so its lowering does
/// not read it as the source.
pub(super) fn excluded_other(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectFilter,
    plain: &mut ast::ObjectFilter,
) -> Result<Option<Ref>, Failure> {
    if printed.other != Some(true) {
        return Ok(None);
    }
    let excluded = other_antecedent(cx, printed)?;
    if excluded.is_some() {
        plain.other = None;
    }
    Ok(excluded)
}

/// Whether `filter`'s "other" leaves out an object besides the source.
pub(super) fn other_names_antecedent(filter: &ast::ObjectFilter) -> bool {
    references::other(filter)
        .is_some_and(|resolved| !matches!(referent(&resolved), Ok(ResolvedRef::Source(_))))
}

/// What `printed`'s "other" leaves out, taken out of the copy `plain`: the
/// antecedent the account proved, or the source (CR 109.1, 201.5).
pub(super) fn other_atom(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectFilter,
    plain: &mut ast::ObjectFilter,
) -> Result<Option<Atom>, Failure> {
    let object = match excluded_other(cx, printed, plain)? {
        Some(object) => Some(object),
        None => match plain.other.take() {
            None => None,
            Some(true) => Some(Ref::Source),
            Some(false) => return Err(operand("filter", "other:false")),
        },
    };
    Ok(object.map(|object| Atom::IsNot { object }))
}

/// `printed` answers referent lookups (the account is keyed by the printed
/// node); `what` is the copy to lower, its measured properties removed.
fn unmeasured_board_set(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectRef,
    what: &ast::ObjectRef,
) -> Result<SetExpr, Failure> {
    let filter = match printed {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        _ => return lower_board_set(what, cx.context, cx.x.is_none()),
    };
    let related = relations(filter, |other| permanent(cx, other))?;
    let mut plain = what.clone();
    match &mut plain {
        ast::ObjectRef::All(set) => take_relations(&mut set.filter),
        ast::ObjectRef::Each(set) => take_relations(&mut set.filter),
        _ => unreachable!("checked set shape"),
    }
    Ok(match lower_board_set(&plain, cx.context, cx.x.is_none())? {
        SetExpr::Matching { zone, mut filter } => {
            filter.0.extend(related);
            SetExpr::Matching { zone, filter }
        }
        set => set,
    })
}

/// CR 608.2h: the object `object` names, for a step that only reads it.
pub(super) fn resolve(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    match named::name(cx, object, named::Want::Measure)? {
        Some(named::Referent::One(object)) => Ok(object),
        _ => Err(operand("object", "unresolved")),
    }
}

/// CR 109.2, 110.1: a permanent action acts on neither a spell nor a card.
pub(super) fn on_battlefield(cx: &StepCx<'_>, named: &named::Referent) -> Result<(), Failure> {
    use named::Referent::{Group, One};
    let permanent = |slot: &u32| {
        (cx.program.targets.get(*slot as usize))
            .is_some_and(mtg_contracts::TargetSpec::on_battlefield)
    };
    let refused = match named {
        One(Ref::Source) if cx.context == Context::Spell => "pronoun:spell_source",
        One(
            Ref::EventStackObject
            | Ref::EventObject {
                role: kir::EventObjectRole::CastSpell,
            },
        ) => "pronoun:nonpermanent_event",
        One(
            Ref::Past {
                of: kir::Past::Next {
                    of: kir::Next::Source,
                },
                ..
            }
            | Ref::EventObject {
                role: kir::EventObjectRole::ZoneChangeSuccessor,
            },
        ) => "pronoun:departed_event",
        One(Ref::Target { slot, .. }) if !permanent(slot) => "pronoun:nonpermanent_target",
        Group(SetExpr::Targets { slots }) if !slots.iter().all(permanent) => {
            "pronoun:nonpermanent_target"
        }
        _ => return Ok(()),
    };
    Err(operand("object", refused))
}

/// The one permanent `object` names when a step acts on it.
pub(super) fn permanent(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    if references::names_source(object) && cx.context != Context::Spell {
        return Ok(Ref::Source);
    }
    if let Some(host) = attached_host(cx, object, TargetRequirement::Permanent)? {
        return Ok(host);
    }
    let named = named::name(cx, object, named::Want::Act)?
        .ok_or_else(|| operand("object", variant(object)))?;
    on_battlefield(cx, &named)?;
    match named {
        named::Referent::One(object) => Ok(object),
        named::Referent::Group(set) => (set.kept_id())
            .map(|id| Ref::kept(id, kir::StepRole::Objects))
            .ok_or_else(|| operand("object", "group")),
    }
}

/// CR 400.7e, 603.6e: the card the event's object, or the source, became.
pub(super) fn successor(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<Ref>, Failure> {
    let became = |object: &Ref| {
        matches!(
            object,
            Ref::Past {
                of: kir::Past::Next {
                    of: kir::Next::Source
                },
                ..
            } | Ref::EventObject {
                role: kir::EventObjectRole::ZoneChangeSuccessor
            }
        )
    };
    Ok(match named::name(cx, object, named::Want::Act)? {
        Some(named::Referent::One(object)) if became(&object) => Some(object),
        _ => None,
    })
}

/// CR 603.7c: the permanent a created trigger's event names, by what its
/// creator holds of it.
pub(super) fn watched(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Watched, Failure> {
    if matches!(object, ast::ObjectRef::Target(_)) {
        let slot = super::targets::printed_target(cx, object, TargetRequirement::Permanent)?;
        return Ok(Watched::Taken(Source::Target(kir::TargetUse {
            slot,
            member: None,
        })));
    }
    Ok(match permanent(cx, object)? {
        Ref::Source => Watched::Source,
        Ref::Target { slot, member } => {
            Watched::Taken(Source::Target(kir::TargetUse { slot, member }))
        }
        Ref::EventObject { role } => Watched::Taken(Source::Event(role)),
        Ref::Past {
            of: kir::Past::Step { id },
            ..
        } if let Some(index) = (cx.program.instructions.iter())
            .position(|Instruction::Kernel { node, .. }| node.kept() == Some(id)) =>
        {
            Watched::Taken(Source::Step(index))
        }
        _ => return Err(operand("object", "watched")),
    })
}

/// The object `named` as a later step of the mode finds it: an earlier one
/// that moved it left a new object (CR 400.7j), which "that creature" is not
/// unless it is on the battlefield (CR 109.2). An "instead" alternative
/// lowers with its original set aside (CR 614.15), so the original is
/// never earlier. Nor is a sentence's own outcome earlier than what its
/// "otherwise" begins with (CR 608.2c): only one of them happens.
fn found_now(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
    named: Ref,
) -> Result<Referent, Failure> {
    let other = references::path(object).and_then(|path| {
        let (sentence, _) = path.split_once("/otherwise/steps/0/")?;
        references::instruction_of(&format!("{sentence}/steps/0"))
    });
    let end = other.unwrap_or(cx.program.instructions.len());
    let Some(moved) = named::mover(cx, named, end)? else {
        return Ok(Referent::One(named));
    };
    if !matches!(object, ast::ObjectRef::It(_)) && !named::names_card(object) && !moved.permanents()
    {
        return Err(operand("object", "CR 109.2:left"));
    }
    named::acted(cx, &moved).map(Referent::Group)
}

/// CR 608.2c, 701.20a, 701.20e: the cards an earlier inspection of this
/// block looked at or revealed, when the account resolved the pronoun to
/// that step, and the player who owns them (CR 401.1, 402.1). They are read
/// while they stay where they were inspected.
pub(super) fn inspection(object: &ast::ObjectRef) -> Option<(SetExpr, PlayerExpr)> {
    if !matches!(
        object,
        ast::ObjectRef::It(_)
            | ast::ObjectRef::That(_)
            | ast::ObjectRef::Them(_)
            | ast::ObjectRef::Related(_)
    ) {
        return None;
    }
    references::inspection(object).map(|(var, owner)| {
        let set = SetExpr::shown(var, kir::Pred::default());
        (set, owner)
    })
}

/// `filter` when it describes the objects "dealt damage this way".
pub(super) fn dealt_this_way(filter: &ast::ObjectFilter) -> Option<&ast::ObjectFilter> {
    matches!(
        filter.damage_history.as_deref(),
        Some(ast::DamageHistoryPredicate::Recipient(hit))
            if hit.damage.is_none()
                && hit.source.is_none()
                && matches!(&*hit.window, ast::PlayerFilterDamageHistoryWindow::Event(_))
    )
    .then_some(filter)
}

/// CR 603.7c: the entry of its creator's target, or of the object of its
/// creator's event, that this created trigger names, and whether that is a
/// permanent; `card` when the text calls it a card.
fn creators(cx: &StepCx<'_>, of: &ResolvedRef, card: bool) -> Option<(u32, bool)> {
    let takes = &cx.vars.takes;
    match of {
        ResolvedRef::Target(target) => {
            let selection = references::selection_of(target.slot)?;
            if cx.slots.contains_key(&selection) {
                return None;
            }
            let (slot, permanent) = takes.target(&selection)?;
            let target = kir::TargetUse { slot, member: None };
            Some((takes.take(Source::Target(target)), permanent))
        }
        ResolvedRef::EventObject(row) => {
            let role = crate::resolution::object_role(&row.role)?;
            if cx.event.supplies_object(role) {
                return None;
            }
            let role = takes.event(role, role.departed(), card)?;
            Some((takes.take(Source::Event(role)), true))
        }
        _ => None,
    }
}

/// CR 603.7c, 608.2h: [`creators`], for the facts of what it was: a
/// permanent's as it last was, any other target's as its creator saw them.
fn creators_facts(cx: &StepCx<'_>, of: &ResolvedRef) -> Option<Ref> {
    let (id, permanent) = creators(cx, of, false)?;
    Some(Ref::Past {
        of: kir::Past::Step { id },
        role: kir::StepRole::Objects,
        side: permanent.then_some(kir::Side::Was),
    })
}

/// [`named::name`] of a back reference to act on. A trigger for an object
/// leaving the battlefield finds the card it became (CR 400.7e, 603.6c), as
/// "it", "that card" or "this card"; "that creature" no longer exists.
pub(super) fn live(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<Referent>, Failure> {
    use ast::ObjectRef as O;
    let this_card = matches!(object, O::This(this) if this.noun == "card");
    let mention = named::plural(object).is_some()
        || matches!(
            object,
            O::ChoiceResult(_) | O::PreventionEventObject(_) | O::ReplacementEventObject(_)
        );
    let Some(resolved) = references::object(object) else {
        return match mention {
            true => Err(operand("object", "unresolved")),
            false => Ok(None),
        };
    };
    if let RefEntry::Ref(entry) = &resolved.entry
        && let ResolvedRef::SourceSuccessor(_) = &*entry.r#ref
    {
        let taken = cx.vars.takes.source_successor().map(SetExpr::kept);
        return Ok(Some(
            taken.map_or(Referent::One(Ref::NEXT_OF_SOURCE), Referent::Group),
        ));
    }
    if !mention && !this_card {
        return Ok(None);
    }
    let of = referent(&resolved)?;
    if this_card && !matches!(of, ResolvedRef::EventObject(_)) {
        return Ok(None);
    }
    let card = this_card || matches!(object, O::It(_)) || named::names_card(object);
    if let Some((id, permanent)) = creators(cx, of, card) {
        return match permanent {
            true => Ok(Some(Referent::Group(SetExpr::kept(id)))),
            false => Err(operand("object", "target:unbound")),
        };
    }
    let one = match of {
        // CR 201.5a: the card's name inside a quoted ability.
        ResolvedRef::Source(_) if references::grantor(object) => {
            super::grantor_allowed()?;
            Ref::Grantor
        }
        ResolvedRef::Source(_) => Ref::Source,
        ResolvedRef::Target(target) => Ref::target(slot(cx, target.slot)?),
        ResolvedRef::SpellTarget(target) => Ref::target(spell_slot(cx, target)?),
        ResolvedRef::AttachedTo(_) => Ref::AttachedTo,
        ResolvedRef::EventObject(row) => {
            let role = accounted_event_object(cx, row)?;
            if role.departed() {
                return became(cx, role, card).map(|card| Some(Referent::One(card)));
            }
            Ref::EventObject { role }
        }
        ResolvedRef::EventMembers(row) => {
            let role = crate::resolution::object_role(&row.role)
                .ok_or_else(|| operand("object", "event_members:unbound"))?;
            return Ok(Some(Referent::Group(SetExpr::event(role))));
        }
        ResolvedRef::EventStackObject(_) => Ref::EventStackObject,
        ResolvedRef::Together(_) => return together(cx, of).map(|set| Some(Referent::Group(set))),
        // CR 608.2h: the member its instruction is being performed for.
        ResolvedRef::BoundVar(bound) => bound_ref(cx, bound)?,
        ResolvedRef::StepResult(result) => {
            if let Some(chosen) = crate::operands::chosen_one(result) {
                return Ok(Some(Referent::One(chosen)));
            }
            if let Some(chosen) = crate::operands::chosen_objects(object) {
                return Ok(Some(Referent::Group(chosen)));
            }
            let found =
                named::earlier(cx, object)?.ok_or_else(|| operand("object", "step_result"))?;
            return named::acted(cx, &found).map(|set| Some(Referent::Group(set)));
        }
        ResolvedRef::Controller(_)
        | ResolvedRef::EventPlayer(_)
        | ResolvedRef::LinkedResult(_)
        | ResolvedRef::SourceSuccessor(_)
        | ResolvedRef::AnnouncedX(_) => return Err(operand("object", "referent")),
    };
    // CR 115.1d, 608.2b: the targets of a group, each while it is legal.
    let several = match one {
        Ref::Target { slot, .. } => (cx.program.targets.get(slot as usize))
            .map(|target| target.number.is_several())
            .ok_or_else(|| operand("object", "target:unbound"))?,
        _ => false,
    };
    if let Ref::Target { slot, .. } = one
        && several
        && !matches!(object, O::It(_))
    {
        if named::mover(cx, one, cx.program.instructions.len())?.is_some() {
            return Err(operand("object", "CR 400.7:moved"));
        }
        return Ok(Some(Referent::Group(SetExpr::group(slot))));
    }
    found_now(cx, object, one).map(Some)
}

/// CR 608.2c: the live objects of one mention, or of the several a plural
/// names together: each target while it is legal (CR 608.2b), and what each
/// step made.
pub(super) fn together(cx: &mut StepCx<'_>, of: &ResolvedRef) -> Result<SetExpr, Failure> {
    let set = match of {
        ResolvedRef::Together(all) => {
            let parts = (all.parts.iter())
                .map(|part| together(cx, part))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(union(parts));
        }
        ResolvedRef::Target(target) => {
            let slot = slot(cx, target.slot)?;
            let one = Ref::target(slot);
            match named::mover(cx, one, cx.program.instructions.len())? {
                Some(moved) => named::acted(cx, &moved)?,
                None => SetExpr::group(slot),
            }
        }
        ResolvedRef::StepResult(result) => {
            let found = named::step(cx, result).ok_or_else(|| operand("object", "step_result"))?;
            named::acted(cx, &found)?
        }
        _ => return Err(operand("object", "referent")),
    };
    Ok(set)
}

/// `parts` as one set: announced ones are read together (CR 608.2b).
fn union(parts: Vec<SetExpr>) -> SetExpr {
    let mut slots = vec![];
    let mut others = vec![];
    for part in parts {
        match part {
            SetExpr::Targets { slots: more } => slots.extend(more),
            part => others.push(part),
        }
    }
    if !slots.is_empty() {
        others.insert(0, SetExpr::Targets { slots });
    }
    match <[SetExpr; 1]>::try_from(others) {
        Ok([one]) => one,
        Err(parts) => SetExpr::Union { parts },
    }
}

/// CR 400.7e: the card an object that left the battlefield became.
fn became(cx: &StepCx<'_>, role: kir::EventObjectRole, card: bool) -> Result<Ref, Failure> {
    use kir::EventObjectRole::{Died, LeftBattlefield, ZoneChangeSuccessor};
    if !matches!(role, Died | LeftBattlefield) || !cx.event.supplies_object(ZoneChangeSuccessor) {
        return Err(operand("object", "successor:event"));
    }
    if !card {
        return Err(operand("object", "CR 109.2:left"));
    }
    Ok(Ref::EventObject {
        role: ZoneChangeSuccessor,
    })
}

/// The source of damage a pronoun names (CR 113.7a, 608.2h). The source,
/// a trigger's event object and an announced permanent target are read from
/// last known information once gone: "Destroy target artifact. That
/// artifact deals damage ..." has the destroyed artifact deal it, as it
/// last existed (CR 608.2h, last sentence; CR 120.2b), because the object
/// deals the damage and is not acted on. This is the one site a moved
/// target is admitted; every action on one still rejects (CR 400.7,
/// [`permanent`]). A target already illegal as resolution began deals none
/// (CR 608.2b). The host of the source has no retained last-known
/// information, so it is not a damage source here.
pub(super) fn damage_source(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    match facts(cx, object)? {
        resolved @ Ref::Target { slot, .. } => {
            if !cx
                .program
                .targets
                .get(slot as usize)
                .is_some_and(|target| target.permanent().is_some())
            {
                return Err(operand("object", "pronoun:nonpermanent_target"));
            }
            Ok(resolved)
        }
        Ref::AttachedTo => Err(operand("object", "attached:damage_source")),
        resolved => Ok(resolved),
    }
}

/// CR 608.2c, 608.2h: the player the block account resolved a player
/// pronoun ("that player", "they", "their") to; `None` when the account has
/// no entry for the node.
pub(super) fn player(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
) -> Result<Option<PlayerExpr>, Failure> {
    references::player(who)
        .map(|resolved| answer(cx, &resolved))
        .transpose()
}

/// CR 608.2c: the player a filter's printed "that player controls" names,
/// as the block account resolved the filter's word.
pub(super) fn filter_controller(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<PlayerExpr, Failure> {
    let resolved = references::filter_control(filter)
        .ok_or_else(|| operand("filter", "that_player:unresolved"))?;
    answer(cx, &resolved)
}

/// CR 608.2h: a public zone count names its owner through the account.
pub(super) fn zone_owner(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<Option<PlayerExpr>, Failure> {
    references::zone_owner(filter)
        .map(|owner| answer(cx, &owner))
        .transpose()
}

/// CR 101.4, 608.2c: "each player exiles/returns all ... from their
/// graveyard": whether the account proves that "their" names each acting
/// player, so together the players move the matching cards of every
/// graveyard.
pub(super) fn each_graveyard(who: &ast::PlayerRef, what: &ast::ObjectRef) -> bool {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    matches!(who, ast::PlayerRef::EachPlayer(_))
        && matches!(what, ast::ObjectRef::All(set)
            if set.filter.zone.as_deref().is_some_and(|zone| {
                zone.zone == ast::Zone::Graveyard && zone.owner.as_deref() == Some(&Owner::Their)
            }) && references::zone_owner(&set.filter)
                .zip(references::player_path(who))
                .is_some_and(|(owner, who)| owner.names_member(&who)))
}

/// CR 608.2c: prove that the printed zone owner or permanent controller
/// names the acting player. Read the account before copying the filter.
pub(super) fn mover_matches(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    mover: &PlayerExpr,
    what: &ast::ObjectRef,
) -> Result<bool, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    use ast::PlayerRef as P;
    let filter = match what {
        ast::ObjectRef::LibraryCards(prefix) => {
            let Some(owner) = references::library_owner(what) else {
                return Ok(false);
            };
            return Ok(
                prefix.of.owner.as_deref() == Some(&Owner::Their) && &answer(cx, &owner)? == mover
            );
        }
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Filter(set) => &set.filter,
        _ => return Ok(false),
    };
    if let Some(zone) = &filter.zone {
        return Ok(match zone.owner.as_deref() {
            Some(Owner::Your) => matches!(who, P::You(_)),
            Some(Owner::Their | Owner::ThatPlayer) => {
                !mover.is_group() && zone_owner(cx, filter)?.as_ref() == Some(mover)
            }
            _ => false,
        });
    }
    Ok(match (filter.controlled_by.as_deref(), filter.control) {
        (Some(P::You(_)), None) | (None, Some(ast::ObjectFilterControl::You)) => {
            matches!(who, P::You(_))
        }
        (Some(they @ P::They(_)), None) => {
            matches!(who, P::EachPlayer(_) | P::EachOpponent(_))
                || (!matches!(who, P::You(_)) && player(cx, they)?.as_ref() == Some(mover))
        }
        _ => false,
    })
}

/// Whether a zone owner reads the same announced player as this mention.
pub(super) fn zone_owner_names(filter: &ast::ObjectFilter, who: &ast::PlayerRef) -> bool {
    let target = |account: Option<Resolved>| match account?.entry {
        RefEntry::Ref(row) if row.scope.is_none() => match *row.r#ref {
            ResolvedRef::Target(target) => Some(target.slot),
            _ => None,
        },
        _ => None,
    };
    let owner = target(references::zone_owner(filter));
    owner.is_some() && owner == target(references::player(who))
}

/// The account's player, spelled in KIR. Event roles must be supplied by
/// the checked pattern. An object relation outside the trigger description
/// reads the object's current or last known information (CR 608.2h).
pub(super) fn answer(cx: &mut StepCx<'_>, resolved: &Resolved) -> Result<PlayerExpr, Failure> {
    match &resolved.entry {
        RefEntry::Ref(entry) => match &*entry.r#ref {
            ResolvedRef::Target(target) => match references::target_player(target.slot) {
                Some(who) if !cx.vars.takes.created() && !references::in_quoted() => {
                    super::pilot_player(cx, &who)
                }
                _ => Ok(PlayerExpr::target(slot(cx, target.slot)?)),
            },
            ResolvedRef::EventPlayer(_) => resolved
                .event_role()
                .filter(|&role| cx.event.supplies(role))
                .map(PlayerExpr::event)
                .ok_or_else(|| operand("player", "event_player:unbound")),
            ResolvedRef::BoundVar(bound) => Ok(PlayerExpr::Is {
                who: bound_ref(cx, bound)?,
            }),
            ResolvedRef::StepResult(_) => Err(operand("player", "step_result")),
            _ => Err(operand("player", "referent")),
        },
        RefEntry::Derived(derived) => {
            let of = &*derived.derived.of;
            match (derived.derived.relation, of) {
                (PlayerRelation::Controller, _) => {
                    let object = related(cx, of)?;
                    Ok(controller_of(cx, object))
                }
                (PlayerRelation::Owner, _) => Ok(PlayerExpr::OwnerOf {
                    object: related(cx, of)?,
                }),
                (PlayerRelation::ItselfOrController, ResolvedRef::Target(target)) => {
                    Ok(PlayerExpr::target_or_controller(slot(cx, target.slot)?))
                }
                _ => Err(operand("player", "derived:relation")),
            }
        }
        RefEntry::Evaluated(_) => Err(operand("player", "evaluated")),
    }
}

/// CR 608.2h: `object`'s controller. CR 603.2: a spell or ability that did
/// the targeting had the player who targeted.
pub(super) fn controller_of(cx: &StepCx<'_>, object: Ref) -> PlayerExpr {
    let targeting = kir::EventPlayerRole::TargetingPlayer;
    if object == Ref::EventStackObject && cx.event.supplies(targeting) {
        return PlayerExpr::event(targeting);
    }
    PlayerExpr::ControllerOf { object }
}

fn bound_ref(
    cx: &StepCx<'_>,
    bound: &crate::resolution::vocabulary::ResolvedRefBoundVar,
) -> Result<Ref, Failure> {
    let id = cx
        .vars
        .named(&bound.id)
        .ok_or_else(|| operand("ref", "member_out_of_scope"))?;
    Ok(Ref::BoundVar { id })
}

/// The object a related player's relation reads.
fn related(cx: &mut StepCx<'_>, of: &ResolvedRef) -> Result<Ref, Failure> {
    if let Some(taken) = creators_facts(cx, of) {
        return Ok(taken);
    }
    Ok(match of {
        ResolvedRef::Source(_) => Ref::Source,
        ResolvedRef::Target(target) => Ref::Target {
            slot: slot(cx, target.slot)?,
            member: None,
        },
        ResolvedRef::SpellTarget(target) => Ref::Target {
            slot: spell_slot(cx, target)?,
            member: None,
        },
        ResolvedRef::AttachedTo(_) => Ref::AttachedTo,
        ResolvedRef::SourceSuccessor(_) => Ref::NEXT_OF_SOURCE,
        ResolvedRef::EventObject(object) => Ref::EventObject {
            role: accounted_event_object(cx, object)?,
        },
        ResolvedRef::EventStackObject(_) => Ref::EventStackObject,
        ResolvedRef::StepResult(result) => named::facts(cx, result, false)?
            .ok_or_else(|| operand("player", "related:step_result"))?,
        ResolvedRef::BoundVar(bound) => bound_ref(cx, bound)?,
        _ => return Err(operand("player", "related:referent")),
    })
}

fn accounted_event_object(
    cx: &StepCx<'_>,
    row: &crate::resolution::vocabulary::ResolvedRefEventObject,
) -> Result<kir::EventObjectRole, Failure> {
    crate::resolution::object_role(&row.role)
        .filter(|&role| cx.event.supplies_object(role))
        .ok_or_else(|| operand("object", "event_object:unbound"))
}

/// CR 608.2h: [`named::name`] of an object a step only reads.
pub(super) fn facts(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    let Some(resolved) = references::object(object) else {
        return Err(operand("object", "unresolved"));
    };
    let reference = referent(&resolved)?;
    if let Some(taken) = creators_facts(cx, reference) {
        return Ok(taken);
    }
    Ok(match reference {
        // CR 201.5a: the card's name inside a quoted ability.
        ResolvedRef::Source(_) if references::grantor(object) => {
            super::grantor_allowed()?;
            Ref::Grantor
        }
        ResolvedRef::Source(_) => Ref::Source,
        ResolvedRef::Target(target) => Ref::Target {
            slot: slot(cx, target.slot)?,
            member: None,
        },
        ResolvedRef::SpellTarget(target) => Ref::Target {
            slot: spell_slot(cx, target)?,
            member: None,
        },
        ResolvedRef::AttachedTo(_) => Ref::AttachedTo,
        ResolvedRef::SourceSuccessor(_) => Ref::NEXT_OF_SOURCE,
        ResolvedRef::EventObject(object) => Ref::EventObject {
            role: accounted_event_object(cx, object)?,
        },
        ResolvedRef::EventStackObject(_) => Ref::EventStackObject,
        ResolvedRef::StepResult(result)
            if let Some(chosen) = crate::operands::chosen_one(result) =>
        {
            chosen
        }
        ResolvedRef::StepResult(result) => named::facts(cx, result, named::names_card(object))?
            .ok_or_else(|| operand("object", "step_result"))?,
        // CR 608.2h: the member its instruction is being performed for.
        ResolvedRef::BoundVar(bound) => bound_ref(cx, bound)?,
        ResolvedRef::Controller(_)
        | ResolvedRef::Together(_)
        | ResolvedRef::EventMembers(_)
        | ResolvedRef::EventPlayer(_)
        | ResolvedRef::LinkedResult(_)
        | ResolvedRef::AnnouncedX(_) => return Err(operand("object", "referent")),
    })
}

/// CR 608.2c: what a set's printed "other" excludes when the block account
/// proved an antecedent other than the source: an announced target, the
/// attack subject or the objects the preceding instruction recorded. `None` for the source
/// (CR 109.1, 201.5), which the filter lowerers exclude themselves.
pub(super) fn other_antecedent(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<Option<Ref>, Failure> {
    let Some(resolved) = references::other(filter) else {
        return Ok(None);
    };
    Ok(Some(match referent(&resolved)? {
        ResolvedRef::Source(_) => return Ok(None),
        ResolvedRef::Target(target) => Ref::Target {
            slot: slot(cx, target.slot)?,
            member: None,
        },
        ResolvedRef::SpellTarget(target) => Ref::Target {
            slot: spell_slot(cx, target)?,
            member: None,
        },
        ResolvedRef::EventObject(event) => Ref::EventObject {
            role: accounted_event_object(cx, event)?,
        },
        ResolvedRef::StepResult(result) => super::card_result::excluded_result(cx, result)?,
        ResolvedRef::AttachedTo(_) => Ref::AttachedTo,
        _ => return Err(operand("filter", "other:referent")),
    }))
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

/// CR 601.2c: the program slot an earlier paragraph of this spell bound
/// its target selection to.
fn spell_slot(
    cx: &StepCx<'_>,
    target: &crate::resolution::ResolvedRefSpellTarget,
) -> Result<u32, Failure> {
    let selection = target.selection.as_str();
    // An earlier paragraph's slots are out of this block's slot map; the
    // program's targets still carry its selection.
    cx.program
        .targets
        .iter()
        .find(|target| target.selection_id == selection)
        .map(|target| target.slot)
        .ok_or_else(|| operand("object", "target:unbound"))
}
