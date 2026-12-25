//! CR 608.2c, 608.2h, 701.9c, 701.17c: what a printed "discarded/milled/
//! exiled/returned/destroyed this way" and an amount read of an earlier step
//! of the block, by the name of its record. "Drawn this way" reads only the
//! number drawn (CR 121.2, 400.2). A mention of the objects themselves is
//! lowered by [`super::named`].
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `counts`: linked counts, step quantity producers, and per-member quantity sequences.
//! - `players`: reported players who drew, performed, or were unable to act.
//! - `zones`: card-zone and battlefield result queries (exiled, public, captured, recipient, counters).

use super::*;

mod counts;
mod players;
mod zones;

pub(crate) use counts::{acting, count_this_way, damage_role, dealt_to, revealed_count};
pub(super) use counts::{
    counted, counters_removed, damage, greatest_discarded, last_controlled_count, linked_count,
    measured, member_quantity_sequence, paid_group,
};
pub(super) use players::reported_players;
pub(crate) use players::{PlayerResultRead, player_result_read};
pub(super) use zones::{
    counted_group, excluded_result, exiled_by_each, exiled_cards, linked_capture, public_cards,
    recipient_result, set_this_way,
};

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
        of: kir::Past::Step { id },
        reached: Some(zone),
        filter: Pred::default(),
    }
}

/// What a printed "this way" says was done to the objects it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Did {
    Event(ast::ObjectRelationEventResultEvent),
    /// CR 400.3, 614.6: any action that puts its objects into this zone.
    Reached(ast::Zone),
    /// CR 120.1.
    Damage,
    /// CR 122.1, 122.6, 609.3.
    Counters {
        put: bool,
    },
}

