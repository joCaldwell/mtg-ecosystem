//! Finite public-information planner for the v16 mana pool. No native state,
//! hidden hands, library order, receipts or query recovery data are consulted.
use crate::query::mana_made::{ManaMade, ManaQuestion};
use crate::query::{
    self,
    production::{TextLoss, text_loss},
};
use mtg_contracts::kir::{
    Amount, Atom, Lasting, Layer, Open, Past, PickedValue, Pred, Ref, Scope, SetExpr, ZoneExpr,
};
use mtg_contracts::mana_spend::{Fund, Kept, spend, spend_keeping};
use mtg_contracts::predefined_tokens::PrintedAbilities;
use mtg_contracts::{
    Act, ActivatedAbility, CardKind, Catalog, Color, Definition, FaceLayout, FunctioningZone,
    ManaAbility, ManaColors, ManaCost, ManaOutput, ManaProduction, ManaSplit, Quantity,
    SourceMarks, StaticEffect, basic_land_color,
};
use mtg_contracts::{CostTerm, On};
use mtg_view::{
    CreaturePayer, GrantedAbilityId, ManaAbilityIdentity, ManaText, ObjectHandle, PermittedView,
    PlayerId, TapPick, VisibleAnswer, VisibleEffectKind, VisibleObject, Zone,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

mod live;
#[cfg(feature = "testkit")]
pub use live::payment_advice_with_limit;
pub use live::{
    ActivationAdvice, PaymentAdvice, advice_around, payment_advice, starves_taps, surely_made,
};

#[derive(Default)]
struct Work {
    remaining: Option<usize>,
}

impl Work {
    fn charge(&mut self, steps: usize) -> Option<()> {
        if let Some(remaining) = &mut self.remaining {
            *remaining = remaining.checked_sub(steps)?;
        }
        Some(())
    }
}

/// CR 113.10a, 613.1f: look up a visible granted ability's KIR payload from
/// the public catalog using its grantor oracle ID and face.
pub fn granted_ability<'a>(
    catalog: &'a Catalog,
    granted: &'a mtg_view::VisibleGrantedAbility,
) -> Option<query::GrantedRef<'a>> {
    let oracle_id = granted.grantor_oracle_id.as_deref()?;
    let root = catalog.definition_by_oracle_id(oracle_id)?;
    let face = root.face(granted.grantor_face.into())?;
    query::granted_ability(face, &granted.id).ok()
}

/// CR 113.10a, 613.1f: each mana ability statics grant `o`, with its grant.
pub fn granted_mana<'a>(
    catalog: &'a Catalog,
    o: &'a VisibleObject,
) -> impl Iterator<Item = (&'a GrantedAbilityId, &'a ManaAbility)> {
    o.granted_abilities.iter().filter_map(|granted| {
        if granted.kind != mtg_view::GrantedAbilityKind::Mana {
            return None;
        }
        match granted_ability(catalog, granted)? {
            query::GrantedRef::Mana(ability) => Some((&granted.id, ability)),
            _ => None,
        }
    })
}

#[derive(Clone)]
pub struct PlannedMana {
    pub source: ObjectHandle,
    pub color: Option<Color>,
    pub bundle: Option<Vec<Color>>,
    pub ability: Option<ManaAbilityIdentity>,
    /// The offered `ManaSource` option and output index, for a live offer.
    pub offer: Option<(u32, u32)>,
    pub tap_other: Option<ObjectHandle>,
    /// CR 107.4e, 605.3a: the announced alternative of each hybrid symbol
    /// of the ability's cost, in printed order.
    pub hybrid: Vec<mtg_contracts::HybridPayment>,
}
struct Source<'a> {
    energy: Quantity,
    /// What the payment asks of a mana's source that this one is, and the mana
    /// it makes itself: a trigger's or replacement's isn't its own.
    from: SourceMarks,
    own: Vec<Color>,
    object_index: usize,
    ability: Option<ManaAbilityIdentity>,
    offer: Option<(u32, u32)>,
    handle: &'a ObjectHandle,
    land: bool,
    /// What kind of creature a live offer says it is; `plan_quote` doesn't.
    creature: Option<CreaturePayer>,
    taps: bool,
    sacrifices: bool,
    /// CR 106.6, 702.51a, 702.126a: credit only the outer purchase.
    scoped: bool,
    /// Object candidate for a tap payment, sharing the mana source's used bit.
    payer: Option<TapPick>,
    stable_after_departure: bool,
    /// A live offer whose fixed mana counts an object the plan may sacrifice:
    /// its activation must come before that departure. `plan_quote` recounts.
    counts_departing: bool,
    /// A live option that removes counters from its source: used after every
    /// other source. `plan_quote` doesn't mark its own.
    removes_counters: bool,
    /// It makes the same mana after a counter leaves another permanent.
    stable_after_counters: bool,
    tap_other: Option<mtg_contracts::kir::Things>,
    amount: Quantity,
    makes: Makes,
    choose_bundle: bool,
    colors: Vec<Color>,
    /// How many colors the whole object can make: the less flexible source
    /// is used first.
    flex: usize,
    cost: Option<ManaCost>,
    /// The hybrid announcement this source's `cost` assumes.
    hybrid: Vec<mtg_contracts::HybridPayment>,
    /// Pays life or performs a rider (damage, life gain): used last.
    harm: bool,
    /// It asks for a color or spends energy: used after its equals in `harm`.
    last: bool,
    /// It does more than add mana, but nothing its controller minds.
    steps: bool,
    /// How often it can still be activated, when it only turns mana into other
    /// mana ([`ManaOption::converts`](mtg_view::ManaOption::converts)).
    converts: Option<u32>,
}
/// How a planned source's mana is counted.
#[derive(Clone, Debug)]
enum Makes {
    /// Its amount of each symbol.
    Fixed { symbols: Vec<Color> },
    /// As many of each symbol as this counts when it is used.
    Counted { symbols: Vec<Color>, count: Amount },
    /// Its amount of one of its colors.
    Color,
    /// One color, as many as the viewer's devotion to it.
    Devotion,
    /// Its amount of one type that lands could produce, read as it is used
    /// (CR 106.7).
    Lands { production: ManaProduction },
}

/// What one planned activation does to the unrestricted pool.
struct Flow {
    /// The activation's own mana cost and the mana planned for it.
    paid: Option<(ManaCost, BTreeMap<Color, Quantity>)>,
    made: BTreeMap<Color, Quantity>,
    /// The colors its source could make as it was picked.
    colors: Vec<Color>,
    /// It makes the same mana wherever the plan puts it.
    movable: bool,
    sacrifices: bool,
    counts_departing: bool,
}
/// By the color a pick makes: its places in `chosen` and `plan`, a source of
/// its object that makes another color, and that color.
type Switches = BTreeMap<Color, ((usize, usize), usize, Color)>;
struct Planner<'a> {
    energy: Quantity,
    catalog: &'a Catalog,
    view: &'a PermittedView,
    reserved: &'a [&'a ObjectHandle],
    exclude: Option<&'a ObjectHandle>,
    sources: Vec<Source<'a>>,
    used: Vec<bool>,
    /// How often the plan activated each source that only converts mana.
    converted: BTreeMap<(usize, Option<u32>), u32>,
    tapped: Vec<bool>,
    departed: BTreeSet<usize>,
    /// Whether the plan removed counters from a source.
    counters_removed: bool,
    pool: BTreeMap<Color, Quantity>,
    scoped_mana: BTreeMap<Color, Quantity>,
    /// The mana that floats before the plan, and whether it is scoped; only
    /// where a part of the cost has a test for it.
    floating: Vec<(bool, Fund)>,
    /// Pooled mana set aside for the coloured symbols of a cost whose
    /// sources are being paid for; empty while only the outer cost is open.
    held: BTreeMap<Color, Quantity>,
    /// Whether a source's own cost may set mana aside.
    holds: bool,
    /// Whether the plan paid for a source around mana set aside.
    held_back: bool,
    /// Whether whoever follows the plan pays each source's own cost with
    /// mana the rest doesn't need first. The simulator's policies don't.
    keeps: bool,
    plan: Vec<PlannedMana>,
    /// One row for each of `plan`.
    flows: Vec<Flow>,
    taps: Vec<TapPick>,
    /// The source of each of `plan` and of each tap the planner added.
    chosen: Vec<usize>,
    /// Whether sources that do harm come after tap payments, and lands
    /// first among sources that tie.
    careful: bool,
    /// Whether noncreatures come first, then creatures with mana of their
    /// own, before what each source pays is compared.
    by_class: bool,
    /// The sources this pass leaves out.
    shuns: fn(&Source<'_>) -> bool,
    /// Whether a source with a cost of its own is the first to pay a part of
    /// the cost that only some mana pays, not the last.
    filters_first: bool,
    /// Whether a source with a cost of its own comes before those without.
    feeds: bool,
    /// The view index of each object that what is being paid for targets:
    /// tapped after its equals.
    targets: BTreeSet<usize>,
    /// Whether what makes only {C} pays generic mana before what makes a
    /// color: nothing else the seat holds asks for {C}.
    colorless_first: bool,
    /// The most symbols of each color that one other card asks for, in the
    /// seat's own hand or usable from its graveyard.
    later: BTreeMap<Color, usize>,
}
pub fn repeated_amount(
    operand: &Amount,
    source: Option<&VisibleObject>,
    count: impl FnOnce(&ZoneExpr, &Pred) -> usize,
) -> Quantity {
    match operand {
        Amount::Count {
            set: SetExpr::Matching { zone, filter },
        } => Quantity::from(i64::try_from(count(zone, filter)).expect("bounded visible objects")),
        Amount::CountersOn {
            object: Ref::Source,
            counter: Some(counter),
        } => source.map_or_else(Quantity::zero, |object| object.counter_count(counter)),
        Amount::Times { factor, of } => {
            let mut value = repeated_amount(of, source, count);
            value.multiply(factor);
            value
        }
        _ => Quantity::zero(),
    }
}

/// The part of a [`Planner`] that a failed attempt puts back.
#[derive(Clone)]
struct Saved {
    energy: Quantity,
    used: Vec<bool>,
    converted: BTreeMap<(usize, Option<u32>), u32>,
    tapped: Vec<bool>,
    departed: BTreeSet<usize>,
    counters_removed: bool,
    pool: BTreeMap<Color, Quantity>,
    scoped_mana: BTreeMap<Color, Quantity>,
    held: BTreeMap<Color, Quantity>,
    held_back: bool,
    plan: usize,
    taps: usize,
    chosen: usize,
}

fn add_mana(pool: &mut BTreeMap<Color, Quantity>, made: &BTreeMap<Color, Quantity>) {
    for (color, amount) in made {
        pool.entry(*color).or_default().add(amount);
    }
}

/// The mana one activation makes per unit of its amount.
fn output_symbols<'s>(source: &'s Source<'_>, color: &'s Option<Color>) -> &'s [Color] {
    match &source.makes {
        Makes::Fixed { symbols } | Makes::Counted { symbols, .. } => symbols,
        _ => color.as_slice(),
    }
}

