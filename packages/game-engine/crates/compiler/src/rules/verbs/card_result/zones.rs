//! Card-zone and battlefield result queries (exiled, public, captured, recipient, counter sets).

use super::super::{
    Failure, Instruction, PlayerExpr, Ref, SetExpr, StepCx, Verb, ast, kir, named, operand,
    present_fields, selection,
};
use super::{Arrival, Did, action_of, bare_card_filter, keep, link, producer, reached, this_way};
use crate::compose::turn_facts::happened;

use ast::ObjectRelationEventResultEvent as Event;

/// The one earlier instruction of this block that exiled cards.
fn exile_producer(cx: &StepCx<'_>) -> Result<usize, Failure> {
    let instructions = &cx.program.instructions;
    let start = cx.floor.instructions;
    let base = instructions[start..]
        .iter()
        .rposition(|instruction| instruction.source_block() != cx.source_block)
        .map_or(start, |index| start + index + 1);
    let nodes = (instructions[base..].iter()).map(|Instruction::Kernel { node, .. }| node);
    Ok(base + producer(nodes, Did::Event(Event::Exile))?)
}

/// CR 400.7j, 406.2, 608.2c: the cards an earlier step of the block exiled
/// that are in exile still, and whose they are when they came from one
/// player's library: "the exiled cards that weren't cast this way", or "the
/// rest" once some were cast. `None` for any other object.
pub(in super::super) fn exiled_cards(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<(SetExpr, Option<PlayerExpr>)>, Failure> {
    let exiled = |set: &SetExpr| {
        matches!(
            set,
            SetExpr::Past {
                of: kir::Past::Step { .. },
                reached: Some(kir::ZoneExpr::Exile),
                ..
            }
        )
    };
    if let Some(pool) = crate::references::rest_of(what) {
        let Some(exile) = named::instruction(cx, &pool) else {
            return Ok(None);
        };
        let Some(Verb::Play { permit }) =
            (cx.program.instructions.last()).and_then(Instruction::verb)
        else {
            return Ok(None);
        };
        let Instruction::Kernel { node, .. } = &cx.program.instructions[exile];
        let of_it = permit.cards.kept_id().is_some() && permit.cards.kept_id() == node.kept();
        let owner = named::library_owner(node).cloned();
        let left = of_it && exiled(&permit.cards);
        return Ok(left.then(|| (reached(keep(cx, exile), kir::ZoneExpr::Exile), owner)));
    }
    if let ast::ObjectRef::All(all) = what {
        let Some((set, filter, owner)) = public_cards(cx, &all.filter)? else {
            return Ok(None);
        };
        if !exiled(&set) || owner.is_none() {
            return Ok(None);
        }
        let filter = cx.cards(&filter)?;
        return Ok(Some((selection::matching(set, filter), owner)));
    }
    if named::plural(what) != Some(true) {
        return Ok(None);
    }
    let Some(found) = named::earlier(cx, what)?.filter(|found| found.owner.is_some()) else {
        return Ok(None);
    };
    let set = named::acted(cx, &found)?;
    Ok(exiled(&set).then_some((set, found.owner)))
}

/// CR 406.2, 608.2c: "each player puts ... all cards they exiled this way":
/// the cards still in exile that this block's one exile moved there, when
/// "they" names `who` and that exile was "each player" exiling their own
/// cards. `None` when `filter` is not that mention.
pub(in super::super) fn exiled_by_each(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    filter: &ast::ObjectFilter,
) -> Result<Option<SetExpr>, Failure> {
    use ast::ObjectRelationEventResultEvent::Exile;
    use ast::ObjectRelationEventResultScope::ThisWay;

    let Some(ast::ObjectRelation::EventResult(relation)) = filter.relation.as_deref() else {
        return Ok(None);
    };
    let (Exile, ThisWay, Some(they), None) = (
        relation.event,
        relation.scope,
        relation.who.as_deref(),
        &relation.period,
    ) else {
        return Ok(None);
    };
    let same = matches!(who, ast::PlayerRef::EachPlayer(_))
        && crate::references::player(they)
            .zip(crate::references::player_path(who))
            .is_some_and(|(they, who)| they.names_member(&who));
    if !same || present_fields(filter) != ["cls", "relation"] {
        return Err(operand("this_way", "who"));
    }
    let index = exile_producer(cx)?;
    let id = crate::references::each_player_performs(index)
        .then(|| keep(cx, index))
        .ok_or_else(|| operand("this_way", "who"))?;
    Ok(Some(reached(id, kir::ZoneExpr::Exile)))
}

/// CR 608.2h: the lexical pool counted at the account's operand.
pub(in super::super) fn counted_group(cx: &StepCx<'_>, object: &ast::ObjectRef) -> Option<SetExpr> {
    use crate::resolution::{Past, RefEntry, ResolvedRef};
    let RefEntry::Ref(row) = crate::references::object(object)?.entry else {
        return None;
    };
    let ResolvedRef::Past(Past::Group(at)) = *row.r#ref else {
        return None;
    };
    Some(SetExpr::Pool {
        pool: Ref::BoundVar {
            id: cx.vars.named(&at)?,
        },
    })
}

