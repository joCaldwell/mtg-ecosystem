//! CR 608.2c, 608.2h, 701.9c, 701.17c: what a printed "discarded/milled/
//! exiled/returned/destroyed this way" and an amount read of an earlier step
//! of the block, by the name of its record. "Drawn this way" reads only the
//! number drawn (CR 121.2, 400.2). A mention of the objects themselves is
//! lowered by [`super::named`].
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// An unqualified mention of a card, with no characteristic or relation.
pub(super) fn bare_card_filter(filter: &ast::ObjectFilter) -> bool {
    filter.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(filter) == ["cls"]
}

/// An unqualified mention of a permanent or of a creature.
fn bare_permanent_filter(filter: &ast::ObjectFilter) -> bool {
    match crate::operands::present_fields(filter).as_slice() {
        ["cls"] => filter.cls == Some(ast::ObjectFilterCls::Permanent),
        ["types"] => matches!(filter.types.as_deref(), Some([kind]) if kind == "creature"),
        _ => false,
    }
}

/// A direct result mention, classified by printed number and noun.
pub(crate) fn movement_mention(object: &ast::ObjectRef, zone: &kir::ZoneExpr) -> Option<bool> {
    use ast::ObjectRefCopyResultNumber::Plural;
    use ast::ObjectRelationEventResultEvent::Exile;
    use ast::ObjectRelationEventResultScope::{Contextual, ThisWay};

    match object {
        ast::ObjectRef::It(_) => Some(false),
        ast::ObjectRef::Them(_) => Some(true),
        ast::ObjectRef::That(mention)
            if *zone == kir::ZoneExpr::Exile && bare_card_filter(&mention.filter) =>
        {
            Some(mention.plural.is_some())
        }
        // CR 110.1: the new permanent ("that permanent", "those creatures").
        ast::ObjectRef::That(mention)
            if *zone == kir::ZoneExpr::Battlefield && bare_permanent_filter(&mention.filter) =>
        {
            Some(mention.plural.is_some())
        }
        ast::ObjectRef::Related(mention)
            if *zone == kir::ZoneExpr::Exile
                && matches!(&*mention.relation, ast::ObjectRelation::EventResult(event)
                    if event.event == Exile && matches!(event.scope, Contextual | ThisWay)
                        && event.who.is_none() && event.period.is_none())
                && bare_card_filter(&mention.filter) =>
        {
            Some(mention.number == Plural)
        }
        _ => None,
    }
}

/// CR 608.2c: the name of the instruction at `index`, whose result the step
/// now lowering reads: given now if it has none.
pub(crate) fn keep(cx: &mut StepCx<'_>, index: usize) -> u32 {
    let free = cx.free_name();
    let Instruction::Kernel { node, .. } = &mut cx.program.instructions[index];
    node.kept().unwrap_or_else(|| {
        let step = std::mem::replace(node, kir::Node::Seq(Vec::new()));
        *node = step.keep(free);
        free
    })
}

/// The live objects of the entry `id` that reached `zone`.
pub(super) fn reached(id: u32, zone: kir::ZoneExpr) -> SetExpr {
    SetExpr::Past {
        of: kir::Past::Kept { id },
        reached: Some(zone),
        filter: Pred::default(),
    }
}

/// The objects of the entry `id` that match `filter`, as they were (CR
/// 608.2i), and reached `destination`.
fn matching(id: u32, filter: Pred, destination: Option<kir::ZoneExpr>) -> SetExpr {
    SetExpr::Past {
        of: kir::Past::Kept { id },
        reached: destination,
        filter,
    }
}

/// The step result the block account resolved `object` to.
pub(super) fn account_step_result(
    object: &ast::ObjectRef,
) -> Option<crate::resolution::vocabulary::ResolvedRefStepResult> {
    crate::references::step_result(object)
}

