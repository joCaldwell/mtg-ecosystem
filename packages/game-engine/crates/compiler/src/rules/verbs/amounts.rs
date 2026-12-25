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
                ast::Effect::Draw(_) | ast::Effect::Variant98(_) | ast::Effect::Damage(_)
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
    per_count(factor, pilot_count(cx, filter, None)?)
}

/// CR 400.1, 608.2c: whose zone the account says `of`'s cards are in.
fn zone_of(cx: &mut StepCx<'_>, of: &ast::ObjectFilter) -> Result<Option<PlayerExpr>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    match of.zone.as_deref().and_then(|zone| zone.owner.as_deref()) {
        Some(Owner::PlayerRef(who)) => cx.doer(who).map(Some),
        Some(Owner::Their | Owner::ThatPlayer) => referent::zone_owner(cx, of),
        _ => Ok(None),
    }
}

pub(super) fn pilot_each_filter(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    factor: &ast::Amount,
    subject: Option<&PlayerExpr>,
) -> Result<Amount, Failure> {
    per_count(factor, pilot_count(cx, filter, subject)?)
}

pub(super) fn pilot_count(
    cx: &mut StepCx<'_>,
    of: &ast::ObjectFilter,
    subject: Option<&PlayerExpr>,
) -> Result<Amount, Failure> {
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
    // "Each player ... they control" needs a separate read per member,
    // whereas this operand is one shared quantity (CR 608.2c,h).
    if subject.is_some_and(PlayerExpr::is_group)
        && matches!(of.controlled_by.as_deref(), Some(ast::PlayerRef::They(_)))
    {
        return Err(operand("filter", "per_player_controller"));
    }
    // A step's "you" is second person. Its third-person count filter
    // can refer to an event player and cannot inherit that local "you".
    let subject = subject.filter(|player| !player.is_you());
    crate::operands::count(of, &mut cx.at(subject))
}

/// The place of one step: what the block account and the program know, and
/// the `subject` whose own number it may be ("they lose life equal to ...").
pub(super) struct Step<'s, 'a> {
    pub(super) cx: &'s mut StepCx<'a>,
    pub(super) subject: Option<&'s PlayerExpr>,
    /// Whose "their graveyard" is.
    pub(super) mover: Option<&'s PlayerExpr>,
}

impl<'a> StepCx<'a> {
    pub(super) fn at<'s>(&'s mut self, subject: Option<&'s PlayerExpr>) -> Step<'s, 'a> {
        Step {
            cx: self,
            subject,
            mover: None,
        }
    }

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
        crate::operands::lower_number(&mut self.at(subject), amount)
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
    fn that_one(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        self.cx.that_player(who)
    }
    fn known(&mut self, who: &ast::PlayerRef) -> Result<Option<PlayerExpr>, Failure> {
        match (who, self.subject) {
            (ast::PlayerRef::They(_), Some(subject)) => Ok(Some(subject.clone())),
            _ => self.cx.known_player(who),
        }
    }
    fn another(&self, of: &crate::operands::Who) -> PlayerExpr {
        use kir::EventPlayerRole::DamagedPlayer;
        let opponents = PlayerExpr::opponents_of(self.you());
        match *of == crate::operands::Who::Each(opponents) && self.cx.event.supplies(DamagedPlayer)
        {
            true => PlayerExpr::event(DamagedPlayer),
            false => self.you(),
        }
    }
    fn vars(&self) -> Option<&crate::compose::vars::VarIds<'_>> {
        Some(self.cx.vars)
    }
    fn count(&mut self, of: &ast::ObjectFilter) -> Result<Amount, Failure> {
        pilot_count(self.cx, of, self.subject)
    }
    fn lasting(&self) -> bool {
        false
    }
    fn other(&mut self, of: &ast::ObjectFilter) -> Result<Option<Ref>, Failure> {
        match of.other {
            None => return Ok(None),
            Some(false) => return Err(operand("describe", "other:false")),
            Some(true) => {}
        }
        if let Some(other) = referent::excluded_other(self.cx, of)? {
            return Ok(Some(other));
        }
        if self.cx.context == Context::Spell && references::other(of).is_none() {
            return Err(operand("describe", "other:unnamed"));
        }
        Ok(Some(Ref::Source))
    }
    fn than(&mut self) -> Option<Ref> {
        than(self.cx)
    }
    fn that_player(&mut self, of: &ast::ObjectFilter) -> Result<PlayerExpr, Failure> {
        referent::filter_controller(self.cx, of)
    }
    fn related(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure> {
        match what {
            ast::ObjectRef::Target(_) => pilot_object(self.cx, what),
            _ => referent::permanent(self.cx, what),
        }
    }
    fn owner(&mut self, of: &ast::ObjectFilter) -> Result<Option<PlayerExpr>, Failure> {
        use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
        match (
            of.zone.as_deref().and_then(|zone| zone.owner.as_deref()),
            self.mover,
        ) {
            (Some(Owner::Their | Owner::ThatPlayer), Some(mover)) => Ok(Some(mover.clone())),
            _ => zone_of(self.cx, of),
        }
    }
    fn among(&mut self, among: &ast::ObjectRef) -> Result<SetExpr, Failure> {
        match among {
            ast::ObjectRef::Each(each) => crate::operands::counted(self.count(&each.filter)?),
            ast::ObjectRef::Related(related) if related.filter.relation.is_none() => {
                let mut filter = (*related.filter).clone();
                filter.relation = Some(related.relation.clone());
                if references::names_cost(among) {
                    return card_result::paid_group(&filter, self.cx.context);
                }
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
                    players: crate::operands::player(&count.of, &mut cx.at(None))?,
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
        false => Ok(Some(SetExpr::shown(shown, kir::Pred::default()))),
    }
}

/// Whether a bound X's value itself reads the announced X.
pub(super) fn contains_x(amount: &Amount) -> bool {
    amount.is_announced_x() || amount.parts().any(contains_x)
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
            Some(ast::Effect::Variant98(life)) => Some(&life.who),
            _ => None,
        };
        if let Some(who) = who
            && matches!(
                who.as_ref(),
                ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_)
            )
            && referent::zone_owner_names(&count.of, who)
        {
            cx.doer(who)?;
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
