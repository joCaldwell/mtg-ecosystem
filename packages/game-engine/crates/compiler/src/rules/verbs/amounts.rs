use super::*;
use crate::step_shape::is_evaluated;

/// CR 608.2h: a bound X is read as each reading step is performed. When
/// several steps read it, every step from the first reader up to the last
/// one must be a draw, life change or damage, which move no permanent or
/// graveyard card and change no power, so each read sees the same number.
/// A count of your hand changes as you draw and is read by one step only.
/// "Damage changes no power" holds only while wither, infect and loyalty
/// damage stay unmodelled; admitting them must narrow this list.
pub(super) fn stable_rereads(
    steps: &[ast::Effect],
    reads_x: &[bool],
    x: &kir::Amount,
) -> Result<(), Failure> {
    let readers: Vec<_> = reads_x
        .iter()
        .enumerate()
        .filter_map(|(index, &reads)| reads.then_some(index))
        .collect();
    let (Some(&first), Some(&last)) = (readers.first(), readers.last()) else {
        return Err(unsupported("bindings", "unused X"));
    };
    if first == last {
        return Ok(());
    }
    if x.counts_hand()
        || !steps[first..last].iter().all(|step| {
            matches!(
                step,
                ast::Effect::Draw(_) | ast::Effect::Variant99(_) | ast::Effect::Damage(_)
            )
        })
    {
        return Err(operand("bindings", "reread_after_change"));
    }
    Ok(())
}

/// CR 608.2h: a set naming another object or a controller needs the
/// step's references. Keep the ordinary "for each" rules for plain filters.
pub(super) fn board_for_each(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    factor: &ast::Amount,
) -> Result<Amount, Failure> {
    // CR 608.2h: "for each [card] [event] this way" counts the linked step's
    // actual objects.
    if let Some(linked) = card_result::linked_count(cx, filter)? {
        return per_count(factor, linked);
    }
    if filter.characteristic_relations.is_some() {
        pilot_each_filter(cx, filter, factor, None)
    } else if names_controller(filter) || referent::other_names_antecedent(filter) {
        per_count(factor, named_board_count(cx, filter)?)
    } else {
        lower_for_each(filter, factor, cx.context)
    }
}

pub(super) fn named_board_count(
    cx: &mut StepCx<'_>,
    of: &ast::ObjectFilter,
) -> Result<Amount, Failure> {
    lower_count_with(of, cx.context, None, |filter| {
        named_board_filter(cx, filter)
    })
}

pub(super) fn pilot_each_filter(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    factor: &ast::Amount,
    subject: Option<&PlayerExpr>,
) -> Result<Amount, Failure> {
    per_count(factor, pilot_count(cx, filter, subject)?)
}

pub(super) fn per_count(factor: &ast::Amount, count: Amount) -> Result<Amount, Failure> {
    let factor = fixed_positive_amount(factor)?;
    Ok(if factor == Quantity::from(1) {
        count
    } else {
        Amount::Times {
            factor,
            of: Box::new(count),
        }
    })
}

