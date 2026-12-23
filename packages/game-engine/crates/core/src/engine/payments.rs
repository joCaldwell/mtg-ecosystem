use super::*;
use activation_payment::{BoundPayment, PaymentBinding};
use mtg_contracts::kir::PlayerAction;

mod tap_keywords;
pub(in crate::engine) use tap_keywords::{
    TapKeywords, activation_tap_keywords, entry_tap_keywords, open_tap_keywords,
    proposed_tap_keywords, tap_candidates_for,
};

/// CR 106.6: the purchase that owns this exact payment window. `x_cost`:
/// the cost being paid contains {X} (CR 107.3, 601.2f).
#[derive(Clone)]
pub(in crate::engine) enum ManaUse {
    Spell {
        spell: Characteristics,
        x_cost: bool,
    },
    Activation {
        source: Option<Characteristics>,
        battlefield: bool,
        x_cost: bool,
    },
    Resolution {
        x_cost: bool,
    },
}

impl ManaUse {
    pub(super) fn permits(&self, rule: &mtg_contracts::ManaUnitRule) -> bool {
        let (Self::Spell { x_cost, .. }
        | Self::Activation { x_cost, .. }
        | Self::Resolution { x_cost }) = self;
        (*x_cost && rule.permits_cost_with_x())
            || match self {
                Self::Spell { spell, .. } => rule.permits_spell(spell),
                Self::Activation {
                    source,
                    battlefield,
                    ..
                } => rule.permits_activation(source.as_ref(), *battlefield),
                Self::Resolution { .. } => rule.permits_resolution_payment(),
            }
    }
}

/// CR 106.6: the pool, production offers and viewer hint belong to the
/// same payment, including a mana ability nested inside another payment.
pub(super) fn payment_use(txn: &RulesTxn) -> Result<ManaUse, String> {
    match &txn.state.rules.frame {
        Frame::Mana { .. } | Frame::SpendMana { .. } => txn.announced_mana_use(txn.top()?),
        Frame::ManaAbility { activation } => txn.activation_mana_use(activation.source, None),
        Frame::ResolutionPayment { payment, .. } => {
            resolution_payment::resolution_use(txn, payment)
        }
        Frame::SpecialAction { payment } => {
            face_down::special_action_use(txn, payment.kind, payment.object)
        }
        Frame::DeclarationPayment { .. } => Ok(declaration_cost::DECLARATION_USE),
        _ => Err("missing mana payment frame".into()),
    }
}

/// Lack of funds is an ordinary casting outcome; corrupt inputs are not.
#[derive(Debug, PartialEq, Eq)]
pub enum PaymentError {
    InsufficientMana,
    Invariant(&'static str),
}
impl From<PaymentError> for String {
    fn from(error: PaymentError) -> Self {
        match error {
            PaymentError::InsufficientMana => "insufficient mana".into(),
            PaymentError::Invariant(reason) => reason.into(),
        }
    }
}

/// Successful completion is distinct from a rules inability to pay and from
/// an engine error. This receipt is produced only after every cost and the one
/// cast occurrence; a caller, rather than the payment primitive, owns resumption.
#[derive(Debug, PartialEq, Eq)]
pub struct AnnouncementCompleted {
    pub stack_id: StackId,
    pub controller: PlayerId,
}
#[derive(Debug, PartialEq, Eq)]
pub enum AnnouncementPayment {
    Completed(AnnouncementCompleted),
    Unpayable,
}

fn can_pay_life(txn: &RulesTxn, player: PlayerId, amount: &Quantity) -> Result<bool, String> {
    let life = &txn
        .state
        .rules
        .players
        .get(usize::from(player.0))
        .ok_or("missing life payer")?
        .life;
    Ok(*amount == Quantity::zero()
        || (*amount > Quantity::zero()
            && *life >= *amount
            && !txn.player_restricted(player, PlayerAction::LoseLife)?))
}

pub(super) fn phyrexian_life(choices: &[HybridPayment]) -> Quantity {
    let mut total = Quantity::zero();
    for choice in choices {
        if *choice == HybridPayment::PayTwoLife {
            total.add(&2.into());
        }
    }
    total
}

impl RulesTxn {
    /// CR 119.4: whether `player` can pay `amount` life. Paying 0 is always
    /// possible (CR 119.4b, 118.3); a player who can't lose life can pay
    /// no other amount (CR 119.8). Every life payment and every offer of
    /// one reads this.
    #[inline]
    pub fn can_pay_life(&self, player: PlayerId, amount: &Quantity) -> Result<bool, String> {
        can_pay_life(self, player, amount)
    }

    #[inline]
    pub(super) fn announcement_life_cost(&self, stack: &StackInstance) -> Result<Quantity, String> {
        announcement_life_cost(self, stack)
    }