impl Source<'_> {
    /// It is sacrificed, loses counters or its only use, or costs life or damage.
    fn costly(&self) -> bool {
        self.sacrifices || self.removes_counters || self.harm
    }

    /// Its fixed mana, one by one, by what made it.
    fn funds(&self) -> Vec<Fund> {
        let Makes::Fixed { symbols } = &self.makes else {
            return vec![];
        };
        let mana = mtg_view::made_by(symbols, &self.own, self.from);
        (mana.into_iter())
            .map(|(color, from)| Fund {
                color,
                from,
                amount: self.amount.clone(),
            })
            .collect()
    }

    fn makes_several(&self) -> bool {
        matches!(&self.makes, Makes::Fixed { symbols } if symbols.len() > 1)
    }

    /// It makes one mana, and only the color of that can change.
    fn switchable(&self) -> bool {
        (match &self.makes {
            Makes::Fixed { symbols } => symbols.len() == 1,
            Makes::Counted { .. } | Makes::Devotion => false,
            Makes::Color | Makes::Lands { .. } => self.amount == 1.into(),
        }) && self.energy.is_zero()
            && self.cost.is_none()
            && self.tap_other.is_none()
            && !self.removes_counters
    }
}

impl Source<'_> {
    /// Its key in [`Planner::converted`].
    fn conversion(&self) -> (usize, Option<u32>) {
        (self.object_index, self.offer.map(|(option, _)| option))
    }
}

