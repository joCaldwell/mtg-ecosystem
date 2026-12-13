use super::*;
use activation_payment::BoundPayment;
use mtg_contracts::kir::PlayerAction;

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
    pub(in crate::engine) fn can_pay_life(
        &self,
        player: PlayerId,
        amount: &Quantity,
    ) -> Result<bool, String> {
        can_pay_life(self, player, amount)
    }

    #[inline]
    fn announcement_life_cost(&self, stack: &StackInstance) -> Result<Quantity, String> {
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
        use_on: ManaUse,
    ) -> Result<ManaPool, String> {
        mana_payment_pool(self, player, use_on)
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
        spending: &BTreeMap<Color, Quantity>,
        restricted: &[RestrictedMana],
    ) -> Result<(), String> {
        validate_announced_allocation(self, stack, cost, spending, restricted)
    }

    #[inline]
    pub(super) fn validate_spending(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        use_on: ManaUse,
        spending: &BTreeMap<Color, Quantity>,
        restricted: &[RestrictedMana],
    ) -> Result<(), String> {
        validate_spending(self, player, cost, use_on, spending, restricted)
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
    fn tap_payment_candidates(
        &self,
        entry: &StackInstance,
    ) -> Result<Vec<(ObjectId, Vec<Color>)>, String> {
        tap_payment_candidates(self, entry)
    }

    #[inline]
    pub(super) fn tap_payment_decision(
        &self,
        cast: &Casting,
    ) -> Result<Option<Decision<Rules>>, String> {
        tap_payment_decision(self, cast)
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
        selected: &[ObjectId],
    ) -> Result<(), String> {
        payment_step_with_objects(self, cast, selected)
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
        selected: &[ObjectId],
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
    let mut life = phyrexian_life(&stack.hybrid_colors);
    // CR 107.3a, 601.2f: a required life payment; its X counts once announced.
    if stack.kind.is_spell() && !txn.is_spell_copy(stack) {
        for amount in txn
            .program_for(stack)?
            .additional_costs
            .iter()
            .filter_map(CostTerm::life)
        {
            match amount {
                CostQuantity::Fixed(amount) => life.add(amount),
                CostQuantity::X => life.add(stack.x.as_ref().unwrap_or(&Quantity::zero())),
            }
        }
    }
    // CR 119.4, 601.2b: the life an announced declaration pays.
    if stack.kind.is_spell()
        && !txn.is_spell_copy(stack)
        && let Some(selected) = &stack.selected_additional_costs
    {
        for cost in txn.optional_cost_declarations(stack)? {
            if selected.contains(&cost.identity) {
                for amount in cost.terms.iter().filter_map(CostTerm::life) {
                    life.add(amount);
                }
            }
        }
    }
    if stack.kind.is_spell()
        && stack.uses_printed_graveyard_route()
        && let Some(amount) = txn
            .stack_definition(stack)?
            .graveyard_costs
            .iter()
            .find_map(CostTerm::life)
    {
        life.add(amount);
    }
    Ok(life)
}
fn life_x_limit(txn: &RulesTxn, stack: &StackInstance) -> Result<Option<Quantity>, String> {
    let program = txn.program_for(stack)?;
    if txn.is_spell_copy(stack)
        || !program
            .additional_costs
            .iter()
            .any(SpellCostTerm::announces_x)
    {
        return Ok(None);
    }
    let life = &txn
        .state
        .rules
        .players
        .get(usize::from(stack.controller.0))
        .ok_or("missing life payer")?
        .life;
    let mut room = life.clone();
    room.subtract(&announcement_life_cost(txn, stack)?);
    Ok(Some(
        if room > Quantity::zero() && can_pay_life(txn, stack.controller, life)? {
            room
        } else {
            Quantity::zero()
        },
    ))
}
#[cfg(any(test, feature = "testkit"))]
fn can_pay(txn: &RulesTxn, player: PlayerId, cost: &ManaCost) -> Result<bool, String> {
    match txn.payment_pool(player, cost) {
        Ok(_) => Ok(true),
        Err(PaymentError::InsufficientMana) => Ok(false),
        Err(error) => Err(error.into()),
    }
}
fn mana_payment_pool(
    txn: &RulesTxn,
    player: PlayerId,
    use_on: ManaUse,
) -> Result<ManaPool, String> {
    let payer = &txn.state.rules.players[player.0 as usize];
    let restricted = payer
        .restricted_mana
        .iter()
        .filter(|unit| use_on.permits(&unit.restriction))
        .cloned()
        .collect();
    Ok(ManaPool {
        unrestricted: payer.mana.clone(),
        restricted,
    })
}
fn can_pay_for(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &ManaCost,
    use_on: ManaUse,
) -> Result<bool, String> {
    Ok(txn.is_live(player)
        && mtg_contracts::mana_spend::payment(
            cost,
            &txn.mana_payment_pool(player, use_on)?.available(),
        )
        .is_some())
}
fn announced_mana_use(txn: &RulesTxn, stack: &StackInstance) -> Result<ManaUse, String> {
    Ok(if stack.kind.is_spell() {
        ManaUse::Spell {
            spell: txn.derived_characteristics_with_sources(stack.source_id()?, None)?,
            // CR 107.3b: only the printed mana cost carries the spell's {X};
            // additional and alternative costs with {X} do not compile.
            x_cost: txn.stack_definition(stack)?.announces_x() && stack.play_cost.is_printed(),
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
fn activation_mana_use(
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
    spending: &BTreeMap<Color, Quantity>,
    restricted: &[RestrictedMana],
) -> Result<(), String> {
    txn.validate_spending(
        stack.controller,
        cost,
        txn.announced_mana_use(stack)?,
        spending,
        restricted,
    )
}
fn validate_spending(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &ManaCost,
    use_on: ManaUse,
    spending: &BTreeMap<Color, Quantity>,
    restricted: &[RestrictedMana],
) -> Result<(), String> {
    let pool = txn.mana_payment_pool(player, use_on)?;
    let pay = if restricted.is_empty() {
        PayAnswer::Spend {
            unrestricted: spending.clone(),
        }
    } else {
        PayAnswer::SpendRestricted {
            unrestricted: spending.clone(),
            restricted: restricted.to_vec(),
        }
    };
    Shape::Pay {
        cost: cost.clone(),
        pool,
        step: PayStep::Spend { forced: None },
    }
    .check(&Answer::Pay { pay })
}
fn delve_candidates(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<ObjectId>, String> {
    if !entry.kind.is_spell()
        || !txn.stack_definition(entry)?.delve
        || entry.total_cost.generic == Quantity::zero()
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
) -> Result<Vec<(ObjectId, Vec<Color>)>, String> {
    if !entry.kind.is_spell() {
        return Ok(vec![]);
    }
    tap_candidates_for(txn, entry.controller, txn.stack_definition(entry)?)
}

pub(super) fn tap_candidates_for(
    txn: &RulesTxn,
    controller: PlayerId,
    definition: &Definition,
) -> Result<Vec<(ObjectId, Vec<Color>)>, String> {
    let kind = match (definition.convoke, definition.improvise) {
        (true, false) => CardKind::Creature,
        (false, true) => CardKind::Artifact,
        _ => return Ok(vec![]),
    };
    let mut candidates = vec![];
    for object in txn.state.rules.objects.values().filter(|object| {
        object.present_on_battlefield() && object.controller == controller && !object.tapped
    }) {
        let characteristics = txn.derived_characteristics_with_sources(object.id, None)?;
        if characteristics.has_type(kind) {
            let colors = if definition.convoke {
                characteristics.colors.clone()
            } else {
                vec![]
            };
            candidates.push((object.id, colors));
        }
    }
    Ok(candidates)
}
fn tap_payment_decision(txn: &RulesTxn, cast: &Casting) -> Result<Option<Decision<Rules>>, String> {
    if cast.tap_payment.is_some() {
        return Ok(None);
    }
    let entry = txn.top()?;
    let eligible = txn.tap_payment_candidates(entry)?;
    if eligible.is_empty() {
        return Ok(None);
    }
    let cost = &entry.total_cost;
    let available = txn
        .mana_payment_pool(entry.controller, txn.announced_mana_use(entry)?)?
        .available();
    // The pool already pays: no tap choice is asked (CR 702.51a lets it tap none).
    if mtg_contracts::mana_spend::payment(cost, &available).is_some() {
        return Ok(None);
    }
    let mut total_due = cost.generic.clone();
    total_due.add(&Quantity::from(cost.colored.len() as i64));
    for n in available.values() {
        total_due.subtract(n);
    }
    let Some(minimum) = total_due.max(Quantity::zero()).to_u32() else {
        return Ok(None);
    };
    let mut candidates: Vec<_> = eligible
        .iter()
        .map(|(object, _)| Candidate::Object { object: *object })
        .collect();
    let mut slots = vec![];
    for color in cost.colored.iter().copied().collect::<BTreeSet<_>>() {
        let allowed: Vec<u32> = eligible
            .iter()
            .enumerate()
            .filter(|(_, (_, colors))| color != Color::C && colors.contains(&color))
            .map(|(index, _)| index as u32)
            .collect();
        let symbols = cost
            .colored
            .iter()
            .filter(|&&symbol| symbol == color)
            .count() as u32;
        let available_count = available
            .get(&color)
            .cloned()
            .unwrap_or_default()
            .to_u32()
            .unwrap_or(u32::MAX);
        let min = symbols.saturating_sub(available_count);
        let max = symbols.min(allowed.len() as u32);
        if min > max {
            return Ok(None);
        }
        if max > 0 {
            let subject = candidates.len() as u32;
            candidates.push(Candidate::Color { color });
            slots.push(Slot {
                role: SlotRole::Choice,
                subject: Some(subject),
                allowed,
                min,
                max,
                repeat: false,
            });
        }
    }
    if cost.generic > Quantity::zero() {
        let max = (eligible.len() as u32).min(cost.generic.to_u32().unwrap_or(u32::MAX));
        slots.push(Slot {
            role: SlotRole::Choice,
            subject: None,
            allowed: (0..eligible.len() as u32).collect(),
            min: 0,
            max,
            repeat: false,
        });
    }
    if slots.is_empty() || distinct_payment_choices(&slots, minimum, minimum).is_none() {
        return Ok(None);
    }
    let rules = vec![
        JointRule::Distinct {
            slots: (0..slots.len() as u32).collect(),
        },
        JointRule::Total {
            min: minimum,
            max: eligible.len() as u32,
        },
    ];
    Ok(Some(txn.decision(
        entry.controller,
        Reason::ChosenObjectCost {
            action: CostChoiceAction::Tap,
        },
        candidates,
        Shape::Pick { slots, rules },
    )))
}
fn mana_due(txn: &RulesTxn, entry: &StackInstance, cast: &Casting) -> Result<ManaCost, String> {
    let mut cost = entry.total_cost.clone();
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
        for (object, color) in selected {
            let colors = eligible
                .get(object)
                .ok_or("ineligible tap payment permanent")?;
            if !used.insert(object) {
                return Err("duplicate tap payment permanent".into());
            }
            match color {
                Some(color) if *color != Color::C && colors.contains(color) => {
                    let index = cost
                        .colored
                        .iter()
                        .position(|symbol| symbol == color)
                        .ok_or("unmatched tap payment color")?;
                    cost.colored.remove(index);
                }
                None if cost.generic > Quantity::zero() => cost.generic.subtract(&1.into()),
                _ => return Err("invalid tap payment".into()),
            }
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
    let max = (candidates.len() as u32).min(entry.total_cost.generic.to_u32().unwrap_or(u32::MAX));
    let mut colored = entry.total_cost.clone();
    colored.generic = Quantity::zero();
    let pool = txn.mana_payment_pool(entry.controller, txn.announced_mana_use(entry)?)?;
    let surplus = match RulesTxn::deduct_payment_cost(pool.available(), &colored) {
        Ok(pool) => pool.into_values().fold(Quantity::zero(), |mut sum, n| {
            sum.add(&n);
            sum
        }),
        Err(PaymentError::InsufficientMana) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut deficit = entry.total_cost.generic.clone();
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
                    from: mtg_contracts::CostCardZone::Graveyard,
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
    if !cast.origin.is_spell() || txn.top()?.controller != viewer {
        return Ok(false);
    }
    Ok(matches!(
        txn.finish_mana_frame(cast.clone())?,
        Frame::SpendMana { .. }
    ))
}
fn finish_mana_frame(txn: &RulesTxn, cast: Casting) -> Result<Frame, String> {
    let stack = txn.top()?;
    Ok(
        if txn
            .mode_payment_objects(stack)?
            .is_none_or(|(cost, eligible)| eligible.len() >= cost.count as usize)
            && txn.can_pay_life(stack.controller, &phyrexian_life(&stack.hybrid_colors))?
            && (txn.delve_decision(&cast)?.is_some()
                || txn.tap_payment_decision(&cast)?.is_some()
                || txn.can_pay_announced(stack, &stack.total_cost)?)
        {
            Frame::SpendMana { cast }
        } else {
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
    let pool = txn
        .state
        .rules
        .players
        .get(player.0 as usize)
        .ok_or("missing paying player")?
        .mana
        .clone();
    let remaining = mtg_view::subtract_selected_mana(pool, spending)?;
    mtg_view::validate_selected_mana_cost(cost, spending)?;
    Ok(remaining)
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
    if let Answer::Pick { picks } = &input.answer
        && let Some(decision) = txn.tap_payment_decision(&cast)?
        && let Shape::Pick { slots, .. } = &decision.shape
    {
        let mut selected = vec![];
        for (slot, choices) in slots.iter().zip(picks) {
            let color = if let Some(index) = slot.subject {
                let Candidate::Color { color } = decision.candidate(index)? else {
                    return Err("invalid tap payment symbol".into());
                };
                Some(*color)
            } else {
                None
            };
            for &index in choices {
                let Candidate::Object { object } = decision.candidate(index)? else {
                    return Err("invalid tap payment choice".into());
                };
                selected.push((*object, color));
            }
        }
        cast.tap_payment = Some(selected);
        txn.mana_due(txn.top()?, &cast)?;
        txn.rules_mut().frame = Frame::SpendMana { cast };
        return Ok(());
    }
    let Answer::Pay { pay } = &input.answer else {
        return Err("expected mana spending".into());
    };
    let (unrestricted, restricted) = pay.spending().ok_or("expected mana allocation")?;
    cast.spending = Some(unrestricted.clone());
    cast.spending_restricted = restricted.to_vec();
    enter_spent_stage(txn, cast)
}
/// The cost stage after the mana spend is chosen.
fn spent_frame(txn: &RulesTxn, cast: Casting) -> Result<Frame, String> {
    Ok(
        if txn.invocation_chosen_cost(txn.top()?)?.is_some()
            || txn.invocation_counter_placement(txn.top()?)?.is_some()
        {
            RulesTxn::chosen_cost_frame(cast)
        } else if txn.invocation_sacrifice(txn.top()?).is_some() {
            Frame::SacrificeCost { cast }
        } else {
            Frame::Payment { cast, order: None }
        },
    )
}
/// CR 601.2g-h: a {0} total with no card alternatives has nothing to
/// produce or spend, so its mana window offers no decision.
fn free_mana(txn: &RulesTxn, cast: &Casting) -> Result<bool, String> {
    Ok(txn.mana_due(txn.top()?, cast)? == zero_mana_cost()
        && txn.delve_decision(cast)?.is_none()
        && txn.tap_payment_decision(cast)?.is_none()
        && matches!(
            finish_mana_frame(txn, cast.clone())?,
            Frame::SpendMana { .. }
        ))
}
/// Step a free mana window straight to the cost stage after the spend.
fn spend_free_mana(txn: &mut RulesTxn, mut cast: Casting) -> Result<(), String> {
    cast.spending = Some(BTreeMap::new());
    enter_spent_stage(txn, cast)
}
fn enter_spent_stage(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    match spent_frame(txn, cast)? {
        Frame::Payment { cast, order: None } => txn.payment_step(cast),
        frame => {
            txn.rules_mut().frame = frame;
            Ok(())
        }
    }
}
fn payment_step(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    txn.payment_step_with_objects(cast, &[])
}
fn payment_step_with_objects(
    txn: &mut RulesTxn,
    cast: Casting,
    selected: &[ObjectId],
) -> Result<(), String> {
    txn.start_stack_payment(cast, selected)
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
                Some(completed.stack_id),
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
                .is_some_and(|(cost, eligible)| eligible.len() < cost.count as usize)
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
    selected: &[ObjectId],
) -> Result<Option<BoundPayment>, String> {
    let stack = txn.top()?;
    txn.validate_cost_lock(stack)?;
    txn.validate_additional_cost_entry(stack)?;
    if stack.id != cast.stack_id || stack.paid.is_some() || !stack.kind.is_spell() {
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
            .is_some_and(|(cost, eligible)| eligible.len() < cost.count as usize)
    {
        return Ok(None);
    }
    txn.check_sacrifice_payment(stack, cast)?;
    let mut terms = txn.spell_cost_terms(stack)?;
    let subjects = if let Some(chosen) = txn.invocation_chosen_cost(stack)? {
        if !txn.chosen_cost_payable(player, source, &chosen, false, selected)? {
            return Err("chosen-object cost is not payable".into());
        }
        // Retrace and escape provide the chosen term at invocation.
        if !terms
            .iter()
            .any(|term| term.chosen_object() == Some(&chosen))
        {
            terms.push(CostTerm::Object {
                cost: ObjectCost::Chosen(chosen),
            });
        }
        selected
    } else if let Some((filter, ..)) = terms.iter().find_map(CostTerm::chosen_counter_placement) {
        if !matches!(selected, [id] if txn.counter_cost_recipient(player, *id, Some(filter))) {
            return Ok(None);
        }
        selected
    } else if selected.is_empty() {
        &cast.sacrifices
    } else {
        return Err("unexpected cast cost selection".into());
    };

    let spending = cast
        .spending
        .clone()
        .ok_or("missing explicit mana spending")?;
    let restricted = cast.spending_restricted.clone();
    txn.validate_announced_allocation(stack, &cost, &spending, &restricted)?;
    let mut fixed = vec![ProposedEvent::PayManaSelected {
        player,
        cost,
        spending,
        restricted,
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
        phyrexian_life(&stack.hybrid_colors),
        subjects,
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
    let commander = txn
        .state
        .rules
        .commanders
        .history(stack.source_id()?.card)
        .is_some_and(|history| history.owner == stack.controller);
    let mut riders = SpentRiders::default();
    for unit in &cast.spending_restricted {
        riders.uncounterable |= unit.restriction.prevents_countering(&spell);
        if let Some((kind, amount)) = unit.restriction.entry_counters(&spell, commander) {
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
    let entry = txn.rules_mut().stack.last_mut().ok_or("missing stack")?;
    entry.mana_uncounterable = riders.uncounterable;
    entry.mana_entry_counters = riders.entry_counters;
    txn.record_event(Event::SpellCast { stack_id: stack.id })?;
    txn.finish_target_triggers(stack.id)?;
    txn.record_cast_history(
        stack,
        cast.spending
            .as_ref()
            .ok_or("missing committed mana spending")?,
        &cast.spending_restricted,
    )?;
    txn.collect_cast_triggers(stack)?;
    txn.consume_play_permission(stack)?;
    txn.rules_mut().commanders.record_cast(
        stack.source_id()?.card,
        stack.controller,
        stack.cast_from,
    )?;
    Ok(())
}