/// The one earlier instruction of this block that exiled cards.
fn exile_producer(cx: &StepCx<'_>) -> Result<usize, Failure> {
    let instructions = &cx.program.instructions;
    let start = cx.floor.instructions;
    let base = instructions[start..]
        .iter()
        .rposition(|instruction| instruction.source_block() != cx.source_block)
        .map_or(start, |index| start + index + 1);
    let nodes = (instructions[base..].iter()).map(|Instruction::Kernel { node, .. }| node);
    Ok(base + producer(nodes, ResultFamily::Exile)?)
}

/// CR 406.2, 608.2c: the cards this block's one exile put in exile that a
/// cast among them left there ("the rest", "the exiled cards that weren't
/// cast this way"), and whether they came from your own library. The cast
/// is the step lowered just before, and names that exile. `None` for any
/// other object.
pub(super) fn uncast_exiled(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<(SetExpr, bool)>, Failure> {
    if crate::references::remainder(what).is_none() && !exile::uncast_cards(what) {
        return Ok(None);
    }
    let Some((index, last)) = cx.program.instructions.iter().enumerate().next_back() else {
        return Ok(None);
    };
    if index < cx.floor.instructions || last.source_block() != cx.source_block {
        return Ok(None);
    }
    let Some(Verb::Play {
        what:
            SetExpr::Past {
                of: kir::Past::Kept { id },
                reached: Some(kir::ZoneExpr::Exile),
                ..
            },
        ..
    }) = last.verb()
    else {
        return Ok(None);
    };
    let Some(exile) = (cx.program.instructions.iter())
        .position(|Instruction::Kernel { node, .. }| node.kept() == Some(*id))
    else {
        return Ok(None);
    };
    // "This way" and "the rest" name every card exiled, so the cast's exile
    // must be the block's only one.
    let mut exiles = 0;
    for Instruction::Kernel { node, source_block } in
        &cx.program.instructions[cx.floor.instructions..]
    {
        if *source_block == cx.source_block {
            kir::visit_verbs(node, &mut |verb| {
                exiles += usize::from(ResultFamily::Exile.produces(verb));
            });
        }
    }
    if exiles != 1 {
        return Err(operand("result", "ambiguous_event_result"));
    }
    let own = matches!(
        cx.program.instructions[exile].verb(),
        Some(Verb::ExileLibraryTop { player, .. }) if player.is_you()
    );
    let id = keep(cx, exile);
    Ok(Some((reached(id, kir::ZoneExpr::Exile), own)))
}

/// CR 406.2, 608.2c: "each player puts ... all cards they exiled this way":
/// the cards still in exile that this block's one exile moved there, when
/// "they" names `who` and that exile was "each player" exiling their own
/// cards. `None` when `filter` is not that mention.
pub(super) fn exiled_by_each(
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
        return Err(operand("result", "qualified_event_result"));
    }
    let index = exile_producer(cx)?;
    let id = crate::references::each_player_performs(index)
        .then(|| keep(cx, index))
        .ok_or_else(|| operand("result", "qualified_event_result"))?;
    Ok(Some(reached(id, kir::ZoneExpr::Exile)))
}

/// CR 608.2h: the lexical pool counted at the account's operand.
pub(super) fn counted_group(cx: &StepCx<'_>, object: &ast::ObjectRef) -> Option<SetExpr> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};
    let RefEntry::Ref(row) = crate::references::object(object)?.entry else {
        return None;
    };
    let ResolvedRef::StepResult(result) = *row.r#ref else {
        return None;
    };
    if result.role != StepResultRole::Group {
        return None;
    }
    Some(SetExpr::Pool {
        pool: Ref::BoundVar {
            id: cx.vars.named(&result.step)?,
        },
    })
}