impl Planner<'_> {
    /// Whether the plan may still activate `source`.
    fn open(&self, source: &Source<'_>) -> bool {
        if (self.shuns)(source) {
            return false;
        }
        match source.converts {
            None => !self.used[source.object_index],
            Some(left) => {
                !self.departed.contains(&source.object_index)
                    && (self.converted.get(&source.conversion())).is_none_or(|used| *used < left)
            }
        }
    }

    fn can_use(&self, source: &Source<'_>) -> bool {
        (self.departed.is_empty() || source.stable_after_departure)
            && (!self.counters_removed || source.stable_after_counters)
    }

    fn tap_helper(&self, source: &Source<'_>) -> Option<usize> {
        let cost = source.tap_other.as_ref()?;
        self.view
            .objects
            .iter()
            .enumerate()
            .filter(|(index, object)| {
                (*index != source.object_index || !source.taps && !cost.excludes_source())
                    && !self.used[*index]
                    && !self.tapped[*index]
                    && !object.tapped
                    && controlled_permanent(self.view, object)
                    && self.exclude != Some(&object.handle)
                    && !self.reserved.contains(&&object.handle)
                    && cost.filters().any(|filter| {
                        let object = query::in_view(self.view, object);
                        query::matches_battlefield_pred(&object, self.view.viewer, filter).is_yes()
                    })
            })
            // The helper may be summoning sick. Prefer one that cannot pay a tap
            // symbol, then one without a mana source in this payment plan.
            .min_by_key(|(index, object)| {
                (
                    available_tap(object),
                    self.sources.iter().any(|s| s.object_index == *index),
                    *index,
                )
            })
            .map(|(index, _)| index)
    }

    fn amount(&self, source: &Source<'_>, color: Option<Color>) -> Quantity {
        if matches!(source.makes, Makes::Devotion) {
            return color.map_or_else(Quantity::zero, |color| {
                devotion_of(
                    self.view
                        .objects
                        .iter()
                        .enumerate()
                        .filter_map(|(index, object)| {
                            (!self.departed.contains(&index)).then_some(object)
                        }),
                    self.view.viewer,
                    &[color],
                )
            });
        }
        let Makes::Counted { count, .. } = &source.makes else {
            return source.amount.clone();
        };
        repeated_amount(
            count,
            self.view.objects.get(source.object_index),
            |zone, filter| {
                self.view
                    .objects
                    .iter()
                    .enumerate()
                    .filter(|(index, object)| {
                        if self.departed.contains(index) {
                            return false;
                        }
                        let mut facts = query::in_view(self.view, object);
                        if *index == source.object_index || self.tapped[*index] {
                            facts = facts.after_tap();
                        }
                        // Reserved convokers and improvisers are still untapped during
                        // mana production (CR 601.2g–h). Require a match in both states
                        // so a reserved tap can never improve the counted mana quote.
                        query::matches_zone_pred(&facts, self.view.viewer, zone, filter).is_yes()
                            && (!self.reserved.contains(&&object.handle)
                                || query::matches_zone_pred(
                                    &facts.after_tap(),
                                    self.view.viewer,
                                    zone,
                                    filter,
                                )
                                .is_yes())
                    })
                    .count()
            },
        )
    }

    fn choose_color(
        &self,
        source: &Source<'_>,
        colors: &[Color],
        preferred: Option<Color>,
    ) -> Option<Color> {
        let available = |color| {
            self.departed.is_empty()
                || !matches!(source.makes, Makes::Devotion)
                || self.amount(source, Some(color)) > Quantity::zero()
        };
        preferred
            .filter(|color| colors.contains(color) && available(*color))
            .or_else(|| colors.iter().copied().find(|&color| available(color)))
    }

    fn has_output(&self, source: &Source<'_>, deficit: Option<Color>) -> bool {
        match source.makes {
            Makes::Counted { .. } => self.amount(source, None) > Quantity::zero(),
            Makes::Devotion if !self.departed.is_empty() => self
                .choose_color(source, &source.colors, deficit)
                .is_some_and(|color| deficit.is_none_or(|needed| color == needed)),
            _ => true,
        }
    }

    fn balance(&self, color: &Color, nested: bool) -> Quantity {
        let mut amount = self.pool.get(color).cloned().unwrap_or_default();
        if let Some(held) = self.held.get(color) {
            amount.subtract(held);
        }
        if !nested && let Some(spell) = self.scoped_mana.get(color) {
            amount.add(spell);
        }
        amount
    }

    /// The unrestricted pool without the mana set aside.
    fn free_mana(&self) -> BTreeMap<Color, Quantity> {
        let mut pool = self.pool.clone();
        for (color, held) in &self.held {
            if let Some(amount) = pool.get_mut(color) {
                amount.subtract(held);
            }
        }
        pool
    }

    /// The mana that can pay a cost now.
    fn open_mana(&self, nested: bool) -> BTreeMap<Color, Quantity> {
        let mut pool = self.free_mana();
        if !nested {
            add_mana(&mut pool, &self.scoped_mana);
        }
        pool
    }

    fn can_fund(&self, cost: &ManaCost, nested: bool) -> bool {
        spend(cost, &self.open_mana(nested)).is_some()
    }

    /// How much more mana `cost` needs, whatever its colors.
    fn short_of(&self, cost: &ManaCost, nested: bool) -> Quantity {
        let mut short = cost.total();
        for amount in self.open_mana(nested).values() {
            short.subtract(amount);
        }
        short.max(1.into())
    }

    /// Plans the whole of `cost`. A first try sets coloured mana aside
    /// while it pays for sources; when that finds no plan the seat's
    /// automatic payments can follow, a second try sets nothing aside.
    fn plan_cost(&mut self, cost: &ManaCost, work: &mut Work) -> Option<bool> {
        work.charge(self.used.len() + self.tapped.len())?;
        let start = self.save();
        self.holds = true;
        let funded = self.fund(cost, false, work)?;
        if !self.held_back || funded && self.settle_order(&start.pool, cost, work)? {
            return Some(funded);
        }
        self.restore(start);
        self.holds = false;
        self.fund(cost, false, work)
    }

    fn save(&self) -> Saved {
        Saved {
            energy: self.energy.clone(),
            used: self.used.clone(),
            converted: self.converted.clone(),
            tapped: self.tapped.clone(),
            departed: self.departed.clone(),
            counters_removed: self.counters_removed,
            pool: self.pool.clone(),
            scoped_mana: self.scoped_mana.clone(),
            held: self.held.clone(),
            held_back: self.held_back,
            plan: self.plan.len(),
            taps: self.taps.len(),
            chosen: self.chosen.len(),
        }
    }

    fn restore(&mut self, saved: Saved) {
        self.energy = saved.energy;
        self.used = saved.used;
        self.converted = saved.converted;
        self.tapped = saved.tapped;
        self.departed = saved.departed;
        self.counters_removed = saved.counters_removed;
        self.pool = saved.pool;
        self.scoped_mana = saved.scoped_mana;
        self.held = saved.held;
        self.held_back = saved.held_back;
        self.plan.truncate(saved.plan);
        self.flows.truncate(saved.plan);
        self.taps.truncate(saved.taps);
        self.chosen.truncate(saved.chosen);
    }

    /// CR 605.3a: whoever follows a plan pays each source from all the mana
    /// then floating, by the fixed rule of [`spend`] or, with `keeps`, by that
    /// of [`spend_keeping`]. Where that spends mana set aside, it has to be
    /// made later. Orders the plan that way; false when no order tried still
    /// pays `cost`.
    fn settle_order(
        &mut self,
        start: &BTreeMap<Color, Quantity>,
        cost: &ManaCost,
        work: &mut Work,
    ) -> Option<bool> {
        let count = self.flows.len();
        work.charge(count)?;
        if self.follows((0..count).collect(), start, cost, work)? {
            return Some(true);
        }
        if !self.flows.iter().all(|flow| flow.movable) {
            return Some(false);
        }
        work.charge(count * count)?;
        // Each paid source comes as early as it can: after just the free
        // sources whose mana was planned for it.
        let mut order = Vec::with_capacity(count);
        let mut pool = start.clone();
        for (index, flow) in self.flows.iter().enumerate() {
            let Some((_, planned)) = &flow.paid else {
                continue;
            };
            for (color, amount) in planned {
                for prior in (0..index).rev() {
                    if pool.get(color).is_some_and(|mana| mana >= amount) {
                        break;
                    }
                    let made = &self.flows[prior].made;
                    if made.contains_key(color) && !order.contains(&prior) {
                        add_mana(&mut pool, made);
                        order.push(prior);
                    }
                }
                if let Some(mana) = pool.get_mut(color) {
                    mana.subtract(amount);
                }
            }
            add_mana(&mut pool, &flow.made);
            order.push(index);
        }
        let rest: Vec<_> = (0..count).filter(|i| !order.contains(i)).collect();
        order.extend(rest);
        work.charge(count)?;
        self.follows(order, start, cost, work)
    }

    /// CR 605.3b, 608.2h: a count is read as its mana ability resolves, so
    /// each source that counts a departing object moves ahead of every other
    /// sacrifice. False when no order tried still pays `cost`.
    fn count_before_departures(
        &mut self,
        start: &BTreeMap<Color, Quantity>,
        cost: &ManaCost,
        work: &mut Work,
    ) -> Option<bool> {
        work.charge(self.flows.len())?;
        let counts = |flow: &Flow| flow.counts_departing;
        let Some(last) = self.flows.iter().rposition(counts) else {
            return Some(true);
        };
        let early = &self.flows[..last];
        if !early.iter().any(|flow| flow.sacrifices) {
            return Some(true);
        }
        // Two that both count and depart would each shrink the other's count.
        if (self.flows.iter())
            .filter(|flow| flow.sacrifices && counts(flow))
            .count()
            > 1
        {
            return Some(false);
        }
        let mut order: Vec<_> = (0..self.flows.len()).collect();
        order[..=last].sort_by_key(|&index| {
            let flow = &self.flows[index];
            (flow.sacrifices, !counts(flow))
        });
        work.charge(order.len())?;
        self.follows(order, start, cost, work)
    }

    /// Whether activating the plan in `order` pays every source's cost and
    /// then `cost`; if so, the plan takes that order.
    fn follows(
        &mut self,
        order: Vec<usize>,
        start: &BTreeMap<Color, Quantity>,
        cost: &ManaCost,
        work: &mut Work,
    ) -> Option<bool> {
        let kept = if self.keeps {
            work.charge(order.len())?;
            let steps = order.iter().map(|&index| {
                let flow = &self.flows[index];
                (flow.paid.as_ref().map(|(cost, _)| cost), &flow.made)
            });
            kept_for(steps, cost, [&self.scoped_mana])
        } else {
            vec![Kept::default(); order.len()]
        };
        let mut pool = start.clone();
        for (&index, kept) in order.iter().zip(&kept) {
            let flow = &self.flows[index];
            if let Some((cost, _)) = &flow.paid {
                let Some(spent) = spend_keeping(cost, &pool, kept) else {
                    return Some(false);
                };
                for (color, amount) in &spent {
                    if let Some(mana) = pool.get_mut(color) {
                        mana.subtract(amount);
                    }
                }
            }
            add_mana(&mut pool, &flow.made);
        }
        add_mana(&mut pool, &self.scoped_mana);
        if spend(cost, &pool).is_none() {
            return Some(false);
        }
        self.plan = order
            .iter()
            .map(|&index| self.plan[index].clone())
            .collect();
        Some(true)
    }

    fn fund(&mut self, cost: &ManaCost, nested: bool, work: &mut Work) -> Option<bool> {
        work.charge(1 + cost.colored.len())?;
        let mut required = BTreeMap::<Color, Quantity>::new();
        for c in &cost.colored {
            required.entry(*c).or_default().add(&1.into());
        }
        // A source whose own cost cannot be funded (one filter-land
        // announcement) is skipped, and its object stays free for another
        // announcement of the same ability (CR 107.4e, 605.3a). Every
        // iteration that continues skips a candidate, uses its object, or
        // switches picks, which leaves less missing or a color to do so for.
        let mut skipped = vec![false; self.sources.len()];
        let picks = self.chosen.len();
        let converted = self.converted.values().sum::<u32>();
        let colored = u32::try_from(cost.colored.len()).ok()?;
        let mut reopened = None;
        loop {
            let before = work.remaining;
            work.charge(1 + cost.colored.len())?;
            if self.can_fund(cost, nested) {
                return Some(true);
            }
            let missing = |spent: &BTreeMap<Color, Quantity>| {
                (required.iter())
                    .filter_map(|(&color, amount)| {
                        let mut available = self.balance(&color, nested);
                        if let Some(spent) = spent.get(&color) {
                            available.subtract(spent);
                        }
                        (available < *amount).then(|| {
                            let mut missing = amount.clone();
                            missing.subtract(&available);
                            (color, missing)
                        })
                    })
                    .collect::<BTreeMap<_, _>>()
            };
            let needed = missing(&BTreeMap::new());
            let switched = (reopened.take()).filter(|color| needed.contains_key(color));
            let deficit = switched.or_else(|| needed.keys().next().copied());
            work.charge(self.sources.len())?;
            if work.remaining.is_some() {
                // Account for each surviving source's output probes here.
                for (index, source) in self.sources.iter().enumerate() {
                    if self.open(source) && !skipped[index] {
                        work.charge(source.colors.len())?;
                        if let Makes::Fixed { symbols } = &source.makes {
                            work.charge(symbols.len())?;
                        }
                    }
                }
            }
            // Objects that can make a needed colour and keep their counters.
            let mut spared = BTreeSet::new();
            if self.sources.iter().any(|source| source.removes_counters) {
                work.charge(self.sources.len())?;
                spared.extend(
                    (self.sources.iter())
                        .filter(|s| !s.removes_counters)
                        .filter(|s| s.colors.iter().any(|color| needed.contains_key(color)))
                        .map(|s| s.object_index),
                );
            }
            let free = self.free_mana();
            // CR 605.3a: by source, what is missing once the free mana has
            // paid that source's own cost.
            let mut after_cost = BTreeMap::new();
            for (index, source) in self.sources.iter().enumerate() {
                if let Some(cost) = &source.cost
                    && self.open(source)
                {
                    work.charge(1 + required.len())?;
                    if let Some(spent) = spend(cost, &free) {
                        after_cost.insert(index, missing(&spent));
                    }
                }
            }
            let ready = |index: &usize, source: &Source<'_>| {
                source.cost.is_none() || after_cost.contains_key(index)
            };
            // A source's cost gains nothing from sources that each need one
            // more source paid first.
            if nested
                && !(self.sources.iter().enumerate())
                    .any(|(i, s)| self.open(s) && !s.scoped && s.converts.is_none() && ready(&i, s))
            {
                return Some(false);
            }
            // CR 605.3a: mana is converted at most once for each symbol, and
            // never to pay for another source.
            let converts = !nested
                && deficit.is_some()
                && self.converted.values().sum::<u32>() < converted + colored;
            let usable = |index: usize, source: &Source<'_>, deficit: Option<Color>| {
                self.open(source)
                    && (source.converts.is_none() || converts)
                    && !skipped[index]
                    && (!nested || !source.scoped)
                    // CR 702.51a: a coloured tap pays only an outstanding
                    // symbol of its colour. Generic is a separate offer.
                    && (source.payer.is_none()
                        || source.colors[0] == Color::C
                        || deficit == Some(source.colors[0]))
                    && source.energy <= self.energy
                    && self.can_use(source)
                    && (source.tap_other.is_none() || self.tap_helper(source).is_some())
                    && deficit.is_none_or(|color| source.colors.contains(&color))
                    && self.has_output(source, deficit)
            };
            let short = self.short_of(cost, nested);
            // How far the open sources of a color that others ask for fall
            // short of it.
            let mut asked = BTreeMap::new();
            for (color, need) in &self.later {
                work.charge(self.sources.len())?;
                let able: BTreeSet<_> = (self.sources.iter())
                    .filter(|source| self.open(source) && source.colors.contains(color))
                    .map(|source| source.object_index)
                    .collect();
                asked.insert(*color, *need as i64 - able.len() as i64);
            }
            let sources = || self.sources.iter().enumerate();
            let chosen = sources()
                .filter(|(index, source)| usable(*index, source, deficit))
                .min_by_key(|(index, source)| {
                    let mut needed = after_cost.get(index).unwrap_or(&needed).clone();
                    let mut useful = Quantity::zero();
                    let color = deficit.or_else(|| self.choose_color(source, &source.colors, None));
                    let symbols = output_symbols(source, &color);
                    let output = self.amount(source, color);
                    // What it pays of the whole cost, beside its own. The
                    // simulator's policies don't look at it.
                    let mut pays = Quantity::zero();
                    let mut wasted = Quantity::zero();
                    if self.careful || self.keeps {
                        let mut net = output.clone();
                        net.multiply(&Quantity::from(symbols.len() as i64));
                        if let Some(own) = &source.cost {
                            net.subtract(&own.total());
                        }
                        if self.careful {
                            pays = net.clone().min(short.clone());
                        }
                        net.subtract(&short);
                        wasted = net.max(Quantity::zero());
                    }
                    let pays = std::cmp::Reverse(pays);
                    for symbol in symbols {
                        if let Some(missing) = needed.get_mut(symbol) {
                            let amount = missing.clone().min(output.clone());
                            missing.subtract(&amount);
                            useful.add(&amount);
                        }
                    }
                    (
                        source.removes_counters,
                        source.removes_counters && spared.contains(&source.object_index),
                        source.sacrifices,
                        (self.careful && source.harm, source.payer.is_some()),
                        (
                            source.converts.is_some(),
                            source.steps,
                            source.cost.is_some() != (self.feeds && !nested),
                        ),
                        !ready(index, source),
                        (
                            source.harm,
                            self.targets.contains(&source.object_index),
                            source.last,
                            (source.creature.filter(|_| self.by_class))
                                .map(|creature| creature == CreaturePayer::Other),
                        ),
                        (
                            wasted,
                            std::cmp::Reverse(useful),
                            deficit.is_none().then(|| pays.clone()),
                        ),
                        source.tap_other.is_some(),
                        // A creature is worth more than a land's color.
                        (
                            !(self.colorless_first
                                && deficit.is_none()
                                && source.creature.is_none()
                                && source.colors == [Color::C]),
                            (source.colors.iter())
                                .filter_map(|color| asked.get(color))
                                .max(),
                            source.flex,
                        ),
                        (source.land != self.careful, pays),
                        *index,
                    )
                })
                .map(|(index, _)| index);
            if let Some(missing) = deficit
                && switched.is_none()
                && self.chosen.len() > picks
                && chosen.is_none_or(|index| self.sources[index].costly())
            {
                let end = |color| {
                    let left = self.balance(&color, nested);
                    if (required.get(&color)).is_none_or(|amount| left > *amount) {
                        return Some(false);
                    }
                    let others = sources().filter(|(i, s)| usable(*i, s, Some(color)));
                    // Paying for a source can take mana that the plan needs.
                    let costly = others.map(|(_, s)| s.costly() || s.cost.is_some()).min()?;
                    (chosen.is_none() || !costly).then_some(costly)
                };
                // The plan keeps its steps: it may already pay without a switch.
                if let Some((found, color)) = self.recolor(missing, picks, end, Work { ..*work }) {
                    self.switch(&found, color);
                    work.remaining = before;
                    reopened = Some(color);
                    continue;
                }
            }
            let Some(i) = chosen else { return Some(false) };
            work.charge(self.used.len() + self.tapped.len() + self.departed.len())?;
            let saved = self.save();
            // CR 118.3, 605.3a. Reserve before recursively paying for this source.
            self.energy.subtract(&self.sources[i].energy);
            if self.sources[i].converts.is_some() {
                *(self.converted.entry(self.sources[i].conversion())).or_default() += 1;
            } else {
                self.used[self.sources[i].object_index] = true;
            }
            let paid = self.fund_source_cost(i, &required, deficit, nested, work)?;
            let source = &self.sources[i];
            let tap_other = self.tap_helper(source);
            if paid.is_none()
                || !self.can_use(source)
                || (self.departed != saved.departed
                    && (!self.has_output(source, deficit)
                        || (source.tap_other.is_some() && tap_other.is_none())))
            {
                self.restore(saved);
                skipped[i] = true;
                continue;
            }
            // CR 601.2h, 602.2b, 605.3b: pay the source's departure before credit.
            if source.sacrifices {
                self.departed.insert(source.object_index);
            }
            self.counters_removed |= source.removes_counters;
            let colors = if let Makes::Lands { production } = &source.makes
                && (source.taps
                    || !self.departed.is_empty()
                    || self.tapped.iter().any(|tapped| *tapped))
            {
                let mut view = self.view.clone();
                for (index, object) in view.objects.iter_mut().enumerate() {
                    object.tapped |=
                        self.tapped[index] || (index == source.object_index && source.taps);
                    object.phased_out |= self.departed.contains(&index);
                }
                let source = &view.objects[source.object_index];
                view_made(self.catalog, &view, view.viewer, source, production, None).colors()
            } else {
                source.colors.clone()
            };
            let color = match source.makes {
                Makes::Fixed { .. } | Makes::Counted { .. } => None,
                _ => self.choose_color(source, &colors, deficit),
            };
            let symbols = output_symbols(source, &color);
            let amount = self.amount(source, color);
            work.charge(symbols.len())?;
            self.tapped[source.object_index] |= source.taps;
            if let Some(helper) = tap_other {
                self.tapped[helper] = true;
                self.used[helper] = true;
            }
            let mut made = BTreeMap::<Color, Quantity>::new();
            for &c in symbols {
                made.entry(c).or_default().add(&amount);
            }
            let pool = if source.scoped {
                &mut self.scoped_mana
            } else {
                &mut self.pool
            };
            add_mana(pool, &made);
            self.chosen.push(i);
            if let Some(tap) = &source.payer {
                self.taps.push(*tap);
                continue;
            }
            self.flows.push(Flow {
                paid: source.cost.clone().zip(paid),
                made: if source.scoped { BTreeMap::new() } else { made },
                colors,
                movable: matches!(source.makes, Makes::Fixed { .. })
                    && !source.sacrifices
                    && !source.removes_counters
                    && tap_other.is_none(),
                sacrifices: source.sacrifices,
                counts_departing: source.counts_departing,
            });
            self.plan.push(PlannedMana {
                source: source.handle.clone(),
                ability: source.ability.clone(),
                offer: source.offer,
                tap_other: tap_other.map(|index| self.view.objects[index].handle.clone()),
                color,
                bundle: source.choose_bundle.then(|| symbols.to_vec()),
                hybrid: source.hybrid.clone(),
            });
        }
    }

    /// Switches among the picks since `picks` that make the `missing` color, an
    /// augmenting path of a matching, and the color where it ends. `end`: is
    /// one mana less of a color costly (the last resort), `None` if impossible.
    fn recolor(
        &self,
        missing: Color,
        picks: usize,
        end: impl Fn(Color) -> Option<bool>,
        mut work: Work,
    ) -> Option<(Switches, Color)> {
        work.charge(self.chosen.len() - picks)?;
        // CR 605.3a: a source's own cost was paid from what came before it,
        // so only the picks after the last such source can change.
        let free: BTreeMap<_, _> = (self.chosen.iter().enumerate().skip(picks).rev())
            .filter(|&(_, &index)| self.sources[index].payer.is_none())
            .zip(self.flows.iter().enumerate().rev())
            .take_while(|(_, (_, flow))| flow.paid.is_none())
            .filter(|&((_, &index), _)| self.sources[index].switchable())
            .map(|((at, &index), (row, _))| (self.sources[index].object_index, (at, row)))
            .collect();
        let (mut found, mut last_resort) = (Switches::new(), None);
        let mut open = VecDeque::from([missing]);
        while let Some(to) = open.pop_front() {
            work.charge(self.sources.len())?;
            for (index, source) in self.sources.iter().enumerate() {
                let Some(&at) = free.get(&source.object_index) else {
                    continue;
                };
                let (picked, flow) = (self.chosen[at.0], &self.flows[at.1]);
                let old = &self.sources[picked];
                // What lands could produce is read as a source is picked.
                let read = matches!(source.makes, Makes::Lands { .. });
                let colors = if read { &flow.colors } else { &source.colors };
                let from = match &old.makes {
                    Makes::Fixed { symbols } => symbols[0],
                    _ => self.plan[at.1].color?,
                };
                if from == missing
                    || found.contains_key(&from)
                    || !colors.contains(&to)
                    || !source.switchable()
                    || (old.taps, old.sacrifices, old.harm, old.scoped)
                        != (source.taps, source.sacrifices, source.harm, source.scoped)
                    || !(picked == index || !read && self.can_use(source))
                {
                    continue;
                }
                found.insert(from, (at, index, to));
                open.push_back(from);
                work.charge(self.sources.len())?;
                match end(from) {
                    Some(false) => return Some((found, from)),
                    Some(true) => last_resort = last_resort.or(Some(from)),
                    None => {}
                }
            }
        }
        last_resort.map(|color| (found, color))
    }

    /// Makes the switches in `found` that lead from `color` to the first.
    fn switch(&mut self, found: &Switches, mut color: Color) {
        while let Some(&((chosen, row), index, to)) = found.get(&color) {
            let source = &self.sources[index];
            let fixed = matches!(source.makes, Makes::Fixed { .. });
            let (flow, row) = (&mut self.flows[row], &mut self.plan[row]);
            // CR 106.6: a step's own mana keeps to its pool.
            let pool = if source.scoped {
                &mut self.scoped_mana
            } else {
                flow.made = BTreeMap::from([(to, 1.into())]);
                &mut self.pool
            };
            flow.movable = fixed && !source.sacrifices;
            flow.counts_departing = source.counts_departing;
            row.ability.clone_from(&source.ability);
            row.offer = source.offer;
            row.color = (!fixed).then_some(to);
            row.bundle = source.choose_bundle.then(|| vec![to]);
            self.chosen[chosen] = index;
            pool.entry(color).or_default().subtract(&1.into());
            pool.entry(to).or_default().add(&1.into());
            color = to;
        }
    }

    /// Pays the mana cost of source `index`, itself wanted for a cost with
    /// `required` coloured symbols, `deficit` the first one short. The mana
    /// planned for it, or `None` inside when nothing pays it.
    fn fund_source_cost(
        &mut self,
        index: usize,
        required: &BTreeMap<Color, Quantity>,
        deficit: Option<Color>,
        nested: bool,
        work: &mut Work,
    ) -> Option<Option<BTreeMap<Color, Quantity>>> {
        work.charge(1)?;
        let Some(cost) = self.sources[index].cost.clone() else {
            return Some(Some(BTreeMap::new()));
        };
        if self.holds {
            work.charge(required.len() + self.used.len() + self.tapped.len())?;
            let saved = self.save();
            if self.hold(index, required, deficit, nested) {
                let paid = self.pay_nested(&cost, &Kept::default(), work)?;
                if paid.is_some() {
                    self.held = saved.held;
                    self.held_back = true;
                    return Some(paid);
                }
                self.restore(saved);
            }
        }
        self.pay_nested(&cost, &Kept::default(), work)
    }

    /// Sets aside the free mana that `required` still needs once source
    /// `index` has made its own. False when that is none.
    fn hold(
        &mut self,
        index: usize,
        required: &BTreeMap<Color, Quantity>,
        deficit: Option<Color>,
        nested: bool,
    ) -> bool {
        let source = &self.sources[index];
        let color = deficit.or_else(|| self.choose_color(source, &source.colors, None));
        let output = self.amount(source, color);
        let mut keep = required.clone();
        for symbol in output_symbols(source, &color) {
            if let Some(amount) = keep.get_mut(symbol) {
                amount.subtract(&output);
            }
        }
        let free = self.free_mana();
        let mut any = false;
        for (color, mut amount) in keep {
            if !nested && let Some(scoped) = self.scoped_mana.get(&color) {
                amount.subtract(scoped);
            }
            let amount = amount.min(free.get(&color).cloned().unwrap_or_default());
            if amount > Quantity::zero() {
                self.held.entry(color).or_default().add(&amount);
                any = true;
            }
        }
        any
    }

    /// Pays a source's own `cost`, with the mana in `kept` last.
    fn pay_nested(
        &mut self,
        cost: &ManaCost,
        kept: &Kept,
        work: &mut Work,
    ) -> Option<Option<BTreeMap<Color, Quantity>>> {
        if spend(cost, &self.free_mana()).is_none() && !self.fund(cost, true, work)? {
            return Some(None);
        }
        let Some(allocation) = spend_keeping(cost, &self.free_mana(), kept) else {
            return Some(None);
        };
        for (color, quantity) in &allocation {
            let Some(bucket) = self.pool.get_mut(color) else {
                return Some(None);
            };
            bucket.subtract(quantity);
        }
        Some(Some(allocation))
    }
}