pub(super) fn pilot_count(
    cx: &mut StepCx<'_>,
    of: &ast::ObjectFilter,
    subject: Option<&PlayerExpr>,
) -> Result<Amount, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    if let Some(chosen) = &of.chosen_type
        && crate::operands::resolution_names_value()
    {
        if of.zone.is_some() {
            return Err(operand("result", "qualified_chosen_type"));
        }
        let mut filter = of.clone();
        filter.chosen_type = None;
        let filter = crate::references::copied(of, filter);
        let mut pred = pilot_filter_relative(cx, &filter, subject)?;
        pred.0.push(crate::operands::chosen_type(
            chosen.kind.is_some(),
            false,
            false,
        )?);
        return Ok(Amount::Count {
            set: SetExpr::battlefield(pred),
        });
    }
    // CR 608.2c, 608.2h: "they controlled" in a group member's count names
    // that member, read against each result's last-known controller.
    if let (Some(ast::PlayerRef::They(_)), Some(member)) = (of.controlled_by.as_deref(), subject)
        && matches!(
            of.relation.as_deref(),
            Some(ast::ObjectRelation::EventResult(_) | ast::ObjectRelation::ZoneChange(_))
        )
    {
        let mut unowned = of.clone();
        unowned.controlled_by = None;
        if let Some(Amount::Count {
            set:
                SetExpr::Past {
                    of,
                    reached,
                    mut filter,
                },
        }) = card_result::linked_count(cx, &unowned)?
        {
            filter.0.push(Atom::ControlledBy {
                player: member.clone(),
            });
            return Ok(Amount::Count {
                set: SetExpr::Past {
                    of,
                    reached,
                    filter,
                },
            });
        }
    }
    if let Some(amount) = card_result::linked_count(cx, of)? {
        return Ok(amount);
    }
    // CR 402.3, 404.1, 608.2h: count the named owner's zone. The account
    // resolves a possessive independently of this instruction's subject.
    let owner = match of.zone.as_deref() {
        Some(ast::ZoneRef {
            zone: ast::Zone::Graveyard | ast::Zone::Hand,
            owner: Some(owner),
            depth: None,
            position: None,
        }) => match &**owner {
            Owner::PlayerRef(who) => Some(pilot_player(cx, who)?),
            Owner::Their | Owner::ThatPlayer => referent::zone_owner(cx, of)?,
            _ => None,
        },
        _ => None,
    };
    lower_count_with(of, cx.context, owner, |filter| {
        pilot_measure_filter(cx, filter, subject)
    })
}

pub(super) fn pilot_amount(cx: &mut StepCx<'_>, amount: &ast::Amount) -> Result<Amount, Failure> {
    pilot_amount_relative(cx, amount, None)
}

