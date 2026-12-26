use super::*;

impl RulesTxn {
    /// CR 601.2g–h, 605.3a: the deficit this mana ability could fund in
    /// the payment that opened its mana window.
    #[inline]
    pub fn quote_mana_counter_removal(&self, viewer: PlayerId) -> Result<Option<Quantity>, String> {
        quote_mana_counter_removal(self, viewer)
    }

    #[inline]
    pub(in crate::engine) fn mana_split(
        &self,
        player: PlayerId,
        reason: Reason<Rules>,
        colors: Vec<Color>,
        total: Quantity,
    ) -> Decision<Rules> {
        mana_split(self, player, reason, colors, total)
    }
}

/// CR 106.1a: any share, zero included, of `total` mana for each color.
fn mana_split(
    txn: &RulesTxn,
    player: PlayerId,
    reason: Reason<Rules>,
    colors: Vec<Color>,
    total: Quantity,
) -> Decision<Rules> {
    let buckets = (0..colors.len() as u32)
        .map(|candidate| Bucket {
            candidate,
            min: Quantity::zero(),
            max: total.clone(),
        })
        .collect();
    txn.decision(
        player,
        reason,
        colors
            .into_iter()
            .map(|color| Candidate::Color { color })
            .collect(),
        Shape::distribution(total, buckets, vec![], &[]),
    )
}

