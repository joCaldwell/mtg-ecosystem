//! Greedy mana-source planner and nested cost funding.
use super::board::{devotion_of, view_made};
use super::{PlannedMana, Work, available_tap, controlled_permanent, repeated_amount};
use crate::query;
use mtg_contracts::kir::Amount;
use mtg_contracts::mana_spend::{Fund, Kept, spend, spend_keeping};
use mtg_contracts::{Catalog, Color, ManaCost, ManaProduction, Quantity, SourceMarks};
use mtg_view::{CreaturePayer, ManaAbilityIdentity, ObjectHandle, PermittedView, TapPick};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Source<'a> {
    pub(super) energy: Quantity,
    /// What the payment asks of a mana's source that this one is, and the mana
    /// it makes itself: a trigger's or replacement's isn't its own.
    pub(super) from: SourceMarks,
    pub(super) own: Vec<Color>,
    pub(super) object_index: usize,
    pub(super) ability: Option<ManaAbilityIdentity>,
    pub(super) offer: Option<(u32, u32)>,
    pub(super) handle: &'a ObjectHandle,
    pub(super) land: bool,
    /// What kind of creature a live offer says it is; `plan_quote` doesn't.
    pub(super) creature: Option<CreaturePayer>,
    pub(super) taps: bool,
    pub(super) sacrifices: bool,
    /// CR 106.6, 702.51a, 702.126a: credit only the outer purchase.
    pub(super) scoped: bool,
    /// Object candidate for a tap payment, sharing the mana source's used bit.
    pub(super) payer: Option<TapPick>,
    pub(super) stable_after_departure: bool,
    /// A live offer whose fixed mana counts an object the plan may sacrifice:
    /// its activation must come before that departure. `plan_quote` recounts.
    pub(super) counts_departing: bool,
    /// A live option that removes counters from its source: used after every
    /// other source. `plan_quote` doesn't mark its own.
    pub(super) removes_counters: bool,
    /// It makes the same mana after a counter leaves another permanent.
    pub(super) stable_after_counters: bool,
    pub(super) tap_other: Option<mtg_contracts::kir::Things>,
    /// The view indices of the other permanents that a live option taps, where
    /// the seat has no choice between them. `plan_quote` picks from `tap_other`.
    pub(super) helpers: Vec<usize>,
    pub(super) amount: Quantity,
    pub(super) makes: Makes,
    pub(super) choose_bundle: bool,
    pub(super) colors: Vec<Color>,
    /// How many colors the whole object can make: the less flexible source
    /// is used first.
    pub(super) flex: usize,
    pub(super) cost: Option<ManaCost>,
    /// The hybrid announcement this source's `cost` assumes.
    pub(super) hybrid: Vec<mtg_contracts::HybridPayment>,
    /// Pays life or performs a rider (damage, life gain): used last.
    pub(super) harm: bool,
    /// It asks for a color or spends energy: used after its equals in `harm`.
    pub(super) last: bool,
    /// It does more than add mana, but nothing its controller minds.
    pub(super) steps: bool,
    /// How often it can still be activated, when it only turns mana into other
    /// mana ([`ManaOption::converts`](mtg_view::ManaOption::converts)).
    pub(super) converts: Option<u32>,
}
/// How a planned source's mana is counted.
#[derive(Clone, Debug)]
pub(super) enum Makes {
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
pub(super) struct Flow {
    /// The activation's own mana cost and the mana planned for it.
    pub(super) paid: Option<(ManaCost, BTreeMap<Color, Quantity>)>,
    pub(super) made: BTreeMap<Color, Quantity>,
    /// The colors its source could make as it was picked.
    pub(super) colors: Vec<Color>,
    /// It makes the same mana wherever the plan puts it.
    pub(super) movable: bool,
    pub(super) sacrifices: bool,
    pub(super) counts_departing: bool,
}

pub(super) struct Planner<'a> {
    pub(super) energy: Quantity,
    pub(super) catalog: &'a Catalog,
    pub(super) view: &'a PermittedView,
    pub(super) reserved: &'a [&'a ObjectHandle],
    pub(super) exclude: Option<&'a ObjectHandle>,
    pub(super) sources: Vec<Source<'a>>,
    pub(super) used: Vec<bool>,
    /// How often the plan activated each source that only converts mana.
    pub(super) converted: BTreeMap<(usize, Option<u32>), u32>,
    pub(super) tapped: Vec<bool>,
    pub(super) departed: BTreeSet<usize>,
    /// Whether the plan removed counters from a source.
    pub(super) counters_removed: bool,
    pub(super) pool: BTreeMap<Color, Quantity>,
    pub(super) scoped_mana: BTreeMap<Color, Quantity>,
    /// The mana that floats before the plan, and whether it is scoped; only
    /// where a part of the cost has a test for it.
    pub(super) floating: Vec<(bool, Fund)>,
    /// Pooled mana set aside for the coloured symbols of a cost whose
    /// sources are being paid for; empty while only the outer cost is open.
    pub(super) held: BTreeMap<Color, Quantity>,
    /// Whether a source's own cost may set mana aside.
    pub(super) holds: bool,
    /// Whether the plan paid for a source around mana set aside.
    pub(super) held_back: bool,
    /// Whether whoever follows the plan pays each source's own cost with
    /// mana the rest doesn't need first. The simulator's policies don't.
    pub(super) keeps: bool,
    pub(super) plan: Vec<PlannedMana>,
    /// One row for each of `plan`.
    pub(super) flows: Vec<Flow>,
    pub(super) taps: Vec<TapPick>,
    /// The source of each of `plan` and of each tap the planner added.
    pub(super) chosen: Vec<usize>,
    /// Whether sources that do harm come after tap payments, and lands
    /// first among sources that tie.
    pub(super) careful: bool,
    /// Whether noncreatures come first, then creatures with mana of their
    /// own, before what each source pays is compared.
    pub(super) by_class: bool,
    /// The sources this pass leaves out.
    pub(super) shuns: fn(&Source<'_>) -> bool,
    /// Whether a source with a cost of its own is the first to pay a part of
    /// the cost that only some mana pays, not the last.
    pub(super) filters_first: bool,
    /// Whether a source with a cost of its own comes before those without.
    pub(super) feeds: bool,
    /// The view index of each object that what is being paid for targets:
    /// tapped after its equals.
    pub(super) targets: BTreeSet<usize>,
    /// Whether what makes only {C} pays generic mana before what makes a
    /// color: nothing else the seat holds asks for {C}.
    pub(super) colorless_first: bool,
    /// The most symbols of each color that one other card asks for, in the
    /// seat's own hand or usable from its graveyard.
    pub(super) later: BTreeMap<Color, usize>,
}

