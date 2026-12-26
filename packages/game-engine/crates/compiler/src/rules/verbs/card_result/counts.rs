//! Linked result counts, step quantity producers, and per-member quantity sequences.

use super::super::{
    Amount, Atom, Failure, Instruction, PlayerExpr, Ref, SetExpr, StepCx, Verb, ast, kir, named,
    operand, references,
};
use crate::compose::takes::Source;
use crate::operands::{Printed, Thing, describe};

use super::{Arrival, Did, Steps, action_of, keep, link, producer, this_way};

use ast::ObjectRelationEventResultEvent as Event;

/// CR 109.4, 608.2h: how many permanents an earlier step destroyed or
/// exiled were last controlled by `player`. Each is read as it last existed
/// on the battlefield, so its filter is a permanent's.
/// CR 701.8, 614.6: a destroyed permanent need not have reached a
/// graveyard. Only an explicit arrival clause tests the final destination.
pub(in super::super) fn last_controlled_count(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    player: PlayerExpr,
) -> Result<Amount, Failure> {
    let way = this_way(filter)?
        .filter(|way| {
            way.who.is_none()
                && matches!(
                    way.did,
                    Did::Event(Event::Destroy | Event::Exile) | Did::Reached(ast::Zone::Graveyard)
                )
        })
        .ok_or_else(|| operand("result", "last_controller"))?;
    let mut filter = cx.permanents(&way.filter, None)?;
    filter.0.push(Atom::ControlledBy { player });
    let (index, id) = link(cx, way.did)?;
    let destination = match way.reached {
        None => None,
        Some(Arrival::Graveyard(ast::ZoneRefOwner::Any))
            if Did::Event(Event::Destroy).by(action_of(cx, index)) =>
        {
            Some(kir::ZoneExpr::Graveyards)
        }
        Some(_) => return Err(operand("result", "last_controller")),
    };
    Ok(Amount::Count {
        set: SetExpr::Past {
            of: kir::Past::Step { id },
            reached: destination,
            filter,
        },
    })
}

/// The player a printed "[verb]ed this way" says acted.
pub(crate) fn acting(filter: &ast::ObjectFilter) -> Option<&ast::PlayerRef> {
    match filter.relation.as_deref()? {
        ast::ObjectRelation::EventResult(relation) => relation.who.as_deref(),
        _ => None,
    }
}

/// CR 608.2h, 701.20a: "for each card revealed this way". `None` for a filter
/// that names no such cards of this block.
pub(crate) fn revealed_count(
    filter: &ast::ObjectFilter,
    at: &mut dyn crate::operands::Place,
) -> Result<Option<Amount>, Failure> {
    let Some(ast::ObjectRelation::EventResult(relation)) = filter.relation.as_deref() else {
        return Ok(None);
    };
    let ast::ObjectRelationEventResult {
        event: Event::Reveal,
        scope: ast::ObjectRelationEventResultScope::ThisWay,
        who: None,
        period: None,
    } = relation.as_ref()
    else {
        return Ok(None);
    };
    let Some(shown) = references::revealed_this_way(filter) else {
        return Ok(None);
    };
    let mut plain = filter.clone();
    plain.relation = None;
    let of = describe(&references::copied(filter, plain), Thing::Card(None), at)?;
    let set = SetExpr::shown(shown.var, of);
    Ok(Some(Amount::Count { set }))
}