pub(super) fn pilot_amount_relative(
    cx: &mut StepCx<'_>,
    amount: &ast::Amount,
    subject: Option<&PlayerExpr>,
) -> Result<Amount, Failure> {
    match amount {
        ast::Amount::Fixed(number) if number.value >= 0 => Ok(Amount::fixed(number.value)),
        ast::Amount::X(_) => Ok(cx.bound_x().unwrap_or_else(Amount::announced_x)),
        ast::Amount::KickerCount(count) => {
            let object = pilot_object(cx, &count.of)?;
            if object != Ref::Source
                && !(cx.event_is_source
                    && matches!(
                        object,
                        Ref::EventObject {
                            role: kir::EventObjectRole::Entered
                        }
                    ))
            {
                return Err(operand("amount", "unlinked-kicker-count"));
            }
            Ok(Amount::CostPayments {
                options: crate::compose::cast_options::own(CastKeyword::Kicker),
            })
        }
        // CR 702.140d: the ability's own permanent, merged once per mutation.
        ast::Amount::MutationCount(count) => match pilot_object(cx, &count.of)? {
            Ref::Source => Ok(Amount::Mutations {}),
            _ => Err(operand("amount", "mutation-count-subject")),
        },
        ast::Amount::DiceResult(result) => crate::operands::read_die_result(result),
        ast::Amount::VoteCount(count) => crate::operands::read_vote_count(&count.choice),
        ast::Amount::Variant(event) if let ast::AmountVariant::CoinFlip(wins) = event.as_ref() => {
            coin::wins(cx, wins)
        }
        ast::Amount::Variant(event) if let ast::AmountVariant::ManaPaid(paid) = event.as_ref() => {
            pay_any::paid(cx, paid)
        }
        ast::Amount::Variant(event)
            if let ast::AmountVariant::CounterRemoval(removed) = event.as_ref() =>
        {
            card_result::counters_removed(cx, removed)
        }
        ast::Amount::ThatMuch(_) => card_result::counted(cx, amount),
        // CR 615.12: the damage that would have been dealt is still read
        // when it can't be prevented, which the event does not record.
        ast::Amount::PreventionEventQuantity(q)
            if q.quantity != ast::AmountPreventionEventQuantityQuantity::Prevented =>
        {
            Err(operand("amount", "prevention:incoming"))
        }
        // CR 614.1a, 615.5: "that much" of the event the replacement is
        // replacing, or the damage it prevented.
        ast::Amount::ReplacementEventQuantity(_) | ast::Amount::PreventionEventQuantity(_) => cx
            .event
            .supplies_amount(kir::EventAmountRole::Occurrence)
            .then_some(Amount::Var {
                of: Ref::EventAmount,
            })
            .ok_or_else(|| operand("amount", "quantity_event_unavailable")),
        // CR 603.2: "the amount of life you gained", where the account names
        // the trigger's own life change.
        ast::Amount::Variant(event)
            if matches!(event.as_ref(), ast::AmountVariant::LifeChange(_))
                && crate::references::amount(amount).is_some() =>
        {
            card_result::counted(cx, amount)
        }
        ast::Amount::PerPlayerExtremum(extremum) => card_result::greatest_discarded(cx, extremum),
        ast::Amount::Plus(sum) => Ok(Amount::Sum {
            terms: vec![
                pilot_amount_relative(cx, &sum.a, subject)?,
                pilot_amount_relative(cx, &sum.b, subject)?,
            ],
        }),
        ast::Amount::Minus(difference) => Ok(Amount::Difference {
            minuend: Box::new(pilot_amount_relative(cx, &difference.a, subject)?),
            subtrahend: Box::new(pilot_amount_relative(cx, &difference.b, subject)?),
        }),
        ast::Amount::Twice(twice) => Ok(Amount::Times {
            factor: 2.into(),
            of: Box::new(pilot_amount_relative(cx, &twice.of, subject)?),
        }),
        ast::Amount::Product(product) => {
            let factors: Vec<_> = product
                .factors
                .iter()
                .map(|factor| pilot_amount_relative(cx, factor, subject))
                .collect::<Result<_, _>>()?;
            crate::operands::fixed_product(factors)
        }
        ast::Amount::Devotion(devotion) => lower_devotion(devotion, cx.context),
        ast::Amount::CastCount(_)
        | ast::Amount::LifeChange(_)
        | ast::Amount::ManaSpent(_)
        | ast::Amount::PlayerActionCount(_)
        | ast::Amount::AttackedPlayerCount(_)
        | ast::Amount::CombatHistoryCount(_) => {
            crate::operands::lower_history_amount(amount, "amount")
        }
        ast::Amount::CastManaValueSum(sum) => lower_other_casts_mana_value(sum, cx.context),
        ast::Amount::CounterCount(count) => {
            use crate::operands::CounterHolder;
            crate::operands::lower_counter_amount(count, |on| {
                Ok(match on {
                    ast::AmountCounterCountOn::ObjectRef(on) => {
                        CounterHolder::Object(pilot_object(cx, on)?)
                    }
                    ast::AmountCounterCountOn::PlayerRef(who) => {
                        CounterHolder::Player(pilot_player(cx, who)?)
                    }
                })
            })
        }
        ast::Amount::DistinctCount(distinct) => pilot_distinct(cx, distinct, subject),
        ast::Amount::Count(count) => pilot_count(cx, &count.of, subject),
        // CR 608.2h: "the greatest power among creatures sacrificed this
        // way", each read as it last was.
        ast::Amount::AttributeExtremum(extremum)
            if extremum.extremum == ast::AmountAttributeExtremumExtremum::Maximum
                && extremum.among.relation.is_some()
                && let Some(Amount::Count { set }) =
                    card_result::linked_count(cx, &extremum.among)? =>
        {
            let member = cx.vars.bind();
            let stat = crate::operands::attribute_stat(extremum.attribute);
            Ok(Amount::greatest_stat_of(member.id(), set, stat))
        }
        ast::Amount::AttributeSum(sum) => Ok(Amount::Total {
            set: among(cx, &sum.among, subject)?
                .ok_or_else(|| operand("amount", "attribute_sum:among"))?,
            stat: crate::operands::attribute_stat(sum.attribute),
        }),
        ast::Amount::AttributeExtremum(extremum) => {
            let member = cx.vars.bind();
            crate::operands::lower_greatest(extremum, cx.context, member.id(), "amount", |filter| {
                pilot_measure_filter(cx, filter, subject)
            })
        }
        ast::Amount::Attribute(attribute) => {
            use ast::PropertyConstraintProperty as Property;
            let stat = match attribute.attribute {
                Property::Power => kir::Stat::Power,
                Property::Toughness => kir::Stat::Toughness,
                Property::ManaValue => kir::Stat::ManaValue,
                _ => return Err(operand("amount", "unsupported object measure")),
            };
            if let Some(shown) = shown_card(cx, &attribute.of)? {
                return Ok(Amount::Total { set: shown, stat });
            }
            let object = measured_object(cx, &attribute.of)?;
            Ok(Amount::StatOf { object, stat })
        }
        // CR 102.2-102.3: "the number of opponents you have" counts the
        // live opponents as the step reads it.
        ast::Amount::OpponentCount(count) => match pilot_player(cx, &count.who)? {
            player if player.is_you() => Ok(Amount::CountPlayers {
                players: PlayerExpr::opponents_of(player),
            }),
            _ => Err(operand("amount", "opponent_count:not_you")),
        },
        // CR 608.2c: the counted group reads the same account row as
        // a direct instruction addressed to those players.
        ast::Amount::PlayerCount(count) => match count.of.as_ref() {
            ast::PlayerRef::Filtered(filtered)
                if card_result::player_result_read(filtered).is_some() =>
            {
                Ok(Amount::CountPlayers {
                    players: pilot_player(cx, &count.of)?,
                })
            }
            _ => crate::operands::lower_player_count(count, cx.context, cx.vars),
        },
        ast::Amount::LifeTotal(total) => Ok(Amount::LifeOf {
            player: pilot_player(cx, &total.of)?,
        }),
        // CR 102.2-102.3, 608.2h: one player's total, the highest in a group.
        ast::Amount::LifeTotalExtremum(highest)
            if highest.extremum == ast::AmountAttributeExtremumExtremum::Maximum =>
        {
            let players = pilot_player(cx, &highest.among)?;
            let var = cx.vars.bind();
            Ok(Amount::Greatest {
                var: var.id(),
                over: kir::Domain::players(players),
                of: Box::new(Amount::LifeOf {
                    player: PlayerExpr::Is {
                        who: Ref::BoundVar { id: var.id() },
                    },
                }),
            })
        }
        ast::Amount::Half(half) => fraction(cx, &half.of, 2, half.round, subject),
        ast::Amount::Third(third) => fraction(cx, &third.of, 3, third.round, subject),
        _ => Err(operand("amount", variant(amount))),
    }
}