fn quote_mana_counter_removal(
    txn: &RulesTxn,
    viewer: PlayerId,
) -> Result<Option<Quantity>, String> {
    let Frame::ManaAbility { activation } = &txn.state.rules.frame else {
        return Ok(None);
    };
    if activation.stage != ManaStage::CounterCount || activation.player != viewer {
        return Ok(None);
    }
    let production = &activation.ability.production;
    let paid = production
        .paid_output()
        .ok_or("missing paid counter mana symbol")?;
    let colors = paid.colors.listed().unwrap_or_default();
    let parent = txn.saved_frame(activation.resume)?;
    if matches!(parent, Frame::Priority) {
        return Ok(None);
    }
    let mut enclosing = txn.fork();
    enclosing.rules_mut().frame = parent.clone();
    let Some(decision) = enclosing.frame_decision()? else {
        return Ok(None);
    };
    let Shape::Pay { cost, pool, .. } = decision.shape else {
        return Ok(None);
    };
    if decision.player != viewer {
        return Err("mana counter removal payer differs from enclosing payment".into());
    }
    let mut available = pool.available();
    let one = Quantity::from(1);
    // The ability's own mana cost ("{1}, Remove X counters") is paid before
    // its mana is added. It is counted as extra demand on the floating pool:
    // its colored symbols use matching floating mana and its generic part
    // joins the enclosing generic. It never adds to the quote beyond the
    // enclosing generic, since its own mana can't pay its own cost and
    // leftover floating mana is the only demand it raises.
    let own = activation.payment_cost()?.unwrap_or_default();
    let (own_rest, enclosing_rest) = (own.uncolored(), cost.uncolored());
    for required in own.colored {
        let units = available.entry(required).or_default();
        if *units > Quantity::zero() {
            units.subtract(&one);
        }
    }
    // What it adds beside the counters covers its part of the demand.
    for output in production.outputs().filter(|output| !output.reads_cost()) {
        let amount = output.amount.as_fixed().cloned().unwrap_or_default();
        for color in output.colors.listed().unwrap_or_default() {
            available.entry(*color).or_default().add(&amount);
        }
    }
    let mut uncovered = BTreeMap::<Color, Quantity>::new();
    for required in cost.colored {
        let units = available.entry(required).or_default();
        if *units > Quantity::zero() {
            units.subtract(&one);
        } else if colors.contains(&required) {
            uncovered.entry(required).or_default().add(&one);
        }
    }
    // CR 106.1a: "any combination" funds every uncovered color; "any one
    // color" funds only the largest single-color shortfall.
    let mut needed = if paid.split == ManaSplit::One {
        uncovered.into_values().max().unwrap_or_default()
    } else {
        uncovered.values().fold(Quantity::zero(), |mut sum, n| {
            sum.add(n);
            sum
        })
    };
    let mut generic = enclosing_rest.clone();
    generic.add(&own_rest);
    for units in available.values() {
        generic.subtract(units);
    }
    needed.add(&generic.max(Quantity::zero()).min(enclosing_rest));
    Ok(Some(needed))
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn validate_new_mana_costs(
        &self,
        player: PlayerId,
        source: ObjectId,
        slot: ManaSlot,
    ) -> Result<(), String> {
        // CR 605.3c: not while this very activation is still being paid for.
        if let Frame::ManaAbility { activation } = &self.state.rules.frame
            && (activation.source, activation.slot) == (source, slot)
        {
            return Err("this mana ability is being activated".into());
        }
        validate_permanent_mana_costs(self, player, source, slot, None)
    }

    /// CR 113.7a, 601.2h: recheck the cost of the announced ability
    /// even if paying it removed the permanent that lent it.
    #[inline]
    pub(super) fn validate_open_mana_costs(&self, a: &ManaActivation) -> Result<(), String> {
        validate_permanent_mana_costs(self, a.player, a.source, a.slot(), Some(a))
    }

    #[inline]
    pub(super) fn mana_cost_request(
        &self,
        activation: &ManaActivation,
    ) -> Result<Option<Decision<Rules>>, String> {
        mana_cost_request(self, activation)
    }

    #[inline]
    pub(in crate::engine) fn mana_option_takes(
        &self,
        player: PlayerId,
        source: ObjectId,
        object: &mut dyn FnMut(ObjectId) -> u32,
    ) -> Result<Vec<Option<ManaTakes>>, String> {
        mana_option_takes(self, player, source, object)
    }

    #[inline]
    pub(super) fn mana_cost_picks(
        &self,
        activation: &ManaActivation,
        input: &PendingInput,
    ) -> Result<Vec<ObjectId>, String> {
        mana_cost_picks(self, activation, input)
    }

    #[inline]
    pub(in crate::engine) fn can_reserve_intrinsic_tap(
        &self,
        source: ObjectId,
    ) -> Result<bool, String> {
        can_reserve_intrinsic_tap(self, source)
    }

    #[inline]
    pub(crate) fn mixed_mana_choices(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::GrantEffect>>, String> {
        mixed_mana_choices(self, player, source)
    }

    #[inline]
    pub(in crate::engine) fn mana_source_colors(
        &self,
        player: PlayerId,
        source: ObjectId,
        scope: ManaSourceScope,
    ) -> Result<Vec<Color>, String> {
        mana_source_colors(self, player, source, scope)
    }

    #[inline]
    pub(in crate::engine) fn mana_source_choice_step(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        scope: ManaSourceScope,
        resume: Frame,
    ) -> Result<(), String> {
        mana_source_choice_step(self, player, source, scope, resume)
    }

    #[inline]
    pub(in crate::engine) fn begin_payment_mana(
        &mut self,
        input: &PendingInput,
        source: ObjectId,
        resume: Frame,
    ) -> Result<(), String> {
        begin_payment_mana(self, input, source, resume)
    }

    #[inline]
    pub(in crate::engine) fn begin_permanent_mana(
        &mut self,
        input: &AcceptedInput,
        source: ObjectId,
        resume: Frame,
    ) -> Result<(), String> {
        begin_permanent_mana(self, input, source, resume)
    }

    #[inline]
    pub(super) fn start_mana_ability(
        &mut self,
        input: &AcceptedInput,
        source: ObjectId,
        slot: ManaSlot,
        resume: Frame,
    ) -> Result<(), String> {
        start_mana_ability(self, input, source, slot, Named::default(), resume)
    }

    #[inline]
    pub(in crate::engine) fn permanent_mana_request(
        &self,
        a: &ManaActivation,
    ) -> Result<Option<Decision<Rules>>, String> {
        permanent_mana_request(self, a)
    }

    #[inline]
    pub(in crate::engine) fn permanent_mana_step(
        &mut self,
        a: ManaActivation,
    ) -> Result<(), String> {
        permanent_mana_step(self, a)
    }

    #[inline]
    pub(super) fn bound_mana_payment(
        &self,
        a: &ManaActivation,
        selection: &ManaOrder,
    ) -> Result<BoundPayment, String> {
        bound_mana_payment(self, a, selection)
    }

    #[inline]
    pub(super) fn settle_mana_ability(
        &mut self,
        a: ManaActivation,
        selection: ManaOrder,
        order: &[u8],
    ) -> Result<(), String> {
        settle_mana_ability(self, a, selection, order)
    }
}

/// CR 601.2g–h: mana abilities must leave enough objects for the
/// enclosing payment. Tap costs also need those objects untapped.
#[derive(Default)]
struct PaymentBudget {
    staged: BTreeSet<ObjectId>,
    /// CR 601.2b: the other objects picked for the spell's costs, which may
    /// tap but not leave.
    kept: BTreeSet<ObjectId>,
    conflict: bool,
    needs_untapped: bool,
    eligible: Vec<ObjectId>,
    required: usize,
}

impl PaymentBudget {
    fn consumes(&self, action: Act, id: ObjectId) -> bool {
        (matches!(
            action,
            Act::Sacrifice | Act::Return | Act::Discard | Act::Exile
        ) || (self.needs_untapped && action == Act::Tap))
            && self.eligible.binary_search(&id).is_ok()
    }

    /// Whether `id` pays for the spell and couldn't if it paid this too.
    fn committed(&self, action: Act, id: &ObjectId) -> bool {
        self.staged.contains(id) || action != Act::Tap && self.kept.contains(id)
    }

    fn reserve(&mut self, action: Act, id: ObjectId) {
        self.conflict |= self.committed(action, &id);
        if self.consumes(action, id)
            && let Ok(index) = self.eligible.binary_search(&id)
        {
            self.eligible.remove(index);
        }
    }

    fn reserve_source(&mut self, source: ObjectId, terms: &Terms) {
        for term in &terms.0 {
            match term {
                mtg_contracts::CostTerm::Tap => self.reserve(Act::Tap, source),
                mtg_contracts::CostTerm::The { act, .. } => self.reserve(*act, source),
                _ => {}
            }
        }
    }

    fn available(&self) -> bool {
        !self.conflict && self.eligible.len() >= self.required
    }
}

fn outer_payment_budget(txn: &RulesTxn, frame: &Frame) -> Result<Option<PaymentBudget>, String> {
    let Frame::Mana { cast } = txn.underlying_mana_frame(frame)? else {
        return Ok(None);
    };
    let entry = txn.top()?;
    let mut budget = if cast.origin.is_spell() {
        // CR 601.2g–h: staged payers stay available until payment even
        // when this spell has no separate cost for choosing modes.
        let mut budget = PaymentBudget::default();
        if let Some(picks) = &cast.tap_payment {
            budget.staged.extend(picks.iter().map(|(id, _)| *id));
        }
        for (action, id) in chosen_cost::early_picks(txn, entry)? {
            match action {
                Act::Tap => budget.staged.insert(id),
                _ => budget.kept.insert(id),
            };
        }
        if let Some((cost, eligible)) = txn.mode_payment_objects(entry)? {
            budget.needs_untapped = cost.act == Act::Tap;
            budget.eligible = eligible;
            budget.required = cost.least_count();
        } else if budget.staged.is_empty() && budget.kept.is_empty() {
            return Ok(None);
        }
        budget
    } else {
        // CR 601.2g–h, 602.2b: even another mana ability's chosen
        // sacrifice must leave the exact source available for exile.
        // Tapping it for mana is legal unless the outer cost needs {T}.
        let mut budget = PaymentBudget::default();
        if let Some(picks) = &cast.tap_payment {
            budget.staged.extend(picks.iter().map(|(id, _)| *id));
        }
        if let Some(terms) = txn
            .stack_cost_terms(entry)
            .filter(|cost| cost.source_act(Act::Exile))
        {
            budget.needs_untapped = terms.taps_source();
            budget.eligible = vec![entry.source_id()?];
            budget.required = 1;
        } else if budget.staged.is_empty() {
            return Ok(None);
        }
        budget
    };
    // A nested mana payment must also leave the payers already committed
    // to its unfinished parent activations free for those activations.
    let mut frame = frame;
    loop {
        match frame {
            Frame::ManaAbility { activation } => {
                if activation.paid.is_none() {
                    budget.reserve_source(activation.source, &activation.ability.cost().terms);
                }
                frame = txn.saved_frame(activation.resume)?;
            }
            Frame::ManaSourceChoice { resume, .. } => frame = txn.saved_frame(*resume)?,
            _ => break,
        }
    }
    Ok(Some(budget))
}

fn can_reserve_intrinsic_tap(txn: &RulesTxn, source: ObjectId) -> Result<bool, String> {
    Ok(
        outer_payment_budget(txn, &txn.state.rules.frame)?.is_none_or(|mut budget| {
            budget.reserve(Act::Tap, source);
            budget.available()
        }),
    )
}

/// CR 118.3, 601.2g–h, 605.3a. The live balance already reflects paid
/// activations. Leave enough for every still unpaid enclosing cost.
pub(super) fn check_energy_budget<'a>(
    txn: &'a RulesTxn,
    mut frame: &'a Frame,
    player: PlayerId,
    price: &Quantity,
) -> Result<(), String> {
    let mut required = price.clone();
    loop {
        match frame {
            Frame::ManaAbility { activation } => {
                if activation.player == player
                    && activation.paid.is_none()
                    && let Some(amount) = activation.ability.cost().terms.energy()
                {
                    required.add(amount);
                }
                frame = txn.saved_frame(activation.resume)?;
            }
            Frame::ManaSourceChoice { resume, .. } => frame = txn.saved_frame(*resume)?,
            Frame::Mana { cast } if !cast.origin.is_spell() => {
                let entry = txn.top()?;
                if entry.controller == player
                    && let Some(amount) = txn.stack_cost_terms(entry).and_then(Terms::energy)
                {
                    required.add(amount);
                }
                break;
            }
            _ => break,
        }
    }
    if !txn.can_pay_counters(
        player,
        mtg_contracts::kir::PlayerCounterKind::Energy,
        &required,
    ) {
        return Err("energy reserved for an enclosing payment".into());
    }
    Ok(())
}