/// CR 601.2g-h, 605.3a: the mana to keep while each step's own cost is paid,
/// worked out from the end. `steps` are activations in order, each with that
/// cost and what it makes; `cost` is paid last, by the `scoped` mana too.
fn kept_for<'c>(
    steps: impl DoubleEndedIterator<Item = (Option<&'c ManaCost>, &'c BTreeMap<Color, Quantity>)>,
    cost: &ManaCost,
    scoped: impl IntoIterator<Item = &'c BTreeMap<Color, Quantity>>,
) -> Vec<Kept> {
    let make = |later: &mut Kept, made: &BTreeMap<Color, Quantity>| {
        (made.iter()).for_each(|(color, amount)| later.make(*color, amount));
    };
    let mut later = Kept::default();
    later.owe(cost);
    (scoped.into_iter()).for_each(|made| make(&mut later, made));
    let mut kept: Vec<_> = (steps.rev())
        .map(|(own, made)| {
            make(&mut later, made);
            let kept = later.clone();
            own.into_iter().for_each(|own| later.owe(own));
            kept
        })
        .collect();
    kept.reverse();
    kept
}

fn controlled_permanent(view: &PermittedView, object: &VisibleObject) -> bool {
    object.zone == Zone::Battlefield && !object.phased_out && object.controller == view.viewer
}

pub fn available_tap(object: &VisibleObject) -> bool {
    !object.tapped
        && (!object
            .characteristics
            .as_ref()
            .is_some_and(|c| c.has_type(CardKind::Creature))
            || object.attack_ready
            || object.has_keyword_ability(mtg_contracts::KeywordAbility::Haste))
}

fn usable_printed(ability: &ManaAbility, object: &VisibleObject, life: &Quantity) -> bool {
    ability.cost().terms.things().is_none_or(|cost| {
        cost.act == Act::Tap && cost.single()
    }) && ability.cost().terms.life().is_none_or(|n| *life >= n.least())
        && (!ability.taps_source() || available_tap(object))
        && ability
            .cost()
            .terms.removed_counters()
            .is_none_or(|(kind, n)| n.fixed().is_some() && object.can_remove_counters(kind, n))
        && !(ability.limit.is_some() && object.mana_ability_used == Some(true))
        // A window isn't read here, and "only as an instant" needs priority.
        && ability.window.is_none()
        && ability.timing.is_none()
        && ability.cost().terms.iter().all(|term| match term {
            CostTerm::Tap
            | CostTerm::Counters { put: false, on: On::The(_), .. }
            | CostTerm::Things(_) => true,
            CostTerm::The { act, .. } => *act == Act::Sacrifice,
            CostTerm::Player { kind, .. } => {
                *kind == mtg_contracts::kir::PlayerCounterKind::Energy
            }
            // Life paid without a tap could be paid again and again.
            CostTerm::Life(_) => ability.taps_source(),
            CostTerm::Counters { .. }
            | CostTerm::Loyalty { .. }
            | CostTerm::Top { .. }
            | CostTerm::RevealChoice { .. } => false,
        })
}