/// CR 207.2c, 611.2c: a later paragraph can read a whole continuous
/// capture.
pub(in super::super) fn linked_capture(
    cx: &mut StepCx<'_>,
    resolved: Option<crate::references::Resolved>,
) -> Option<SetExpr> {
    use crate::resolution::{Past, RefEntry, ResolvedRef};
    let RefEntry::Ref(row) = resolved?.entry else {
        return None;
    };
    let ResolvedRef::Past(Past::Linked { block, of }) = *row.r#ref else {
        return None;
    };
    let producer = cx.program.instructions.first()?;
    let captured = matches!(*of, Past::Group(at) if at == "/effects/0/steps/0/what")
        && block == producer.source_block() as usize
        && producer.source_block() < cx.source_block
        && matches!(
            producer.verb(),
            Some(Verb::Continuous(kir::Lasting {
                hold: kir::Fixed {
                    what: SetExpr::Matching {
                        zone: kir::ZoneExpr::Battlefield,
                        ..
                    },
                    ..
                },
                ..
            }))
        );
    captured.then(|| SetExpr::kept(keep(cx, 0)))
}

/// CR 611.2c, 608.2c: a grant's "they" ("They gain haste until end of
/// turn") names the objects of the step the block account resolved it to:
/// the set a continuous effect captured, or the live objects of a step.
/// `None` when the account resolved it to anything else.
pub(in super::super) fn recipient_result(
    cx: &mut StepCx<'_>,
    what: &ast::EffectGainAbilitiesWhat,
) -> Result<Option<SetExpr>, Failure> {
    use crate::resolution::vocabulary::{RefEntry, ResolvedRef};

    if let Some(set) = linked_capture(cx, crate::references::recipient(what)) {
        return Ok(Some(set));
    }
    let Some(resolved) = crate::references::recipient(what) else {
        return Ok(None);
    };
    if let RefEntry::Ref(entry) = &resolved.entry
        && let ResolvedRef::Target(target) = &*entry.r#ref
    {
        return match acted_targets(cx, target.slot) {
            Some(set) => Ok(Some(set)),
            None => super::referent::together(cx, &entry.r#ref).map(Some),
        };
    }
    if let RefEntry::Ref(entry) = &resolved.entry
        && let ResolvedRef::Past(crate::resolution::vocabulary::Past::Event { .. }) = &*entry.r#ref
    {
        return super::referent::together(cx, &entry.r#ref).map(Some);
    }
    named::recipients(cx, what)
}

/// CR 608.2c: "they" resolved to an announced target names the announced
/// set the block's previous instruction acted on ("put a +1/+1 counter on
/// each of up to two target creatures. They gain trample").
fn acted_targets(cx: &StepCx<'_>, slot: i64) -> Option<SetExpr> {
    let selection = crate::references::selection_of(slot)?;
    let slot = *cx.slots.get(&selection)?;
    let last = cx.program.instructions.last()?;
    if last.source_block() != cx.source_block {
        return None;
    }
    let set = last.verb()?.acted_set()?;
    let names = match set {
        SetExpr::One {
            object: Ref::Target { slot: at, .. },
        } => *at == slot,
        SetExpr::Targets { slots } => slots.contains(&slot),
        _ => false,
    };
    names.then(|| set.clone())
}

/// CR 608.2c: "destroy all other creatures" after token creation excludes
/// every object that step recorded (the account's antecedent `result`).
pub(in super::super) fn excluded_result(
    cx: &mut StepCx<'_>,
    result: &crate::resolution::vocabulary::Past,
) -> Result<Ref, Failure> {
    if let Some(chosen) = crate::operands::chosen_result(result, false) {
        return Ok(chosen);
    }
    let found = named::step(cx, result).ok_or_else(|| operand("filter", "other:step_result"))?;
    // CR 608.2c: "another" after each player sacrificed is other than yours.
    if let Some(Verb::Sacrifice { player, .. }) = found.verb(cx)
        && !player.names_one()
    {
        return Err(operand("filter", "other:each_players"));
    }
    Ok(Ref::kept(found.name(cx), kir::StepRole::Objects))
}

/// CR 400.7j, 608.2c, 701.17c: the cards an earlier step of the block put in
/// a public zone, which "from among them" or "this way" in `filter` names,
/// each still there, the filter without that mention, and whose they are when
/// they are all one player's. `None` when it names no such step.
pub(in super::super) fn public_cards(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<Option<(SetExpr, ast::ObjectFilter, Option<PlayerExpr>)>, Failure> {
    use ast::ZoneRefOwner as Owner;
    // CR 607.2a: "a [filter] card exiled with this".
    if crate::operands::exiled_with_this(filter) {
        let yours = filter.own == Some(ast::ObjectFilterOwn::You);
        let mut plain = filter.clone();
        plain.relation = None;
        plain.types = None;
        plain.all_of = None;
        plain.permanent = None;
        plain.own = None;
        plain.other = None;
        let owner = yours.then(|| PlayerExpr::you(cx.context));
        return Ok(Some((cx.set(filter, None)?, plain, owner)));
    }
    let mut rest = filter.clone();
    // CR 614.6: a card a replacement sent elsewhere isn't there.
    let (mut reached, mut in_yours) = (None, false);
    let (index, id, supply) = if let Some(among) = rest.from_among.take() {
        match *among {
            ast::ObjectRef::Related(related) => {
                let mut printed = (*related.filter).clone();
                printed.relation = Some(related.relation.clone());
                // "The milled cards" are those milled this way.
                if let Some(ast::ObjectRelation::EventResult(event)) =
                    printed.relation.as_deref_mut()
                {
                    event.scope = ast::ObjectRelationEventResultScope::ThisWay;
                }
                let Some(way) = this_way(&printed)?.filter(|way| way.who.is_none()) else {
                    return Ok(None);
                };
                if !bare_card_filter(&way.filter) || way.reached.is_some() {
                    return Err(reject_pool());
                }
                let (index, id) = link(cx, way.did)?;
                (index, id, named::supply(&cx.program.instructions, index))
            }
            _ => {
                let among = filter.from_among.as_deref().expect("taken above");
                let cards = pool_cards(cx, among)?;
                return Ok(cards.map(|(set, owner)| (set, rest, owner)));
            }
        }
    } else {
        let Some(way) = this_way(filter)?.filter(|way| way.who.is_none()) else {
            return Ok(None);
        };
        (reached, in_yours) = match way.reached {
            None => (None, false),
            Some(Arrival::Graveyard(Owner::Any)) => (Some(kir::ZoneExpr::Graveyards), false),
            Some(Arrival::Graveyard(Owner::Your)) => {
                let of = PlayerExpr::you(cx.context);
                (Some(kir::ZoneExpr::Graveyard { of }), true)
            }
            _ => return Ok(None),
        };
        let (index, id) = link(cx, way.did)?;
        rest = way.filter;
        (index, id, named::supply(&cx.program.instructions, index))
    };
    let (mut set, whose) = still_there(cx, index, id, supply)?;
    if let (
        SetExpr::Past {
            of: kir::Past::Step { .. },
            reached: at,
            ..
        },
        Some(zone),
    ) = (&mut set, reached)
    {
        *at = Some(zone);
    }
    // CR 601.2a: a card cast from exile has left it.
    if matches!(
        &set,
        SetExpr::Past {
            reached: Some(kir::ZoneExpr::Exile),
            ..
        }
    ) {
        let said = rest.happened.take().into_iter().flatten();
        let said: Vec<_> = (said.filter(|said| !happened::uncast_this_way(said))).collect();
        rest.happened = (!said.is_empty()).then_some(said);
    }
    let owner = match in_yours {
        true => Some(PlayerExpr::you(cx.context)),
        false => whose,
    };
    Ok(Some((set, rest, owner)))
}

/// CR 400.7j, 608.2c: the cards the earlier step that `among` ("them", "the
/// milled cards") names put in a public zone, each still there, and whose they
/// are when they are all one player's. `None` when it names no such step.
pub(in super::super) fn pool_cards(
    cx: &mut StepCx<'_>,
    among: &ast::ObjectRef,
) -> Result<Option<(SetExpr, Option<PlayerExpr>)>, Failure> {
    let Some(found) = named::earlier(cx, among)? else {
        return Ok(None);
    };
    let id = found.name(cx);
    let index = (cx.program.instructions.iter())
        .position(|Instruction::Kernel { node, .. }| node.kept() == Some(id))
        .ok_or_else(reject_pool)?;
    let supply = named::supply(&cx.program.instructions, index);
    still_there(cx, index, id, supply).map(Some)
}

fn still_there(
    cx: &StepCx<'_>,
    index: usize,
    id: u32,
    supply: Option<kir::Supply>,
) -> Result<(SetExpr, Option<PlayerExpr>), Failure> {
    let supply = supply
        .filter(|supply| {
            matches!(
                supply.home,
                kir::Home::Public | kir::Home::Reached(kir::ZoneExpr::Exile)
            )
        })
        .ok_or_else(reject_pool)?;
    let set = supply.live(id).ok_or_else(reject_pool)?;
    let owner = match action_of(cx, index) {
        Verb::Mill { player, .. }
        | Verb::Discard { player, .. }
        | Verb::ExileLibraryTop { player, .. } => Some(player.clone()),
        _ => None,
    };
    Ok((set, owner.filter(|owner| !owner.is_group())))
}

/// CR 608.2c: the objects "all" or "each ... this way" names, to act on: the
/// permanents a step gave counters or damage, or the cards it put in a
/// public zone. `None` for any other set.
pub(in super::super) fn set_this_way(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    let filter = match what {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        _ => return Ok(None),
    };
    if let Some(set) = given_counters(cx, what)? {
        return Ok(Some(set));
    }
    if let Some(way) = this_way(filter)?.filter(|way| way.did == Did::Damage) {
        let hit = cx.permanents(&way.filter, None)?;
        let (_, id) = link(cx, way.did)?;
        return Ok(Some(selection::matching(SetExpr::kept(id), hit)));
    }
    let Some((set, filter, _)) = public_cards(cx, filter)? else {
        return Ok(None);
    };
    let filter = cx.cards(&filter)?;
    Ok(Some(selection::matching(set, filter)))
}

fn reject_pool() -> Failure {
    operand("result", "from_among")
}

/// CR 122.6, 608.2c: "each creature that had a [kind] counter put on it this
/// way": the permanents the block's one placement of that kind put any on.
/// `None` for any other set.
fn given_counters(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Option<SetExpr>, Failure> {
    let ast::ObjectRef::Each(set) = what else {
        return Ok(None);
    };
    let Some(ast::ObjectRelation::CountersPut(relation)) = set.filter.relation.as_deref() else {
        return Ok(None);
    };
    let ast::ObjectRelationCountersPutCounter::CounterSpec(counter) = &*relation.counter else {
        return Ok(None);
    };
    let refused = || operand("filter", "relation:counters-put");
    if relation.period.is_some()
        || relation.who.is_some()
        || present_fields(&set.filter) != ["types", "relation"]
        || set.filter.types.as_deref() != Some(&["creature".to_owned()])
    {
        return Err(refused());
    }
    let kind = crate::operands::object_counter_kind(&counter.r#type)?;
    let (index, id) = link(cx, Did::Counters { put: true })?;
    let Verb::PutCounters { parts } = action_of(cx, index) else {
        return Err(refused());
    };
    let creatures = |set: &SetExpr| match set {
        SetExpr::One {
            object: Ref::Target { slot, .. },
        } => {
            (cx.program.targets[*slot as usize].things.iter()).all(|kind| kind.is.only_creatures())
        }
        SetExpr::Matching { filter, .. } => filter.only_creatures(),
        _ => false,
    };
    match parts.as_slice() {
        [part] if part.counter.named() == Some(&kind) && creatures(&part.on) => {
            Ok(Some(SetExpr::kept(id)))
        }
        _ => Err(refused()),
    }
}