fn validate_permanent_mana_costs(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    slot: ManaSlot,
    open: Option<&ManaActivation>,
) -> Result<(), String> {
    let o = txn.current(source)?;
    let current;
    let (a, exhausted) = match open.and_then(|a| a.loan.as_ref().map(|loan| (&a.ability, loan))) {
        Some((a, loan)) => (
            a,
            a.limit
                .is_some_and(|limit| txn.activation_use_count((**loan).clone()) >= limit.uses()),
        ),
        None => {
            current = txn.mana_ability_at(source, slot)?;
            (
                &current,
                txn.mana_uses_left(source, slot, &current) == Some(0),
            )
        }
    };
    // CR 602.5, 605.1a: a ban that covers mana abilities forbids printed
    // and granted slots alike (CR 101.2a).
    if txn.activation_forbidden(player, source, true)? {
        return Err("a static ability prohibits activating this mana ability".into());
    }
    // CR 602.2: only the controller activates; the published
    // `activation_bans` rely on it.
    if !o.present_on_battlefield()
        || o.controller != player
        || !txn.is_live(player)
        || txn
            .check_activation_source_terms(player, source, None, &a.cost().terms)
            .is_err()
        || exhausted
        || (a.window.as_ref()).is_some_and(|window| !play_window::open(txn, player, window))
        || a.condition
            .as_ref()
            .is_some_and(|c| txn.activation_condition_check(player, source, c).is_err())
    {
        return Err("invalid permanent mana source or tap eligibility".into());
    }
    let quote = txn.mana_ability_quote(player, source, a)?;
    if let Some(cost) = a.cost().terms.things()
        && !txn.can_choose_cost(
            player,
            source,
            &a.cost().terms,
            cost,
            None,
            a.cost().base().and(quote.as_ref()),
        )?
    {
        return Err("no eligible object for mana cost".into());
    }
    let frame = match &txn.state.rules.frame {
        Frame::ManaAbility { activation }
            if activation.source == source && activation.slot == slot =>
        {
            txn.saved_frame(activation.resume)?
        }
        frame => frame,
    };
    let opened = match frame {
        Frame::ManaSourceChoice { resume, .. } => txn.saved_frame(*resume)?,
        frame => frame,
    };
    // CR 605.1, 117.1: "only as an instant" needs priority itself.
    if !match a.timing {
        None => true,
        Some(SpellTiming::Instant) => matches!(opened, Frame::Priority),
        Some(SpellTiming::MainPhase) => txn.main_phase_action_in_frame(player, opened),
    } {
        return Err("mana ability outside its timing".into());
    }
    unpaid_activations_allow(txn, frame, source, slot, a)?;
    if let Some(amount) = a.cost().terms.energy() {
        check_energy_budget(txn, frame, player, amount)?;
    }
    if let Some(mut budget) = remaining_payment_budget(txn, frame, source, &a.cost().terms)? {
        // Its own steps would take the source from what it was picked for.
        if steps_move_source(a) {
            budget.reserve(Act::Sacrifice, source);
        }
        if !budget.available() {
            return Err("mana source would consume a reserved payer".into());
        }
        if let Some(cost) = a.cost().terms.things()
            && mana_cost_offer(txn, player, source, &a.cost().terms, cost, Some(&budget))?.is_none()
        {
            return Err("mana cost would consume a reserved payer".into());
        }
    }
    Ok(())
}

/// CR 605.3c: an ability that isn't done yet can't be activated again. One
/// source's other abilities can pay for it, unless they take what it still
/// has to pay with: the source itself, or its untapped state.
fn unpaid_activations_allow<'a>(
    txn: &'a RulesTxn,
    mut frame: &'a Frame,
    source: ObjectId,
    slot: ManaSlot,
    ability: &ManaAbility,
) -> Result<(), String> {
    loop {
        frame = match frame {
            Frame::ManaSourceChoice { resume, .. } => txn.saved_frame(*resume)?,
            Frame::ManaAbility { activation } => {
                if activation.source == source
                    && (activation.slot == slot
                        || ability.cost().terms.moves_source()
                        || steps_move_source(ability)
                        || ability.taps_source() && activation.ability.taps_source())
                {
                    return Err("this mana ability is being activated".into());
                }
                txn.saved_frame(activation.resume)?
            }
            _ => return Ok(()),
        };
    }
}

fn remaining_payment_budget(
    txn: &RulesTxn,
    frame: &Frame,
    source: ObjectId,
    terms: &Terms,
) -> Result<Option<PaymentBudget>, String> {
    Ok(outer_payment_budget(txn, frame)?.map(|mut budget| {
        budget.reserve_source(source, terms);
        budget
    }))
}

/// The objects a mana ability's cost may take. Of those in `shared`, which
/// the outer payment can use too, all its mana abilities may take `spare`.
struct ManaCostOffer {
    objects: Vec<ObjectId>,
    shared: Vec<ObjectId>,
    spare: usize,
}

