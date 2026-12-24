use super::*;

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
        && crate::operands::chosen_value_bound()
    {
        if of.zone.is_some() {
            return Err(operand("result", "qualified_chosen_type"));
        }
        let mut filter = of.clone();
        filter.chosen_type = None;
        let filter = crate::references::copied(of, filter);
        let mut pred = pilot_filter_relative(cx, &filter, subject)?;
        pred.0.push(crate::operands::read_chosen_value(chosen)?);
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
            zone: ast::Zone::Graveyard | ast::Zone::Hand | ast::Zone::Library,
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

/// The place of one step: what the block account and the program know, and
/// the `subject` whose own number it may be ("they lose life equal to ...").
struct Step<'s, 'a> {
    cx: &'s mut StepCx<'a>,
    subject: Option<&'s PlayerExpr>,
}

impl StepCx<'_> {
    /// CR 608.2h: a number, read as the step is performed.
    pub(crate) fn number(&mut self, amount: &ast::Amount) -> Result<Amount, Failure> {
        self.number_of(amount, None)
    }

    /// [`Self::number`], maybe of each `subject`.
    pub(crate) fn number_of(
        &mut self,
        amount: &ast::Amount,
        subject: Option<&PlayerExpr>,
    ) -> Result<Amount, Failure> {
        crate::operands::lower_number(&mut Step { cx: self, subject }, amount)
    }
}