/// CR 602.5: whether an "Activate only if" condition provably holds in the
/// permitted view, read the way the rules core reads it. Each counted object
/// must be decided from public facts; an undecided object or an unaudited
/// condition leaves the source out, so a plan never names a source the
/// payment window may not offer.
fn condition_holds(
    view: &PermittedView,
    source: &VisibleObject,
    condition: Option<&mtg_contracts::kir::Cond>,
) -> bool {
    let Some(condition) = condition else {
        return true;
    };
    mtg_contracts::kir::Asker::PERMANENT
        .check(condition)
        .is_ok()
        && view_condition(view, view.viewer, Some(source), condition, true) == Some(true)
}

/// A condition read from the permitted view: battlefield counts, the
/// viewer's graveyard and hand size, and the source's own facts. `None`
/// when any read is undecided or is not planned from the view (turn
/// history, opponents' boards, names, life). With `taps`, a read of tapped
/// status is undecided: the plan's own taps would change it.
fn view_condition(
    view: &PermittedView,
    you: PlayerId,
    source: Option<&VisibleObject>,
    condition: &mtg_contracts::kir::Cond,
    taps: bool,
) -> Option<bool> {
    use mtg_contracts::kir::{Amount, Atom, Cmp, Cond, Pred, Ref, SetExpr, ZoneExpr};
    use query::{Tri, in_view, matches_battlefield_pred, matches_pred};
    fn reads_tapped(atoms: &[Atom]) -> bool {
        atoms.iter().any(|a| match a {
            Atom::Tapped | Atom::Untapped => true,
            Atom::AnyOf { alternatives } => alternatives.iter().any(|p| reads_tapped(&p.0)),
            _ => false,
        })
    }
    let usable = |filter: &Pred| !(taps && reads_tapped(&filter.0));
    let decided = |answers: &mut dyn Iterator<Item = Tri>| -> Option<i64> {
        let mut count = 0i64;
        for answer in answers {
            match answer {
                Tri::Yes => count += 1,
                Tri::No => {}
                Tri::Unknown => return None,
            }
        }
        Some(count)
    };
    let count = |set: &SetExpr| -> Option<i64> {
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } if usable(filter) => decided(
                &mut view
                    .objects
                    .iter()
                    .filter(|o| o.zone == Zone::Battlefield)
                    .map(|o| matches_battlefield_pred(&in_view(view, o), you, filter)),
            ),
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } if of.is_you() => decided(
                &mut view
                    .objects
                    .iter()
                    .filter(|o| o.zone == (Zone::Graveyard { owner: you }) && o.token.is_none())
                    .map(|o| matches_pred(&in_view(view, o), you, filter)),
            ),
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of },
                filter,
            } if of.is_you() && filter.0.is_empty() => view
                .players
                .iter()
                .find(|p| p.player == you)
                .map(|p| i64::from(p.hand_count)),
            // CR 607.2a: the face-up exiled rows the view links to the source,
            // without those only exiled until it leaves (CR 610.3).
            SetExpr::Past {
                of: Past::Linked { .. },
                ..
            } => {
                let source = &source?.handle;
                i64::try_from(
                    view.objects
                        .iter()
                        .filter(|o| {
                            o.zone == Zone::Exile
                                && !o.face_down
                                && !o.exiled_until_it_leaves
                                && o.exiled_by.as_ref() == Some(source)
                        })
                        .count(),
                )
                .ok()
            }
            _ => None,
        }
    };
    match condition {
        Cond::Not { condition } => {
            view_condition(view, you, source, condition, taps).map(|held| !held)
        }
        Cond::All { conditions } => conditions
            .iter()
            .map(|c| view_condition(view, you, source, c, taps))
            .collect::<Option<Vec<_>>>()
            .map(|held| held.into_iter().all(|h| h)),
        Cond::Exists { set } => count(set).map(|n| n > 0),
        Cond::Compare {
            left,
            cmp,
            right: Amount::Fixed { value },
        } if *condition != Cond::lands_played() => {
            let actual = match left {
                Amount::Count { set } => Quantity::from(count(set)?),
                Amount::CountersOn {
                    object: Ref::Source,
                    counter: Some(counter),
                } => source?.counter_count(counter),
                _ => return None,
            };
            Some(match cmp {
                Cmp::AtLeast => actual >= *value,
                Cmp::AtMost => actual <= *value,
                Cmp::Exactly => actual == *value,
            })
        }
        Cond::Satisfies {
            object: Ref::Source,
            filter,
        } if usable(filter) => match matches_pred(&in_view(view, source?), you, filter) {
            Tri::Yes => Some(true),
            Tri::No => Some(false),
            Tri::Unknown => None,
        },
        // CR 305.3: only the active player can have played one.
        condition if *condition == Cond::lands_played() => {
            Some(view.active == Some(you) && view.turn.lands_played > 0)
        }
        _ => None,
    }
}

fn devotion_of<'a>(
    objects: impl Iterator<Item = &'a VisibleObject>,
    player: PlayerId,
    colors: &[Color],
) -> Quantity {
    let symbols: usize = objects
        .filter(|object| {
            object.zone == Zone::Battlefield && !object.phased_out && object.controller == player
        })
        .filter_map(|object| object.characteristics.as_ref())
        .map(|c| c.devotion_symbols(colors))
        .sum();
    Quantity::from(i64::try_from(symbols).expect("bounded visible devotion"))
}

/// The colors and amounts of `production` as `controller`'s `source` would add
/// them now, read from the public board. An ability's costs don't matter, and
/// what the view doesn't tell adds nothing. `table`: what lands are known to
/// produce, read when absent.
fn view_made(
    catalog: &Catalog,
    view: &PermittedView,
    controller: PlayerId,
    source: &VisibleObject,
    production: &ManaProduction,
    table: Option<&LandTypes>,
) -> ManaMade {
    let production = active_production(view, controller, Some(source), production)
        .bind_color(|link| chosen_color(source, link));
    let members = |zone: &ZoneExpr, filter: &Pred| {
        (view.objects.iter().enumerate())
            .filter(|(_, object)| {
                let facts = query::in_view(view, object);
                query::matches_zone_pred(&facts, controller, zone, filter).is_yes()
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>()
    };
    let colors = |colors: &ManaColors| -> Result<Vec<Color>, std::convert::Infallible> {
        let types: BTreeSet<Color> = match colors {
            ManaColors::Listed { colors } => return Ok(colors.clone()),
            ManaColors::Commander {} => {
                let commanders = view.commanders.iter().map(|c| &c.history);
                query::commander_colors(commanders, controller).unwrap_or_default()
            }
            ManaColors::CouldProduce {
                lands: SetExpr::Matching { zone, filter },
                colors_only,
            } => {
                let read;
                let table = match table {
                    Some(table) => table,
                    None => {
                        read = could_produce_table(catalog, view);
                        &read
                    }
                };
                (members(zone, filter).iter())
                    .filter_map(|index| table.get(index))
                    .flatten()
                    .copied()
                    .filter(|color| !(*colors_only && *color == Color::C))
                    .collect()
            }
            ManaColors::Among {
                set: SetExpr::Matching { zone, filter },
            } => (members(zone, filter).iter())
                .filter_map(|index| view.objects[*index].characteristics.as_ref())
                .flat_map(|read| read.colors.iter().copied())
                .filter(|color| *color != Color::C)
                .collect(),
            _ => BTreeSet::new(),
        };
        Ok(types.into_iter().collect())
    };
    let amount = |amount: &Amount| {
        Ok(match amount {
            Amount::Devotion { colors, .. } => devotion_of(view.objects.iter(), controller, colors),
            // CR 106.7: what its cost removes is at least one.
            Amount::Var { .. } => 1.into(),
            amount => repeated_amount(amount, Some(source), |zone, filter| {
                members(zone, filter).len()
            }),
        })
    };
    ManaMade::read(&production, colors, amount).unwrap_or_else(|never| match never {})
}

/// The most mana the viewer's `source` could add: a count is as large as
/// the board.
pub fn most_made(
    view: &PermittedView,
    source: &VisibleObject,
    production: &ManaProduction,
) -> Quantity {
    let production = active_production(view, source.controller, Some(source), production)
        .bind_color(|_| {
            Some(PickedValue::Colors {
                colors: vec![Color::C],
            })
        });
    let made = ManaMade::read::<std::convert::Infallible>(
        &production,
        |colors| {
            Ok(match colors {
                ManaColors::Listed { colors } => colors.clone(),
                _ => vec![Color::C],
            })
        },
        |amount| {
            Ok(match amount {
                Amount::Devotion { colors, .. } => {
                    devotion_of(view.objects.iter(), source.controller, colors)
                }
                amount => repeated_amount(amount, Some(source), |_, _| view.objects.len()),
            })
        },
    );
    made.unwrap_or_else(|never| match never {}).most()
}

/// One way to use an ability's production, as the planner counts it.
struct PlannedOutput {
    makes: Makes,
    amount: Quantity,
    colors: Vec<Color>,
    /// The seat is asked for the whole list.
    bundle: bool,
}

/// The ways to use `source`'s production; none when an amount that the
/// planner doesn't recount is read as the mana is added.
fn planned_outputs(
    catalog: &Catalog,
    view: &PermittedView,
    source: &VisibleObject,
    production: &ManaProduction,
) -> Vec<PlannedOutput> {
    let production = active_production(view, source.controller, Some(source), production)
        .bind_color(|link| chosen_color(source, link));
    let made = || view_made(catalog, view, view.viewer, source, &production, None);
    let one = |makes, amount, colors: Vec<Color>| {
        let row = PlannedOutput {
            makes,
            amount,
            colors,
            bundle: false,
        };
        (!row.colors.is_empty())
            .then_some(row)
            .into_iter()
            .collect()
    };
    if by_devotion(&production) {
        return one(Makes::Devotion, 1.into(), made().colors());
    }
    if let [outputs] = production.options.as_slice()
        && let [output] = outputs.as_slice()
    {
        match (&output.colors, output.split, output.amount.as_fixed()) {
            (ManaColors::CouldProduce { .. }, ManaSplit::One, Some(amount)) => {
                let makes = Makes::Lands {
                    production: production.clone(),
                };
                return one(makes, amount.clone(), made().colors());
            }
            // A counted board may become productive as earlier sources tap.
            // The planner checks its live count before use.
            (ManaColors::Listed { colors }, ManaSplit::Each, None) => {
                let some = repeated_amount(&output.amount, Some(source), |_, _| 1);
                if some <= Quantity::zero() {
                    return vec![];
                }
                let makes = Makes::Counted {
                    symbols: colors.clone(),
                    count: output.amount.clone(),
                };
                return one(makes, 1.into(), colors.clone());
            }
            _ => {}
        }
    }
    if (production.options.iter().flatten()).any(|output| output.amount.as_fixed().is_none()) {
        return vec![];
    }
    let made = made();
    let list = |symbols: Vec<Color>, bundle| PlannedOutput {
        colors: symbols.clone(),
        makes: Makes::Fixed { symbols },
        amount: 1.into(),
        bundle,
    };
    match made.question() {
        Ok(ManaQuestion::Color { choices }) => {
            let mut rows: Vec<PlannedOutput> = vec![];
            for (color, amount) in choices {
                match rows.iter_mut().find(|row| row.amount == amount) {
                    Some(row) => row.colors.push(color),
                    None => rows.extend::<Vec<_>>(one(Makes::Color, amount, vec![color])),
                }
            }
            rows
        }
        Ok(question) => {
            let bundle = !matches!(question, ManaQuestion::Nothing { .. });
            (made.outputs(mtg_contracts::MAX_MANA_BUNDLES))
                .unwrap_or_default()
                .into_iter()
                .filter(|symbols| !symbols.is_empty())
                .map(|symbols| list(symbols, bundle))
                .collect()
        }
        Err(_) => vec![],
    }
}

/// Whether each option is one color, as many as the devotion to it.
fn by_devotion(production: &ManaProduction) -> bool {
    !production.options.is_empty()
        && production
            .options
            .iter()
            .all(|outputs| match outputs.as_slice() {
                [
                    ManaOutput {
                        colors: ManaColors::Listed { colors },
                        amount: Amount::Devotion { player, colors: to },
                        split: ManaSplit::Each,
                    },
                ] => player.is_you() && colors.len() == 1 && colors == to,
                _ => false,
            })
}

/// CR 614.15, 605.3b, 106.7: choose the branch from the controller's
/// public board or current land-play count. Admitted tests ignore taps.
fn active_production<'a>(
    view: &PermittedView,
    controller: PlayerId,
    source: Option<&VisibleObject>,
    mut production: &'a ManaProduction,
) -> &'a ManaProduction {
    while let Some(instead) = &production.instead
        && view_condition(view, controller, source, &instead.condition, false) == Some(true)
    {
        production = &instead.production;
    }
    production
}