/// The part of a [`Planner`] that a failed attempt puts back.
#[derive(Clone)]
pub(super) struct Saved {
    pub(super) energy: Quantity,
    pub(super) used: Vec<bool>,
    pub(super) converted: BTreeMap<(usize, Option<u32>), u32>,
    pub(super) tapped: Vec<bool>,
    pub(super) departed: BTreeSet<usize>,
    pub(super) counters_removed: bool,
    pub(super) pool: BTreeMap<Color, Quantity>,
    pub(super) scoped_mana: BTreeMap<Color, Quantity>,
    pub(super) held: BTreeMap<Color, Quantity>,
    pub(super) held_back: bool,
    pub(super) plan: usize,
    pub(super) taps: usize,
    pub(super) chosen: usize,
}

pub(super) fn add_mana(pool: &mut BTreeMap<Color, Quantity>, made: &BTreeMap<Color, Quantity>) {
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
    pub(super) fn costly(&self) -> bool {
        self.sacrifices || self.removes_counters || self.harm
    }

    /// Its fixed mana, one by one, by what made it.
    pub(super) fn funds(&self) -> Vec<Fund> {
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

    pub(super) fn makes_several(&self) -> bool {
        matches!(&self.makes, Makes::Fixed { symbols } if symbols.len() > 1)
    }

    /// It makes one mana, and only the color of that can change.
    pub(super) fn switchable(&self) -> bool {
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
    pub(super) fn conversion(&self) -> (usize, Option<u32>) {
        (self.object_index, self.offer.map(|(option, _)| option))
    }
}

enum PickedSource {
    Chosen(usize),
    Switched(Color),
    None,
}

impl Planner<'_> {
    /// Whether the plan may still activate `source`.
    pub(super) fn open(&self, source: &Source<'_>) -> bool {
        if (self.shuns)(source) {
            return false;
        }
        let free = |index: &usize| !self.used[*index] && !self.tapped[*index];
        if !source.helpers.iter().all(free) {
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

    /// CR 118.3: what `source` taps besides itself pays nothing else.
    pub(super) fn tap_helpers(&mut self, source: usize) {
        for &helper in &self.sources[source].helpers {
            self.tapped[helper] = true;
            self.used[helper] = true;
        }
    }

    pub(super) fn can_use(&self, source: &Source<'_>) -> bool {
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
                (*index != source.object_index || !source.taps)
                    && !self.used[*index]
                    && !self.tapped[*index]
                    && !object.tapped
                    && controlled_permanent(self.view, object)
                    && self.exclude != Some(&object.handle)
                    && !self.reserved.contains(&&object.handle)
                    && cost.filters().any(|filter| {
                        let object = query::in_view(self.view, object);
                        let own = *index == source.object_index;
                        query::matches_cost_part(&object, self.view.viewer, own, filter).is_yes()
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
    pub(super) fn plan_cost(&mut self, cost: &ManaCost, work: &mut Work) -> Option<bool> {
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

    pub(super) fn save(&self) -> Saved {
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

    pub(super) fn restore(&mut self, saved: Saved) {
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
            match self.pick_source(
                cost,
                &required,
                &needed,
                &after_cost,
                &spared,
                &skipped,
                picks,
                converted,
                colored,
                deficit,
                switched,
                nested,
                before,
                work,
            )? {
                PickedSource::Switched(color) => {
                    reopened = Some(color);
                    continue;
                }
                PickedSource::None => return Some(false),
                PickedSource::Chosen(i) => {
                    self.apply_source(i, &required, deficit, nested, &mut skipped, work)?;
                }
            }
        }
    }

    /// Picks the best open source for the current deficit, or switches an earlier
    /// pick's color when no free source covers `deficit`.
    fn pick_source(
        &mut self,
        cost: &ManaCost,
        required: &BTreeMap<Color, Quantity>,
        needed: &BTreeMap<Color, Quantity>,
        after_cost: &BTreeMap<usize, BTreeMap<Color, Quantity>>,
        spared: &BTreeSet<usize>,
        skipped: &[bool],
        picks: usize,
        converted: u32,
        colored: u32,
        deficit: Option<Color>,
        switched: Option<Color>,
        nested: bool,
        before: Option<usize>,
        work: &mut Work,
    ) -> Option<PickedSource> {
        let ready = |index: &usize, source: &Source<'_>| {
            source.cost.is_none() || after_cost.contains_key(index)
        };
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
                let mut needed = after_cost.get(index).unwrap_or(needed).clone();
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
                    source.tap_other.is_some() || !source.helpers.is_empty(),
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
                return Some(PickedSource::Switched(color));
            }
        }
        Some(match chosen {
            Some(i) => PickedSource::Chosen(i),
            None => PickedSource::None,
        })
    }

    /// Reserves source `i`, funds its own cost, and records its production.
    fn apply_source(
        &mut self,
        i: usize,
        required: &BTreeMap<Color, Quantity>,
        deficit: Option<Color>,
        nested: bool,
        skipped: &mut [bool],
        work: &mut Work,
    ) -> Option<()> {
        work.charge(self.used.len() + self.tapped.len() + self.departed.len())?;
        let saved = self.save();
        // CR 118.3, 605.3a. Reserve before recursively paying for this source.
        self.energy.subtract(&self.sources[i].energy);
        if self.sources[i].converts.is_some() {
            *(self.converted.entry(self.sources[i].conversion())).or_default() += 1;
        } else {
            self.used[self.sources[i].object_index] = true;
        }
        self.tap_helpers(i);
        let paid = self.fund_source_cost(i, required, deficit, nested, work)?;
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
            return Some(());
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
            return Some(());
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
        Some(())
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
    pub(super) fn pay_nested(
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