/// CR 608.2c, 608.2h, 608.2i: how many objects of `filter` one of `steps`
/// drew, tapped or moved "this way", with `who` the lowered [`acting`] player.
/// `targeted` says whether a player is an announced target. `None` for a
/// filter that names no step.
pub(crate) fn count_this_way(
    steps: &mut dyn Steps,
    filter: &ast::ObjectFilter,
    who: Option<PlayerExpr>,
    context: kir::Context,
    targeted: &dyn Fn(&PlayerExpr) -> bool,
) -> Result<Option<Amount>, Failure> {
    use ast::ObjectRelationEventResultScope::ThisWay;

    if let Some(revealed) = revealed_count(filter, &mut Printed::of(context).lasting_if(false))? {
        return Ok(Some(revealed));
    }
    let number = |of| Amount::Var {
        of: Ref::Past {
            of,
            role: kir::StepRole::Amount,
            side: None,
        },
    };
    if let Some(ast::ObjectRelation::EventResult(relation)) = filter.relation.as_deref()
        && relation.event == Event::Draw
    {
        let mut filter = filter.clone();
        filter.relation = None;
        if relation.scope != ThisWay
            || relation.period.is_some()
            || !Printed::of(context)
                .lasting_if(false)
                .describe(&filter, Thing::Card(None))?
                .is_empty()
        {
            return Err(operand("this_way", "drawn_card"));
        }
        let at = producer(steps.nodes(), Did::Event(Event::Draw))?;
        let drew = kir::step_of(steps.nodes()[at]).map(|step| step.verb);
        if who.is_some_and(|who| !matches!(drew, Some(Verb::Draw { player, .. }) if *player == who))
        {
            return Err(operand("this_way", "who"));
        }
        return Ok(Some(number(steps.past(at))));
    }
    if let Some(of) = references::paid(filter) {
        return Ok(Some(Amount::Count {
            set: paid_group(of, filter, context)?,
        }));
    }
    let Some(way) = this_way(filter)? else {
        return Ok(None);
    };
    let at = producer(steps.nodes(), way.did)?;
    let of = steps.past(at);
    let nodes = steps.nodes();
    let step = kir::step_of(nodes[at]).expect("a checked producer");
    if way.did == Did::Event(Event::Tap) {
        // CR 701.26a: every permanent it was picked from passed the filter.
        let refused = || operand("result", "tapped_filter");
        let Some(SetExpr::Matching {
            zone: kir::ZoneExpr::Battlefield,
            filter: from,
        }) = step.out_of()
        else {
            return Err(refused());
        };
        let printed = Printed::of(context)
            .lasting_if(false)
            .describe(&way.filter, Thing::Permanent)?;
        if way.who.is_some() || !printed.0.iter().all(|atom| from.0.contains(atom)) {
            return Err(refused());
        }
        return Ok(Some(number(of)));
    }
    let milled =
        at + 1 == nodes.len() && matches!(step.verb, Verb::Mill { player, .. } if targeted(player));
    let set = way.members(nodes[at], of, who, context, milled)?;
    // CR 608.2i, 731.3: a move records one departure per permanent,
    // even when several cards arrive. Only use that amount if the entire
    // pool was on the battlefield and the count has no further restriction.
    if matches!(
        way.did,
        Did::Event(Event::Exile) | Did::Reached(ast::Zone::Exile)
    ) && way.filter.cls == Some(ast::ObjectFilterCls::Permanent)
        && matches!(&set, SetExpr::Past { filter, .. } if filter.is_empty())
    {
        return match step.out_of() {
            Some(SetExpr::Matching {
                zone: kir::ZoneExpr::Battlefield,
                ..
            }) => Ok(Some(number(of))),
            _ => Err(operand("result", "exiled_permanents")),
        };
    }
    Ok(Some(Amount::Count { set }))
}