/// CR 207.2c, 611.2c: a later paragraph can read a whole continuous
/// capture.
pub(super) fn linked_capture(
    cx: &mut StepCx<'_>,
    resolved: Option<crate::references::Resolved>,
) -> Option<SetExpr> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};
    let RefEntry::Ref(row) = resolved?.entry else {
        return None;
    };
    let ResolvedRef::LinkedResult(link) = *row.r#ref else {
        return None;
    };
    let producer = cx.program.instructions.first()?;
    let captured = link.role == StepResultRole::Group
        && link.step == "/effects/0/steps/0/what"
        && link.block == i64::from(producer.source_block())
        && producer.source_block() < cx.source_block
        && matches!(
            producer.verb(),
            Some(Verb::Continuous {
                what: SetExpr::Matching {
                    zone: kir::ZoneExpr::Battlefield,
                    ..
                },
                ..
            })
        );
    captured.then(|| SetExpr::kept(keep(cx, 0)))
}

/// CR 611.2c, 608.2c: a grant's "they" ("They gain haste until end of
/// turn") names the objects of the step the block account resolved it to:
/// the set a continuous effect captured, or the live objects of a step.
/// `None` when the account resolved it to anything else.
pub(super) fn recipient_result(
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
        return Ok(acted_targets(cx, target.slot));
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
            object: Ref::Target { slot: at },
        } => *at == slot,
        SetExpr::Targets { slots } => slots.contains(&slot),
        _ => false,
    };
    names.then(|| set.clone())
}

/// CR 608.2c: "destroy all other creatures" after token creation excludes
/// every object that step recorded (the account's antecedent `result`).
pub(super) fn excluded_result(
    cx: &mut StepCx<'_>,
    result: &crate::resolution::vocabulary::ResolvedRefStepResult,
) -> Result<Ref, Failure> {
    let found = named::step(cx, result).ok_or_else(|| operand("filter", "other:step_result"))?;
    Ok(Ref::kept(keep(cx, found.index), kir::StepRole::Objects))
}

/// The action whose result a printed "this way" names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResultFamily {
    Draw,
    Discard,
    Mill,
    /// CR 406.2: a move to exile.
    Exile,
    /// CR 400.3: a move to a hand or onto the battlefield.
    Return,
    /// CR 701.8a: the permanents a destruction moved off the battlefield.
    Destroy,
    /// CR 701.21a.
    Sacrifice,
    /// CR 122.1, 609.3.
    RemoveCounters,
}

impl ResultFamily {
    fn produces(self, verb: &Verb) -> bool {
        match (self, verb) {
            (Self::Draw, Verb::Draw { .. }) => true,
            (Self::Discard, Verb::Discard { .. }) | (Self::Mill, Verb::Mill { .. }) => true,
            (
                Self::Exile,
                // CR 406.3a: cards exiled face down have nothing to read.
                Verb::Move {
                    to:
                        Destination::Exile {
                            face_down: false, ..
                        },
                    ..
                },
            ) => verb.is_evaluated(),
            (Self::Exile, Verb::ExileLibraryTop { .. })
            | (Self::Destroy, Verb::Destroy { .. })
            | (Self::Sacrifice, Verb::Sacrifice { .. })
            | (Self::RemoveCounters, Verb::RemoveCounters { .. }) => true,
            (
                Self::Return,
                Verb::Move {
                    to: Destination::OwnerHand | Destination::Battlefield { .. },
                    ..
                },
            ) => verb.is_evaluated(),
            _ => false,
        }
    }
}

/// The action a printed "this way" names, and the filter without it. A
/// different relation is handled by its own operand lowerer.
fn this_way(
    filter: &ast::ObjectFilter,
) -> Result<Option<(ResultFamily, ast::ObjectFilter)>, Failure> {
    use ast::ObjectRelationEventResultEvent as Event;
    let Some(ast::ObjectRelation::EventResult(relation)) = filter.relation.as_deref() else {
        return Ok(None);
    };
    let family = match relation.event {
        Event::Discard => ResultFamily::Discard,
        Event::Mill => ResultFamily::Mill,
        // Another exile or return relation ("the exiled card", "cards
        // exiled with") belongs to its own lowerer.
        Event::Exile | Event::Return
            if relation.scope != ast::ObjectRelationEventResultScope::ThisWay =>
        {
            return Ok(None);
        }
        Event::Exile => ResultFamily::Exile,
        Event::Return => ResultFamily::Return,
        Event::Destroy => ResultFamily::Destroy,
        Event::Sacrifice => ResultFamily::Sacrifice,
        _ => return Ok(None),
    };
    if relation.scope != ast::ObjectRelationEventResultScope::ThisWay
        || relation.who.is_some()
        || relation.period.is_some()
    {
        return Err(operand("result", "qualified_event_result"));
    }
    let mut filter = filter.clone();
    filter.relation = None;
    Ok(Some((family, filter)))
}