/// CR 601.2h, 118.3: the objects a mana ability's chosen cost may take at
/// once, leaving enough of them for the outer payment `budget` describes.
/// None when no selection pays the cost.
fn mana_cost_offer(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    terms: &Terms,
    cost: &Things,
    budget: Option<&PaymentBudget>,
) -> Result<Option<ManaCostOffer>, String> {
    let mut objects = txn.eligible_cost_objects(player, source, cost, terms.taps_source())?;
    // CR 601.2h: it takes all of them, none of which is promised elsewhere.
    if cost.takes_all() {
        let free = budget.is_none_or(|budget| {
            budget.available()
                && (objects.iter())
                    .all(|id| !budget.committed(cost.act, id) && !budget.consumes(cost.act, *id))
        });
        return Ok(free.then_some(ManaCostOffer {
            objects,
            shared: vec![],
            spare: 0,
        }));
    }
    let count = cost.locked_count()? as usize;
    let (mut shared, mut spare) = (vec![], 0);
    if let Some(budget) = budget {
        if !budget.available() {
            return Ok(None);
        }
        spare = budget.eligible.len() - budget.required;
        let needed = |id: &ObjectId| budget.consumes(cost.act, *id);
        objects.retain(|id| !budget.committed(cost.act, id) && (spare > 0 || !needed(id)));
        shared = objects.iter().copied().filter(|id| needed(id)).collect();
        if objects.len() - shared.len() + shared.len().min(spare) < count {
            return Ok(None);
        }
    }
    Ok((objects.len() >= count).then_some(ManaCostOffer {
        objects,
        shared,
        spare,
    }))
}

/// CR 605.3a: what each ability `mana_options` lists for `source` may take,
/// where its cost has the seat choose, with `object` naming the candidates.
fn mana_option_takes(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    object: &mut dyn FnMut(ObjectId) -> u32,
) -> Result<Vec<Option<ManaTakes>>, String> {
    let frame = &txn.state.rules.frame;
    let outer = outer_payment_budget(txn, frame)?.filter(|budget| !budget.eligible.is_empty());
    let takes = |identity| -> Result<_, String> {
        let slot = match identity {
            ManaAbilityIdentity::Intrinsic { .. } => return Ok(None),
            ManaAbilityIdentity::Printed { index } => ManaSlot::Printed(index),
            ManaAbilityIdentity::Granted { grant } => ManaSlot::Granted(grant),
        };
        let ability = txn.mana_ability_at(source, slot)?;
        let terms = &ability.cost().terms;
        let Some(cost) = terms.things().filter(|cost| !cost.takes_all()) else {
            return Ok(None);
        };
        let budget = remaining_payment_budget(txn, frame, source, terms)?;
        let offer = mana_cost_offer(txn, player, source, terms, cost, budget.as_ref())?;
        let count = cost.locked_count()?;
        Ok(offer.map(|offer| ManaTakes {
            count,
            from: offer.objects.into_iter().map(&mut *object).collect(),
            limit: outer.as_ref().map(|outer| TakeLimit {
                among: outer.eligible.iter().copied().map(&mut *object).collect(),
                most: outer.eligible.len().saturating_sub(outer.required) as u32,
                tapped: outer.needs_untapped,
            }),
        }))
    };
    (txn.mana_option_identities(player, source)?.into_iter())
        .map(takes)
        .collect()
}

/// One pick of every object the pending mana ability's cost takes.
fn mana_cost_request(
    txn: &RulesTxn,
    a: &ManaActivation,
) -> Result<Option<Decision<Rules>>, String> {
    let terms = &a.ability.cost().terms;
    let cost = terms.things().ok_or("missing chosen mana cost")?;
    let budget = remaining_payment_budget(txn, txn.saved_frame(a.resume)?, a.source, terms)?;
    let Some(ManaCostOffer {
        objects,
        shared,
        spare,
    }) = mana_cost_offer(txn, a.player, a.source, terms, cost, budget.as_ref())?
    else {
        return Ok(None);
    };
    let reason = chosen_cost::pick_reason(cost);
    let count = cost.locked_count()? as usize;
    let mut decision = txn.pick_objects(a.player, reason, objects, count);
    // By the decision's own order of its candidates.
    let weight = |row: &_| {
        let needed = matches!(row, Candidate::Object { object } if shared.contains(object));
        Quantity::from(-i64::from(needed))
    };
    let rule = (shared.len().min(count) > spare).then(|| JointRule::WeightAtLeast {
        weights: decision.candidates.iter().map(weight).collect(),
        min: Quantity::from(-(spare as i64)),
    });
    if let Shape::Pick { rules, .. } = &mut decision.shape {
        rules.extend(rule);
    }
    Ok(Some(decision))
}

/// The objects `input` picked, ascending, if the current offer admits them.
fn mana_cost_picks(
    txn: &RulesTxn,
    a: &ManaActivation,
    input: &PendingInput,
) -> Result<Vec<ObjectId>, String> {
    let offer = txn
        .mana_cost_request(a)?
        .ok_or("chosen mana cost no longer payable")?;
    admitted(&offer, input.objects()?).ok_or_else(|| "ineligible cost selection".into())
}

/// `objects`, ascending, if `offer` admits them as its pick.
fn admitted(offer: &Decision<Rules>, mut objects: Vec<ObjectId>) -> Option<Vec<ObjectId>> {
    let picks = objects
        .iter()
        .map(|&object| offer.index(&Candidate::Object { object }))
        .collect::<Option<Vec<_>>>()?;
    offer.check(&Answer::Pick { picks: vec![picks] }).ok()?;
    objects.sort_unstable();
    Some(objects)
}