/// [`count_this_way`], of the block the step now lowering is in.
pub(in super::super) fn linked_count(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<Option<Amount>, Failure> {
    // CR 701.20a, 400.7: keep the public count while the inspected
    // incarnations still exist. Reads immediately following the reveal
    // need no extra name. No later board facts can enter the snapshot.
    if let Some(amount) = revealed_count(filter, &mut Printed::of(cx.context).lasting_if(false))? {
        let Amount::Count { set } = &amount else {
            return Err(operand("reveal", "count"));
        };
        let shown = set.shown_cards().ok_or_else(|| operand("reveal", "pool"))?;
        let at = cx.program.instructions.iter().rposition(
            |Instruction::Kernel { node, source_block }| {
                *source_block == cx.source_block
                    && matches!(node.unnamed(), kir::Node::Inspect {
                var, visibility: kir::InspectVisibility::Public, ..
            } if *var == shown.var)
            },
        );
        let Some(at) = at else {
            return Ok(Some(amount));
        };
        if at + 1 == cx.program.instructions.len() {
            return Ok(Some(amount));
        }
        if !crate::operands::present_fields(filter).iter().all(|field| {
            matches!(
                *field,
                "relation" | "cls" | "types" | "nonTypes" | "non_types" | "subtypes" | "colors"
            )
        }) {
            return Err(operand("reveal", "historical_filter"));
        }
        let id = cx.free_name();
        cx.program.instructions.insert(
            at + 1,
            Instruction::Kernel {
                node: kir::Node::Read { amount }.keep(id),
                source_block: cx.source_block,
            },
        );
        references::shifted(at + 1);
        return Ok(Some(Amount::Var {
            of: Ref::kept(id, kir::StepRole::Amount),
        }));
    }
    let who = match this_way(filter)?.and_then(|way| way.who) {
        Some(who) => Some(cx.doer(who)?),
        None => None,
    };
    let own = cx.program.targets.get(cx.floor.targets..);
    let own: Vec<_> = (own.unwrap_or_default().iter())
        .map(|target| PlayerExpr::target(target.slot))
        .collect();
    let context = cx.context;
    count_this_way(cx, filter, who, context, &|player| own.contains(player))
}

/// CR 601.2h, 608.2h: the objects of `filter` among those the cost took, as
/// each last was.
pub(in super::super) fn paid_group(
    of: kir::Past,
    filter: &ast::ObjectFilter,
    context: kir::Context,
) -> Result<SetExpr, Failure> {
    let mut printed = filter.clone();
    let permanents = match printed.relation.take().as_deref() {
        Some(ast::ObjectRelation::EventResult(result)) => match result.event {
            Event::Sacrifice | Event::Tap | Event::Return => true,
            Event::Discard | Event::Exile | Event::Reveal => false,
            _ => return Err(operand("result", "paid_event")),
        },
        _ => return Err(operand("result", "paid_event")),
    };
    let thing = match permanents {
        true => Thing::Permanent,
        false => Thing::Card(None),
    };
    let filter = Printed::of(context)
        .lasting_if(false)
        .describe(&printed, thing)?;
    Ok(SetExpr::Past {
        of,
        reached: None,
        filter,
    })
}

/// CR 608.2h, 701.9a: "the greatest number of cards a player discarded this
/// way": each player of the group bound in turn, counting the earlier
/// discard's cards that player controls, their own (CR 108.4a).
pub(in super::super) fn greatest_discarded(
    cx: &mut StepCx<'_>,
    extremum: &ast::AmountPerPlayerExtremum,
) -> Result<Amount, Failure> {
    let ast::PerPlayerCount::EventResult(count) = &*extremum.count else {
        return Err(operand("amount", "per_player_extremum:count"));
    };
    let players = cx.doer(&extremum.among)?;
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
        over: kir::Domain::players(players),
        of: Box::new(Amount::Count {
            set: SetExpr::Past {
                of,
                reached,
                filter,
            },
        }),
    })
}

/// CR 120.10, 603.2, 608.2h: "the damage dealt this way", "the excess damage
/// dealt to that creature", "the amount of damage it dealt to that player":
/// all the damage of the step or event, whose dealer and recipient are those
/// the words name.
pub(in super::super) fn damage(
    cx: &mut StepCx<'_>,
    amount: &ast::Amount,
    printed: &ast::AmountVariantDamage,
) -> Result<Amount, Failure> {
    use ast::ObjectFilterAttachedTo as To;
    let other = || operand("amount", "damage:other_event");
    let role = damage_role(printed);
    let measured = measured(cx, amount, role)?;
    // CR 603.2c: "those creatures" are all that dealt the grouped damage.
    let all = printed.by.as_deref().is_some_and(|by| {
        references::object(by).is_some_and(|found| {
            matches!(found.entry, crate::resolution::RefEntry::Ref(row)
                if matches!(&*row.r#ref, crate::resolution::ResolvedRef::Past(
                    crate::resolution::Past::Event { role }) if role == "deals-damage"))
        })
    });
    let by = match printed.by.as_deref().filter(|_| !all) {
        Some(by) => Some(super::super::pilot_object(cx, by)?),
        None => None,
    };
    let step = match &measured {
        Amount::Var {
            of:
                Ref::Past {
                    of: kir::Past::Step { id },
                    ..
                },
        } => Some(*id),
        _ => None,
    };
    let Some(id) = step else {
        use kir::{EventObjectRole as Role, EventPlayerRole as Who};
        let dealt = |object: &Ref| {
            *object
                == Ref::EventObject {
                    role: Role::DealtDamage,
                }
                || *object == Ref::Source && cx.event.source_object(Role::DealtDamage)
        };
        if role != kir::StepRole::Amount || !by.as_ref().is_none_or(dealt) {
            return Err(other());
        }
        let same = match printed.to.as_deref() {
            None => true,
            Some(To::PlayerRef(who)) => {
                cx.doer(who)?
                    == PlayerExpr::Is {
                        who: Ref::EventPlayer {
                            role: Who::DamagedPlayer,
                        },
                    }
            }
            Some(To::ObjectRef(what)) => {
                super::super::pilot_object(cx, what)?
                    == Ref::EventObject {
                        role: Role::Damaged,
                    }
            }
        };
        return same.then_some(measured).ok_or_else(other);
    };
    let to = match printed.to.as_deref() {
        None => None,
        Some(To::ObjectRef(what)) => Some(super::super::pilot_object(cx, what)?),
        Some(To::PlayerRef(_)) => return Err(other()),
    };
    let step = (cx.kept(id)).and_then(|Instruction::Kernel { node, .. }| kir::step_of(node));
    if all || !step.is_some_and(|step| measures_damage(step.verb, role, by.as_ref(), to.as_ref())) {
        return Err(other());
    }
    Ok(measured)
}