/// Read the printed relation, leaving the same card predicate shared by
/// library and other public result reads.
pub(crate) fn card_result(
    filter: &ast::ObjectFilter,
    context: Context,
) -> Result<Option<(ResultFamily, Pred)>, Failure> {
    let Some((family, filter)) = this_way(filter)? else {
        return Ok(None);
    };
    // CR 608.2h: a permanent that left the battlefield is read as it last
    // existed there, so its filter is a permanent's.
    let filter = match family {
        ResultFamily::Destroy | ResultFamily::Sacrifice => {
            crate::operands::lower_permanent_filter(&filter, &PlayerExpr::you(context))?
        }
        _ => crate::operands::lower_card_filter(&filter)?,
    };
    Ok(Some((family, filter)))
}

/// Select one direct producer in the same written sequence. Where any
/// competing action appears in a nested node, refuse to guess which result
/// the phrase links to.
pub(crate) fn producer<'a>(
    nodes: impl IntoIterator<Item = &'a kir::Node>,
    family: ResultFamily,
) -> Result<usize, Failure> {
    let is_family = |verb: &Verb| family.produces(verb);
    let mut producer = None;
    for (index, node) in nodes.into_iter().enumerate() {
        let mut count = 0;
        kir::visit_verbs(node, &mut |verb| count += usize::from(is_family(verb)));
        // CR 608.2d: declining a direct destruction leaves no result.
        let action = match (family, node.unnamed()) {
            (ResultFamily::Destroy, kir::Node::Optional { node, .. }) => node.as_ref(),
            (_, node) => node,
        };
        if count > 0
            && (count != 1
                || !action.verb().is_some_and(is_family)
                || producer.replace(index).is_some())
        {
            return Err(operand("result", "ambiguous_event_result"));
        }
    }
    producer.ok_or_else(|| operand("result", "unbound_event_result"))
}

/// CR 109.4, 608.2h: how many permanents an earlier step destroyed or
/// exiled were last controlled by `player`. Each is read as it last existed
/// on the battlefield, so its filter is a permanent's.
/// CR 701.8, 614.6: a destroyed permanent need not have reached a
/// graveyard. Only an explicit arrival clause tests the final destination.
pub(super) fn last_controlled_count(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    player: PlayerExpr,
) -> Result<Amount, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Any;
    let (family, subject, destination) = match filter.relation.as_deref() {
        Some(ast::ObjectRelation::ZoneChange(change))
            if change.scope.is_some()
                && change.period.is_none()
                && change.who.is_none()
                && change.from.is_none()
                && change.to.zone == ast::Zone::Graveyard
                && matches!(change.to.owner.as_deref(), Some(Any))
                && change.to.depth.is_none()
                && change.to.position.is_none() =>
        {
            let mut subject = filter.clone();
            subject.relation = None;
            (
                ResultFamily::Destroy,
                subject,
                Some(kir::ZoneExpr::Graveyards),
            )
        }
        _ => match this_way(filter)? {
            Some((family @ (ResultFamily::Destroy | ResultFamily::Exile), subject)) => {
                (family, subject, None)
            }
            _ => return Err(operand("result", "last_controller")),
        },
    };
    let mut filter =
        crate::operands::lower_permanent_filter(&subject, &PlayerExpr::you(cx.context))?;
    filter.0.push(Atom::ControlledBy { player });
    let (_, id) = link(cx, family)?;
    Ok(Amount::Count {
        set: matching(id, filter, destination),
    })
}