/// CR 607.2d: the color `object` keeps as its last answer to `link`.
fn chosen_color(object: &VisibleObject, link: u32) -> Option<PickedValue> {
    let kept = object.choices.iter().rev().find(|row| row.link == link)?;
    match kept.value {
        VisibleAnswer::Color { color } => Some(PickedValue::Colors {
            colors: vec![color],
        }),
        _ => None,
    }
}

#[derive(Default)]
struct PossibleAbilityLoss<'a> {
    all: BTreeSet<&'a str>,
    printed: BTreeSet<&'a str>,
}

/// CR 111.3, 707.2, 709.4–5: interference scans need an upper bound
/// on printed text. A source needs a single proved set of mana abilities.
enum ObjectRows<'a> {
    Template(&'static PrintedAbilities),
    /// A token's text is one of these, its creator's recipes.
    Recipes(Vec<&'a PrintedAbilities>),
    Active(&'a Definition),
    /// Several texts, none of them proved to be the whole: both faces of a
    /// card, or each card of a merged permanent (CR 702.140e).
    Several(Vec<&'a Definition>),
}

struct AbilityRows<'a> {
    mana: &'a [ManaAbility],
    statics: &'a [mtg_contracts::StaticAbility],
    triggered: &'a [mtg_contracts::TriggeredAbility],
}

impl<'a> ObjectRows<'a> {
    fn possible(&self) -> impl Iterator<Item = AbilityRows<'a>> {
        let (recipes, texts) = match self {
            Self::Template(t) => (std::slice::from_ref(t), &[][..]),
            Self::Recipes(recipes) => (recipes.as_slice(), &[][..]),
            Self::Active(d) => (&[][..], std::slice::from_ref(d)),
            Self::Several(texts) => (&[][..], texts.as_slice()),
        };
        let recipes = recipes.iter().map(|t| AbilityRows {
            mana: &t.mana_abilities,
            statics: &t.static_abilities,
            triggered: &t.triggered,
        });
        recipes.chain(texts.iter().map(|d| AbilityRows {
            mana: &d.mana_abilities,
            statics: &d.static_abilities,
            triggered: &d.triggered,
        }))
    }

    fn active(&self) -> Option<&'a Definition> {
        match self {
            Self::Active(face) => Some(face),
            _ => None,
        }
    }

    fn mana(&self) -> Option<&'a [ManaAbility]> {
        match self {
            Self::Template(t) => Some(&t.mana_abilities),
            Self::Active(d) => Some(&d.mana_abilities),
            Self::Several(_) | Self::Recipes(_) => None,
        }
    }

    fn activated(&self) -> Option<&'a [ActivatedAbility]> {
        match self {
            Self::Template(t) => Some(&t.activated),
            Self::Active(d) => Some(&d.activated),
            Self::Several(_) | Self::Recipes(_) => None,
        }
    }
}

fn printed_mana<'a>(
    object: &VisibleObject,
    rows: Option<&ObjectRows<'a>>,
    loss: &PossibleAbilityLoss<'_>,
) -> &'a [ManaAbility] {
    // The template already proves active printed text. Copies of cards
    // need the same CR 613.1f proof as the cards themselves.
    rows.filter(|r| matches!(r, ObjectRows::Template(_)) || loss.printed_is_proved(object))
        .and_then(ObjectRows::mana)
        .unwrap_or_default()
}

impl<'a> PossibleAbilityLoss<'a> {
    fn of(&mut self, text: TextLoss) -> &mut BTreeSet<&'a str> {
        match text {
            TextLoss::All => &mut self.all,
            TextLoss::Printed => &mut self.printed,
        }
    }

    fn intrinsic_is_proved(&self, object: &VisibleObject) -> bool {
        !self.all.contains(object.handle.0.as_str())
    }

    fn printed_is_proved(&self, object: &VisibleObject) -> bool {
        !object.face_down
            && self.intrinsic_is_proved(object)
            && !self.printed.contains(object.handle.0.as_str())
    }
}

/// CR 613.1f and 305.7: omit printed text when a public ability removal or
/// land-type setter could reach it. This screen only rules out recipients
/// using stable public facts. It does not apply continuous effects.
fn possible_ability_loss<'a>(
    catalog: &Catalog,
    view: &'a PermittedView,
) -> PossibleAbilityLoss<'a> {
    let mut loss = PossibleAbilityLoss::default();
    let board = || {
        view.objects
            .iter()
            .filter(|object| object.zone == Zone::Battlefield && !object.phased_out)
    };
    for effect in &view.effects {
        if effect.removes_all_abilities {
            loss.all
                .extend(effect.cards.iter().map(|handle| handle.0.as_str()));
        }
    }
    let mut unknown_scanned_controllers = [false; 4];
    // A permanent whose text is proved removes nothing, and its unknown
    // source must not bring in the match's other cards.
    for holder in board().filter(|object| !no_mana_text(object)) {
        let rows = object_rows(catalog, holder);
        // Without a face proof, keep every checked possibility.
        let roots = if rows.is_some() {
            &[][..]
        } else if let Some(root) = catalog
            .definition_by_oracle_id(holder.values_oracle_id())
            .filter(|_| holder.merged.is_empty() && holder.mana_text.is_none())
        {
            std::slice::from_ref(root)
        } else {
            let seat = usize::from(holder.controller.0);
            if holder.attached_to.is_none()
                && seat < 4
                && std::mem::replace(&mut unknown_scanned_controllers[seat], true)
            {
                // Same controller + no attachment: only Scope::Source could differ.
                // Check if any catalog static has Scope::Source removal for this holder.
                for definition in definition_faces(catalog.definitions.as_slice()) {
                    for ability in &definition.static_abilities {
                        if ability.functioning_zone != FunctioningZone::Battlefield {
                            continue;
                        }
                        let StaticEffect::Continuous(Lasting {
                            hold:
                                Open {
                                    scope: Scope::Source,
                                    ..
                                },
                            changes,
                        }) = &ability.effect
                        else {
                            continue;
                        };
                        if let Some(text) = text_loss(changes) {
                            loss.of(text).insert(holder.handle.0.as_str());
                        }
                    }
                }
                continue;
            }
            catalog.definitions.as_slice()
        };
        let checked = rows
            .iter()
            .flat_map(ObjectRows::possible)
            .map(|r| r.statics);
        for abilities in
            checked.chain(definition_faces(roots).map(|d| d.static_abilities.as_slice()))
        {
            for ability in abilities {
                if ability.functioning_zone != FunctioningZone::Battlefield {
                    continue;
                }
                let StaticEffect::Continuous(Lasting {
                    hold: Open { scope: affects, .. },
                    changes,
                }) = &ability.effect
                else {
                    continue;
                };
                let Some(text) = text_loss(changes) else {
                    continue;
                };
                let removed = loss.of(text);
                let after_types = changes.iter().all(|change| change.layer() > Layer::Type);
                removed.extend(board().filter_map(|object| {
                    let possibly_affected = match affects {
                        Scope::Source => holder.handle == object.handle,
                        Scope::Matching { filter, .. } => {
                            let other_host = affects.attachment().is_some()
                                && holder
                                    .attached_to
                                    .as_ref()
                                    .is_some_and(|host| host != &object.handle);
                            !other_host
                                && (!after_types
                                    || !filter.0.iter().any(|atom| {
                                        matches!(
                                            atom,
                                            Atom::Type { .. }
                                                | Atom::NotType { .. }
                                                | Atom::AnyType { .. }
                                        ) && query::matches_atom(
                                            object,
                                            holder.controller.into(),
                                            atom,
                                        ) == query::Tri::No
                                    }))
                        }
                    };
                    possibly_affected.then_some(object.handle.0.as_str())
                }));
            }
        }
    }
    loss
}

/// CR 111.3, 708.2, 731.2a: whether an object's printed rows can't affect
/// production, except by moving power ([`ManaText`]). Its grants still can.
fn no_mana_text(object: &VisibleObject) -> bool {
    object.face_down
        || matches!(
            object.mana_text,
            Some(ManaText::Quiet | ManaText::PowerOnly)
        )
}