/// The number of a damage step the words ask for.
pub(crate) fn damage_role(printed: &ast::AmountVariantDamage) -> kir::StepRole {
    match printed.measure {
        ast::AmountVariantDamageMeasure::Dealt => kir::StepRole::Amount,
        ast::AmountVariantDamageMeasure::Excess if printed.to.is_some() => {
            kir::StepRole::ExcessToNamed
        }
        ast::AmountVariantDamageMeasure::Excess => kir::StepRole::Excess,
    }
}

/// CR 614.9: only the recipient-specific excess excludes redirected damage.
pub(crate) fn measures_damage(
    verb: &Verb,
    role: kir::StepRole,
    by: Option<&Ref>,
    to: Option<&Ref>,
) -> bool {
    matches!(verb, Verb::Damage { source, .. } if by.is_none_or(|by| by == source))
        && to.is_none_or(|who| {
            role == kir::StepRole::ExcessToNamed && verb.row().named_recipient() == Some(who)
        })
}

/// CR 603.2, 608.2c: lower the account's quantity producer. A local step
/// yields what it actually did in the same sequence.
pub(in super::super) fn counted(
    cx: &mut StepCx<'_>,
    amount: &ast::Amount,
) -> Result<Amount, Failure> {
    named_number(cx, amount, None)
}

/// CR 608.2h: a number the words name by its kind ("the life lost this way"),
/// summed over every player and thing of the step.
pub(in super::super) fn measured(
    cx: &mut StepCx<'_>,
    amount: &ast::Amount,
    role: kir::StepRole,
) -> Result<Amount, Failure> {
    named_number(cx, amount, Some(role))
}