    /// CR 107.3a, 118.3, 119.4: the greatest X a spell's "pay X life" cost
    /// can pay beside the cast's other life payments; `None` when no
    /// required cost pays X life.
    #[inline]
    pub(super) fn life_x_limit(&self, stack: &StackInstance) -> Result<Option<Quantity>, String> {
        life_x_limit(self, stack)
    }

    #[cfg(any(test, feature = "testkit"))]
    #[inline]
    pub(crate) fn can_pay(&self, player: PlayerId, cost: &ManaCost) -> Result<bool, String> {
        can_pay(self, player, cost)
    }

    #[inline]
    pub(super) fn mana_payment_pool(
        &self,
        player: PlayerId,
        use_on: &ManaUse,
    ) -> Result<ManaPool, String> {
        mana_payment_pool(self, player, use_on)
    }

    /// CR 601.2h: the mana the pool holds for what `pay` picked from
    /// [`Self::mana_payment_pool`].
    #[inline]
    pub(super) fn selected_mana(
        &self,
        player: PlayerId,
        use_on: &ManaUse,
        pay: &PayAnswer,
    ) -> Result<ManaUnits, String> {
        selected_mana(self, player, use_on, pay)
    }

    #[inline]
    pub(super) fn can_pay_for(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        use_on: ManaUse,
    ) -> Result<bool, String> {
        can_pay_for(self, player, cost, use_on)
    }

    #[inline]
    pub(super) fn announced_mana_use(&self, stack: &StackInstance) -> Result<ManaUse, String> {
        announced_mana_use(self, stack)
    }

    /// A mana ability, or an activation quoted before X: no {X} is paid.
    #[inline]
    pub(super) fn activation_mana_use(
        &self,
        source: ObjectId,
        last: Option<&ObjectBefore>,
    ) -> Result<ManaUse, String> {
        activation_mana_use(self, source, last, false)
    }

    #[inline]
    pub(super) fn can_pay_announced(
        &self,
        stack: &StackInstance,
        cost: &ManaCost,
    ) -> Result<bool, String> {
        can_pay_announced(self, stack, cost)
    }

    #[inline]
    pub(super) fn validate_announced_allocation(
        &self,
        stack: &StackInstance,
        cost: &ManaCost,
        spending: &ManaUnits,
    ) -> Result<(), String> {
        validate_announced_allocation(self, stack, cost, spending)
    }

    #[inline]
    pub(super) fn validate_spending(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        use_on: &ManaUse,
        spending: &ManaUnits,
    ) -> Result<(), String> {
        validate_spending(self, player, cost, use_on, spending)
    }

    #[inline]
    fn delve_candidates(&self, entry: &StackInstance) -> Result<Vec<ObjectId>, String> {
        delve_candidates(self, entry)
    }

    // CR 601.2h, 702.51: this ability taps a creature as spell payment.
    // Improvise (CR 702.126) taps artifacts and pays generic mana only.
    // The permanent's own tap abilities and summoning sickness are irrelevant.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn tap_payment_candidates(
        &self,
        entry: &StackInstance,
    ) -> Result<Vec<(ObjectId, Vec<mtg_view::TapPay>)>, String> {
        tap_payment_candidates(self, entry)
    }

    #[inline]
    pub(super) fn mana_owed(
        &self,
        entry: &StackInstance,
        cast: &Casting,
    ) -> Result<ManaCost, String> {
        mana_owed(self, entry, cast)
    }

    #[inline]
    pub(super) fn mana_due(
        &self,
        entry: &StackInstance,
        cast: &Casting,
    ) -> Result<ManaCost, String> {
        mana_due(self, entry, cast)
    }

    // CR 601.2g-h and 702.66a-b: choose cards after the mana ability window
    // and keep the locked total intact. Exile only when payment commits.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    /// CR 702.66a: how many cards delve could exile for `generic` mana.
    pub(super) fn delve_cards(
        &self,
        entry: &StackInstance,
        generic: &Quantity,
    ) -> Result<Option<u32>, String> {
        let cards = delve_candidates(self, entry)?.len() as u32;
        let most = cards.min(generic.to_u32().unwrap_or(u32::MAX));
        Ok((most > 0).then_some(most))
    }

    pub(super) fn delve_decision(&self, cast: &Casting) -> Result<Option<Decision<Rules>>, String> {
        delve_decision(self, cast)
    }

    /// Quote whether the caster can finish producing mana with the current
    /// pool and the payment choices that would follow.
    #[inline]
    pub fn quote_finish_spell_mana(&self, viewer: PlayerId) -> Result<bool, String> {
        quote_finish_spell_mana(self, viewer)
    }