impl crate::operands::Place for Step<'_, '_> {
    fn you(&self) -> PlayerExpr {
        PlayerExpr::you(self.cx.context)
    }
    fn member(&self) -> u32 {
        self.cx.vars.bind().id()
    }
    fn object(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure> {
        measured_object(self.cx, what)
    }
    fn player(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        pilot_player(self.cx, who)
    }
    fn count(&mut self, of: &ast::ObjectFilter) -> Result<Amount, Failure> {
        pilot_count(self.cx, of, self.subject)
    }
    fn among(&mut self, among: &ast::ObjectRef) -> Result<SetExpr, Failure> {
        match among {
            ast::ObjectRef::Each(each) => crate::operands::counted(self.count(&each.filter)?),
            ast::ObjectRef::Related(related) if related.filter.relation.is_none() => {
                let mut filter = (*related.filter).clone();
                filter.relation = Some(related.relation.clone());
                (card_result::linked_count(self.cx, &filter)?)
                    .ok_or_else(|| operand("amount", "among"))
                    .and_then(crate::operands::counted)
            }
            one => Ok(SetExpr::One {
                object: self.object(one)?,
            }),
        }
    }
    fn own(&mut self, amount: &ast::Amount) -> Result<Option<Amount>, Failure> {
        let cx = &mut *self.cx;
        Ok(Some(match amount {
            ast::Amount::X(_) => cx.bound_x().unwrap_or_else(Amount::announced_x),
            ast::Amount::KickerCount(count)
                if cx.event_is_source
                    && matches!(
                        pilot_object(cx, &count.of)?,
                        Ref::EventObject {
                            role: kir::EventObjectRole::Entered
                        }
                    ) =>
            {
                Amount::CostPayments {
                    options: crate::compose::cast_options::own(CastKeyword::Kicker),
                }
            }
            ast::Amount::DiceResult(result) => crate::operands::read_die_result(result)?,
            ast::Amount::VoteCount(count) => crate::operands::read_vote_count(&count.choice)?,
            ast::Amount::Variant(event) => match event.as_ref() {
                ast::AmountVariant::CoinFlip(wins) => coin::wins(cx, wins)?,
                ast::AmountVariant::ManaPaid(paid) => pay::paid(cx, paid)?,
                ast::AmountVariant::CounterRemoval(removed) => {
                    card_result::counters_removed(cx, removed)?
                }
                // CR 603.2: "the amount of life you gained", where the
                // account names the trigger's own life change.
                ast::AmountVariant::LifeChange(_)
                    if crate::references::amount(amount).is_some() =>
                {
                    card_result::counted(cx, amount)?
                }
                _ => return Ok(None),
            },
            ast::Amount::ThatMuch(_) => card_result::counted(cx, amount)?,
            // CR 615.12: the damage that would have been dealt is still read
            // when it can't be prevented, which the event does not record.
            ast::Amount::PreventionEventQuantity(q)
                if q.quantity != ast::AmountPreventionEventQuantityQuantity::Prevented =>
            {
                return Err(operand("amount", "prevention:incoming"));
            }
            // CR 614.1a, 615.5: "that much" of the event the replacement is
            // replacing, or the damage it prevented.
            ast::Amount::ReplacementEventQuantity(_) | ast::Amount::PreventionEventQuantity(_) => {
                if !cx.event.supplies_amount(kir::EventAmountRole::Occurrence) {
                    return Err(operand("amount", "quantity_event_unavailable"));
                }
                Amount::Var {
                    of: Ref::EventAmount,
                }
            }
            ast::Amount::PerPlayerExtremum(extremum)
                if matches!(*extremum.count, ast::PerPlayerCount::EventResult(_)) =>
            {
                card_result::greatest_discarded(cx, extremum)?
            }
            // CR 903.8: how many times the spell of the trigger's event has
            // been cast from the command zone this game.
            ast::Amount::TimesCast(cast) => {
                let object = super::super::activations::command_zone_cast_object(cast)
                    .ok_or_else(|| operand("amount", "times_cast:scope"))?;
                match pilot_object(cx, object)? {
                    Ref::EventObject {
                        role: kir::EventObjectRole::CastSpell,
                    } => kir::HistoryQuery::event_command_casts().amount(),
                    _ => return Err(operand("amount", "times_cast:object")),
                }
            }
            // CR 202.3, 208.3: of the card an earlier step showed.
            ast::Amount::Attribute(attribute) => {
                let Some(shown) = shown_card(cx, &attribute.of)? else {
                    return Ok(None);
                };
                let (_, stat) = crate::operands::measured_attribute(amount)
                    .ok_or_else(|| operand("amount", "unsupported object measure"))?;
                Amount::Total { set: shown, stat }
            }
            // CR 608.2c: the counted group reads the same account row as a
            // direct instruction addressed to those players.
            ast::Amount::PlayerCount(count)
                if !matches!(count.of.as_ref(), ast::PlayerRef::Filtered(filtered)
                    if card_result::player_result_read(filtered).is_some()) =>
            {
                Amount::CountPlayers {
                    players: crate::operands::counted_players(&count.of, cx.context, cx.vars)?,
                }
            }
            _ => return Ok(None),
        }))
    }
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

/// CR 107.3, 608.2h: the number "where X is" says X is, for the steps of the
/// sentence to read as each is performed. One that reads an earlier step's
/// result is the reading step's to lower.
pub(super) fn sentence_x(
    cx: &mut StepCx<'_>,
    sentence: &ast::Sentence,
) -> Result<Option<Amount>, Failure> {
    let bindings = sentence.bindings.as_deref().unwrap_or_default();
    let Some(printed) = crate::operands::printed_x(bindings)? else {
        return Ok(None);
    };
    if let ast::Amount::Count(count) = printed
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
    }
    let targets = cx.program.targets.len();
    let amount = cx.number(printed)?;
    if kir::amount_reads_past(&amount) {
        return Err(operand("bindings", "linked_result_lifetime"));
    }
    // A counted player's zone is where its target is announced.
    let announces = matches!(&amount, Amount::Count { set: SetExpr::Matching { zone, .. } }
        if *zone != kir::ZoneExpr::Battlefield);
    if contains_x(&amount) || !announces && cx.program.targets.len() != targets {
        return Err(operand("bindings", variant(printed)));
    }
    Ok(Some(amount))
}