pub(super) fn linked_count(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<Option<Amount>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    use ast::{ObjectRelationEventResultEvent as Event, ObjectRelationEventResultScope::ThisWay};

    if let Some(ast::ObjectRelation::EventResult(relation)) = filter.relation.as_deref()
        && relation.event == Event::Draw
    {
        let mut filter = filter.clone();
        filter.relation = None;
        if relation.scope != ThisWay
            || relation.who.is_some()
            || relation.period.is_some()
            || !crate::operands::lower_card_filter(&filter)?.is_empty()
        {
            return Err(operand("result", "qualified_draw_count"));
        }
        let (_, id) = link(cx, ResultFamily::Draw)?;
        return Ok(Some(Amount::Var {
            of: Ref::kept(id, kir::StepRole::Amount),
        }));
    }

    if let Some(ast::ObjectRelation::ZoneChange(relation)) = filter.relation.as_deref()
        && relation.scope.is_some()
    {
        let ast::ZoneRef {
            zone: ast::Zone::Graveyard,
            owner: Some(owner),
            depth: None,
            position: None,
        } = &*relation.to
        else {
            return Err(operand("result", "destination"));
        };
        if relation.period.is_some() || relation.who.is_some() || relation.from.is_some() {
            return Err(operand("result", "qualified_zone_change"));
        }
        let (index, id) = link(cx, ResultFamily::Mill)?;
        let Some(Verb::Mill { player, .. }) = cx.program.instructions[index].verb() else {
            unreachable!("checked mill producer");
        };
        let owner_matches = match &**owner {
            Owner::Your => player.is_you(),
            // CR 400.3, 701.17a: milled cards go to their owner's graveyard,
            // the milling player's; "their" names that player when an
            // announced target player milled in the step just before.
            Owner::Their | Owner::ThatPlayer => {
                index + 1 == cx.program.instructions.len()
                    && cx
                        .program
                        .targets
                        .get(cx.floor.targets..)
                        .unwrap_or_default()
                        .iter()
                        .any(|target| *player == PlayerExpr::target(target.slot))
            }
            // CR 400.3, 701.17a: "a graveyard" is any milling player's.
            Owner::Any => player.is_group(),
            _ => false,
        };
        if !owner_matches {
            return Err(operand("result", "unbound_destination_owner"));
        }
        let destination = match &**owner {
            Owner::Any => kir::ZoneExpr::Graveyards,
            _ => kir::ZoneExpr::Graveyard { of: player.clone() },
        };
        let mut filter = filter.clone();
        filter.relation = None;
        return Ok(Some(Amount::Count {
            set: matching(
                id,
                crate::operands::lower_card_filter(&filter)?,
                Some(destination),
            ),
        }));
    }

    let Some((family, filter)) = card_result(filter, cx.context)? else {
        return Ok(None);
    };
    let (_, id) = link(cx, family)?;
    Ok(Some(Amount::Count {
        set: matching(id, filter, None),
    }))
}

/// CR 608.2h, 701.9a: "the greatest number of cards a player discarded this
/// way": each player of the group bound in turn, counting the earlier
/// discard's cards that player controls, their own (CR 108.4a).
pub(super) fn greatest_discarded(
    cx: &mut StepCx<'_>,
    extremum: &ast::AmountPerPlayerExtremum,
) -> Result<Amount, Failure> {
    let ast::PerPlayerCount::EventResult(count) = &*extremum.count else {
        return Err(operand("amount", "per_player_extremum:count"));
    };
    let players = pilot_player(cx, &extremum.among)?;
    if !players.is_group() {
        return Err(operand("amount", "per_player_extremum:among"));
    }
    let mut of = (*count.of).clone();
    if of.relation.is_some() {
        return Err(operand("amount", "per_player_extremum:relation"));
    }
    of.relation = Some(Box::new(ast::ObjectRelation::EventResult(Box::new(
        ast::ObjectRelationEventResult {
            period: None,
            who: None,
            event: ast::ObjectRelationEventResultEvent::Discard,
            scope: ast::ObjectRelationEventResultScope::ThisWay,
        },
    ))));
    let Some(Amount::Count {
        set: SetExpr::Past {
            of,
            reached,
            mut filter,
        },
    }) = linked_count(cx, &of)?
    else {
        return Err(operand("amount", "per_player_extremum:result"));
    };
    let member = cx.vars.bind();
    filter.0.push(kir::Atom::ControlledBy {
        player: PlayerExpr::Is {
            who: Ref::BoundVar { id: member.id() },
        },
    });
    Ok(Amount::Greatest {
        var: member.id(),
        over: kir::Domain::Players { players },
        of: Box::new(Amount::Count {
            set: SetExpr::Past {
                of,
                reached,
                filter,
            },
        }),
    })
}