/// CR 107.1a: a half or a third of a number, rounded as printed.
fn fraction(
    cx: &mut StepCx<'_>,
    of: &ast::Amount,
    divisor: u8,
    round: ast::AmountHalfRound,
    subject: Option<&PlayerExpr>,
) -> Result<Amount, Failure> {
    let round_up = match round {
        ast::AmountHalfRound::Up => true,
        ast::AmountHalfRound::Down => false,
        ast::AmountHalfRound::Exact => return Err(operand("amount", "fraction:exact")),
    };
    Ok(Amount::Fraction {
        of: Box::new(pilot_amount_relative(cx, of, subject)?),
        divisor,
        round_up,
    })
}

/// CR 608.2h, 701.20a: the one card an earlier step showed where it still
/// is ("reveal the top card of your library. You gain life equal to that
/// card's toughness"), as the set that is empty when there was none. An
/// instruction between them that can move a card is refused.
fn shown_card(cx: &StepCx<'_>, of: &ast::ObjectRef) -> Result<Option<SetExpr>, Failure> {
    let Some((shown, _)) = crate::references::inspection(of) else {
        return Ok(None);
    };
    let shows = |Instruction::Kernel { node, .. }: &Instruction| {
        matches!(node.unnamed(),
            kir::Node::Inspect { var, .. } | kir::Node::Choose { var, .. } if *var == shown)
    };
    let stays = |verb: &kir::Verb| {
        matches!(
            verb,
            kir::Verb::GainLife { .. }
                | kir::Verb::LoseLife { .. }
                | kir::Verb::Damage { .. }
                | kir::Verb::Continuous { .. }
                | kir::Verb::PutCounters { .. }
        )
    };
    let since = (cx.program.instructions.iter().rposition(shows)).map_or(0, |at| at + 1);
    let moves = cx.program.instructions[since..]
        .iter()
        .any(|Instruction::Kernel { node, .. }| node.any_verb(&mut |verb| !stays(verb)));
    match moves {
        true => Err(operand("amount", "shown_card:moved")),
        false => Ok(Some(SetExpr::Revealed {
            var: shown,
            filter: kir::Pred::default(),
            except: None,
        })),
    }
}

