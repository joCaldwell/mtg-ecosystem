use super::*;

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
    use ast::ZoneRefOwner as Owner;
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
    fn target_player(
        &mut self,
        who: &ast::PlayerRef,
        among: PlayerExpr,
    ) -> Result<PlayerExpr, Failure> {
        self.cx.target_players(who, among)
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
        self.cx
            .event
            .subject()
            .map(|role| Ref::EventObject { role })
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
        use ast::ZoneRefOwner as Owner;
        match (
            of.zone.as_deref().and_then(|zone| zone.owner.as_deref()),
            self.mover,
        ) {
            (Some(Owner::Their | Owner::ThatPlayer), Some(mover)) => Ok(Some(mover.clone())),
            _ => zone_of(self.cx, of),
        }
    }
    fn among(&mut self, among: &ast::ObjectRef) -> Result<SetExpr, Failure> {
        // CR 400.7j, 608.2h: measure what the earlier action actually
        // produced, including a short or empty result, before any
        // single-object fallback. The set checker requires public facts.
        if let ast::ObjectRef::That(mention) = among
            && mention.plural.is_some()
            && let Some(earlier) = named::earlier(self.cx, among)?
        {
            let filter = if card_result::bare_card_filter(&mention.filter) {
                Pred::default()
            } else {
                crate::operands::describe(&mention.filter, Thing::said(&mention.filter), self)?
            };
            return Ok(SetExpr::Past {
                of: kir::Past::Step {
                    id: earlier.name(self.cx),
                },
                reached: None,
                filter,
            });
        }
        if let ast::ObjectRef::That(mention) = among
            && mention.plural.is_some()
            && card_result::bare_card_filter(&mention.filter)
            && let Some(group @ SetExpr::Targets { .. }) = named::live(self.cx, among)?
        {
            return Ok(group);
        }
        match among {
            ast::ObjectRef::Each(each) => crate::operands::counted(self.count(&each.filter)?),
            ast::ObjectRef::Related(related) if related.filter.relation.is_none() => {
                let mut filter = (*related.filter).clone();
                filter.relation = Some(related.relation.clone());
                if let Some(of) = references::paid_as(among) {
                    return card_result::paid_group(of, &filter, self.cx.context);
                }
                (card_result::linked_count(self.cx, &filter)?)
                    .ok_or_else(|| operand("amount", "among"))
                    .and_then(crate::operands::counted)
            }
            one => match referent::acted_together(self.cx, one) {
                Some(group) => crate::operands::counted(self.count(&group)?),
                None => Ok(SetExpr::One {
                    object: self.object(one)?,
                }),
            },
        }
    }
    fn own(&mut self, amount: &ast::Amount) -> Result<Option<Amount>, Failure> {
        let cx = &mut *self.cx;
        Ok(Some(match amount {
            ast::Amount::X(_) => cx.bound_x()?.unwrap_or_else(Amount::announced_x),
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
                // CR 603.2, 608.2h: the step or trigger the account names.
                ast::AmountVariant::LifeChange(_) => {
                    card_result::measured(cx, amount, kir::StepRole::Amount)?
                }
                ast::AmountVariant::Damage(damage) => card_result::damage(cx, amount, damage)?,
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
            ast::Amount::Happened(said)
                if let Some(object) = crate::compose::turn_facts::command_casts_of(&said.of) =>
            {
                match pilot_object(cx, object)? {
                    Ref::EventObject {
                        role: kir::EventObjectRole::CastSpell,
                    } => kir::HistoryQuery::event_command_casts().amount(),
                    _ => return Err(operand("amount", "times_cast:object")),
                }
            }
            // CR 202.3, 208.3: of the card an earlier step showed.
            ast::Amount::Attribute(attribute) => {
                let nodes =
                    (cx.program.instructions.iter()).map(|Instruction::Kernel { node, .. }| node);
                let Some(shown) = shown_card(nodes, &attribute.of)? else {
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
/// instruction between them, the last of `steps`, that can move a card is
/// refused.
pub(crate) fn shown_card<'n>(
    steps: impl DoubleEndedIterator<Item = &'n kir::Node>,
    of: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    let Some(references::Shown { var: shown, .. }) = references::shown(of) else {
        return Ok(None);
    };
    let shows = |node: &&kir::Node| {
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
    let moves = (steps.rev().take_while(|node| !shows(node)))
        .any(|node| node.any_verb(&mut |verb| !stays(verb)));
    match moves {
        true => Err(operand("amount", "shown_card:moved")),
        false => Ok(Some(SetExpr::shown(shown, kir::Pred::default()))),
    }
}

/// Whether a bound X's value itself reads the announced X.
pub(super) fn contains_x(amount: &Amount) -> bool {
    amount.is_announced_x() || amount.parts().any(contains_x)
}

/// CR 107.3i, 608.2h: the X a sentence says a number is. It is read once, right
/// before the first step that prints it, after that step has announced its
/// targets (CR 601.2c); the steps after that one read what was kept.
pub(crate) struct SentenceX<'a> {
    printed: Option<&'a ast::Amount>,
    /// Whether more than one step reads it.
    several: bool,
    /// What a reader reads.
    value: std::cell::RefCell<Option<Amount>>,
    /// The name ([`Names::ahead`](crate::compose::names::Names::ahead)) and the
    /// number of a reading not yet placed before its step.
    unplaced: std::cell::RefCell<Option<((u32, u32), Amount)>>,
}

impl<'a> SentenceX<'a> {
    pub(super) fn printed(printed: &'a ast::Amount, several: bool) -> Self {
        Self {
            printed: Some(printed),
            several,
            value: None.into(),
            unplaced: None.into(),
        }
    }

    pub(super) fn is(amount: Amount) -> Self {
        Self {
            printed: None,
            several: false,
            value: Some(amount).into(),
            unplaced: None.into(),
        }
    }

    /// Puts the reading the step lowered from `start` on asked for before it.
    pub(super) fn place(
        &self,
        program: &mut SpellProgram,
        start: usize,
        source_block: u32,
        vars: &VarIds,
    ) {
        let Some(((id, floor), amount)) = self.unplaced.take() else {
            return;
        };
        vars.names.placed(floor);
        let node = kir::Node::Read { amount }.keep(id);
        program
            .instructions
            .insert(start, Instruction::Kernel { node, source_block });
        references::shifted(start);
    }
}

impl StepCx<'_> {
    /// The bound X, which the step then has read. A caller uses it for every
    /// X of its step, and announces the step's targets first.
    pub(crate) fn bound_x(&mut self) -> Result<Option<Amount>, Failure> {
        let Some(x) = self.x else {
            return Ok(None);
        };
        self.x_consumed = true;
        if let Some(value) = &*x.value.borrow() {
            return Ok(Some(value.clone()));
        }
        let printed = x.printed.expect("an unread X is printed");
        let amount = self.unbound(printed)?;
        let value = match x.several {
            true => {
                let before = crate::compose::names::nodes(&self.program.instructions);
                let (id, floor) = self.vars.names.ahead(before);
                x.unplaced.replace(Some(((id, floor), amount)));
                Amount::Var {
                    of: Ref::kept(id, kir::StepRole::Amount),
                }
            }
            false => amount,
        };
        x.value.replace(Some(value.clone()));
        Ok(Some(value))
    }

    /// CR 601.2c, 608.2h: what a step acts on and its number. What it acts on
    /// is chosen before the number is read, so the number can read it. A
    /// number that announces a target of its own prints it first.
    pub(super) fn then_number<T>(
        &mut self,
        mut on: impl FnMut(&mut Self) -> Result<T, Failure>,
        mut number: impl FnMut(&mut Self) -> Result<Amount, Failure>,
    ) -> Result<(T, Amount), Failure> {
        let first = self.program.targets.len();
        let before = (self.program.targets.clone(), self.slots.clone());
        let chosen = on(self)?;
        let last = self.program.targets.len();
        let amount = number(self)?;
        if first == last || last == self.program.targets.len() {
            return Ok((chosen, amount));
        }
        (self.program.targets, *self.slots) = before;
        let amount = number(self)?;
        Ok((on(self)?, amount))
    }

    /// The number `printed` that a sentence says X is.
    pub(super) fn unbound(&mut self, printed: &ast::Amount) -> Result<Amount, Failure> {
        let (x, subject) = (self.x.take(), self.subject.take());
        let targets = self.program.targets.len();
        let amount = self.number(printed);
        (self.x, self.subject) = (x, subject);
        let amount = amount?;
        // A counted player's zone is where its target is announced.
        let announces = matches!(&amount, Amount::Count { set: SetExpr::Matching { zone, .. } }
            if *zone != kir::ZoneExpr::Battlefield);
        if contains_x(&amount) || !announces && self.program.targets.len() != targets {
            return Err(operand("bindings", variant(printed)));
        }
        Ok(amount)
    }
}