/// CR 603.2, 608.2c: lower the account's quantity producer. A local
/// discard or sacrifice yields its actual count in the same sequence
/// (CR 701.9, 701.21).
pub(super) fn counted(cx: &mut StepCx<'_>, amount: &ast::Amount) -> Result<Amount, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};

    let unproved = || operand("amount", "quantity_unproved");
    let Some(references::Resolved {
        entry: RefEntry::Ref(row),
    }) = references::amount(amount)
    else {
        return Err(unproved());
    };
    let ResolvedRef::StepResult(producer) = row.r#ref.as_ref() else {
        return Err(unproved());
    };
    if producer.role != StepResultRole::Quantity {
        return Err(unproved());
    }
    // CR 113.10, 603.2c: a granted ability reads its own occurrence.
    // The innermost quote excludes both the granting trigger and outer quotes.
    let quoted = references::in_quoted();
    if quoted || producer.step == "/trigger" {
        if quoted {
            let (grant, _) = row.path.rsplit_once("/ability/").ok_or_else(unproved)?;
            if producer.step.strip_suffix("/ability/trigger") != Some(grant) {
                return Err(unproved());
            }
        }
        return if cx.event.supplies_amount(kir::EventAmountRole::Occurrence) {
            Ok(Amount::Var {
                of: Ref::EventAmount,
            })
        } else {
            Err(operand("amount", "quantity_event_unavailable"))
        };
    }

    if producer
        .step
        .strip_prefix("/costs/")
        .is_some_and(|slot| slot.parse::<usize>().is_ok())
    {
        return Ok(Amount::Var {
            of: Ref::Past {
                of: kir::Past::Cost,
                role: kir::StepRole::Amount,
                side: None,
            },
        });
    }

    let from = named::instruction(cx, &producer.step).ok_or_else(unproved)?;
    let verb = cx.program.instructions[from].verb();
    if !verb.is_some_and(|verb| {
        ResultFamily::Discard.produces(verb) || ResultFamily::Sacrifice.produces(verb)
    }) {
        return Err(unproved());
    }
    if matches!(verb, Some(Verb::Discard { player, .. } | Verb::Sacrifice { player, .. }) if player.is_group())
    {
        return Err(operand("amount", "quantity_per_member"));
    }
    let id = keep(cx, from);
    Ok(Amount::Var {
        of: Ref::kept(id, kir::StepRole::Amount),
    })
}