fn mixed_mana_choices(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::GrantEffect>>, String> {
    let mut choices: Vec<_> = txn
        .intrinsic_choice_colors(player, source)
        .unwrap_or_default()
        .into_iter()
        .map(|color| ManaAbilityIdentity::Intrinsic { color })
        .collect();
    for (slot, _) in txn.current_mana_abilities(source)? {
        if txn.validate_new_mana_costs(player, source, slot).is_ok() {
            choices.push(slot.identity());
        }
    }
    if choices.is_empty() {
        return Err("no payable mixed mana ability".into());
    }
    Ok(choices)
}

fn mana_source_colors(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    scope: ManaSourceScope,
) -> Result<Vec<Color>, String> {
    match scope {
        ManaSourceScope::Mixed => Err("mixed provider requires an ability identity".into()),
        ManaSourceScope::Intrinsic if txn.is_permanent_mana(source)? => {
            Err("printed provider cannot select an intrinsic-only scope".into())
        }
        ManaSourceScope::Intrinsic => txn.intrinsic_choice_colors(player, source),
    }
}

fn mana_source_choice_step(
    txn: &mut RulesTxn,
    player: PlayerId,
    source: ObjectId,
    scope: ManaSourceScope,
    resume: Frame,
) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing mana source choice input")?;
    if scope == ManaSourceScope::Mixed {
        let Candidate::ManaAbility { ability } = *input.one()? else {
            return Err("expected mana ability identity".into());
        };
        if input.player != player
            || !txn.mana_resume_player(&resume, player)
            || !txn.mixed_mana_choices(player, source)?.contains(&ability)
        {
            return Err("invalid selected mana ability".into());
        }
        return match ability {
            ManaAbilityIdentity::Intrinsic { color } => {
                txn.activate_selected_intrinsic_mana(&input, source, color, resume)
            }
            ManaAbilityIdentity::Printed { index } => {
                txn.start_mana_ability(&input, source, ManaSlot::Printed(index), resume)
            }
            ManaAbilityIdentity::Granted { grant } => {
                txn.start_mana_ability(&input, source, ManaSlot::Granted(grant), resume)
            }
        };
    }
    let Candidate::Color { color } = *input.one()? else {
        return Err("mana source choice input invariant".into());
    };
    if input.player != player || !txn.mana_resume_player(&resume, player) {
        return Err("invalid mana source choice".into());
    }
    if !txn
        .mana_source_colors(player, source, scope)?
        .contains(&color)
    {
        return Err("invalid mana source choice".into());
    }
    txn.activate_selected_intrinsic_mana(&input, source, color, resume)
}

fn begin_payment_mana(
    txn: &mut RulesTxn,
    input: &PendingInput,
    source: ObjectId,
    resume: Frame,
) -> Result<(), String> {
    // An answer naming the offered option starts that ability; one that no
    // longer matches the source's options asks as usual.
    if let Answer::Pay {
        pay:
            PayAnswer::Activate {
                option: Some(option),
                output,
                takes,
                ..
            },
    } = &input.answer
        && let Some(identity) = txn
            .mana_option_identities(input.player, source)
            .ok()
            .and_then(|identities| identities.get(*option as usize).copied())
    {
        let preset = output.and_then(|output| {
            let option = txn.mana_option(input.player, source, identity, None).ok()?;
            option.outputs.get(output as usize).cloned()
        });
        let takes = (takes.iter())
            .map(|at| match input.decision.candidate(*at)? {
                Candidate::Object { object } => Ok(*object),
                _ => Err("mana cost pick is no object".to_string()),
            })
            .collect::<Result<_, _>>()?;
        let named = Named {
            output: preset,
            takes,
        };
        return begin_selected_mana(txn, input, source, identity, named, resume);
    }
    if txn.is_permanent_mana(source)? {
        txn.begin_permanent_mana(input, source, resume)
    } else {
        txn.begin_intrinsic_mana(input, source, resume)
    }
}

fn begin_permanent_mana(
    txn: &mut RulesTxn,
    input: &AcceptedInput,
    source: ObjectId,
    resume: Frame,
) -> Result<(), String> {
    txn.validate_permanent_mana_activation(input.player, source)?;
    if !txn.mana_resume_player(&resume, input.player) {
        return Err("invalid permanent mana continuation".into());
    }
    if txn.mana_ability_selection(source)? {
        txn.rules_mut().frame = Frame::ManaSourceChoice {
            player: input.player,
            source,
            scope: ManaSourceScope::Mixed,
            resume: txn.save_frame(resume),
        };
        Ok(())
    } else {
        let slot = txn.only_mana_slot(source)?;
        start_mana_ability(txn, input, source, slot, Named::default(), resume)
    }
}

/// What an activation's answer already chose.
#[derive(Default)]
struct Named {
    output: Option<Vec<Color>>,
    takes: Vec<ObjectId>,
}

/// CR 605.3a: activate the named ability of `source` without its pick;
/// `named` is what was chosen up front.
fn begin_selected_mana(
    txn: &mut RulesTxn,
    input: &AcceptedInput,
    source: ObjectId,
    identity: ManaAbilityIdentity<ObjectId, crate::GrantEffect>,
    named: Named,
    resume: Frame,
) -> Result<(), String> {
    if txn.is_permanent_mana(source)? {
        txn.validate_permanent_mana_activation(input.player, source)?;
    } else {
        txn.validate_mana_activation(input.player, source)?;
    }
    if !txn.mana_resume_player(&resume, input.player) {
        return Err("invalid selected mana continuation".into());
    }
    let slot = match identity {
        ManaAbilityIdentity::Intrinsic { color } => {
            return txn.activate_selected_intrinsic_mana(input, source, color, resume);
        }
        ManaAbilityIdentity::Printed { index } => ManaSlot::Printed(index),
        ManaAbilityIdentity::Granted { grant } => ManaSlot::Granted(grant),
    };
    start_mana_ability(txn, input, source, slot, named, resume)
}

fn start_mana_ability(
    txn: &mut RulesTxn,
    input: &AcceptedInput,
    source: ObjectId,
    slot: ManaSlot,
    named: Named,
    resume: Frame,
) -> Result<(), String> {
    let ability = txn.mana_ability_at(source, slot)?;
    let cost_lock = txn.mana_ability_lock(input.player, source, &ability)?;
    let activation = ManaActivation {
        loan: match slot {
            ManaSlot::Granted(grant @ ability_layers::GrantKey::Borrowed { .. }) => {
                Some(Box::new(txn.first_granted_use(source, grant)?))
            }
            _ => None,
        },
        player: input.player,
        source,
        slot,
        spending: ManaUnits::new(),
        children: vec![],
        decision_id: input.decision_id,
        stage: if ability.cost().terms.picked_removal().is_some() {
            ManaStage::CounterCount
        } else if ability.cost().hybrid().is_empty() {
            ManaStage::Payment
        } else {
            ManaStage::Hybrid
        },
        ability,
        hybrid: vec![],
        counter_count: None,
        cost_lock,
        resume: txn.save_frame(resume),
        receipts: vec![],
        paid: None,
        order: None,
        preset: named.output,
        takes: named.takes,
    };
    // CR 118.5: a cost of no mana is paid without a question.
    if activation.stage == ManaStage::Payment && !activation.owes_mana()? {
        return pay_other_costs(txn, activation, ManaUnits::new());
    }
    install(txn, activation);
    Ok(())
}

fn install(txn: &mut RulesTxn, activation: ManaActivation) {
    txn.rules_mut().frame = Frame::ManaAbility {
        activation: Box::new(activation),
    };
}