    #[inline]
    pub(in crate::engine) fn free_mana(&self, cast: &Casting) -> Result<bool, String> {
        free_mana(self, cast)
    }

    #[inline]
    pub(in crate::engine) fn spend_free_mana(&mut self, cast: Casting) -> Result<(), String> {
        spend_free_mana(self, cast)
    }

    #[inline]
    pub(super) fn finish_mana_frame(&self, cast: Casting) -> Result<Frame, String> {
        finish_mana_frame(self, cast)
    }

    // CR 601.2h / 118.3: the payer chooses which available mana pays generic
    // costs. A complete selection must satisfy every colored symbol and pay
    // exactly the total cost. Never silently spend a different color.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[cfg(any(test, feature = "testkit"))]
    #[inline]
    pub(crate) fn selected_payment_pool(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        spending: &BTreeMap<Color, Quantity>,
    ) -> Result<BTreeMap<Color, Quantity>, String> {
        selected_payment_pool(self, player, cost, spending)
    }

    #[inline]
    pub(super) fn spend_mana_step(&mut self, cast: Casting) -> Result<(), String> {
        spend_mana_step(self, cast)
    }

    // Paying an additional sacrifice cost can move the permanent whose ability
    // owns this cast. `cast` is the step's private copy, so the owner it
    // resumes is reconciled with its live stack entry when the step commits
    // its frame lease (CR 608.2h/113.7a).
    #[inline]
    pub(super) fn payment_step(&mut self, cast: Casting) -> Result<(), String> {
        payment_step(self, cast)
    }

    #[inline]
    pub(super) fn payment_step_with_objects(
        &mut self,
        cast: Casting,
        binding: &PaymentBinding,
    ) -> Result<(), String> {
        payment_step_with_objects(self, cast, binding)
    }

    #[inline]
    pub(super) fn finish_announcement_payment(
        &mut self,
        cast: Casting,
        result: AnnouncementPayment,
    ) -> Result<(), String> {
        finish_announcement_payment(self, cast, result)
    }

    #[inline]
    pub(super) fn stack_spell_payment(
        &self,
        cast: &Casting,
        selected: &[Vec<ObjectId>],
    ) -> Result<Option<BoundPayment>, String> {
        stack_spell_payment(self, cast, selected)
    }

    #[inline]
    pub(super) fn cast_spending_riders(
        &self,
        stack: &StackInstance,
        cast: &Casting,
    ) -> Result<SpentRiders, String> {
        cast_spending_riders(self, stack, cast)
    }

    // CR 601.2i: announce the cast once all payments settle. The caller
    // resumes either priority or the resolving frame that permitted the cast.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn finish_paid_cast(
        &mut self,
        stack: &StackInstance,
        cast: &Casting,
        riders: SpentRiders,
    ) -> Result<(), String> {
        finish_paid_cast(self, stack, cast, riders)
    }
}