impl Did {
    /// CR 608.2c: whether that is what `verb` does, by its own row.
    pub(super) fn by(self, verb: &Verb) -> bool {
        use ast::ObjectRelationEventResultEvent as Event;
        use kir::{EvaluatedVerb as Kind, Home, ZoneExpr};
        let row = verb.row();
        let home = |zone: ast::Zone| match (zone, &row.leaves) {
            _ if !row.moves => false,
            (_, kir::Leaves::Things { home, .. }) => match zone {
                ast::Zone::Graveyard => *home == Home::Public,
                // CR 406.3a: cards exiled face down have nothing to read.
                ast::Zone::Exile => {
                    *home == Home::Reached(ZoneExpr::Exile)
                        && !matches!(
                            verb,
                            Verb::Move {
                                to: Destination::Exile {
                                    face_down: true,
                                    ..
                                } | Destination::ExileLinkedToSource { .. },
                                ..
                            }
                        )
                }
                ast::Zone::Battlefield => *home == Home::Reached(ZoneExpr::Battlefield),
                ast::Zone::Hand => matches!(
                    verb,
                    Verb::Move {
                        to: Destination::OwnerHand,
                        ..
                    }
                ),
                _ => false,
            },
            _ => false,
        };
        let kind = |kind| row.kind == Some(kind);
        match self {
            Self::Event(event) => match event {
                Event::Draw => kind(Kind::Draw),
                Event::Discard => kind(Kind::Discard),
                Event::Mill => kind(Kind::Mill),
                Event::Exile => home(ast::Zone::Exile),
                Event::Return => home(ast::Zone::Hand) || home(ast::Zone::Battlefield),
                // CR 700.4: "died" is put into a graveyard from the battlefield.
                Event::Destroy | Event::Die => kind(Kind::Destroy),
                Event::Sacrifice => kind(Kind::Sacrifice),
                Event::Tap => matches!(verb, Verb::Tap { .. }),
                Event::Counter => kind(Kind::Counter),
                Event::Create => kind(Kind::CreateTokens),
                Event::Cast => kind(Kind::Play),
                Event::Reveal | Event::Choose | Event::Goad => false,
            },
            // "Put into your hand" and "put onto the battlefield" are said of
            // either.
            Self::Reached(ast::Zone::Hand | ast::Zone::Battlefield) => {
                Self::Event(Event::Return).by(verb)
            }
            Self::Reached(zone) => home(zone),
            Self::Damage => kind(Kind::Damage),
            Self::Counters { put } => kind(if put {
                Kind::PutCounters
            } else {
                Kind::RemoveCounters
            }),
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
    pub(crate) did: Did,
    filter: ast::ObjectFilter,
    reached: Option<Arrival<'a>>,
    pub(crate) who: Option<&'a ast::PlayerRef>,
}

/// Whether `filter` says "this way" of an earlier step.
pub(crate) fn says_this_way(filter: &ast::ObjectFilter) -> bool {
    referent::dealt_this_way(filter).is_some()
        || match filter.relation.as_deref() {
            Some(ast::ObjectRelation::EventResult(_)) => true,
            Some(ast::ObjectRelation::ZoneChange(change)) => change.scope.is_some(),
            _ => false,
        }
}

/// The "this way" `filter` prints. A different relation is handled by its
/// own operand lowerer.
pub(crate) fn this_way(filter: &ast::ObjectFilter) -> Result<Option<ThisWay<'_>>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::{Any, Your};
    use ast::ObjectRelationEventResultEvent as Event;
    if referent::dealt_this_way(filter).is_some() {
        let mut filter = filter.clone();
        filter.damage_history = None;
        return Ok(Some(ThisWay {
            did: Did::Damage,
            filter,
            reached: None,
            who: None,
        }));
    }
    let (did, reached, who) = match filter.relation.as_deref() {
        Some(ast::ObjectRelation::EventResult(relation)) => {
            let this_way = relation.scope == ast::ObjectRelationEventResultScope::ThisWay;
            match relation.event {
                // Another exile or return relation ("the exiled card", "cards
                // exiled with") belongs to its own lowerer.
                Event::Exile | Event::Return if !this_way => return Ok(None),
                Event::Discard
                | Event::Mill
                | Event::Exile
                | Event::Return
                | Event::Destroy
                | Event::Die
                | Event::Sacrifice
                | Event::Tap => {}
                Event::Draw
                | Event::Cast
                | Event::Reveal
                | Event::Counter
                | Event::Choose
                | Event::Create
                | Event::Goad => return Ok(None),
            }
            if !this_way || relation.period.is_some() {
                return Err(operand("this_way", "qualified"));
            }
            let reached = (relation.event == Event::Die).then_some(Arrival::Graveyard(&Any));
            (Did::Event(relation.event), reached, relation.who.as_deref())
        }
        Some(ast::ObjectRelation::ZoneChange(change)) if change.scope.is_some() => {
            let to = &*change.to;
            let reached = match (to.zone, to.owner.as_deref()) {
                _ if to.depth.is_some() || to.position.is_some() => {
                    return Err(operand("this_way", "destination"));
                }
                (ast::Zone::Graveyard, Some(owner)) => Arrival::Graveyard(owner),
                (ast::Zone::Hand, Some(Your)) => Arrival::YourHand,
                (ast::Zone::Battlefield, None) => Arrival::Battlefield,
                (ast::Zone::Exile, None) => Arrival::Exile,
                _ => return Err(operand("this_way", "destination")),
            };
            if change.period.is_some() || change.who.is_some() || change.from.is_some() {
                return Err(operand("this_way", "zone_change"));
            }
            (Did::Reached(to.zone), Some(reached), None)
        }
        _ => return Ok(None),
    };
    let mut filter = filter.clone();
    filter.relation = None;
    Ok(Some(ThisWay {
        did,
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

        let step = kir::step_of(node).expect("a checked producer");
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
                    && matches!(
                        self.did,
                        Did::Event(
                            ast::ObjectRelationEventResultEvent::Discard
                                | ast::ObjectRelationEventResultEvent::Sacrifice
                        )
                    ) =>
            {
                Some(who)
            }
            // CR 608.2: the resolving effect's own controller acts.
            (Some(who), None) if who.is_you() => None,
            _ => return Err(operand("this_way", "who")),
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
            Some(_) => return Err(operand("this_way", "destination")),
        };
        // CR 608.2h: a permanent that left the battlefield is read as it last
        // existed there, so its filter is a permanent's.
        let permanents = matches!(
            step.verb,
            Verb::Destroy { .. } | Verb::Sacrifice { .. } | Verb::Damage { .. }
        ) || self.filter.cls == Some(ast::ObjectFilterCls::Permanent)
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

/// Select one direct producer in the same written sequence. Where any
/// competing action appears in a nested node, refuse to guess which result
/// the phrase links to.
pub(crate) fn producer<'a>(
    nodes: impl IntoIterator<Item = &'a kir::Node>,
    did: Did,
) -> Result<usize, Failure> {
    let mut producer = None;
    for (index, node) in nodes.into_iter().enumerate() {
        let mut count = 0;
        kir::visit_verbs(node, &mut |verb| count += usize::from(did.by(verb)));
        // CR 608.2d: an action that was declined or not reached has no result.
        if count > 0
            && (count != 1
                || !kir::step_of(node).is_some_and(|step| did.by(step.verb))
                || producer.replace(index).is_some())
        {
            return Err(operand("this_way", "several_steps"));
        }
    }
    producer.ok_or_else(|| operand("this_way", "no_step"))
}

/// The one action of the linked instruction at `index`.
fn action_of<'a>(cx: &'a StepCx<'_>, index: usize) -> &'a Verb {
    let Instruction::Kernel { node, .. } = &cx.program.instructions[index];
    kir::step_of(node).expect("a checked producer").verb
}

/// CR 608.2c: the steps that stand before a word, which it names as it reads
/// them: those of the block a verb is in, or those before an "if".
pub(crate) trait Steps {
    fn nodes(&self) -> Vec<&kir::Node>;
    /// The entry of the step at `at` of [`Self::nodes`], named now if it has
    /// no name.
    fn past(&mut self, at: usize) -> kir::Past;
}

/// CR 700.2: a chosen mode reads only its own instructions, never an
/// earlier chosen mode's in the shared program.
fn block(cx: &StepCx<'_>) -> usize {
    (cx.program.instructions.iter())
        .rposition(|instruction| instruction.source_block() != cx.source_block)
        .map_or(0, |index| index + 1)
        .max(cx.floor.instructions)
}

impl Steps for StepCx<'_> {
    fn nodes(&self) -> Vec<&kir::Node> {
        let own = self.program.instructions[block(self)..].iter();
        own.map(|Instruction::Kernel { node, .. }| node).collect()
    }
    fn past(&mut self, at: usize) -> kir::Past {
        let id = keep(self, block(self) + at);
        kir::Past::Step { id }
    }
}

/// The block's one step that did `did`, whose result the step now lowering
/// reads: its instruction and its name.
fn link(cx: &mut StepCx<'_>, did: Did) -> Result<(usize, u32), Failure> {
    let index = block(cx) + producer(cx.nodes(), did)?;
    let id = keep(cx, index);
    Ok((index, id))
}

/// CR 608.2c, 608.2h: `filter` with its "this way" read as "is one of the
/// objects of that step", for a rule about permanents.
pub(super) fn among_this_way(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<Pred, Failure> {
    let way = this_way(filter)?.ok_or_else(|| operand("this_way", "no_step"))?;
    if way.reached.is_some() || way.who.is_some() {
        return Err(operand("this_way", "who"));
    }
    let mut members = crate::operands::lower_declaration_filter(&way.filter)?;
    let (_, id) = link(cx, way.did)?;
    let object = Ref::kept(id, kir::StepRole::Objects);
    members.0.insert(0, Atom::Is { object });
    Ok(members)
}