/// CR 601.2h: with the mana for the cost selected, picks the permanents or
/// cards it takes, then pays everything.
fn pay_other_costs(
    txn: &mut RulesTxn,
    mut a: ManaActivation,
    spending: ManaUnits,
) -> Result<(), String> {
    if a.asks().is_some() {
        // CR 601.2h: a pick named with the activation is made here, unless
        // what paid the ability's own mana took it.
        let named = std::mem::take(&mut a.takes);
        if !named.is_empty()
            && let Some(offer) = txn.mana_cost_request(&a)?
            && let Some(selected) = admitted(&offer, named)
        {
            return pay_mana_ability(txn, a, spending, selected);
        }
        a.stage = ManaStage::TapObject;
        a.spending = spending;
        install(txn, a);
        return Ok(());
    }
    let terms = &a.ability.cost().terms;
    let all = match terms.things() {
        Some(cost) => txn.eligible_cost_objects(a.player, a.source, cost, terms.taps_source())?,
        None => vec![],
    };
    pay_mana_ability(txn, a, spending, all)
}

fn permanent_mana_request(
    txn: &RulesTxn,
    a: &ManaActivation,
) -> Result<Option<Decision<Rules>>, String> {
    if a.stage == ManaStage::Order {
        let selection = a.order.as_ref().ok_or("missing mana cost order")?;
        if selection.order.is_some() {
            return Ok(None);
        }
        let payment = a.order_payment(txn)?;
        return Ok(Some(payment.decision(txn, payment.orders(txn))));
    }
    if a.stage == ManaStage::Steps {
        return Ok(None);
    }
    let decision = match a.stage {
        ManaStage::Order | ManaStage::Steps => unreachable!(),
        ManaStage::CounterCount => {
            if !txn.activation_matches(a)? {
                return Err("counter removal mana ability changed".into());
            }
            txn.validate_open_mana_costs(a)?;
            let cost = a
                .ability
                .cost()
                .terms
                .picked_removal()
                .ok_or("missing chosen mana counter cost")?;
            payment::counter_removal_offer(txn, a.player, a.source, cost)
        }
        ManaStage::Hybrid => txn.hybrid_pick(a.player, a.ability.cost().hybrid()),
        ManaStage::TapObject => return txn.mana_cost_request(a),
        // CR 605.3a: a mana ability's own cost belongs to its source.
        ManaStage::Payment | ManaStage::Spend => txn.payment_decision(
            a.player,
            Some(PaymentAnchor::Object { object: a.source }),
            a.payment_cost()?.ok_or("missing mana ability cost")?,
            (a.ability.cost().terms.life().and_then(CostN::fixed)).cloned(),
            Some(a.source),
            a.stage == ManaStage::Payment,
        ),
        // CR 605.3b: the seat chooses its mana as the ability resolves.
        ManaStage::Color => {
            let question = txn.activation_question(a)?;
            let amount = match question.amount() {
                Some(n) => resolve::activated_amount(txn, a, n)?,
                None => None,
            };
            (txn.mana_question(a.player, Some(a.source), amount, &question))
                .ok_or_else(|| "this mana ability asks nothing".to_string())
        }
    }?;
    Ok(Some(decision))
}

fn permanent_mana_step(txn: &mut RulesTxn, mut a: ManaActivation) -> Result<(), String> {
    if a.stage == ManaStage::Steps {
        // Its steps can have moved a permanent the payment had picked to tap.
        payments::revise_taps_after_departure(txn)?;
        return txn.finish_mana_ability(a);
    }
    if a.stage == ManaStage::Order {
        let mut selection = a.order.take().ok_or("missing mana cost order")?;
        if let Some(order) = selection.order.take() {
            return txn.settle_mana_ability(a, selection, &order);
        }
        let input = txn
            .rules_mut()
            .pending
            .take()
            .ok_or("missing mana cost order answer")?;
        let Candidate::CostTerm { order } = input.one()? else {
            return Err("expected mana cost order".into());
        };
        let payment = txn.bound_mana_payment(&a, &selection)?;
        validate_order_representative(&payment.orders(txn), Some(order))?;
        selection.order = Some(order.clone());
        a.order = Some(selection);
        txn.rules_mut().frame = Frame::ManaAbility {
            activation: Box::new(a),
        };
        return Ok(());
    }
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing mana ability input")?;
    match &input.answer {
        Answer::Number { value } if a.stage == ManaStage::CounterCount => {
            txn.validate_pending(&input)?;
            let (kind, _) = a
                .ability
                .cost()
                .terms
                .picked_removal()
                .ok_or("missing chosen mana counter cost")?;
            if !matches!(&input.decision.reason, Reason::CounterRemovalCost { source, counter }
                if *source == a.source && counter == kind)
            {
                return Err("counter removal mana source or kind changed".into());
            }
            a.counter_count = Some(value.clone());
            // CR 601.2g-h: with the count announced, a mana cost is paid in
            // the ability's own payment window.
            if a.owes_mana()? {
                a.stage = ManaStage::Payment;
                install(txn, a);
            } else {
                pay_other_costs(txn, a, ManaUnits::new())?;
            }
        }
        Answer::Pick { .. } if a.stage == ManaStage::Hybrid => {
            if input.player != a.player {
                return Err("hybrid announcement player invariant".into());
            }
            a.hybrid = input.hybrid_colors(a.ability.cost().hybrid())?;
            a.stage = ManaStage::Payment;
            if !a.hybrid_bound() {
                return Err(
                    "hybrid announcement requires one allowed color per printed symbol".into(),
                );
            }
            txn.rules_mut().frame = Frame::ManaAbility {
                activation: Box::new(a),
            };
        }
        Answer::Pay {
            pay: PayAnswer::Activate { source, .. },
        } if a.stage == ManaStage::Payment => {
            let object = input.mana_source(*source)?;
            txn.begin_payment_mana(
                &input,
                object,
                Frame::ManaAbility {
                    activation: Box::new(a),
                },
            )?;
        }
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: undo_mana,
            },
        } if a.stage == ManaStage::Payment => {
            let cost = a.payment_cost()?.ok_or("missing nested mana cost")?;
            // CR 601.2g-h: a nested activation may have changed the other
            // costs (a life payment, the source's tap), so every cost is
            // rechecked before the spend decision; otherwise the outer
            // activation is cancelled and its legal nested ones remain.
            if txn.can_pay_for(a.player, &cost, txn.activation_mana_use(a.player, a.source)?)?
                && txn
                    .validate_open_mana_costs(&a)
                    .is_ok()
                // CR 601.2h: the announced counters are still there to remove.
                && payment::bind_counter_removal_terms(
                    txn,
                    a.source,
                    &a.ability.cost().terms.locked(None, None)?,
                    a.counter_count.as_ref(),
                )
                .is_ok()
            {
                a.stage = ManaStage::Spend;
                txn.rules_mut().frame = Frame::ManaAbility {
                    activation: Box::new(a),
                };
            } else {
                if *undo_mana {
                    a.receipts = txn.undo_mana_receipts(a.player, &a.receipts)?;
                }
                txn.resume_mana(txn.saved_frame(a.resume)?.clone(), a.receipts)?;
            }
        }
        Answer::Pay { pay } if a.stage == ManaStage::Spend => {
            let use_on = txn.activation_mana_use(a.player, a.source)?;
            let spending = txn.selected_mana(a.player, &use_on, pay)?;
            pay_other_costs(txn, a, spending)?;
        }
        Answer::Pick { .. } if a.stage == ManaStage::TapObject => {
            let selected = txn.mana_cost_picks(&a, &input)?;
            let spending = std::mem::take(&mut a.spending);
            pay_mana_ability(txn, a, spending, selected)?;
        }
        _ if a.stage == ManaStage::Color => {
            let units = made::answered(&txn.activation_question(&a)?, &input)?;
            txn.produce_mana_units(a, units)?;
        }
        _ => return Err("nested mana frame/input invariant".into()),
    }
    Ok(())
}

