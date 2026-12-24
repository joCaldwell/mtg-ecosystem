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
use super::*;
use crate::compose::resolution_triggers::Watched;
use crate::compose::takes::Source;
use crate::references::{self, Resolved};
use crate::resolution::vocabulary::{PlayerRelation, RefEntry, ResolvedRef};

/// CR 115.1d, 608.2c: the announced target group a plural pronoun ("them",
/// "each of them") names, as the set of its members' slots; each member is
/// acted on while it is still a legal target (CR 608.2b). `None` when the
/// account's referent is not this program's target group.
pub(super) fn target_group(
    cx: &StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    if matches!(object, ast::ObjectRef::It(_)) {
        return Ok(None);
    }
    let Some(resolved) = references::object(object) else {
        return Ok(None);
    };
    let (selection, count) = match referent(&resolved) {
        Ok(ResolvedRef::Target(target)) if cx.floor.targets == 0 => (
            references::selection_of(target.slot),
            cx.program.target_group(),
        ),
        Ok(ResolvedRef::SpellTarget(target)) if target.plural => {
            let count = match cx.program.variable_target_count() {
                Some(kir::VariableTargetCount::X | kir::VariableTargetCount::Computed { .. }) => {
                    Some(1)
                }
                _ => cx.program.target_group(),
            };
            (Some(target.selection.clone()), count)
        }
        _ => return Ok(None),
    };
    let (Some(selection), Some(count)) = (selection, count) else {
        return Ok(None);
    };
    if cx
        .program
        .targets
        .first()
        .is_none_or(|t| t.selection_id != selection)
    {
        return Err(operand("object", "target:unbound"));
    }
    let slots: Vec<u32> = (0..count as u32).collect();
    for &slot in &slots {
        if !battlefield(&cx.program.targets[slot as usize].domain) {
            return Err(operand("object", "pronoun:nonpermanent_target"));
        }
        if moved(cx, object, Ref::Target { slot }) {
            return Err(operand("object", "pronoun:moved_target"));
        }
    }
    Ok(Some(SetExpr::Targets { slots }))
}

/// CR 603.2c, 608.2c: the members of the grouped event named by the account.
pub(super) fn event_members(object: &ast::ObjectRef) -> Result<Option<SetExpr>, Failure> {
    let Some(resolved) = references::object(object) else {
        return Ok(None);
    };
    let Ok(ResolvedRef::EventMembers(row)) = referent(&resolved) else {
        return Ok(None);
    };
    let role = crate::resolution::object_role(&row.role)
        .ok_or_else(|| operand("object", "event_members:unbound"))?;
    Ok(Some(SetExpr::EventMembers { role }))
}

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

/// CR 608.2c: "each of them" acts on all of them, and "each creature that had
/// a counter put on it this way" on what that step acted on.
pub(super) fn named_group(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    if let Some(all) = crate::operands::each_of(what) {
        if let Some(set) = target_group(cx, all)? {
            return Ok(Some(set));
        }
        if let Some(set) = pronoun(cx, all)? {
            return Ok(Some(set));
        }
    }
    card_result::given_counters(cx, what)
}