fn named_number(
    cx: &mut StepCx<'_>,
    amount: &ast::Amount,
    measure: Option<kir::StepRole>,
) -> Result<Amount, Failure> {
    use crate::resolution::{Past, RefEntry, ResolvedRef};

    let unproved = || operand("amount", "quantity_unproved");
    let Some(references::Resolved {
        entry: RefEntry::Ref(row),
    }) = references::amount(amount)
    else {
        return Err(unproved());
    };
    let producer = match row.r#ref.as_ref() {
        ResolvedRef::Past(Past::Number(producer)) => producer,
        // CR 107.3f, 603.12: how many times the cost was paid.
        ResolvedRef::AnnouncedX(_) => return Ok(Amount::announced_x()),
        _ => return Err(unproved()),
    };
    // CR 113.10, 603.2c: a granted ability reads its own occurrence.
    // The innermost quote excludes both the granting trigger and outer quotes.
    let quoted = references::in_quoted();
    if quoted || producer.ends_with("/trigger") {
        if quoted {
            let (grant, _) = row.path.rsplit_once("/ability/").ok_or_else(unproved)?;
            if producer.strip_suffix("/ability/trigger") != Some(grant) {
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

    if let Some(of) = references::payment_at(producer) {
        return Ok(Amount::Var {
            of: Ref::Past {
                of,
                role: kir::StepRole::Amount,
                side: None,
            },
        });
    }

    let own = references::instruction_of(producer);
    let creators = match own {
        None => cx.vars.takes.done(producer),
        Some(_) => None,
    };
    // CR 603.7c: a number of the ability that created this one.
    if let Some((index, node)) = creators {
        let role = tells(node, measure)?;
        let id = cx.vars.takes.take(Source::Step(index));
        return Ok(Amount::Var {
            of: Ref::kept(id, role),
        });
    }
    // CR 608.2c-d: "that many" of a number chosen, while what follows the
    // choice is lowered inside it.
    if own.is_none() {
        return crate::operands::chosen_number(false).ok_or_else(unproved);
    }
    let from = named::instruction(cx, producer).ok_or_else(unproved)?;
    let Instruction::Kernel { node, .. } = &cx.program.instructions[from];
    // CR 608.2h: of what each player did, "that many" is the reader's own.
    if measure.is_none() && parted(node) {
        let member = (cx.vars.named_beside(&row.path))
            .ok_or_else(|| operand("amount", "quantity_per_member"))?;
        let of = kir::Past::Step { id: keep(cx, from) };
        let player = PlayerExpr::Is {
            who: Ref::BoundVar { id: member },
        };
        return Ok(Amount::Count {
            set: SetExpr::Past {
                of,
                reached: None,
                filter: kir::Pred(vec![kir::Atom::OwnedBy { player }]),
            },
        });
    }
    let role = tells(node, measure)?;
    Ok(Amount::Var {
        of: Ref::kept(keep(cx, from), role),
    })
}

/// Whether `amount` is how many cards each of several players discarded,
/// milled or moved.
pub(in super::super) fn reads_part(cx: &StepCx<'_>, amount: &ast::Amount) -> bool {
    use crate::resolution::{Past, RefEntry, ResolvedRef};
    let Some(references::Resolved {
        entry: RefEntry::Ref(row),
    }) = references::amount(amount)
    else {
        return false;
    };
    let ResolvedRef::Past(Past::Number(producer)) = row.r#ref.as_ref() else {
        return false;
    };
    named::instruction(cx, producer).is_some_and(|from| {
        let Instruction::Kernel { node, .. } = &cx.program.instructions[from];
        parted(node)
    })
}

/// Whether several players each did the one step `node` to cards of their own.
fn parted(node: &kir::Node) -> bool {
    kir::step_of(node).is_some_and(|step| match step.verb {
        Verb::Discard { player, .. } | Verb::Mill { player, .. } => player.is_group(),
        Verb::Move {
            what:
                SetExpr::Matching {
                    zone: kir::ZoneExpr::Hand { of } | kir::ZoneExpr::Graveyard { of },
                    ..
                },
            ..
        } => of.is_group(),
        _ => false,
    })
}

/// The number of the step `node` that a word reads: `measure`, or for "that
/// many" the one its record holds.
fn tells(node: &kir::Node, measure: Option<kir::StepRole>) -> Result<kir::StepRole, Failure> {
    let unproved = || operand("amount", "quantity_unproved");
    if node.pays_any() {
        return Ok(kir::StepRole::Amount);
    }
    let step = kir::step_of(node).ok_or_else(unproved)?;
    let role = measure.unwrap_or(kir::StepRole::Amount);
    // What each of several players did is no one number.
    if measure.is_none() && step.repeats || !step.verb.row().tells(role) {
        return Err(unproved());
    }
    let several = matches!(step.verb.row().who, kir::Doer::Players(player) if player.is_group());
    if several && measure.is_none() {
        return Err(operand("amount", "quantity_per_member"));
    }
    Ok(role)
}

/// CR 608.2c, 608.2h: "for each [kind] counter removed this way" is the
/// number the block's one removal took off its one permanent.
pub(in super::super) fn counters_removed(
    cx: &mut StepCx<'_>,
    removed: &ast::AmountVariantCounterRemoval,
) -> Result<Amount, Failure> {
    let ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(counter) =
        removed.counter.as_ref()
    else {
        return Err(operand("result", "removed_counter_kind"));
    };
    let kind = crate::operands::object_counter_kind(&counter.r#type)?;
    let number = |of| Amount::Var {
        of: Ref::Past {
            of,
            role: kir::StepRole::Amount,
            side: None,
        },
    };
    if let Err(none) = producer(cx.nodes(), Did::Counters { put: false }) {
        return references::removed_as_cost(&removed.counter)
            .map(number)
            .ok_or(none);
    }
    let (index, id) = link(cx, Did::Counters { put: false })?;
    match cx.program.instructions[index].verb() {
        Some(Verb::RemoveCounters {
            from: SetExpr::One { .. },
            counter: kir::CounterPick::Named(taken),
            ..
        }) if *taken == kind && removed.scope == ast::ObjectRelationEventResultScope::ThisWay => {
            Ok(Amount::Var {
                of: Ref::kept(id, kir::StepRole::Amount),
            })
        }
        _ => Err(operand("result", "removed_counters")),
    }
}