fn pay_mana_ability(
    txn: &mut RulesTxn,
    mut a: ManaActivation,
    spending: ManaUnits,
    selected: Vec<ObjectId>,
) -> Result<(), String> {
    let selection = ManaOrder {
        spending,
        selected,
        order: None,
    };
    let payment = txn.bound_mana_payment(&a, &selection)?;
    let orders = payment.orders(txn);
    match orders.as_slice() {
        [order] => txn.settle_mana_ability(a, selection, order),
        [] => txn.resume_mana(txn.saved_frame(a.resume)?.clone(), a.receipts),
        _ => {
            a.stage = ManaStage::Order;
            a.order = Some(selection);
            txn.rules_mut().frame = Frame::ManaAbility {
                activation: Box::new(a),
            };
            Ok(())
        }
    }
}

fn bound_mana_payment(
    txn: &RulesTxn,
    a: &ManaActivation,
    selection: &ManaOrder,
) -> Result<BoundPayment, String> {
    txn.validate_open_mana_costs(a)?;
    let locked = a.ability.cost().terms.locked(None, None)?;
    let terms =
        payment::bind_counter_removal_terms(txn, a.source, &locked, a.counter_count.as_ref())?;
    if let Some(cost) = a.ability.cost().terms.things() {
        if !txn.chosen_cost_payable(
            a.player,
            a.source,
            cost,
            a.ability.taps_source(),
            &selection.selected,
        )? {
            return Err("unpayable chosen mana cost".into());
        }
        if let Some(mut budget) = remaining_payment_budget(
            txn,
            txn.saved_frame(a.resume)?,
            a.source,
            &a.ability.cost().terms,
        )? {
            for &object in &selection.selected {
                budget.reserve(cost.act, object);
            }
            if !budget.available() {
                return Err("chosen mana cost would consume a reserved payer".into());
            }
        }
    } else if !selection.selected.is_empty() {
        return Err("unexpected subjects of chosen mana cost".into());
    }
    let mut mana = None;
    if let Some(cost) = a.payment_cost()? {
        let use_on = txn.activation_mana_use(a.player, a.source)?;
        let cost = use_on.due(&cost);
        txn.validate_spending(a.player, &cost, &use_on, &selection.spending)?;
        mana = a.owes_mana()?.then(|| ProposedEvent::PayManaSelected {
            player: a.player,
            cost,
            spending: selection.spending.clone(),
        });
    } else if !selection.spending.is_empty() {
        return Err("unexpected mana allocation".into());
    }
    let payment = BoundPayment::new(
        &terms.0,
        a.source,
        a.player,
        a.cause(),
        mana.into_iter().collect(),
        Quantity::zero(),
        payment::PaymentBinding::objects(selection.selected.to_vec()),
    );
    Ok(if a.counter_count.is_some() {
        payment.observing_tap(a.source)
    } else {
        payment
    })
}