/// CR 301.5, 303.4, 608.2c: a battlefield "all"/"each" set whose printed
/// "attached to it" names the permanent the account resolved the pronoun
/// to, read as the set is. Any other set lowers unchanged.
pub(super) fn board_set(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    // CR 608.2c: "those creatures" of an enclosing choice.
    if let Some(chosen) = crate::operands::chosen_objects(what) {
        return Ok(chosen);
    }
    if let Some(set) = named_group(cx, what)? {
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
    let Some(host) = filter.attached_to.as_deref() else {
        return lower_board_set(what, cx.context, cx.x.is_none());
    };
    let ast::DamageHistoryPredicateSourceTo::ObjectRef(host) = host else {
        return Err(operand("filter", "attached_to:player"));
    };
    let host = permanent(cx, host)?;
    let mut plain = what.clone();
    match &mut plain {
        ast::ObjectRef::All(set) => set.filter.attached_to = None,
        ast::ObjectRef::Each(set) => set.filter.attached_to = None,
        _ => unreachable!("checked set shape"),
    }
    let SetExpr::Matching { zone, mut filter } =
        lower_board_set(&plain, cx.context, cx.x.is_none())?
    else {
        unreachable!("board set lowering always matches the battlefield");
    };
    filter.0.push(Atom::AttachedTo { host });
    Ok(SetExpr::Matching { zone, filter })
}

/// CR 608.2c: the object `object` names.
pub(super) fn resolve(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    convert(cx, object, false)
}

/// The object `object` names, wherever it is now, for a step that only reads
/// what it is.
pub(super) fn mentioned(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    convert(cx, object, true)
}

/// The permanent `object` names when a step acts on it. A cast spell, or a
/// card or spell target, is not a permanent (CR 110.1). An object an earlier
/// instruction of the mode moved is a new object, which the pronoun does not
/// name (CR 400.7).
pub(super) fn permanent(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    let resolved = convert(cx, object, true)?;
    // CR 110.1: a spell's source is the spell on the stack, not a permanent.
    if resolved == Ref::Source && cx.context == Context::Spell {
        return Err(operand("object", "pronoun:spell_source"));
    }
    // CR 400.7: an object that left the battlefield through the trigger
    // event is gone; only a move finds the object it became ([`successor`]).
    if let Ref::EventObject { role } = resolved
        && role.departed()
    {
        return Err(operand("object", "pronoun:departed_event"));
    }
    if let Ref::Target { slot } = resolved
        && !cx
            .program
            .targets
            .get(slot as usize)
            .is_some_and(|target| battlefield(&target.domain))
    {
        return Err(operand("object", "pronoun:nonpermanent_target"));
    }
    if moved(cx, object, resolved) {
        return Err(operand(
            "object",
            match resolved {
                Ref::Target { .. } => "pronoun:moved_target",
                _ => "pronoun:moved_object",
            },
        ));
    }
    Ok(resolved)
}

/// CR 603.7c: the permanent a created trigger's event names, by what its
/// creator holds of it.
pub(super) fn watched(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Watched, Failure> {
    if matches!(object, ast::ObjectRef::Target(_)) {
        let slot = super::targets::printed_target(cx, object, TargetRequirement::Permanent)?;
        return Ok(Watched::Taken(Source::Target(slot)));
    }
    Ok(match permanent(cx, object)? {
        Ref::Source => Watched::Source,
        Ref::Target { slot } => Watched::Taken(Source::Target(slot)),
        Ref::EventObject { role } => Watched::Taken(Source::Event(role)),
        Ref::Past {
            of: kir::Past::Kept { id },
            ..
        } if let Some(index) = (cx.program.instructions.iter())
            .position(|Instruction::Kernel { node, .. }| node.kept() == Some(id)) =>
        {
            Watched::Taken(Source::Step(index))
        }
        _ => return Err(operand("object", "watched")),
    })
}

/// CR 400.7: an earlier instruction of the mode moved `named`, so a
/// pronoun read now would name a new object. An "instead" alternative
/// lowers with its original set aside (CR 614.15), so the original is
/// never earlier. Nor is a sentence's own outcome earlier than what its
/// "otherwise" begins with (CR 608.2c): only one of them happens.
fn moved(cx: &StepCx<'_>, object: &ast::ObjectRef, named: Ref) -> bool {
    let other = references::path(object).and_then(|path| {
        let (sentence, _) = path.split_once("/otherwise/steps/0/")?;
        references::instruction_of(&format!("{sentence}/steps/0"))
    });
    let end = other.unwrap_or(cx.program.instructions.len());
    kir::references_moved_object(
        cx.program
            .instructions
            .get(cx.floor.instructions..end)
            .unwrap_or_default(),
        named,
    )
}

/// CR 110.2a, 400.3, 608.2c: the card in your graveyard a pronoun names,
/// as the announced target slot the account resolved it to, when a step
/// puts it onto the battlefield. `None` leaves any referent other than an
/// announced target to the move's own lowering. A target in another zone,
/// or in a graveyard that may not be yours, rejects: only your own card
/// enters under the control of the player putting it there with no printed
/// controller. A card an earlier instruction moved is a new object, which
/// the pronoun does not name (CR 400.7).
pub(super) fn own_graveyard_card(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<u32>, Failure> {
    if !matches!(object, ast::ObjectRef::It(_) | ast::ObjectRef::That(_)) {
        return Ok(None);
    }
    let Ok(Ref::Target { slot }) = convert(cx, object, true) else {
        return Ok(None);
    };
    match cx
        .program
        .targets
        .get(slot as usize)
        .map(|target| &target.domain)
    {
        Some(TargetDomain::OwnGraveyardCard | TargetDomain::OwnGraveyardCreatureCard) => {}
        Some(TargetDomain::GraveyardCard { .. } | TargetDomain::PlayerGraveyardCards { .. }) => {
            return Err(operand("object", "pronoun:graveyard_entry_owner"));
        }
        _ => return Err(operand("object", "pronoun:noncard_entry")),
    }
    if moved(cx, object, Ref::Target { slot }) {
        return Err(operand("object", "pronoun:moved_target"));
    }
    Ok(Some(slot))
}

/// CR 608.2c, 701.20a, 701.20e: the cards an earlier inspection of this
/// block looked at or revealed, when the account resolved the pronoun to
/// that step. They are read while they stay where they were inspected.
pub(super) fn inspected(object: &ast::ObjectRef) -> Option<SetExpr> {
    inspection(object).map(|(set, _)| set)
}

/// [`inspected`], with the player who owns those cards (CR 401.1, 402.1).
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
        let set = SetExpr::Revealed {
            var,
            filter: kir::Pred::default(),
            except: None,
        };
        (set, owner)
    })
}