/// CR 707.2, 707.8, 723.3c: the printed text an object may have, or `None`
/// where the view doesn't tell. `values_oracle_id` and `names` describe the
/// card whose values it has, which a copy effect changes; `faces` always
/// describes the physical card, so it speaks only for that card's own text.
fn object_rows<'a>(catalog: &'a Catalog, object: &VisibleObject) -> Option<ObjectRows<'a>> {
    if object.face_down {
        return None;
    }
    // CR 702.140e: a merged permanent has the abilities of each component
    // that gives any. A token names no card here, and one that is a copy,
    // or was as it merged, doesn't have its own card's text.
    if !object.merged.is_empty() {
        if object.copied_oracle_id.is_some() {
            return None;
        }
        return (object.merged.iter())
            .filter(|component| !component.face_down)
            .map(|component| {
                let card = catalog.definition_by_oracle_id(&component.oracle_id)?;
                let labels = card.source_labels.as_ref();
                let text = labels.map(|l| l.text.as_str()).filter(|t| !t.is_empty());
                (component.text.as_deref() == text
                    && card.layout == FaceLayout::Single
                    && card.back_face.is_none())
                .then_some(card)
            })
            .collect::<Option<_>>()
            .map(ObjectRows::Several);
    }
    if let Some(token) = &object.token {
        if let Some(token) = token.predefined {
            return Some(ObjectRows::Template(token.printed_abilities()));
        }
        // CR 111.3: a permanent that isn't told to have more text has that of
        // a recipe of its creator ([`VisibleObject::mana_text`]).
        if object.copied_oracle_id.is_none() {
            let told = object.mana_text.is_none()
                && object.zone == Zone::Battlefield
                && !object.phased_out;
            let creator = token.creator_oracle_id.as_deref().filter(|_| told)?;
            let recipes = catalog.definition_by_oracle_id(creator)?.token_recipes();
            let texts = recipes.into_iter().map(|recipe| &recipe.abilities);
            return Some(ObjectRows::Recipes(texts.collect()));
        }
    }
    // CR 707.2, 731.2a: a copy of a merged permanent names its top card
    // alone. A proof doesn't tell the rest of its text.
    if object.mana_text.is_some() {
        return None;
    }
    let root = catalog.definition_by_oracle_id(object.values_oracle_id())?;
    let Some(back) = root.back_face.as_deref() else {
        return (root.layout == FaceLayout::Single).then_some(ObjectRows::Active(root));
    };
    // CR 709.5: which doors are open doesn't matter to an upper bound.
    if root.layout == FaceLayout::Split && object.zone == Zone::Battlefield {
        return Some(ObjectRows::Several(vec![root, back]));
    }
    if let Some([name]) = object.names.as_deref() {
        if *name == root.name {
            return Some(ObjectRows::Active(root));
        }
        if *name == back.name {
            return Some(ObjectRows::Active(back));
        }
    }
    let faces = object.faces.as_ref().filter(|faces| {
        root.layout == FaceLayout::from(faces.layout)
            && root.name == faces.front_name
            && back.name == faces.back_name
    })?;
    match faces.active_face {
        Some(face) => root.face(face.into()).map(ObjectRows::Active),
        None => Some(ObjectRows::Several(vec![root, back])),
    }
}

fn definition_faces(roots: &[Definition]) -> impl Iterator<Item = &Definition> {
    roots
        .iter()
        .flat_map(|root| std::iter::once(root).chain(root.back_face.as_deref()))
}

/// The types each land could produce, by object index.
type LandTypes = BTreeMap<usize, BTreeSet<Color>>;

/// CR 106.7 over the public battlefield, with the engine's semantics: each
/// land's types seed from its intrinsic and defined productions, relative to
/// its own controller; "could produce" lands then add the types of the lands
/// they name until nothing changes (a least fixed point, independent of
/// object order).
fn could_produce_table(catalog: &Catalog, view: &PermittedView) -> LandTypes {
    let mut table = BTreeMap::new();
    let mut reads = vec![];
    let loss = possible_ability_loss(catalog, view);
    for (index, o) in view.objects.iter().enumerate() {
        let Some(rows) = object_rows(catalog, o) else {
            continue;
        };
        let (land, subtypes) = match (&o.characteristics, rows.active()) {
            (Some(c), _) => (c.has_type(CardKind::Land), c.subtypes.as_slice()),
            (None, Some(d)) => (
                d.characteristics.has_type(CardKind::Land),
                d.characteristics.subtypes.as_slice(),
            ),
            (None, None) => continue,
        };
        if o.zone != Zone::Battlefield || o.phased_out || !land {
            continue;
        }
        let intrinsic = loss.intrinsic_is_proved(o).then_some(subtypes);
        let mut types: BTreeSet<Color> = intrinsic
            .iter()
            .flat_map(|subtypes| subtypes.iter())
            .filter_map(|s| basic_land_color(s))
            .collect();
        // CR 106.7, 113.10a: granted abilities are abilities the land has.
        let granted = granted_mana(catalog, o).map(|(_, a)| a);
        for ability in printed_mana(o, Some(&rows), &loss).iter().chain(granted) {
            let production = &ability.production;
            if production.reads_lands() {
                reads.push((index, production));
            } else {
                types.extend(view_made(catalog, view, o.controller, o, production, None).colors());
            }
        }
        table.insert(index, types);
    }
    loop {
        let mut changed = false;
        for &(index, production) in &reads {
            let land = &view.objects[index];
            let table_now = Some(&table);
            let found =
                view_made(catalog, view, land.controller, land, production, table_now).colors();
            let types = table.get_mut(&index).expect("table land");
            let before = types.len();
            types.extend(found);
            changed |= types.len() != before;
        }
        if !changed {
            return table;
        }
    }
}

/// The mana of `pool` that any payment may spend, and the rest, by color.
fn split_pool(pool: &[mtg_view::VisibleMana]) -> [BTreeMap<Color, Quantity>; 2] {
    let mut split = [BTreeMap::new(), BTreeMap::new()];
    for mana in pool {
        split[usize::from(mana.rule.is_some())]
            .entry(mana.color)
            .or_insert_with(Quantity::zero)
            .add(&mana.amount);
    }
    split
}

fn spendable_pool(view: &PermittedView) -> Option<BTreeMap<Color, Quantity>> {
    let player = view.players.iter().find(|p| p.player == view.viewer)?;
    let [pool, _] = split_pool(&player.mana);
    Some(pool)
}

pub fn plan_for(
    catalog: &Catalog,
    view: &PermittedView,
    cost: &ManaCost,
    exclude: Option<&ObjectHandle>,
) -> Option<std::collections::VecDeque<PlannedMana>> {
    plan_for_payment(catalog, view, cost, exclude, &[])
}

pub fn plan_for_payment(
    catalog: &Catalog,
    view: &PermittedView,
    cost: &ManaCost,
    exclude: Option<&ObjectHandle>,
    eligible: &[mtg_view::VisibleMana],
) -> Option<std::collections::VecDeque<PlannedMana>> {
    plan_with_reservations(catalog, view, cost, exclude, eligible, &[])
}

pub fn plan_with_reservations(
    catalog: &Catalog,
    view: &PermittedView,
    cost: &ManaCost,
    exclude: Option<&ObjectHandle>,
    eligible: &[mtg_view::VisibleMana],
    reserved: &[&ObjectHandle],
) -> Option<std::collections::VecDeque<PlannedMana>> {
    plan_quotes(
        catalog,
        view,
        exclude,
        eligible,
        &[FundingQuote {
            cost,
            reserved,
            reserved_energy: None,
        }],
        true,
    )
}

/// A mana quote with the other objects its caller needs to keep for payment.
pub struct FundingQuote<'a> {
    pub reserved_energy: Option<&'a Quantity>,
    pub cost: &'a ManaCost,
    pub reserved: &'a [&'a ObjectHandle],
}

