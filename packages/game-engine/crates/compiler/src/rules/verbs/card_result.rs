//! CR 608.2c, 608.2h, 701.9c, 701.17c: what a printed "discarded/milled/
//! exiled/returned/destroyed this way" and an amount read of an earlier step
//! of the block, by the name of its record. "Drawn this way" reads only the
//! number drawn (CR 121.2, 400.2). A mention of the objects themselves is
//! lowered by [`super::named`].
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// An unqualified mention of a card, with no characteristic or relation.
pub(crate) fn bare_card_filter(filter: &ast::ObjectFilter) -> bool {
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
    Ok(Ref::kept(found.name(cx), kir::StepRole::Objects))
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
    /// CR 701.26a.
    Tap,
    /// CR 122.6.
    PutCounters,
    /// CR 400.3, 614.6: any action that puts its objects into a graveyard.
    ToGraveyard,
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
            | (Self::RemoveCounters, Verb::RemoveCounters { .. })
            | (Self::Tap, Verb::Tap { .. })
            | (Self::PutCounters, Verb::PutCounters { .. })
            | (
                Self::ToGraveyard,
                Verb::Mill { .. }
                | Verb::Destroy { .. }
                | Verb::Sacrifice { .. }
                | Verb::Discard { .. }
                | Verb::Move {
                    to: Destination::OwnerGraveyard,
                    ..
                },
            ) => true,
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

/// The zone a printed "this way" says its objects reached.
#[derive(Clone, Copy)]
pub(crate) enum Arrival<'a> {
    Graveyard(&'a ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner),
    YourHand,
    Battlefield,
    Exile,
}

/// What a printed "this way" names: the action, the filter without it, the
/// zone the objects must have reached, and the player who acted.
pub(crate) struct ThisWay<'a> {
    pub(crate) family: ResultFamily,
    filter: ast::ObjectFilter,
    reached: Option<Arrival<'a>>,
    pub(crate) who: Option<&'a ast::PlayerRef>,
}

/// The "this way" `filter` prints. A different relation is handled by its
/// own operand lowerer.
pub(crate) fn this_way(filter: &ast::ObjectFilter) -> Result<Option<ThisWay<'_>>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::{Any, Your};
    use ast::ObjectRelationEventResultEvent as Event;
    let (family, reached, who) = match filter.relation.as_deref() {
        Some(ast::ObjectRelation::EventResult(relation)) => {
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
                // CR 700.4: "died" is put into a graveyard from the battlefield.
                Event::Destroy | Event::Die => ResultFamily::Destroy,
                Event::Sacrifice => ResultFamily::Sacrifice,
                Event::Tap => ResultFamily::Tap,
                _ => return Ok(None),
            };
            if relation.scope != ast::ObjectRelationEventResultScope::ThisWay
                || relation.period.is_some()
            {
                return Err(operand("result", "qualified_event_result"));
            }
            let reached = (relation.event == Event::Die).then_some(Arrival::Graveyard(&Any));
            (family, reached, relation.who.as_deref())
        }
        Some(ast::ObjectRelation::ZoneChange(change)) if change.scope.is_some() => {
            let to = &*change.to;
            let (family, reached) = match (to.zone, to.owner.as_deref()) {
                _ if to.depth.is_some() || to.position.is_some() => {
                    return Err(operand("result", "destination"));
                }
                (ast::Zone::Graveyard, Some(owner)) => {
                    (ResultFamily::ToGraveyard, Arrival::Graveyard(owner))
                }
                (ast::Zone::Hand, Some(Your)) => (ResultFamily::Return, Arrival::YourHand),
                (ast::Zone::Battlefield, None) => (ResultFamily::Return, Arrival::Battlefield),
                (ast::Zone::Exile, None) => (ResultFamily::Exile, Arrival::Exile),
                _ => return Err(operand("result", "destination")),
            };
            if change.period.is_some() || change.who.is_some() || change.from.is_some() {
                return Err(operand("result", "qualified_zone_change"));
            }
            (family, Some(reached), None)
        }
        _ => return Ok(None),
    };
    let mut filter = filter.clone();
    filter.relation = None;
    Ok(Some(ThisWay {
        family,
        filter,
        reached,
        who,
    }))
}