/// The permanents an instruction acts on together: a board set, the source,
/// its host, "it", or one announced permanent or group of them.
pub(super) fn acted_on(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    if is_set(what) {
        return board_set(cx, what);
    }
    if crate::references::names_source(what) && cx.context != Context::Spell {
        return Ok(SetExpr::source());
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(SetExpr::One { object });
    }
    if let Some(group) = target_group(cx, what)? {
        return Ok(group);
    }
    if let Some(count) = cx.bind_optional_target_group(what)? {
        return Ok(SetExpr::Targets {
            slots: (0..count).collect(),
        });
    }
    match pronoun(cx, what)? {
        Some(pronoun) => Ok(pronoun),
        None => printed_set(cx, what, TargetRequirement::Permanent),
    }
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

/// CR 608.2c: the preceding damage instruction of this block, which alone can
/// supply an unqualified "this way", and the objects of `filter` it damaged,
/// read by the instruction now lowering, which runs right after it.
pub(super) fn damaged_members(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<Option<Pred>, Failure> {
    let previous = cx
        .program
        .instructions
        .get(cx.floor.instructions..)
        .and_then(<[Instruction]>::last)
        .filter(|i| i.source_block() == cx.source_block);
    if !matches!(
        previous.and_then(Instruction::verb),
        Some(Verb::Damage { .. })
    ) {
        return Ok(None);
    }
    let mut residual = filter.clone();
    residual.damage_history = None;
    let mut members = crate::operands::lower_declaration_filter(&residual)?;
    let damage = cx.program.instructions.len() - 1;
    let id = card_result::keep(cx, damage);
    members.0.insert(
        0,
        Atom::Is {
            object: Ref::kept(id, kir::StepRole::Objects),
        },
    );
    Ok(Some(members))
}

/// CR 608.2c, 603.7c: the permanent or set a pronoun names, those of an
/// earlier step included.
pub(super) fn pronoun(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    if let Some(set) = inspected(object) {
        return Ok(Some(set));
    }
    if let Some(set) = named::live(cx, object)? {
        return Ok(Some(set));
    }
    match object {
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => Ok(Some(SetExpr::One {
            object: permanent(cx, object)?,
        })),
        _ => Ok(None),
    }
}

/// CR 603.7c: the object of its creator's event, or the creator's permanent
/// target, that this created trigger's pronoun names, for an action on it.
pub(super) fn taken(cx: &StepCx<'_>, object: &ast::ObjectRef) -> Option<SetExpr> {
    let resolved = references::object(object)?;
    if let Ok(ResolvedRef::SourceSuccessor(_)) = referent(&resolved) {
        return cx.vars.takes.source_successor().map(SetExpr::kept);
    }
    if !matches!(object, ast::ObjectRef::It(_) | ast::ObjectRef::That(_)) {
        return None;
    }
    let id = match referent(&resolved).ok()? {
        ResolvedRef::Target(target) => {
            let (id, permanent) = taken_target(cx, target.slot)?;
            permanent.then_some(id)?
        }
        ResolvedRef::EventObject(row) => {
            let card = matches!(object, ast::ObjectRef::It(_)) || named::names_card(object);
            taken_event(cx, row, card)?
        }
        _ => return None,
    };
    Some(SetExpr::kept(id))
}

/// The entry of an event object this trigger's own event does not supply.
fn taken_event(
    cx: &StepCx<'_>,
    row: &crate::resolution::vocabulary::ResolvedRefEventObject,
    card: bool,
) -> Option<u32> {
    let role = crate::resolution::object_role(&row.role)?;
    if cx.event.supplies_object(role) {
        return None;
    }
    let role = cx.vars.takes.event(role, role.departed(), card)?;
    Some(cx.vars.takes.take(Source::Event(role)))
}

/// The entry of the creator's target in the account's slot `slot`, and
/// whether it is a permanent.
fn taken_target(cx: &StepCx<'_>, slot: i64) -> Option<(u32, bool)> {
    let selection = references::selection_of(slot)?;
    if cx.slots.contains_key(&selection) {
        return None;
    }
    let (slot, permanent) = cx.vars.takes.target(&selection)?;
    Some((cx.vars.takes.take(Source::Target(slot)), permanent))
}

/// CR 603.7c, 608.2h: the facts of what the creator's event or target was:
/// a permanent's as it last was, any other target's as its creator saw them.
fn taken_facts(cx: &StepCx<'_>, of: &ResolvedRef) -> Option<Ref> {
    let (id, permanent) = match of {
        ResolvedRef::Target(target) => taken_target(cx, target.slot)?,
        ResolvedRef::EventObject(row) => (taken_event(cx, row, false)?, true),
        _ => return None,
    };
    Some(Ref::Past {
        of: kir::Past::Kept { id },
        role: kir::StepRole::Objects,
        side: permanent.then_some(kir::Side::Was),
    })
}

/// CR 400.7e: a trigger for an object moving from the battlefield to a
/// public zone finds the new object it became there. A move of the event
/// object (the source included) acts on that successor, when the event
/// supplies one (a death, CR 700.4) and the move takes it on from its public
/// zone: to exile, its owner's hand, graveyard, library or the battlefield (CR
/// 603.6c: found only in the zone it first went to). The operand must name
/// the card ("it", "that card", "this card"); "that creature" names the
/// permanent, which no longer exists. `None` leaves every other operand to
/// the move's own lowering.
pub(super) fn successor(
    cx: &StepCx<'_>,
    object: &ast::ObjectRef,
    to: &Destination,
) -> Result<Option<Ref>, Failure> {
    // CR 400.7f, 603.6e: the account bound an Aura's host-departure
    // mention of itself to the card it became in its owner's graveyard.
    if let Some(resolved) = references::object(object)
        && let Ok(ResolvedRef::SourceSuccessor(_)) = referent(&resolved)
    {
        return Ok(Some(Ref::SourceSuccessor));
    }
    let names_card = match object {
        ast::ObjectRef::It(_) => true,
        ast::ObjectRef::That(that) => that.filter.cls == Some(ast::ObjectFilterCls::Card),
        ast::ObjectRef::This(this) => this.noun == "card",
        _ => return Ok(None),
    };
    let Some(resolved) = references::object(object) else {
        return Ok(None);
    };
    let Ok(ResolvedRef::EventObject(row)) = referent(&resolved) else {
        return Ok(None);
    };
    // CR 603.7c: a delayed ability reads the successor it took.
    if taken(cx, object).is_some() {
        return Ok(None);
    }
    let role = accounted_event_object(cx, row)?;
    if !role.departed() {
        return Ok(None);
    }
    if !matches!(
        role,
        kir::EventObjectRole::Died | kir::EventObjectRole::LeftBattlefield
    ) || !cx
        .event
        .supplies_object(kir::EventObjectRole::ZoneChangeSuccessor)
    {
        return Err(operand("object", "successor:event"));
    }
    if !names_card {
        return Err(operand("object", "successor:noun"));
    }
    if !matches!(
        to,
        Destination::Exile { .. }
            | Destination::OwnerHand
            | Destination::OwnerGraveyard
            | Destination::Library { .. }
            | Destination::Battlefield { .. }
    ) {
        return Err(operand("destination", "successor"));
    }
    let successor = Ref::EventObject {
        role: kir::EventObjectRole::ZoneChangeSuccessor,
    };
    Ok(Some(successor))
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
    match convert(cx, object, false)? {
        resolved @ Ref::Target { slot } => {
            if !cx
                .program
                .targets
                .get(slot as usize)
                .is_some_and(|target| battlefield(&target.domain))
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
            ResolvedRef::Target(target) => Ok(PlayerExpr::target(slot(cx, target.slot)?)),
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
    if let Some(taken) = taken_facts(cx, of) {
        return Ok(taken);
    }
    Ok(match of {
        ResolvedRef::Source(_) => Ref::Source,
        ResolvedRef::Target(target) => Ref::Target {
            slot: slot(cx, target.slot)?,
        },
        ResolvedRef::SpellTarget(target) => Ref::Target {
            slot: spell_slot(cx, target)?,
        },
        ResolvedRef::AttachedTo(_) => Ref::AttachedTo,
        ResolvedRef::SourceSuccessor(_) => Ref::SourceSuccessor,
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

fn convert(cx: &mut StepCx<'_>, object: &ast::ObjectRef, acting: bool) -> Result<Ref, Failure> {
    let Some(resolved) = references::object(object) else {
        return Err(operand("object", "unresolved"));
    };
    let reference = referent(&resolved)?;
    if !acting && let Some(taken) = taken_facts(cx, reference) {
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
        },
        ResolvedRef::SpellTarget(target) => Ref::Target {
            slot: spell_slot(cx, target)?,
        },
        ResolvedRef::AttachedTo(_) => Ref::AttachedTo,
        ResolvedRef::SourceSuccessor(_) => Ref::SourceSuccessor,
        ResolvedRef::EventObject(object) => {
            let role = accounted_event_object(cx, object)?;
            // CR 110.1: a permanent action never acts on a spell.
            if acting && role == kir::EventObjectRole::CastSpell {
                return Err(operand("object", "pronoun:nonpermanent_event"));
            }
            Ref::EventObject { role }
        }
        // CR 110.1: nor on a spell or ability.
        ResolvedRef::EventStackObject(_) if !acting => Ref::EventStackObject,
        ResolvedRef::StepResult(result) => match acting {
            true => named::one(cx, result)?,
            false => named::facts(cx, result, named::names_card(object))?,
        }
        .ok_or_else(|| operand("object", "step_result"))?,
        // CR 608.2h: the member its instruction is being performed for.
        ResolvedRef::BoundVar(bound) => bound_ref(cx, bound)?,
        ResolvedRef::Controller(_)
        | ResolvedRef::EventMembers(_)
        | ResolvedRef::EventStackObject(_)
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
        },
        ResolvedRef::SpellTarget(target) => Ref::Target {
            slot: spell_slot(cx, target)?,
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
    if target.plural {
        return Err(operand("object", "target:plural"));
    }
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

/// CR 110.1: a target in this domain is a permanent.
fn battlefield(domain: &TargetDomain) -> bool {
    matches!(
        domain,
        TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
    )
}