/// Try every quote without a sacrifice before changing the set of sources.
pub fn plan_quotes(
    catalog: &Catalog,
    view: &PermittedView,
    exclude: Option<&ObjectHandle>,
    eligible: &[mtg_view::VisibleMana],
    quotes: &[FundingQuote<'_>],
    allow_sacrifice: bool,
) -> Option<std::collections::VecDeque<PlannedMana>> {
    for sacrifices in [false, true] {
        if sacrifices && (!allow_sacrifice || !stable_departures(catalog, view)) {
            break;
        }
        for quote in quotes {
            if let Some(plan) = plan_quote(catalog, view, exclude, eligible, quote, sacrifices) {
                return Some(plan);
            }
        }
    }
    None
}

/// CR 611.3b, 613.1: a public departure can end a continuous effect or change
/// its applicability. This planner prices departures on boards where it can
/// read the remaining objects' characteristics and abilities directly.
fn stable_departures(catalog: &Catalog, view: &PermittedView) -> bool {
    !view
        .effects
        .iter()
        .any(|effect| effect.kind == VisibleEffectKind::Continuous)
        && view
            .objects
            .iter()
            .filter(|object| {
                object.zone == Zone::Battlefield && !object.phased_out && !object.face_down
            })
            .all(|object| {
                let keeps_stable = |ability: &mtg_contracts::StaticAbility| {
                    !matches!(
                        ability.effect,
                        StaticEffect::Continuous(_) | StaticEffect::DefinePowerToughness { .. }
                    )
                };
                object_rows(catalog, object)
                    .is_some_and(|rows| rows.possible().flat_map(|r| r.statics).all(keeps_stable))
            })
}

/// CR 602.2b: a tap symbol and the exact-source sacrifice are independent terms.
fn plain_source_sacrifice(ability: &ManaAbility) -> bool {
    ability.cost().terms.iter().all(|term| {
        matches!(
            term,
            CostTerm::Tap
                | CostTerm::The {
                    act: Act::Sacrifice,
                    ..
                }
        )
    }) && ability.cost().hybrid().is_empty()
        && ability.then.is_none()
        && ability.spend_restriction.is_none()
        && ability.production.instead.is_none()
        && (ability.production.options.iter().flatten())
            .all(|output| output.colors.listed().is_some() && output.amount.as_fixed().is_some())
}

/// Whether an ability yields the same mana after another object departs:
/// no condition, and no count or event read when it resolves. With
/// `counters`, also after a counter leaves another permanent. `uncounted`
/// says whether a departure may change a battlefield count that the caller
/// doesn't recount: of a filter, or of devotion (`None`).
fn departure_stable(
    ability: &ManaAbility,
    counters: bool,
    uncounted: &impl Fn(Option<&Pred>) -> bool,
) -> bool {
    ability.condition.is_none()
        && ability.production.instead.is_none()
        && ability.production.options.iter().flatten().all(|output| {
            stable_colors(&output.colors, uncounted)
                && (output.amount.as_fixed().is_some()
                    || stable_count(&output.amount, counters, uncounted))
        })
}

fn stable_colors(colors: &ManaColors, uncounted: &impl Fn(Option<&Pred>) -> bool) -> bool {
    match colors {
        ManaColors::Listed { .. } | ManaColors::Commander {} | ManaColors::Chosen { .. } => true,
        // CR 106.7: an opponent's lands stay, and could produce the same as
        // long as no land that they may read departs.
        ManaColors::CouldProduce {
            lands: SetExpr::Matching { filter, .. },
            ..
        } => filter.0.iter().any(
            |atom| matches!(atom, Atom::ControlledBy { player } if player.is_opponents_of_you()),
        ) && !uncounted(Some(&Pred(vec![Atom::Type {
            kind: CardKind::Land,
        }]))),
        ManaColors::CouldProduce { .. } | ManaColors::Among { .. } | ManaColors::Produced {} => {
            false
        }
    }
}

/// A planner that recounts a battlefield set without the departed objects
/// still can't see a counter leave: CR 122.1a, such a set must not read
/// counters or power.
fn stable_count(
    count: &Amount,
    counters: bool,
    uncounted: &impl Fn(Option<&Pred>) -> bool,
) -> bool {
    match count {
        Amount::Count {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
        } => (!counters || query::production::tap_stable(filter, true)) && !uncounted(Some(filter)),
        Amount::CountersOn {
            object: Ref::Source,
            ..
        } => true,
        Amount::Times { of, .. } => stable_count(of, counters, uncounted),
        Amount::Devotion { .. } => !uncounted(None),
        _ => false,
    }
}

fn plan_quote(
    catalog: &Catalog,
    view: &PermittedView,
    exclude: Option<&ObjectHandle>,
    eligible: &[mtg_view::VisibleMana],
    quote: &FundingQuote<'_>,
    allow_sacrifice: bool,
) -> Option<std::collections::VecDeque<PlannedMana>> {
    let FundingQuote {
        cost,
        reserved,
        reserved_energy,
    } = *quote;
    let mut energy = view
        .players
        .iter()
        .find(|p| p.player == view.viewer)?
        .counters
        .get(&mtg_contracts::kir::PlayerCounterKind::Energy)
        .cloned()
        .unwrap_or_default();
    if let Some(amount) = reserved_energy {
        if energy < *amount {
            return None;
        }
        energy.subtract(amount);
    }
    let pool = spendable_pool(view)?;
    let mut scoped_mana = BTreeMap::<Color, Quantity>::new();
    for unit in eligible {
        scoped_mana.entry(unit.color).or_default().add(&unit.amount);
    }
    let mut sources = vec![];
    let loss = possible_ability_loss(catalog, view);
    for (object_index, o) in view.objects.iter().enumerate() {
        // CR 602.5, 605.1a: the view proves each permanent's activation bans.
        // One that covers mana abilities forbids all of them, printed,
        // granted and intrinsic (CR 305.6) alike.
        if !controlled_permanent(view, o)
            || exclude == Some(&o.handle)
            || reserved.contains(&&o.handle)
            || (o.activation_bans.iter()).any(|ban| ban.abilities.covers(true))
        {
            continue;
        }
        let rows = object_rows(catalog, o);
        if rows.is_none() && o.granted_abilities.is_empty() {
            continue;
        }
        let d = rows.as_ref().and_then(ObjectRows::active);
        let (land, subtypes) = match (&o.characteristics, d) {
            (Some(c), _) => (c.has_type(CardKind::Land), c.subtypes.as_slice()),
            (None, Some(d)) => (
                d.characteristics.has_type(CardKind::Land),
                d.characteristics.subtypes.as_slice(),
            ),
            (None, None) => continue,
        };
        // CR 119.4, 119.8: the life the viewer can pay. One who can't lose
        // life pays only 0, and the view proves that rule's absence.
        let life = view
            .players
            .iter()
            .find(|p| p.player == view.viewer)
            .filter(|p| !p.cant_lose_life)
            .map(|p| p.life.clone())
            .unwrap_or_default();
        let printed = printed_mana(o, rows.as_ref(), &loss)
            .iter()
            .enumerate()
            .map(|(index, a)| {
                (
                    ManaAbilityIdentity::Printed {
                        index: index as u32,
                    },
                    a,
                )
            });
        let granted = granted_mana(catalog, o)
            .map(|(id, a)| (ManaAbilityIdentity::Granted { grant: id.clone() }, a));
        for (identity, ability) in printed.chain(granted) {
            let sacrifices = ability.cost().terms.source_act(Act::Sacrifice);
            if sacrifices
                && !(allow_sacrifice
                    && matches!(identity, ManaAbilityIdentity::Printed { .. })
                    && !o.face_down
                    && plain_source_sacrifice(ability))
            {
                continue;
            }
            if ability
                .spend_restriction
                .as_ref()
                .is_some_and(|rule| !rule.unlimited())
                || !usable_printed(ability, o, &life)
                // CR 602.5b: the view says only whether the source's first
                // printed ability was used up.
                || (ability.limit.is_some()
                    && !matches!(identity, ManaAbilityIdentity::Printed { index: 0 }))
                || !condition_holds(view, o, ability.condition.as_ref())
            {
                continue;
            }
            let (then, _) = crate::query::mana_steps::step_effects(ability.instructions());
            if then == mtg_view::ManaSteps::Unknown {
                continue;
            }
            let leaves = sacrifices || crate::query::mana_steps::steps_move_source(ability);
            // A departed object might enter another zone or cease to exist.
            // Preserve only conditions and production we can read without
            // guessing its destination or recalculating active abilities.
            let stable_after_departure = matches!(identity, ManaAbilityIdentity::Printed { .. })
                && departure_stable(ability, false, &|_| false);
            for output in planned_outputs(catalog, view, o, &ability.production) {
                let PlannedOutput {
                    makes,
                    amount,
                    colors,
                    bundle: choose_bundle,
                } = output;
                // CR 107.4e, 602.2b: each announcement fixes one cost; the
                // object is still used at most once.
                for (cost, hybrid) in mtg_contracts::mana_announcements(
                    ability.cost().base(),
                    ability.cost().hybrid(),
                ) {
                    sources.push(Source {
                        object_index,
                        energy: ability.cost().terms.energy().cloned().unwrap_or_default(),
                        from: SourceMarks::NONE,
                        own: vec![],
                        ability: Some(identity.clone()),
                        offer: None,
                        scoped: false,
                        payer: None,
                        handle: &o.handle,
                        amount: amount.clone(),
                        land,
                        creature: None,
                        taps: ability.taps_source(),
                        sacrifices: leaves,
                        stable_after_departure,
                        counts_departing: false,
                        removes_counters: false,
                        stable_after_counters: false,
                        tap_other: ability.cost().terms.things().cloned(),
                        makes: makes.clone(),
                        choose_bundle,
                        flex: colors.len(),
                        colors: colors.clone(),
                        cost,
                        hybrid,
                        harm: then == mtg_view::ManaSteps::Costly
                            || ability.cost().terms.life().is_some(),
                        last: false,
                        steps: then == mtg_view::ManaSteps::Harmless,
                        converts: (!ability.taps_source()
                            && !leaves
                            && ability.cost().terms.is_empty())
                        .then_some(1),
                    });
                }
            }
        }
        if land && d.is_some() && available_tap(o) && loss.intrinsic_is_proved(o) {
            for color in subtypes
                .iter()
                .filter_map(|subtype| basic_land_color(subtype))
            {
                sources.push(Source {
                    object_index,
                    energy: Quantity::zero(),
                    from: SourceMarks::NONE,
                    own: vec![],
                    ability: Some(ManaAbilityIdentity::Intrinsic { color }),
                    offer: None,
                    scoped: false,
                    payer: None,
                    handle: &o.handle,
                    amount: 1.into(),
                    land,
                    creature: None,
                    taps: true,
                    sacrifices: false,
                    stable_after_departure: true,
                    counts_departing: false,
                    removes_counters: false,
                    stable_after_counters: true,
                    tap_other: None,
                    makes: Makes::Fixed {
                        symbols: vec![color],
                    },
                    choose_bundle: false,
                    colors: vec![color],
                    flex: 1,
                    cost: None,
                    hybrid: vec![],
                    harm: false,
                    last: false,
                    steps: false,
                    converts: None,
                });
            }
        }
    }
    if allow_sacrifice && !sources.iter().any(|source| source.sacrifices) {
        return None;
    }
    let mut planner = Planner {
        energy,
        floating: vec![],
        catalog,
        view,
        reserved,
        exclude,
        sources,
        used: vec![false; view.objects.len()],
        converted: BTreeMap::new(),
        tapped: vec![false; view.objects.len()],
        departed: BTreeSet::new(),
        counters_removed: false,
        pool,
        scoped_mana,
        held: BTreeMap::new(),
        holds: false,
        held_back: false,
        keeps: false,
        plan: vec![],
        flows: vec![],
        taps: vec![],
        chosen: vec![],
        careful: false,
        by_class: false,
        shuns: |_| false,
        filters_first: false,
        feeds: false,
        targets: BTreeSet::new(),
        colorless_first: false,
        later: BTreeMap::new(),
    };
    planner
        .plan_cost(cost, &mut Work::default())?
        .then(|| planner.plan.into())
}

/// CR 107.4e-f, 601.2f: the first announcement whose `cost` plus its
/// announced mana the view funds.
pub fn hybrid_plan(
    catalog: &Catalog,
    view: &PermittedView,
    cost: ManaCost,
    symbols: &[mtg_contracts::ColorHybridSymbol],
) -> Option<(
    Vec<mtg_contracts::HybridPayment>,
    std::collections::VecDeque<PlannedMana>,
)> {
    first_funded_announcement(view, symbols, |choices, allow_sacrifice| {
        let mut total = cost.clone();
        for choice in choices {
            choice.add_to(&mut total);
        }
        plan_quotes(
            catalog,
            view,
            None,
            &[],
            &[FundingQuote {
                reserved_energy: None,
                cost: &total,
                reserved: &[],
            }],
            allow_sacrifice,
        )
    })
}

/// Complete the sacrifice-free announcement pass before allowing a sacrifice.
pub fn first_funded_announcement<T>(
    view: &PermittedView,
    symbols: &[mtg_contracts::ColorHybridSymbol],
    mut fund: impl FnMut(&[mtg_contracts::HybridPayment], bool) -> Option<T>,
) -> Option<(Vec<mtg_contracts::HybridPayment>, T)> {
    [false, true].into_iter().find_map(|allow_sacrifice| {
        first_announcement(view, symbols, |choices| fund(choices, allow_sacrifice))
    })
}

/// CR 107.4e-f, 119.4: the first announcement, one alternative per symbol in
/// candidate order (each symbol's colored alternative first), whose
/// Phyrexian life the viewer can pay and that `fund` accepts. The choices
/// are enumerated lazily, so the first viable one allocates nothing more.
pub fn first_announcement<T>(
    view: &PermittedView,
    symbols: &[mtg_contracts::ColorHybridSymbol],
    mut fund: impl FnMut(&[mtg_contracts::HybridPayment]) -> Option<T>,
) -> Option<(Vec<mtg_contracts::HybridPayment>, T)> {
    use mtg_contracts::HybridPayment;
    let payer = view.players.iter().find(|p| p.player == view.viewer)?;
    let mut digits = vec![0usize; symbols.len()];
    let mut choices: Vec<HybridPayment> = symbols.iter().map(|s| s.colors[0]).collect();
    loop {
        let life = choices
            .iter()
            .filter(|c| **c == HybridPayment::PayTwoLife)
            .count();
        // CR 119.8: no life payment other than 0 while the payer can't lose life.
        let payable =
            life == 0 || (payer.life >= Quantity::from(2 * life as i64) && !payer.cant_lose_life);
        if payable && let Some(found) = fund(&choices) {
            return Some((choices, found));
        }
        // Advance the last symbol fastest, so earlier symbols keep their
        // colored alternative longest.
        let mut i = symbols.len();
        loop {
            if i == 0 {
                return None;
            }
            i -= 1;
            digits[i] += 1;
            if digits[i] < symbols[i].colors.len() {
                choices[i] = symbols[i].colors[digits[i]];
                break;
            }
            digits[i] = 0;
            choices[i] = symbols[i].colors[0];
        }
    }
}