/// The set "among [objects]" reads: those a filter would count, or those of
/// an earlier step ("the creatures sacrificed this way").
fn among(
    cx: &mut StepCx<'_>,
    among: &ast::ObjectRef,
    subject: Option<&PlayerExpr>,
) -> Result<Option<SetExpr>, Failure> {
    let count = match among {
        ast::ObjectRef::Each(each) => pilot_count(cx, &each.filter, subject)?,
        ast::ObjectRef::Related(related) if related.filter.relation.is_none() => {
            let mut filter = (*related.filter).clone();
            filter.relation = Some(related.relation.clone());
            match card_result::linked_count(cx, &filter)? {
                Some(count) => count,
                None => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    Ok(match count {
        Amount::Count { set } => Some(set),
        _ => None,
    })
}

/// CR 105.2, 202.2, 608.2h: the number of colours one object has, or the
/// objects of a set have among them, read as the effect is applied ("for
/// each of that spell's colors", "for each color among permanents you
/// control"). One object is a set of one; a set is the one the same filter
/// would count, or an earlier step's, whose card types also count
/// (CR 205.2a). Other characteristics stay rejected here.
fn pilot_distinct(
    cx: &mut StepCx<'_>,
    distinct: &ast::AmountDistinctCount,
    subject: Option<&PlayerExpr>,
) -> Result<Amount, Failure> {
    use ast::AmountDistinctCountCharacteristic as C;
    let characteristic = match distinct.characteristic {
        C::Color => kir::DistinctCharacteristic::Color,
        C::CardType => kir::DistinctCharacteristic::CardType,
        _ => return Err(operand("amount", "distinct_count:characteristic")),
    };
    let set = match distinct.among.as_ref() {
        one @ (ast::ObjectRef::It(_) | ast::ObjectRef::That(_)) => SetExpr::One {
            object: pilot_object(cx, one)?,
        },
        several => {
            among(cx, several, subject)?.ok_or_else(|| operand("amount", "distinct_count:among"))?
        }
    };
    if characteristic == kir::DistinctCharacteristic::CardType && set.kept_id().is_none() {
        return Err(operand("amount", "distinct_count:characteristic"));
    }
    Ok(Amount::Distinct {
        set,
        characteristic,
    })
}

/// Whether a bound X's value itself reads the announced X.
pub(super) fn contains_x(amount: &Amount) -> bool {
    match amount {
        Amount::Var {
            of: Ref::AnnouncedX,
        } => true,
        Amount::Times { of, .. } => contains_x(of),
        Amount::Sum { terms } => terms.iter().any(contains_x),
        Amount::Difference {
            minuend,
            subtrahend,
        } => contains_x(minuend) || contains_x(subtrahend),
        _ => false,
    }
}

/// CR 903.8: how many times the spell of the trigger's event has been cast
/// from the command zone this game.
fn event_spell_command_casts(
    cx: &mut StepCx<'_>,
    cast: &ast::AmountTimesCast,
) -> Result<Amount, Failure> {
    let object = super::super::activations::command_zone_cast_object(cast)
        .ok_or_else(|| operand("amount", "times_cast:scope"))?;
    match pilot_object(cx, object)? {
        Ref::EventObject {
            role: kir::EventObjectRole::CastSpell,
        } => Ok(kir::HistoryQuery::event_command_casts().amount()),
        _ => Err(operand("amount", "times_cast:object")),
    }
}

pub(super) fn pilot_x_binding(
    cx: &mut StepCx<'_>,
    sentence: &ast::Sentence,
) -> Result<Option<Amount>, Failure> {
    let bindings = sentence.bindings.as_deref().unwrap_or_default();
    let original = match lower_x_binding(bindings, cx.context, cx.vars) {
        Ok(amount) => return Ok(amount),
        Err(failure) => failure,
    };
    // CR 608.2h, 903.8: the total of one object's casts does not change
    // while the effect applies, whichever instruction reads it.
    if let [binding] = bindings
        && let ast::Amount::TimesCast(cast) = &*binding.value
        && binding.as_of.is_none()
    {
        return event_spell_command_casts(cx, cast).map(Some);
    }
    if !sentence.steps.iter().all(|step| {
        is_evaluated(step)
            || matches!(
                step,
                ast::Effect::Pump(_)
                    | ast::Effect::Amass(_)
                    | ast::Effect::GainAbilities(_)
                    | ast::Effect::AddMana(_)
            )
    }) {
        return Err(original);
    }
    let [binding] = bindings else {
        return Err(original);
    };
    if binding.as_of.is_some() {
        return Err(original);
    }
    if let ast::Amount::Count(count) = &*binding.value
        && let Some(zone) = &count.of.zone
        && matches!(zone.zone, ast::Zone::Graveyard | ast::Zone::Hand)
    {
        // Allocate a target on the first step before lowering the count,
        // preserving announcement order. The account identifies its slot.
        let who = match sentence.steps.first() {
            Some(ast::Effect::Draw(draw)) => Some(&draw.who),
            Some(ast::Effect::Mill(mill)) => Some(&mill.who),
            Some(ast::Effect::Variant99(life)) => Some(&life.who),
            _ => None,
        };
        if let Some(who) = who
            && matches!(
                who.as_ref(),
                ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_)
            )
            && referent::zone_owner_names(&count.of, who)
        {
            pilot_player(cx, who)?;
        }
        let value = pilot_count(cx, &count.of, None)?;
        if kir::amount_reads_past(&value) {
            return Err(operand("bindings", "linked_result_lifetime"));
        }
        return Ok(Some(value));
    }
    let target_count = cx.program.targets.len();
    // CR 404.2, 608.2h: a pump can bind X to the CDA's public set,
    // read once as the effect begins.
    let amount = if matches!(sentence.steps.as_slice(), [ast::Effect::Pump(_)])
        && matches!(&*binding.value, ast::Amount::DistinctCount(x)
            if x.characteristic == ast::AmountDistinctCountCharacteristic::CardType)
    {
        super::super::statics::cda_value(&binding.value)
            .ok()
            .filter(Amount::counts_graveyard_types)
    } else {
        pilot_amount(cx, &binding.value).ok()
    };
    let Some(amount) = amount else {
        return Err(original);
    };
    if kir::amount_reads_past(&amount) {
        return Err(operand("bindings", "linked_result_lifetime"));
    }
    if contains_x(&amount) || cx.program.targets.len() != target_count {
        return Err(original);
    }
    Ok(Some(amount))
}