fn announcement_life_cost(txn: &RulesTxn, stack: &StackInstance) -> Result<Quantity, String> {
    let mut life = phyrexian_life(&stack.declaration.hybrid);
    // CR 601.2f–h, 602.2b: read the same terms as BoundPayment. In
    // particular, producing mana cannot reprice a locked life payment.
    let terms = if stack.kind.is_spell() {
        txn.spell_cost_terms(stack)?
    } else {
        txn.locked_activation_terms(stack)?.0
    };
    for amount in terms.iter().filter_map(CostTerm::life) {
        life.add(amount);
    }
    Ok(life)
}
fn life_x_limit(txn: &RulesTxn, stack: &StackInstance) -> Result<Option<Quantity>, String> {
    if !stack.kind.is_spell()
        || txn.is_spell_copy(stack)
        || !txn
            .stack_definition(stack)?
            .required_terms()
            .any(|term| matches!(term.life(), Some(CostQuantity::X)))
    {
        return Ok(None);
    }
    let player = stack.controller;
    let life = &txn.state.rules.players[usize::from(player.0)].life;
    // CR 601.2b, 601.2g: X is announced before mana abilities, which can gain
    // life if the spell asks for mana.
    let most = if txn.quote_declared(stack, |_| {})?.0 != zero_mana_cost() {
        chosen_cost::life_ceiling(txn, player)?
    } else if can_pay_life(txn, player, life)? {
        Some(life.clone())
    } else {
        Some(Quantity::zero())
    };
    let Some(mut room) = most else {
        return Ok(None);
    };
    room.subtract(&announcement_life_cost(txn, stack)?);
    Ok(Some(room.max(Quantity::zero())))
}
#[cfg(any(test, feature = "testkit"))]
fn can_pay(txn: &RulesTxn, player: PlayerId, cost: &ManaCost) -> Result<bool, String> {
    match txn.payment_pool(player, cost) {
        Ok(_) => Ok(true),
        Err(PaymentError::InsufficientMana) => Ok(false),
        Err(error) => Err(error.into()),
    }
}
/// CR 106.6: the mana of `player` that may be spent on `use_on`.
fn payable_mana(txn: &RulesTxn, player: PlayerId, use_on: &ManaUse) -> ManaUnits {
    (txn.state.rules.players[player.0 as usize].mana)
        .only(|kind| kind.rule.as_ref().is_none_or(|rule| use_on.permits(rule)))
}
/// CR 106.3, 601.2h: which marks of a mana's source can matter to a payment
/// with `mana`. The payer is not asked about any other.
fn asked_marks(txn: &RulesTxn, player: PlayerId, mana: &ManaUnits) -> Result<SourceMarks, String> {
    let differ = mana.iter().any(|unit| {
        (mana.iter()).any(|other| {
            unit.kind.from != other.kind.from
                && payment_group(&unit.kind, SourceMarks::NONE)
                    == payment_group(&other.kind, SourceMarks::NONE)
        })
    });
    if differ {
        txn.source_marks_asked(player)
    } else {
        Ok(SourceMarks::NONE)
    }
}
/// What a payment can tell apart of `kind`. How long mana lasts is left out:
/// the mana lost soonest is always spent first.
pub(super) fn payment_group(kind: &ManaKind, asked: SourceMarks) -> ManaKind {
    ManaKind {
        from: kind.from.among(asked),
        until: ManaUntil::Step,
        ..kind.clone()
    }
}
/// The mana that may be spent on `use_on`, by what the payment can tell apart.
fn payment_groups(
    txn: &RulesTxn,
    player: PlayerId,
    use_on: &ManaUse,
) -> Result<(SourceMarks, ManaUnits), String> {
    let mana = payable_mana(txn, player, use_on);
    let asked = asked_marks(txn, player, &mana)?;
    let groups = (mana.iter())
        .map(|unit| (payment_group(&unit.kind, asked), unit.amount.clone()))
        .collect();
    Ok((asked, groups))
}
fn mana_payment_pool(
    txn: &RulesTxn,
    player: PlayerId,
    use_on: &ManaUse,
) -> Result<ManaPool, String> {
    Ok((payment_groups(txn, player, use_on)?.1.iter())
        .map(|unit| effects::display::format_mana(unit, player, player))
        .collect())
}
fn selected_mana(
    txn: &RulesTxn,
    player: PlayerId,
    use_on: &ManaUse,
    pay: &PayAnswer,
) -> Result<ManaUnits, String> {
    let picked = pay.spending().ok_or("expected mana allocation")?;
    let (asked, groups) = payment_groups(txn, player, use_on)?;
    let mut spending = ManaUnits::new();
    for (at, pick) in picked.iter().enumerate() {
        if !pick.amount.is_positive() || picked[..at].iter().any(|p| p.group == pick.group) {
            return Err("invalid mana spend".into());
        }
        let group = &groups
            .iter()
            .nth(pick.group as usize)
            .ok_or("mana group out of range")?
            .kind;
        let units = (payable_mana(txn, player, use_on))
            .pick(|kind| payment_group(kind, asked) == *group, &pick.amount)
            .ok_or("insufficient mana")?;
        spending.add_all(&units);
    }
    Ok(spending)
}
fn can_pay_for(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &ManaCost,
    use_on: ManaUse,
) -> Result<bool, String> {
    Ok(txn.is_live(player)
        && mtg_contracts::mana_spend::payment(cost, &payable_mana(txn, player, &use_on).by_color())
            .is_some())
}
fn announced_mana_use(txn: &RulesTxn, stack: &StackInstance) -> Result<ManaUse, String> {
    Ok(if stack.kind.is_spell() {
        ManaUse::Spell {
            spell: txn.derived_characteristics_with_sources(stack.source_id()?, None)?,
            x_cost: costs::entry_symbols(txn, stack)?.x > 0
                || txn.stack_definition(stack)?.required_mana_x(),
        }
    } else {
        activation_mana_use(
            txn,
            stack.source_id()?,
            stack.source_facts.as_ref(),
            txn.entry_activated(stack)?.x_mana > 0,
        )?
    })
}
pub(super) fn activation_mana_use(
    txn: &RulesTxn,
    source: ObjectId,
    last: Option<&ObjectBefore>,
    x_cost: bool,
) -> Result<ManaUse, String> {
    let (source, battlefield) = match txn.current(source) {
        Ok(object) => (
            Some(txn.derived_characteristics_with_sources(source, None)?),
            object.present_on_battlefield(),
        ),
        Err(_) => (last.map(|facts| facts.characteristics.clone()), false),
    };
    Ok(ManaUse::Activation {
        source,
        battlefield,
        x_cost,
    })
}
fn can_pay_announced(
    txn: &RulesTxn,
    stack: &StackInstance,
    cost: &ManaCost,
) -> Result<bool, String> {
    txn.can_pay_for(stack.controller, cost, txn.announced_mana_use(stack)?)
}
fn validate_announced_allocation(
    txn: &RulesTxn,
    stack: &StackInstance,
    cost: &ManaCost,
    spending: &ManaUnits,
) -> Result<(), String> {
    txn.validate_spending(
        stack.controller,
        cost,
        &txn.announced_mana_use(stack)?,
        spending,
    )
}
fn validate_spending(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &ManaCost,
    use_on: &ManaUse,
    spending: &ManaUnits,
) -> Result<(), String> {
    payable_mana(txn, player, use_on)
        .without(spending)
        .ok_or("mana to spend is not in the pool")?;
    mtg_view::validate_selected_mana_cost(cost, &spending.by_color())
}
fn delve_candidates(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<ObjectId>, String> {
    if !entry.kind.is_spell()
        || !txn.stack_definition(entry)?.delve
        || entry.payment.total.generic == Quantity::zero()
    {
        return Ok(vec![]);
    }
    Ok(txn
        .state
        .rules
        .objects
        .values()
        .filter(|object| {
            object.zone
                == Zone::Graveyard {
                    owner: entry.controller,
                }
        })
        .map(|object| object.id)
        .collect())
}
fn tap_payment_candidates(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Vec<(ObjectId, Vec<mtg_view::TapPay>)>, String> {
    let keywords = entry_tap_keywords(txn, entry)?;
    let mut candidates = tap_candidates_for(txn, entry.controller, keywords)?;
    if candidates.is_empty() {
        return Ok(candidates);
    }
    // CR 118.3: the source an activation taps for {T} can't also tap for this.
    if entry.kind.activated().is_some() && txn.entry_activated(entry)?.cost.taps_source() {
        candidates.retain(|(id, _)| Some(*id) != entry.source);
    }
    // CR 601.2h: a creature tapped for another cost can't also tap for this.
    let taps: Vec<ObjectId> = (chosen_cost::early_picks(txn, entry)?.into_iter())
        .filter_map(|(action, id)| (action == ChosenCostAction::Tap).then_some(id))
        .collect();
    candidates.retain(|(id, _)| !taps.contains(id));
    Ok(candidates)
}
/// CR 609.4b: what mana still has to pay, as its permission lets mana pay it.
fn mana_due(txn: &RulesTxn, entry: &StackInstance, cast: &Casting) -> Result<ManaCost, String> {
    let owed = mana_owed(txn, entry, cast)?;
    let spend = txn.permission_spend(entry.permission());
    Ok(mtg_contracts::mana_spend::payable(&owed, spend))
}
/// CR 800.4a: a permanent reserved to tap for the mana can leave with its
/// owner, or what let it pay can, even while a mana ability or a replacement
/// asks a question of its own. The reservations are made again, and the mana
/// is paid after them.
pub(super) fn revise_taps_after_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let root = txn.underlying_mana_frame(&txn.state.rules.frame)?;
    let (cast, drawn) = match root {
        Frame::Mana { cast } | Frame::SpendMana { cast } | Frame::ChosenObjectCost { cast, .. } => {
            (cast, false)
        }
        Frame::Payment {
            cast,
            order: Some(selection),
        } => (cast, selection.draw.is_some()),
        _ => return Ok(()),
    };
    if cast.tap_payment.is_none() || txn.mana_due(txn.top()?, cast).is_ok() {
        return Ok(());
    }
    let cast = Casting {
        tap_payment: None,
        delve: None,
        spending: None,
        picks: vec![],
        undo_mana: false,
        ..cast.clone()
    };
    // CR 605.3b: a mana ability under way finishes. Any other question was
    // about a payment that now starts over.
    let beneath = matches!(root, Frame::Mana { .. })
        .then(|| (txn.state.rules.frames.iter()).position(|saved| std::ptr::eq(saved, root)))
        .flatten();
    let rules = txn.rules_mut();
    if let Some(index) = beneath {
        rules.frames[index] = Frame::Mana { cast };
        return Ok(());
    }
    rules.pending = None;
    rules.frame = Frame::Mana { cast };
    if drawn && let Some(state) = &mut rules.match_state {
        state.random.open = None;
    }
    Ok(())
}
/// CR 701.67a, 702.51a, 702.66a, 702.126a: the symbols left after delve and
/// taps.
fn mana_owed(txn: &RulesTxn, entry: &StackInstance, cast: &Casting) -> Result<ManaCost, String> {
    let mut cost = entry.payment.total.clone();
    if let Some(selected) = &cast.delve {
        let eligible = txn.delve_candidates(entry)?;
        let count = Quantity::from(selected.len() as i64);
        if count > cost.generic
            || selected.iter().collect::<BTreeSet<_>>().len() != selected.len()
            || selected.iter().any(|id| !eligible.contains(id))
        {
            return Err("invalid delve payment".into());
        }
        cost.generic.subtract(&count);
    }
    if let Some(selected) = &cast.tap_payment {
        let eligible: BTreeMap<_, _> = txn.tap_payment_candidates(entry)?.into_iter().collect();
        let mut used = BTreeSet::new();
        // CR 701.67b: only the mana of the waterbend cost.
        let mut waterbend = entry_tap_keywords(txn, entry)?.waterbend;
        for (object, pay) in selected {
            let pays = eligible
                .get(object)
                .ok_or("ineligible tap payment permanent")?;
            if !used.insert(object) {
                return Err("duplicate tap payment permanent".into());
            }
            if !pays.contains(pay) {
                return Err("invalid tap payment".into());
            }
            if pay.via == mtg_view::TapPayKind::Waterbend {
                waterbend = (waterbend.checked_sub(1)).ok_or("no waterbend mana left")?;
            }
            pay.symbol.deduct(&mut cost)?;
        }
    }
    Ok(cost)
}
fn delve_decision(txn: &RulesTxn, cast: &Casting) -> Result<Option<Decision<Rules>>, String> {
    if cast.delve.is_some() {
        return Ok(None);
    }
    let entry = txn.top()?;
    let candidates = txn.delve_candidates(entry)?;
    if candidates.is_empty() {
        return Ok(None);
    }
    let max =
        (candidates.len() as u32).min(entry.payment.total.generic.to_u32().unwrap_or(u32::MAX));
    // CR 609.4b, 702.66a: delve pays only generic mana the spell owes, while
    // the mana still missing depends on how freely the pool may be spent.
    let mut colored = mtg_contracts::mana_spend::payable(
        &entry.payment.total,
        txn.permission_spend(entry.permission()),
    );
    let mut deficit = std::mem::take(&mut colored.generic);
    let pool = payable_mana(txn, entry.controller, &txn.announced_mana_use(entry)?).by_color();
    let surplus = match RulesTxn::deduct_payment_cost(pool, &colored) {
        Ok(pool) => pool.into_values().fold(Quantity::zero(), |mut sum, n| {
            sum.add(&n);
            sum
        }),
        Err(PaymentError::InsufficientMana) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    deficit.subtract(&surplus);
    let deficit = deficit.max(Quantity::zero());
    if deficit > Quantity::from(i64::from(max)) {
        return Ok(None);
    }
    Ok(Some(
        txn.pick(
            entry.controller,
            Reason::ChosenObjectCost {
                action: CostChoiceAction::Exile {
                    from: mtg_view::CostZone::Graveyard,
                },
            },
            candidates
                .into_iter()
                .map(|object| Candidate::Object { object })
                .collect(),
            deficit
                .to_u32()
                .ok_or("delve deficit exceeds candidate bound")?,
            max,
        ),
    ))
}
fn quote_finish_spell_mana(txn: &RulesTxn, viewer: PlayerId) -> Result<bool, String> {
    let Frame::Mana { cast } = &txn.state.rules.frame else {
        return Ok(false);
    };
    if txn.top()?.controller != viewer {
        return Ok(false);
    }
    Ok(matches!(
        txn.finish_mana_frame(cast.clone())?,
        Frame::SpendMana { .. }
    ))
}
fn finish_mana_frame(txn: &RulesTxn, mut cast: Casting) -> Result<Frame, String> {
    let stack = txn.top()?;
    Ok(
        if txn
            .mode_payment_objects(stack)?
            .is_none_or(|(cost, eligible)| eligible.len() >= cost.least_count())
            && txn.can_pay_life(stack.controller, &phyrexian_life(&stack.declaration.hybrid))?
            && (txn.delve_decision(&cast)?.is_some()
                || txn.can_pay_announced(stack, &txn.mana_due(stack, &cast)?)?)
        {
            Frame::SpendMana { cast }
        } else {
            // CR 734.1: the taps are only reservations. Drop them before
            // reversal, leaving actual mana receipts to the normal undo path.
            cast.tap_payment = None;
            Frame::Payment { cast, order: None }
        },
    )
}
#[cfg(any(test, feature = "testkit"))]
fn selected_payment_pool(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &ManaCost,
    spending: &BTreeMap<Color, Quantity>,
) -> Result<BTreeMap<Color, Quantity>, String> {
    if !txn.is_live(player) || cost.generic.is_negative() {
        return Err("invalid mana payer/cost".into());
    }
    let pool = (txn.state.rules.players.get(player.0 as usize))
        .ok_or("missing paying player")?
        .mana
        .only(|kind| kind.rule.is_none());
    let mut left = pool.by_color();
    for (color, amount) in spending {
        let held = left.entry(*color).or_default();
        if amount.is_negative() || amount > held {
            return Err("insufficient mana".into());
        }
        held.subtract(amount);
    }
    mtg_view::validate_selected_mana_cost(cost, spending)?;
    Ok(left)
}
fn spend_mana_step(txn: &mut RulesTxn, mut cast: Casting) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing spending input")?;
    if matches!(input.answer, Answer::Pick { .. }) && txn.delve_decision(&cast)?.is_some() {
        cast.delve = Some(input.objects()?);
        txn.mana_due(txn.top()?, &cast)?;
        txn.rules_mut().frame = Frame::SpendMana { cast };
        return Ok(());
    }
    let Answer::Pay { pay } = &input.answer else {
        return Err("expected mana spending".into());
    };
    let stack = txn.top()?;
    let use_on = txn.announced_mana_use(stack)?;
    cast.spending = Some(txn.selected_mana(stack.controller, &use_on, pay)?);
    enter_spent_stage(txn, cast)
}
/// CR 601.2g-h: a {0} total with no card alternatives has nothing to
/// produce or spend, so its mana window offers no decision.
fn free_mana(txn: &RulesTxn, cast: &Casting) -> Result<bool, String> {
    Ok(cast.tap_payment.is_none()
        && txn.mana_due(txn.top()?, cast)? == zero_mana_cost()
        && txn.delve_decision(cast)?.is_none()
        && matches!(
            finish_mana_frame(txn, cast.clone())?,
            Frame::SpendMana { .. }
        ))
}
/// Step a free mana window straight to the cost stage after the spend.
fn spend_free_mana(txn: &mut RulesTxn, mut cast: Casting) -> Result<(), String> {
    cast.spending = Some(ManaUnits::new());
    enter_spent_stage(txn, cast)
}
/// The cost stage after the mana spend is chosen.
fn enter_spent_stage(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    chosen_cost::pay_chosen_costs(txn, cast, None)
}
fn payment_step(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let binding = chosen_cost::settled_binding(txn, txn.top()?)?;
    txn.payment_step_with_objects(cast, &binding)
}
fn payment_step_with_objects(
    txn: &mut RulesTxn,
    cast: Casting,
    binding: &PaymentBinding,
) -> Result<(), String> {
    txn.start_stack_payment(cast, binding)
}
fn finish_announcement_payment(
    txn: &mut RulesTxn,
    cast: Casting,
    result: AnnouncementPayment,
) -> Result<(), String> {
    let resume = cast.resume;
    match result {
        // CR 608.2g: no player receives priority after a spell is cast
        // during resolution; the resolving owner continues.
        AnnouncementPayment::Completed(completed) if resume.is_some() => {
            return txn.resume_resolution_cast(
                resume.ok_or("missing resolution cast owner")?,
                casting::ResolutionCastEnd::Cast(completed.stack_id),
            );
        }
        AnnouncementPayment::Completed(completed) => {
            txn.rules_mut().priority = completed.controller;
            txn.rules_mut().frame = Frame::Priority;
        }
        AnnouncementPayment::Unpayable => {
            let undo = cast.undo_mana;
            let reason = if !cast.origin.is_spell() {
                "activation costs no longer payable"
            } else if txn
                .mode_payment_objects(txn.top()?)?
                .is_some_and(|(cost, eligible)| eligible.len() < cost.least_count())
            {
                "mode-cost objects no longer payable"
            } else if txn.can_pay_life(
                txn.top()?.controller,
                &txn.announcement_life_cost(txn.top()?)?,
            )? {
                "insufficient mana"
            } else {
                "insufficient life or prohibited life payment"
            };
            txn.reverse_cast(cast, reason, undo)?;
            if resume.is_some() {
                return Ok(());
            }
        }
    }
    Ok(txn.stabilize()?)
}
fn stack_spell_payment(
    txn: &RulesTxn,
    cast: &Casting,
    selected: &[Vec<ObjectId>],
) -> Result<Option<BoundPayment>, String> {
    let stack = txn.top()?;
    txn.validate_cost_lock(stack)?;
    txn.validate_additional_cost_entry(stack)?;
    if stack.id != cast.stack_id || stack.payment.paid.is_some() || !stack.kind.is_spell() {
        return Err("announcement payment binding invariant".into());
    }

    let player = stack.controller;
    let source = stack.source_id()?;
    let cost = txn.mana_due(stack, cast)?;
    let life = txn.announcement_life_cost(stack)?;
    if !txn.can_pay_life(player, &life)?
        || !txn.can_pay_announced(stack, &cost)?
        || txn
            .mode_payment_objects(stack)?
            .is_some_and(|(cost, eligible)| eligible.len() < cost.least_count())
    {
        return Ok(None);
    }
    let choosing = txn.choosing_terms(stack)?;
    if !chosen_cost::picks_payable(txn, stack, &choosing, selected, None)? {
        return Ok(None);
    }
    let terms = txn.spell_cost_terms(stack)?;
    let spending = cast
        .spending
        .clone()
        .ok_or("missing explicit mana spending")?;
    txn.validate_announced_allocation(stack, &cost, &spending)?;
    let mut fixed = vec![ProposedEvent::PayManaSelected {
        player,
        cost,
        spending,
    }];
    // CR 702.51a, 702.126a, 702.66a: these choices pay mana symbols.
    // Their exact subjects settle in the fixed mana position (601.2h).
    fixed.extend(
        cast.delve
            .iter()
            .flatten()
            .map(|&object| ProposedEvent::Move {
                object,
                destination: Zone::Exile,
            }),
    );
    fixed.extend(
        cast.tap_payment
            .iter()
            .flatten()
            .map(|&(object, _)| ProposedEvent::Tap { object }),
    );
    Ok(Some(BoundPayment::new(
        &terms,
        source,
        player,
        BatchCause::Payment {
            stack_id: stack.id,
            player,
        },
        fixed,
        phyrexian_life(&stack.declaration.hybrid),
        PaymentBinding {
            selected: selected.to_vec(),
            counter: None,
        },
    )))
}
/// CR 106.6: what the units spent on a cast spell do to it.
#[derive(Default)]
pub(super) struct SpentRiders {
    /// CR 101.2: the spell can't be countered.
    pub(super) uncounterable: bool,
    /// CR 106.6a: each entry-counter rider, once per unit spent.
    pub(super) entry_counters: Vec<ManaEntryCounters>,
}

fn cast_spending_riders(
    txn: &RulesTxn,
    stack: &StackInstance,
    cast: &Casting,
) -> Result<SpentRiders, String> {
    if !stack.kind.is_spell() {
        return Ok(SpentRiders::default());
    }
    let ManaUse::Spell { spell, .. } = txn.announced_mana_use(stack)? else {
        return Ok(SpentRiders::default());
    };
    // CR 903.3d: casting a commander is a spell that is a commander; "your"
    // commander is one its caster owns.
    let commander =
        txn.state.rules.commanders.owner(stack.source_id()?.card) == Some(stack.controller);
    let mut riders = SpentRiders::default();
    for unit in cast.spending.iter().flatten() {
        let Some(rule) = &unit.kind.rule else {
            continue;
        };
        riders.uncounterable |= rule.prevents_countering(&spell);
        if let Some((kind, amount)) = rule.entry_counters(&spell, commander) {
            riders.entry_counters.push(ManaEntryCounters {
                kind: kind.clone(),
                amount: amount.clone(),
                units: unit.amount.clone(),
            });
        }
    }
    Ok(riders)
}
fn finish_paid_cast(
    txn: &mut RulesTxn,
    stack: &StackInstance,
    cast: &Casting,
    riders: SpentRiders,
) -> Result<(), String> {
    let paid = (txn.rules_mut().stack.last_mut())
        .and_then(|entry| entry.cast.as_mut())
        .ok_or("missing stack")?;
    paid.mana_uncounterable = riders.uncounterable;
    paid.mana_entry_counters = riders.entry_counters;
    // CR 723.3c, 601.2i: an abandoned proposal never reaches this point.
    if stack.permission() == Some(&casting::PlayPermissionId::Prepare) {
        let source = txn.state.rules.tokens[&stack.source_id()?.card].source;
        if let Some(permanent) = txn.rules_mut().objects.get_mut(&source.card)
            && permanent.id == source
        {
            permanent.designations.prepared = false;
        }
    }
    txn.record_event(Event::SpellCast { stack_id: stack.id })?;
    txn.finish_target_triggers(stack.id)?;
    txn.record_cast_history(
        stack,
        cast.spending
            .as_ref()
            .ok_or("missing committed mana spending")?,
    )?;
    txn.collect_cast_triggers(stack)?;
    cast_uses::spend(txn, stack)?;
    if let Some(ability) = (stack.permission()).and_then(cast_uses::StaticPlace::of_permission) {
        let (player, spell) = (stack.controller, stack.source_id()?);
        permission_riders::give(txn, ability, player, spell, stack.id)?;
    }
    txn.rules_mut().commanders.record_cast(
        stack.source_id()?.card,
        stack.controller,
        stack.cast_facts()?.from,
    )?;
    Ok(())
}