/// The cards "you" put into the zone `to` this way, among those of `filter`.
pub(crate) fn put_this_way(filter: &ast::ObjectFilter, to: &ast::ZoneRef) -> ast::ObjectFilter {
    let mut put = filter.clone();
    put.relation = Some(Box::new(ast::ObjectRelation::ZoneChange(Box::new(
        ast::ObjectRelationZoneChange {
            period: None,
            who: None,
            to: Box::new(to.clone()),
            from: None,
            scope: Some(ast::LitThisWay::ThisWay),
        },
    ))));
    put
}

impl ThisWay<'_> {
    /// The objects of the step `node`, named `of`, that this names, with
    /// `who` the lowered player who acted; `milled` when an announced
    /// player's mill is the step just before (CR 608.2c, "their graveyard").
    pub(crate) fn members(
        &self,
        node: &kir::Node,
        of: kir::Past,
        who: Option<PlayerExpr>,
        context: Context,
        milled: bool,
    ) -> Result<SetExpr, Failure> {
        use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;

        let step = kir::step_producer_verb(node).expect("a checked producer");
        let you = PlayerExpr::you(context);
        let acting = match step.verb {
            Verb::Discard { player, .. }
            | Verb::Sacrifice { player, .. }
            | Verb::Mill { player, .. }
            | Verb::ExileLibraryTop { player, .. } => Some(player),
            _ => None,
        };
        let by = match (who, acting) {
            (None, _) => None,
            (Some(who), Some(player)) if who == *player => None,
            // CR 108.4a, 701.9a, 701.21a: what each player discarded or
            // sacrificed was theirs.
            (Some(who), Some(PlayerExpr::EachPlayer))
                if !who.is_group()
                    && matches!(self.family, ResultFamily::Discard | ResultFamily::Sacrifice) =>
            {
                Some(who)
            }
            // CR 608.2: the resolving effect's own controller acts.
            (Some(who), None) if who.is_you() => None,
            _ => return Err(operand("result", "qualified_event_result")),
        };
        let reached = match self.reached {
            None => None,
            // CR 400.3, 701.17a: "a graveyard" is any player's.
            Some(Arrival::Graveyard(Owner::Any)) => Some(kir::ZoneExpr::Graveyards),
            Some(Arrival::YourHand) => Some(kir::ZoneExpr::Hand { of: you.clone() }),
            Some(Arrival::Battlefield) => Some(kir::ZoneExpr::Battlefield),
            Some(Arrival::Exile) => Some(kir::ZoneExpr::Exile),
            Some(Arrival::Graveyard(Owner::Your)) => {
                Some(kir::ZoneExpr::Graveyard { of: you.clone() })
            }
            // CR 400.3, 701.17a: milled cards go to their owner's graveyard,
            // the milling player's; "their" names that player when an
            // announced target player milled in the step just before.
            Some(Arrival::Graveyard(Owner::Their | Owner::ThatPlayer)) if milled => {
                Some(kir::ZoneExpr::Graveyard {
                    of: acting.expect("a mill's player").clone(),
                })
            }
            Some(_) => return Err(operand("result", "unbound_destination_owner")),
        };
        // CR 608.2h: a permanent that left the battlefield is read as it last
        // existed there, so its filter is a permanent's.
        let permanents = matches!(step.verb, Verb::Destroy { .. } | Verb::Sacrifice { .. })
            || self.filter.cls == Some(ast::ObjectFilterCls::Permanent)
                && matches!(
                    step.out_of(),
                    Some(SetExpr::Matching {
                        zone: kir::ZoneExpr::Battlefield,
                        ..
                    })
                );
        let mut filter = if permanents {
            crate::operands::lower_permanent_filter(&self.filter, &you)?
        } else {
            crate::operands::lower_card_filter(&self.filter)?
        };
        filter
            .0
            .extend(by.map(|player| Atom::ControlledBy { player }));
        // CR 111.1: a token put into a hand is not a card.
        if matches!(self.reached, Some(Arrival::YourHand))
            && self.filter.cls == Some(ast::ObjectFilterCls::Card)
        {
            filter.0.push(Atom::NotToken);
        }
        Ok(SetExpr::Past {
            of,
            reached,
            filter,
        })
    }
}