/// CR 608.2e: a step reading a group discard's per-player actual and
/// its producer belong to one player binder.
pub(super) fn member_quantity_sequence(
    sentence: &ast::Sentence,
) -> Option<(std::ops::RangeInclusive<usize>, Vec<&ast::PlayerRef>)> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};

    let steps = &sentence.steps;
    let mut sequence = None;
    for (from, action) in steps.iter().enumerate() {
        let ast::Effect::Discard(discard) = action else {
            continue;
        };
        if !matches!(
            discard.who.as_ref(),
            ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::EachOpponent(_)
        ) {
            continue;
        }
        let path = references::step_path(action)?;
        let mut readers = steps
            .iter()
            .enumerate()
            .skip(from + 1)
            .filter_map(|(at, action)| {
                let mut reads = false;
                action.visit_operands(|_, node| {
                    if let ast::AbilityNode::Amount(amount) = node
                        && let Some(references::Resolved {
                            entry: RefEntry::Ref(row),
                        }) = references::amount(amount)
                        && let ResolvedRef::StepResult(producer) = row.r#ref.as_ref()
                        && producer.role == StepResultRole::Quantity
                        && producer.step == path
                    {
                        reads = true;
                    }
                });
                reads.then_some(at)
            });
        let Some(last) = readers.next_back() else {
            continue;
        };
        if sequence.is_some() {
            return None;
        }
        let mut subjects = Vec::with_capacity(last - from + 1);
        subjects.push(discard.who.as_ref());
        for action in &steps[from + 1..=last] {
            let who = match action {
                ast::Effect::CreateToken(step) => step.who.as_deref()?,
                ast::Effect::Draw(step) => &step.who,
                _ => return None,
            };
            if who != discard.who.as_ref() {
                return None;
            }
            subjects.push(who);
        }
        sequence = Some((from..=last, subjects));
    }
    sequence
}

/// CR 701.17c: link the block's one mill as this step's result. Only
/// the chooser's own mill is read: the pick moves cards to the chooser's
/// hand, and another player's milled cards are not that player's to take.
pub(super) fn milled(cx: &mut StepCx<'_>) -> Result<u32, Failure> {
    let (index, id) = link(cx, ResultFamily::Mill)?;
    match cx.program.instructions[index].verb() {
        Some(Verb::Mill { player, .. }) if player.is_you() => Ok(id),
        _ => Err(step("move-zone", "milled_player")),
    }
}