fn settle_mana_ability(
    rules_txn: &mut RulesTxn,
    mut a: ManaActivation,
    selection: ManaOrder,
    order: &[u8],
) -> Result<(), String> {
    let payment = rules_txn
        .bound_mana_payment(&a, &selection)?
        .bound_in(rules_txn, order)?;
    if payment.answered_unpayable(rules_txn, order) {
        let below = rules_txn.saved_frame(a.resume)?.clone();
        return rules_txn.resume_mana(below, a.receipts);
    }
    // No costs are paid until the nested payment succeeds (601.2g-h).
    let written_taps = recorded_choice(&a.ability)
        .filter(|cost| cost.act == Act::Tap)
        .map_or(&[][..], |_| selection.selected.as_slice());
    let sacrifice = recorded_choice(&a.ability)
        .filter(|cost| cost.act == Act::Sacrifice)
        .map(|_| {
            let [member] = selection.selected.as_slice() else {
                return Err("chosen mana sacrifice requires one member");
            };
            Ok((*member, rules_txn.fork()))
        })
        .transpose()?;
    let sacrificed = a.ability.cost().terms.source_act(Act::Sacrifice);
    let sacrifice_handles = sacrifice
        .as_ref()
        .map(|(member, _)| *member)
        .or_else(|| sacrificed.then_some(a.source))
        .map(|member| rules_txn.issued_object_handles(member))
        .filter(|handles| handles.iter().any(Option::is_some))
        .map(Box::new);
    let mut receipt = ManaActivationReceipt {
        player: a.player,
        source: rules_txn.object_before(a.source)?,
        ability_use: a
            .ability
            .limit
            .map(|_| match &a.loan {
                Some(first) => Ok((**first).clone()),
                None => rules_txn.first_mana_use(a.source, a.slot),
            })
            .transpose()?
            .map(|first| rules_txn.next_activation_use(first)),
        condition: a
            .ability
            .condition
            .as_ref()
            .map(|c| rules_txn.activation_condition_check(a.player, a.source, c))
            .transpose()?,
        credits: vec![],
        pending_triggers: vec![],
        child_uses: BTreeSet::new(),
        child_steps: false,
        own_tap: None,
        own_tap_facts: None,
        spent: selection.spending,
        sacrificed,
        sacrifice_handles,
        chosen_sacrifice: None,
        written_taps: vec![],
        counter_removal: None,
        energy_payment: None,
        ability: a.slot.identity(),
        quoted: match a.slot {
            _ if a.loan.is_some() => a.loan_origin(),
            ManaSlot::Granted(grant) => Some(ability_layers::grant_origin(rules_txn, grant)?),
            ManaSlot::Printed(_) => None,
        },
        cost_events: vec![],
        other_changes: false,
        kept: false,
        ledger: LedgerDelta::default(),
    };
    let chosen_before = written_taps
        .iter()
        .map(|&object| {
            (object != a.source)
                .then(|| rules_txn.object_before(object))
                .transpose()
        })
        .collect::<Result<Vec<_>, String>>()?;
    let history = rules_txn.state.rules.history.clone();
    let links = rules_txn.state.rules.linked_exile.len();
    let (batch, journal) = rules_txn.with_actual_journal(|txn| payment.settle(txn, order))?;
    let occurrences = batch.map_or_else(Vec::new, |batch| batch.occurrences);
    if let Some(amount) = a.ability.cost().terms.energy() {
        // CR 107.14. Retain the exact debit, separate from the source tap.
        let mut debits = journal.actuals.iter().filter_map(|actual| {
            let change = actual.counters()?;
            let mut spent = change.previous.clone();
            spent.subtract(&change.current);
            (change.holder == (CounterHolder::Player { player:a.player })
                && matches!(&change.counter, mtg_contracts::kir::CounterKind::Named { name } if name == "energy")
                && spent == *amount && change.placed_by.is_empty()
                && journal.events.contains(&actual.id)).then_some(actual.id.clone())
        });
        let event = debits.next().ok_or("missing energy debit")?;
        if debits.next().is_some() {
            return Err("duplicate energy debit".into());
        }
        receipt.energy_payment = Some(PaidEnergy {
            amount: amount.clone(),
            event,
        });
    }
    if let Some(count) = a.counter_count.clone() {
        let (kind, _) = a
            .ability
            .cost()
            .terms
            .picked_removal()
            .ok_or("missing checked mana counter removal")?;
        let event = if count == Quantity::zero() {
            None
        } else {
            let (occurrence, _) =
                payment::paid_counter_removal(a.source, a.player, kind, &count, &occurrences)?;
            let actual = journal
                .actuals
                .iter()
                .find(|actual| {
                    &actual.id.occurrence == occurrence
                        && actual.facet(FacetKind::Counters).is_some()
                })
                .ok_or("missing mana counter removal event")?;
            if !journal.events.contains(&actual.id) {
                return Err("mana counter removal event was not recorded".into());
            }
            Some(actual.id.clone())
        };
        let mut expected = receipt.source.counter_balance(Some(kind));
        expected.subtract(&count);
        if rules_txn.current(a.source)?.counter_count(kind) != expected {
            return Err("mana counter removal changed an unexpected balance".into());
        }
        receipt.counter_removal = Some(PaidCounterRemoval { count, event });
    }
    let mut expected = history;
    journal.ledger.apply(&mut expected);
    receipt.ledger = journal.ledger;
    let mut taps = BTreeMap::new();
    for actual in &journal.actuals {
        if let Some(Facet::TapStatus {
            object,
            tapped: true,
            before,
        }) = actual.facet(FacetKind::TapStatus)
            && (before.tapped || taps.insert(*object, (actual.id.clone(), before)).is_some())
        {
            return Err("duplicate or invalid mana cost tap".into());
        }
    }
    if a.ability.taps_source() {
        let (event, facts) = taps
            .remove(&a.source)
            .ok_or("mana source cost did not tap")?;
        let mut facts = facts.clone();
        facts.tapped = true;
        receipt.own_tap = Some(event);
        receipt.own_tap_facts = Some(facts);
    }
    for (&object, before) in written_taps.iter().zip(chosen_before) {
        let (event, _) = taps
            .remove(&object)
            .ok_or("written mana cost did not tap")?;
        receipt.written_taps.push(WrittenTap {
            object,
            event,
            before: before.map(Box::new),
        });
    }
    if !taps.is_empty() && cost_reverses(&a.ability) {
        return Err("unexpected mana cost tap".into());
    }
    receipt.cost_events = journal.events;
    receipt.cost_events.sort();
    receipt.cost_events.dedup();
    // Paying costs can sever a pair or detach encoded spells. Only
    // resolving instructions can create new links.
    receipt.other_changes = !rules_txn.state.rules.replacement_bodies.is_empty()
        || rules_txn.state.rules.linked_exile.len() != links;
    if let Some((member, prior)) = sacrifice {
        receipt.chosen_sacrifice = Some(Box::new(ChosenSacrifice::from_settlement(
            &prior,
            rules_txn,
            &receipt,
            member,
            &journal.actuals,
        )?));
        receipt.retain_pending(&rules_txn.state.rules.pending_triggers);
        receipt.kept = receipt.keeps_payment(&a.ability);
        if !receipt.kept && !resolve::has_exact_cost_inverse(&prior, rules_txn, &receipt) {
            receipt
                .chosen_sacrifice
                .as_mut()
                .expect("settled chosen sacrifice")
                .keep_other_departure_changes();
        }
    }
    receipt.kept = receipt.keeps_payment(&a.ability);
    if !receipt.kept && expected != rules_txn.state.rules.history {
        return Err("reversible mana cost changed an unrecorded turn fact".into());
    }
    // The own-source inverse supports graveyard and exile destinations.
    if receipt.sacrificed {
        receipt.sacrifice_destination()?;
    }
    if let Some(k) = receipt.ability_use.clone() {
        rules_txn.rules_mut().activation_uses.insert(k);
    }
    a.paid = Some(Box::new(receipt));
    let question = rules_txn.activation_question(&a)?;
    // The mana named with the activation needs no pick.
    let units = match question {
        ManaQuestion::Nothing { units } => Some(units),
        question => (a.preset.as_deref()).and_then(|preset| question.named(preset)),
    };
    if let Some(units) = units {
        return rules_txn.produce_mana_units(a, units);
    }
    a.stage = ManaStage::Color;
    rules_txn.rules_mut().frame = Frame::ManaAbility {
        activation: Box::new(a),
    };
    Ok(())
}