/// CR 701.26a, 608.2h: how many permanents the step `node`, named `id`,
/// tapped, for a filter every permanent it was picked from passed.
fn tapped(
    way: &ThisWay<'_>,
    node: &kir::Node,
    id: u32,
    you: &PlayerExpr,
) -> Result<Amount, Failure> {
    let refused = || operand("result", "tapped_filter");
    let from = kir::step_producer_verb(node).and_then(|step| step.out_of().cloned());
    let Some(SetExpr::Matching {
        zone: kir::ZoneExpr::Battlefield,
        filter,
    }) = from
    else {
        return Err(refused());
    };
    let printed = crate::operands::lower_permanent_filter(&way.filter, you)?;
    if way.who.is_some() || !printed.0.iter().all(|atom| filter.0.contains(atom)) {
        return Err(refused());
    }
    Ok(Amount::Var {
        of: Ref::kept(id, kir::StepRole::Amount),
    })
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
        // CR 608.2d: an action that was declined or not reached has no result.
        if count > 0
            && (count != 1
                || !kir::step_producer_verb(node).is_some_and(|step| is_family(step.verb))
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
    let way = this_way(filter)?
        .filter(|way| {
            way.who.is_none()
                && matches!(
                    way.family,
                    ResultFamily::Destroy | ResultFamily::Exile | ResultFamily::ToGraveyard
                )
        })
        .ok_or_else(|| operand("result", "last_controller"))?;
    let mut filter =
        crate::operands::lower_permanent_filter(&way.filter, &PlayerExpr::you(cx.context))?;
    filter.0.push(Atom::ControlledBy { player });
    let (index, id) = link(cx, way.family)?;
    let destination = match way.reached {
        None => None,
        Some(Arrival::Graveyard(ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Any))
            if ResultFamily::Destroy.produces(produced(cx, index)) =>
        {
            Some(kir::ZoneExpr::Graveyards)
        }
        Some(_) => return Err(operand("result", "last_controller")),
    };
    Ok(Amount::Count {
        set: SetExpr::Past {
            of: kir::Past::Kept { id },
            reached: destination,
            filter,
        },
    })
}

/// The one action of the linked instruction at `index`.
fn produced<'a>(cx: &'a StepCx<'_>, index: usize) -> &'a Verb {
    let Instruction::Kernel { node, .. } = &cx.program.instructions[index];
    kir::step_producer_verb(node)
        .expect("a checked producer")
        .verb
}

pub(super) fn linked_count(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<Option<Amount>, Failure> {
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

    let Some(way) = this_way(filter)? else {
        return Ok(None);
    };
    let who = way.who.map(|who| pilot_player(cx, who)).transpose()?;
    let (index, id) = link(cx, way.family)?;
    let Instruction::Kernel { node, .. } = &cx.program.instructions[index];
    if way.family == ResultFamily::Tap {
        return tapped(&way, node, id, &PlayerExpr::you(cx.context)).map(Some);
    }
    let milled = index + 1 == cx.program.instructions.len()
        && matches!(produced(cx, index), Verb::Mill { player, .. }
            if (cx.program.targets.get(cx.floor.targets..).unwrap_or_default().iter())
                .any(|target| *player == PlayerExpr::target(target.slot)));
    let set = way.members(node, kir::Past::Kept { id }, who, cx.context, milled)?;
    Ok(Some(Amount::Count { set }))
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

/// CR 603.2, 608.2c: lower the account's quantity producer. A local step
/// yields what it actually did in the same sequence.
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
    if quoted || producer.step.ends_with("/trigger") {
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
    let Instruction::Kernel { node, .. } = &cx.program.instructions[from];
    // What each of several players did is no one number.
    let verb = kir::step_producer_verb(node)
        .filter(|step| !step.repeats)
        .ok_or_else(unproved)?
        .verb;
    if !kir::producer_signature(verb)
        .is_some_and(|signature| signature.projections.contains(&kir::StepRole::Amount))
    {
        return Err(unproved());
    }
    if let Verb::Discard { player, .. }
    | Verb::Sacrifice { player, .. }
    | Verb::Draw { player, .. }
    | Verb::Mill { player, .. }
    | Verb::GainLife { player, .. }
    | Verb::LoseLife { player, .. } = verb
        && player.is_group()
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
        // CR 101.4, 608.2f: every player chooses how many before any draws.
        if matches!(&*discard.what, ast::CostDiscardWhat::ObjectRef(cards)
            if matches!(&**cards, ast::ObjectRef::Filter(cards)
                if cards.up_to == Some(true) || matches!(&*cards.count, ast::Amount::Chosen(_))))
        {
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

/// CR 400.7j, 608.2c, 701.17c: the cards an earlier step of the block put in
/// a public zone, which "from among them" or "this way" in `filter` names,
/// each still there, and the filter without that mention; `true` when they
/// are all yours. `None` when it names no such step.
pub(super) fn public_cards(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<Option<(SetExpr, ast::ObjectFilter, bool)>, Failure> {
    // CR 607.2a: "a [filter] card exiled with this".
    if let Some(cards) = crate::compose::linked_exile::matching(filter) {
        let yours = cards.own == Some(ast::ObjectFilterOwn::You);
        let mut plain = cards.clone();
        plain.types = None;
        plain.all_of = None;
        plain.permanent = None;
        plain.own = None;
        plain.other = None;
        return Ok(Some((named::linked(cx, cards)?, plain, yours)));
    }
    let mut rest = filter.clone();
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
                let (index, id) = link(cx, way.family)?;
                (index, id, named::supply(&cx.program.instructions, index))
            }
            _ => {
                let among = filter.from_among.as_deref().expect("taken above");
                let Some(found) = named::earlier(cx, among)? else {
                    return Ok(None);
                };
                let id = found.name(cx);
                let Some(index) = (cx.program.instructions.iter())
                    .position(|Instruction::Kernel { node, .. }| node.kept() == Some(id))
                else {
                    return Err(reject_pool());
                };
                (index, id, named::supply(&cx.program.instructions, index))
            }
        }
    } else {
        let Some(way) = this_way(filter)?.filter(|way| way.who.is_none() && way.reached.is_none())
        else {
            return Ok(None);
        };
        let (index, id) = link(cx, way.family)?;
        rest = way.filter;
        (index, id, named::supply(&cx.program.instructions, index))
    };
    let supply = supply
        .filter(|supply| {
            matches!(
                supply.home,
                kir::Home::Public | kir::Home::Reached(kir::ZoneExpr::Exile)
            )
        })
        .ok_or_else(reject_pool)?;
    let set = supply.live(id).ok_or_else(reject_pool)?;
    let yours = match produced(cx, index) {
        Verb::Mill { player, .. }
        | Verb::Discard { player, .. }
        | Verb::ExileLibraryTop { player, .. } => player.is_you(),
        _ => false,
    };
    Ok(Some((set, rest, yours)))
}

fn reject_pool() -> Failure {
    operand("result", "from_among")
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

/// CR 122.6, 608.2c: "each creature that had a [kind] counter put on it this
/// way": the permanents the block's one placement of that kind put any on.
/// `None` for any other set.
pub(super) fn given_counters(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    let ast::ObjectRef::Each(set) = what else {
        return Ok(None);
    };
    let Some(ast::ObjectRelation::CountersPut(relation)) = set.filter.relation.as_deref() else {
        return Ok(None);
    };
    let ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(counter) = &*relation.counter
    else {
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
    let (index, id) = link(cx, ResultFamily::PutCounters)?;
    let Verb::PutCounters { parts } = produced(cx, index) else {
        return Err(refused());
    };
    let creatures = |set: &SetExpr| match set {
        SetExpr::One {
            object: Ref::Target { slot },
        } => (cx.program.targets[*slot as usize].filter.as_ref())
            .is_some_and(|filter| filter.requires_creature()),
        SetExpr::Matching { filter, .. } => filter.only_creatures(),
        _ => false,
    };
    match parts.as_slice() {
        [part] if part.counter == kind && creatures(&part.on) => Ok(Some(SetExpr::kept(id))),
        _ => Err(refused()),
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