/// CR 608.2c, 608.2h: "for each [kind] counter removed this way" is the
/// number the block's one removal took off its one permanent.
pub(super) fn counters_removed(
    cx: &mut StepCx<'_>,
    removed: &ast::AmountVariantCounterRemoval,
) -> Result<Amount, Failure> {
    let ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(counter) =
        removed.counter.as_ref()
    else {
        return Err(operand("result", "removed_counter_kind"));
    };
    let kind = crate::operands::object_counter_kind(&counter.r#type)?;
    let (index, id) = link(cx, ResultFamily::RemoveCounters)?;
    match cx.program.instructions[index].verb() {
        Some(Verb::RemoveCounters {
            from: SetExpr::One { .. },
            counter: Some(taken),
            ..
        }) if *taken == kind && removed.scope == ast::AmountVariantLifeChangeScope::ThisWay => {
            Ok(Amount::Var {
                of: Ref::kept(id, kir::StepRole::Amount),
            })
        }
        _ => Err(operand("result", "removed_counters")),
    }
}

/// The block's one step of `family`, whose result the step now lowering
/// reads: its instruction and its name.
fn link(cx: &mut StepCx<'_>, family: ResultFamily) -> Result<(usize, u32), Failure> {
    // CR 700.2: a chosen mode reads only its own instructions, never an
    // earlier chosen mode's in the shared program.
    let instructions = &cx.program.instructions;
    let base = instructions
        .iter()
        .rposition(|instruction| instruction.source_block() != cx.source_block)
        .map_or(0, |index| index + 1)
        .max(cx.floor.instructions);
    let index = base
        + producer(
            instructions[base..]
                .iter()
                .map(|Instruction::Kernel { node, .. }| node),
            family,
        )?;
    let id = keep(cx, index);
    Ok((index, id))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayerResultRead {
    Drew,
    Unable,
    /// CR 608.2c, 608.2d: the members of a group "may" who said yes.
    Performed,
}

pub(crate) fn player_result_read(filtered: &ast::PlayerRefFiltered) -> Option<PlayerResultRead> {
    if filtered.random.is_some() {
        return None;
    }
    let filter = &filtered.filter;
    let preceding = (crate::operands::player_filter_fields(filter) == ["precedingAction"])
        .then_some(filter.preceding_action)
        .flatten();
    if preceding == Some(ast::PlayerFilterPrecedingAction::Unable) {
        Some(PlayerResultRead::Unable)
    } else if preceding == Some(ast::PlayerFilterPrecedingAction::Performed) {
        Some(PlayerResultRead::Performed)
    } else if reads_draw_players(filter) {
        Some(PlayerResultRead::Drew)
    } else {
        None
    }
}

/// CR 121.2, 608.2c: this filter reads only the successful drawers.
fn reads_draw_players(filter: &ast::PlayerFilter) -> bool {
    let ast::PlayerFilter {
        all_of: None,
        damage_history: None,
        hand_size: None,
        life_total: None,
        counter_constraints: None,
        controls: None,
        life_change: None,
        chose_option: None,
        cast_history: None,
        attack_history: None,
        other_than: None,
        other: None,
        attacking_player: None,
        preceding_action: None,
        event_results: Some(result),
        friend_or_foe: None,
        searched: None,
        voted_for: None,
        zone_change_history: None,
    } = filter
    else {
        return false;
    };
    let ast::PlayerFilterEventResults { of, comparison } = result.as_ref();
    of.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(of) == ["cls", "relation"]
        && matches!(of.relation.as_deref(), Some(ast::ObjectRelation::EventResult(event))
        if matches!(event.as_ref(), ast::ObjectRelationEventResult {
            period: None,
            who: None,
            event: ast::ObjectRelationEventResultEvent::Draw,
            scope: ast::ObjectRelationEventResultScope::ThisWay,
        }))
        && matches!(comparison.as_ref(), ast::Comparison { op: ast::ComparisonOp::Ge, value }
            if matches!(value.as_ref(), ast::Amount::Fixed(amount) if amount.value == 1))
}

/// CR 608.2c: the account supplies the producer, and only a checked
/// instruction in the same sequence can supply its player projection.
pub(super) fn reported_players(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    filtered: &ast::PlayerRefFiltered,
    read: PlayerResultRead,
) -> Result<PlayerExpr, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};

    let unproved = || operand("player_result", "unproved");
    let Some(references::Resolved {
        entry: RefEntry::Ref(row),
    }) = references::player(who)
    else {
        return Err(unproved());
    };
    let ResolvedRef::StepResult(producer) = row.r#ref.as_ref() else {
        return Err(unproved());
    };
    if producer.role != StepResultRole::Player {
        return Err(unproved());
    }
    let base = match filtered.base.as_ref() {
        ast::PlayerRef::EachPlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::EachOpponent(_) => PlayerExpr::opponents(cx.context),
        _ => return Err(unproved()),
    };
    let instructions = &cx.program.instructions;
    let from = references::instruction_of(&producer.step).ok_or_else(unproved)?;
    let Some(instruction) = instructions.get(from) else {
        return Err(unproved());
    };
    let compatible = match (read, instruction.verb()) {
        (PlayerResultRead::Drew, Some(Verb::Draw { player, .. })) => player == &base,
        (PlayerResultRead::Unable, Some(verb)) => kir::group_movement_player(verb) == Some(&base),
        // The account proved the producer is the group's "may", which the
        // block's control wraps after it lowers (`compose::control`); the
        // kernel checker proves the wrapped step projects its players.
        (PlayerResultRead::Performed, Some(_)) => true,
        _ => false,
    };
    if from < cx.floor.instructions || instruction.source_block() != cx.source_block || !compatible
    {
        return Err(unproved());
    }
    let id = keep(cx, from);
    let actual = PlayerExpr::Is {
        who: Ref::kept(id, kir::StepRole::Player),
    };
    Ok(match read {
        PlayerResultRead::Drew | PlayerResultRead::Performed => actual,
        PlayerResultRead::Unable => {
            let member = cx.vars.bind();
            let var = member.id();
            PlayerExpr::Where {
                players: Box::new(base),
                var,
                condition: Box::new(kir::Cond::Not {
                    condition: Box::new(kir::Cond::Among {
                        player: PlayerExpr::Is {
                            who: Ref::BoundVar { id: var },
                        },
                        players: actual,
                    }),
                }),
            }
        }
    })
}
