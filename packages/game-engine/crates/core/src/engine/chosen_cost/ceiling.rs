//! CR 106.1, 601.2g-h, 605.3a: the most mana a player could make for one
//! payment. An upper bound for viewer hints only: it may count mana that
//! can't all be made together, never less than can.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::production::{
    BoardReads, Holder, admits_noncreature, cond_stable, damage_moves_counters, moves_no_counter,
    own_change, set_reads_pt, static_interference, tap_stable,
};
use crate::query::{CharacteristicsFacts, Tri, matches_atom, player_in};
use mana::{BoardProduction, EffectEnd, board_interference, effect_end, leaving_frees_mana};
use mtg_contracts::kir::{
    Amount, Ask, Atom, Change, Cmp, Cond, Deed, EventAct, Lasting, Math, OfPlayer, OfThing,
    OfThings, PlayerExpr, Pred, ProducedType, Ref, Row, Rule, SetExpr, StaticEffect, Whom,
    ZoneExpr,
};
use mtg_contracts::{CostTerm, ManaColors, ManaOutput, ManaSplit};
use payments::ManaUse;
use std::{cell::RefCell, rc::Rc};

/// Independent upper bounds for a set of mana types (CR 106.1b, 107.4a).
/// A three-mana output of any one color adds three units but only one kind.
/// Keep sums uncapped so reserving a tap can subtract its contribution.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Capacity {
    units: usize,
    kinds: usize,
}

/// The most mana that could pay for the symbols of each set of the six
/// kinds (CR 106.1), indexed by the set's bit mask; the full set's entry
/// also bounds the whole cost. A source counts once in a set, however many
/// of its kinds it offers, so kinds that rely on one source are seen to.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::engine) struct Bound {
    sets: [Capacity; 1 << 6],
    /// Flexible, indivisible choices included in the sums above.
    batches: Vec<Batch>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Batch {
    offered: usize,
    units: usize,
    uses: usize,
}

impl Default for Bound {
    fn default() -> Self {
        Self {
            sets: [Capacity::default(); 1 << 6],
            batches: vec![],
        }
    }
}

/// The set of every kind.
const FULL: usize = (1 << 6) - 1;

fn set_of(colors: &[Color]) -> usize {
    (colors.iter()).fold(0, |set, &color| set | 1 << color as usize)
}

impl Bound {
    /// `n` mana of a single type chosen from `colors`.
    fn one_of(colors: &[Color], n: usize) -> Self {
        let offered = set_of(colors);
        let sets = std::array::from_fn(|set| {
            let units = n * usize::from(set & offered != 0);
            Capacity {
                units,
                kinds: units.min(1),
            }
        });
        let mut batches = vec![];
        if n > 1 && offered.count_ones() > 1 {
            batches.push(Batch {
                offered,
                units: n,
                uses: 1,
            });
        }
        Self { sets, batches }
    }

    /// This output made `n` times.
    fn times(mut self, n: usize) -> Option<Self> {
        if n == 0 {
            return Some(Self::default());
        }
        for batch in &mut self.batches {
            batch.uses = batch.uses.checked_mul(n)?;
        }
        for made in &mut self.sets {
            made.units = made.units.checked_mul(n)?;
            made.kinds = made.kinds.checked_mul(n)?;
        }
        Some(self)
    }

    /// Whether some of it could be of `color`.
    fn makes(&self, color: Color) -> bool {
        self.sets[set_of(&[color])].units > 0
    }

    /// What is left of the scarcest of `symbols` once they are paid.
    pub(in crate::engine) fn spare(&self, symbols: &[Color]) -> usize {
        let left = |color: &Color| {
            let asked = symbols.iter().filter(|other| *other == color).count();
            self.sets[set_of(&[*color])].units.saturating_sub(asked)
        };
        symbols.iter().map(left).min().unwrap_or_default()
    }

    /// Exactly `symbols`, `n` times over.
    fn fixed(symbols: &[Color], n: usize) -> Option<Self> {
        let mut bound = Self::default();
        for &color in symbols {
            bound.add(Self::one_of(&[color], n))?;
        }
        Some(bound)
    }

    /// CR 702.51a, 702.126a: one tap that pays for a symbol of `colors` or
    /// for generic mana.
    pub(in crate::engine) fn tap(colors: &[Color]) -> Self {
        let mut bound = Self::one_of(colors, 1);
        bound.sets[FULL].units = 1;
        bound
    }

    /// This output once `price` of the whole is spent on it. Only the total
    /// is net: the input can be of other colours.
    fn net_of(mut self, price: usize) -> Self {
        self.sets[FULL].units = self.sets[FULL].units.saturating_sub(price);
        self
    }

    /// The larger of two alternatives, per set.
    fn join(&mut self, other: Self) {
        // A one-kind alternative inside a batch's palette can use the same
        // choice. Otherwise keep only constraints shared by both alternatives.
        let covers = |a: &Self, b: &Self| match (a.sets[FULL].kinds, b.sets[FULL].kinds) {
            (_, 0) => true,
            (1, 1) => a
                .batches
                .first()
                .is_some_and(|x| b.sets[FULL ^ x.offered].units == 0),
            _ => false,
        };
        if self.batches != other.batches && !covers(self, &other) {
            let keep = covers(&other, self);
            self.batches = if keep { other.batches } else { vec![] };
        }
        for (max, n) in self.sets.iter_mut().zip(other.sets) {
            max.units = max.units.max(n.units);
            max.kinds = max.kinds.max(n.kinds);
        }
    }

    pub(in crate::engine) fn add(&mut self, other: Self) -> Option<()> {
        self.batches.extend(other.batches);
        for (sum, n) in self.sets.iter_mut().zip(other.sets) {
            sum.units = sum.units.checked_add(n.units)?;
            sum.kinds = sum.kinds.checked_add(n.kinds)?;
        }
        Some(())
    }

    /// This sum without `part`, which was added to it.
    fn without(mut self, part: &Self) -> Self {
        for batch in &part.batches {
            let i = self.batches.iter().position(|b| b == batch).unwrap();
            self.batches.swap_remove(i);
        }
        for (sum, n) in self.sets.iter_mut().zip(part.sets) {
            sum.units -= n.units;
            sum.kinds -= n.kinds;
        }
        self
    }
}

/// CR 106.6: what each source could add, kept apart by the rule on where
/// its mana may be spent, so each purchase counts only what it may use.
pub(in crate::engine) struct ManaCeiling {
    pool: Bound,
    restricted_pool: Vec<(usize, Bound)>,
    /// One row per tap, sacrifice or ability that needs neither; true when
    /// it is the tap. What it adds is first less what the abilities cost,
    /// then with that paid by mana this payment can't spend.
    groups: Vec<(ObjectId, bool, [Outputs; 2])>,
    rules: Vec<ManaUnitRule>,
    /// Whether mana under each rule could pay for another mana ability.
    funds_mana: Vec<bool>,
    /// Every rule permitted.
    wide: Rc<Supply>,
    /// One sum per set of permitted rules already asked about.
    sums: RefCell<BTreeMap<Vec<bool>, Rc<Supply>>>,
}

impl ManaCeiling {
    /// The most mana `purchase` could be paid with. Its characteristics are
    /// derived only when some mana is restricted; an unknown one gets all.
    pub(in crate::engine) fn for_use(
        &self,
        purchase: impl FnOnce() -> Result<ManaUse, String>,
    ) -> Rc<Supply> {
        self.permitted_sum(purchase)
            .unwrap_or_else(|| self.wide.clone())
    }

    fn permitted_sum(
        &self,
        purchase: impl FnOnce() -> Result<ManaUse, String>,
    ) -> Option<Rc<Supply>> {
        if self.rules.is_empty() {
            return None;
        }
        let use_on = purchase().ok()?;
        let permitted: Vec<bool> = self.rules.iter().map(|rule| use_on.permits(rule)).collect();
        if let Some(sum) = self.sums.borrow().get(&permitted) {
            return Some(sum.clone());
        }
        let sum = Rc::new(self.sum(&permitted)?);
        self.sums.borrow_mut().insert(permitted, sum.clone());
        Some(sum)
    }

    fn sum(&self, permitted: &[bool]) -> Option<Supply> {
        // CR 605.3a: mana this purchase can't spend might still fund a
        // filter whose output it can.
        let funded = (permitted.iter().zip(&self.funds_mana)).any(|(may, funds)| *funds && !may);
        let mut supply = Supply {
            all: self.pool.clone(),
            ..Supply::default()
        };
        for (rule, output) in &self.restricted_pool {
            if permitted[*rule] {
                supply.all.add(output.clone())?;
            }
        }
        for (id, taps, outputs) in &self.groups {
            let outputs = &outputs[usize::from(funded)];
            supply.include(*id, *taps, outputs.best(|rule| permitted[rule]))?;
        }
        Some(supply)
    }
}

#[derive(Default)]
pub(in crate::engine) struct Supply {
    pub all: Bound,
    /// What each source adds by tapping it.
    taps: BTreeMap<ObjectId, Bound>,
}

impl Supply {
    fn include(&mut self, id: ObjectId, taps: bool, output: Bound) -> Option<()> {
        if taps {
            self.taps.insert(id, output.clone());
        }
        self.all.add(output)
    }

    // CR 602.2b, 601.2h: a source tapped for an ability's cost can't also
    // tap for mana; what it adds by sacrifice alone stays counted.
    fn reserving(&self, source: ObjectId) -> Bound {
        self.taps
            .get(&source)
            .map_or_else(|| self.all.clone(), |tap| self.all.clone().without(tap))
    }

    /// CR 702.51a, 702.126a: `taps` that each pay without making mana, beside
    /// everything else but `reserved`. One permanent taps for the better.
    pub(in crate::engine) fn beside_taps(
        &self,
        reserved: Option<ObjectId>,
        taps: impl IntoIterator<Item = (ObjectId, Bound)>,
    ) -> Option<Bound> {
        let mut all = reserved.map_or_else(|| self.all.clone(), |source| self.reserving(source));
        for (id, mut pays) in taps.into_iter().filter(|(id, _)| reserved != Some(*id)) {
            if let Some(makes) = self.taps.get(&id) {
                all = all.without(makes);
                pays.join(makes.clone());
            }
            all.add(pays)?;
        }
        Some(all)
    }
}

// CR 601.2h, 602.2b: compare the quote with the most the player could
// produce. The symbols of every set of the cost's colours need that many
// mana of those colours: a surplus outside the set cannot cover them.
pub(in crate::engine) fn bound_short(
    cost: &ManaCost,
    available: &Bound,
    grave: usize,
) -> Option<bool> {
    let grave = grave.min(cost.generic.to_usize()?);
    let needed = Bound::fixed(&cost.colored, 1)?;
    let mut required = set_of(&cost.colored);
    let mut colors = required;
    // CR 107.4h: what a part's source must be is the caller's question.
    let mut parts = vec![];
    for part in cost.parts.iter().filter(|part| !part.by.colors.is_empty()) {
        let set = set_of(&Vec::from(part.by.colors));
        parts.push((set, part.amount.to_usize()?));
        colors |= set;
        // A part that accepts several types requires no particular one.
        if set.is_power_of_two() {
            required |= set;
        }
    }
    let asked = |within: usize| -> usize {
        let parts = parts.iter().filter(|(set, _)| set & !within == 0);
        needed.sets[within].units + parts.map(|(_, amount)| amount).sum::<usize>()
    };
    if cost.total().to_usize()? - grave > available.sets[FULL].units {
        return Some(true);
    }
    let mut spare = [0; FULL + 1];
    for set in (1..=FULL).filter(|set| set & !colors == 0) {
        let capacity = available.sets[set];
        let units = asked(set);
        if units > capacity.units || (required & set).count_ones() as usize > capacity.kinds {
            return Some(true);
        }
        spare[set] = capacity.units - units;
    }
    let batches = available
        .batches
        .iter()
        .filter(|b| (b.offered & colors).count_ones() > 1)
        .flat_map(|b| std::iter::repeat_n(*b, b.uses));
    Some(!fits(batches, colors, &spare, &mut 128))
}

/// CR 107.4a-b: committing a batch to one type loses its entire contribution
/// to every set missing that type. A choice outside the cost never helps more
/// than one inside it. On exhausting the search budget leave the hint open.
fn fits(
    mut batches: impl Iterator<Item = Batch> + Clone,
    colors: usize,
    spare: &[usize; FULL + 1],
    budget: &mut usize,
) -> bool {
    let Some(batch) = batches.next() else {
        return true;
    };
    let choices = batch.offered & colors;
    'choice: for color in (0..6).map(|i| 1 << i).filter(|bit| bit & choices != 0) {
        if *budget == 0 {
            return true;
        }
        *budget -= 1;
        let mut next = *spare;
        let mut set = colors ^ color;
        while set != 0 {
            if set & batch.offered != 0 {
                if next[set] < batch.units {
                    continue 'choice;
                }
                next[set] -= batch.units;
            }
            set = (set - 1) & (colors ^ color);
        }
        if fits(batches.clone(), colors, &next, budget) {
            return true;
        }
    }
    false
}

/// Separate maxima for one tap or sacrifice so each price is checked once:
/// one for unrestricted mana and one for each rule, by its index.
#[derive(Clone, Default)]
struct Outputs {
    unrestricted: Bound,
    restricted: BTreeMap<usize, Bound>,
}

impl Outputs {
    fn include(&mut self, output: Bound, rule: Option<usize>) {
        let bound = match rule {
            Some(rule) => self.restricted.entry(rule).or_default(),
            None => &mut self.unrestricted,
        };
        bound.join(output);
    }

    fn best(&self, permitted: impl Fn(usize) -> bool) -> Bound {
        let mut best = self.unrestricted.clone();
        for (&rule, output) in &self.restricted {
            if permitted(rule) {
                best.join(output.clone());
            }
        }
        best
    }
}

/// Alternatives that consume the same tap or the same sacrifice.
#[derive(Default)]
struct Alternatives {
    free: Outputs,
    /// Each price with what it buys, less how much mana, and the rule on it.
    priced: Vec<(ManaCost, (Bound, usize), Option<usize>)>,
}

impl Alternatives {
    /// `funded`: other mana than what counts pays the prices.
    fn best(&self, available: Option<&Bound>, funded: bool) -> Option<Outputs> {
        let mut best = self.free.clone();
        for (price, (output, spent), rule) in &self.priced {
            if let Some(mana) = available
                && bound_short(price, mana, 0)?
            {
                continue;
            }
            let price = if funded { 0 } else { *spent };
            best.include(output.clone().net_of(price), *rule);
        }
        Some(best)
    }
}

/// The index of `rule`, added once.
fn rule_index(rules: &mut Vec<ManaUnitRule>, rule: ManaUnitRule) -> usize {
    rules
        .iter()
        .position(|known| *known == rule)
        .unwrap_or_else(|| {
            rules.push(rule);
            rules.len() - 1
        })
}

/// The most each set of colours and all sources together could add. A
/// source counts its best tapping ability plus its best that only
/// sacrifices it, whatever rider or extra cost those have and unless a
/// condition keeps them unusable all payment ([`only_ends`]), plus
/// every use of each ability that does neither ([`uses_staying`]). A tap
/// also counts the mana triggers it could set off ([`triggered_bound`]). A
/// flexible ability counts toward every set with a colour it could make.
/// Restricted pool units and abilities (CR 106.6) stay apart by rule for
/// [`ManaCeiling::for_use`]; every purchase shares this one production
/// scan. A cost that moves counters (CR 122.1) is counted too, at its best
/// output; then no count or static that reads counters is trusted. An amount
/// that could rise is unlimited ([`UNSETTLED`]). `None` (no hint) when an
/// effect could change production during the payment in another way.
pub(in crate::engine) fn mana_ceiling(txn: &RulesTxn, player: PlayerId) -> Option<ManaCeiling> {
    let mut sources = vec![];
    for object in txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.present_on_battlefield() && o.controller == player)
    {
        sources.push((object.id, txn.current_mana_abilities(object.id).ok()?));
    }
    let counters_move = (sources.iter())
        .flat_map(|(_, abilities)| abilities)
        .any(|(_, ability)| !moves_no_counter(&ability.cost().terms));
    let places = (sources.iter())
        .flat_map(|(_, abilities)| abilities)
        .any(|(_, ability)| mana_permanents::steps_place_counters(ability));
    let mut whole = board_interference(txn, player, false, counters_move || places).ok()??;
    whole.places_counters |= (sources.iter())
        .flat_map(|(_, abilities)| abilities)
        .flat_map(|(_, ability)| &ability.cost().terms)
        .any(|term| matches!(term, CostTerm::Counters { put: true, .. }))
        || places;
    let mut holding = vec![];
    for &(id, _) in &sources {
        let object = txn.current(id).ok()?;
        if leaving_frees_mana(txn, object, &whole.holding).ok()? {
            holding.push(object);
        }
    }
    whole.holding = holding;
    let account = &txn.state.rules.players[player.0 as usize];
    let mut pool = Bound::default();
    let mut startable = Bound::default();
    let mut rules = vec![];
    let mut restricted_pool = vec![];
    for unit in &account.mana {
        let output = Bound::one_of(&[unit.kind.color], unit.amount.to_usize()?);
        startable.add(output.clone())?;
        match &unit.kind.rule {
            None => pool.add(output)?,
            Some(rule) => {
                let rule = rule_index(&mut rules, ManaUnitRule::clone(rule));
                restricted_pool.push((rule, output));
            }
        }
    }
    let mut groups = vec![];
    for (id, abilities) in sources {
        source_ceiling_groups(txn, player, id, abilities, &whole, &mut rules, &mut groups)?;
    }
    // CR 601.2h, 602.2b: mana that floats, or that the others already make,
    // starts the next ability. Two that wait for each other never start,
    // whatever else their sources make alone.
    let mut started = vec![Bound::default(); groups.len()];
    loop {
        let mut grew = false;
        for ((_, _, group), made) in groups.iter().zip(&mut started) {
            let others = startable.clone().without(made);
            // Funding must only grow. A new alternative can tighten a batch
            // constraint, so apply those only to the final payment below.
            let mut most = group.best(Some(&others), true)?.best(|_| true);
            most.batches = vec![];
            if most != *made {
                (startable, grew) = (others, true);
                startable.add(most.clone())?;
                *made = most;
            }
        }
        if !grew {
            break;
        }
    }
    let mut funds_mana = vec![false; rules.len()];
    let mut outputs = vec![];
    for ((id, taps, group), made) in groups.into_iter().zip(started) {
        if made == Bound::default() {
            continue;
        }
        if !rules.is_empty() && !group.priced.is_empty() {
            let use_on = txn.activation_mana_use(player, id);
            for (funds, rule) in funds_mana.iter_mut().zip(&rules) {
                *funds |= use_on.as_ref().map_or(true, |use_on| use_on.permits(rule));
            }
        }
        // CR 605.3a,c: exclude every alternative using this same tap or
        // sacrifice. Any other that can start may fund it, whatever the order.
        let others = Some(&startable.clone().without(&made));
        let made = [group.best(others, false)?, group.best(others, true)?];
        outputs.push((id, taps, made));
    }
    let mut ceiling = ManaCeiling {
        pool,
        restricted_pool,
        groups: outputs,
        funds_mana,
        wide: Rc::default(),
        sums: RefCell::default(),
        rules,
    };
    ceiling.wide = Rc::new(ceiling.sum(&vec![true; ceiling.rules.len()])?);
    Some(ceiling)
}

#[allow(clippy::too_many_arguments)]
fn source_ceiling_groups(
    txn: &RulesTxn,
    player: PlayerId,
    id: ObjectId,
    abilities: Vec<(mana_permanents::ManaSlot, ManaAbility)>,
    whole: &BoardProduction<'_>,
    rules: &mut Vec<ManaUnitRule>,
    groups: &mut Vec<(ObjectId, bool, Alternatives)>,
) -> Option<()> {
    // CR 602.5: a published ban outlasts this payment, unless its holder
    // can leave (below), and only an ability usable now can take it first.
    if txn.activation_forbidden(player, id, true).ok()? {
        return Some(());
    }
    let tappable = txn.source_tap_payable(player, id).ok()?;
    let mut tap = Alternatives::default();
    let mut sacrifice = Alternatives::default();
    for color in txn
        .intrinsic_choice_colors(player, id)
        .unwrap_or_default()
        .into_iter()
        .filter(|_| tappable)
    {
        let mut output = Bound::one_of(&[color], 1);
        output.add(triggered_bound(txn, player, id, &output, true, whole)?)?;
        tap.free.include(output, None);
    }
    let mut stays = vec![];
    for (slot, ability) in abilities {
        let taps_source = ability.taps_source();
        // Tapped, summoning sick or used up: unusable all payment.
        if (taps_source && !tappable)
            || ability.timing.is_some()
            || (ability.window.as_ref()).is_some_and(|w| !play_window::open(txn, player, w))
            || (txn.mana_uses_left(id, slot, &ability)).is_some_and(|left| left == 0)
            || (ability.condition.as_ref()).is_some_and(|condition| {
                only_ends(condition, whole.reads)
                    && txn.evaluate_condition(&Binder::sourced(player, Some(id)), condition)
                        == Ok(false)
            })
        {
            continue;
        }
        if !whole.holding.is_empty()
            && takes_any(txn, player, id, &ability.cost().terms, &whole.holding)?
        {
            return None;
        }
        // A step may do anything; one that only the player can judge may make
        // more mana, and any but damage or life lost may end what holds the
        // rest back.
        if ability.then.is_some() {
            let (then, steps) = mana_permanents::step_effects(ability.instructions());
            let hurts = |step: &ManaEffect| {
                matches!(step, ManaEffect::Damage { .. } | ManaEffect::Life { .. })
            };
            if then == ManaSteps::Unknown || !whole.holding.is_empty() && !steps.iter().all(hurts) {
                return None;
            }
        }
        let mut output = production_bound(txn, player, id, &ability.production, &[], whole)?;
        let mut uses = 1;
        let extra = triggered_bound(txn, player, id, &output, taps_source, whole)?;
        output.add(extra.clone())?;
        if taps_source {
            // Its tap is used once.
        } else if !ability.cost().terms.source_act(Sacrifice) {
            uses = uses_staying(txn, id, slot, &ability, whole.places_counters)
                .into_iter()
                .chain(uses_taking(
                    txn,
                    player,
                    id,
                    &ability.cost().terms,
                    whole.reads,
                ))
                .min()?;
            output = output.times(uses)?;
        }
        let rule = match &ability.spend_restriction {
            Some(rule) => Some(rule_index(
                rules,
                mana_permanents::bound_spend_rule(txn, id, rule).ok()?,
            )),
            None => None,
        };
        let group = if taps_source {
            &mut tap
        } else if ability.cost().terms.source_act(Sacrifice) {
            &mut sacrifice
        } else {
            stays.push(Alternatives::default());
            stays.last_mut()?
        };
        // CR 106.6: a rule on the source's mana is not on a trigger's.
        let mut offers = vec![(output, rule)];
        if rule.is_some() && extra != Bound::default() {
            offers.push((extra, None));
        }
        if ability.cost().base().is_none() && ability.cost().hybrid().is_empty() {
            for (output, rule) in offers {
                group.free.include(output, rule);
            }
            continue;
        }
        // CR 107.4e-f, 601.2f: price each announcement before choosing
        // the best net output. Keep gross colours: the input can differ.
        let lock = txn.mana_ability_lock(player, id, &ability).ok()?;
        for outcome in mtg_contracts::hybrid_outcomes(ability.cost().hybrid()).ok()? {
            let mut price = ability.cost().base_mana();
            for payment in outcome.payments {
                payment.add_to(&mut price);
            }
            let price = costs::locked_activation_total(price, lock.as_ref()).ok()?;
            let spent = price.total().to_usize()?.checked_mul(uses)?;
            for (output, rule) in &offers {
                (group.priced).push((price.clone(), (output.clone(), spent), *rule));
            }
        }
    }
    let once = [(true, tap), (false, sacrifice)];
    for (taps, group) in once
        .into_iter()
        .chain(stays.into_iter().map(|group| (false, group)))
    {
        if group.best(None, false)?.best(|_| true) != Bound::default() {
            groups.push((id, taps, group));
        }
    }
    Some(())
}

/// CR 605.3b, 611.3a: whether paying these costs can take one of `holders`
/// off the battlefield, which ends its statics before the next activation.
fn takes_any(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    costs: &Terms,
    holders: &[&Object],
) -> Option<bool> {
    for term in &costs.0 {
        let taken = match term {
            CostTerm::The { act, .. } if act.gives_up() => vec![source],
            CostTerm::Things(cost)
                if !cost.act.gives_up()
                    || cost.only_from(CostCardZone::Hand)
                    || cost.only_from(CostCardZone::Graveyard)
                    || cost.only_from(CostCardZone::AnyGraveyard) =>
            {
                continue;
            }
            // CR 611.3a: power may move, and with it what the cost takes.
            CostTerm::Things(cost) if cost.filters().any(|f| f.needs().stats) => return Some(true),
            CostTerm::Things(cost) => txn
                .eligible_cost_objects(player, source, cost, costs.taps_source())
                .ok()?,
            _ => continue,
        };
        if holders.iter().any(|holder| taken.contains(&holder.id)) {
            return Some(true);
        }
    }
    Some(false)
}

/// CR 119.4, 601.2g-h: whether `player` can pay `amount` life, now or, in a
/// payment that `asks_mana`, once their mana abilities have been used. Every
/// offer, announcement and hint before the payment itself reads this.
pub(in crate::engine) fn life_in_reach(
    txn: &RulesTxn,
    player: PlayerId,
    amount: &Quantity,
    asks_mana: bool,
) -> Result<bool, String> {
    Ok(txn.can_pay_life(player, amount)?
        || asks_mana && life_ceiling(txn, player)?.is_none_or(|most| *amount <= most))
}

/// CR 119.4, 119.7-8, 601.2g-h: the most life `player` could pay after using
/// the mana abilities they can activate, which can gain life or take their own
/// permanent that says they can't lose any. `None` when nothing bounds it.
pub(in crate::engine) fn life_ceiling(
    txn: &RulesTxn,
    player: PlayerId,
) -> Result<Option<Quantity>, String> {
    let bans = txn.static_rules(None, |rule| {
        matches!(
            rule,
            Rule::Cant {
                who: Whom::Players { .. },
                deed: Deed::LoseLife,
            }
        )
    })?;
    // An emblem never leaves to pay a cost.
    let holders: Vec<&Object> = (bans.into_iter())
        .filter(|held| {
            held.maker.you() == player
                && (held.rule.player())
                    .is_some_and(|who| txn.static_player(who, txn.seats(held.maker), player))
        })
        .filter_map(|held| held.maker.object())
        .collect();
    let mut banned = txn.player_restricted(player, Deed::LoseLife)?;
    let gains = !txn.player_restricted(player, Deed::GainLife)?;
    let mut most = Some(txn.state.rules.players[usize::from(player.0)].life.clone());
    for object in txn.state.rules.objects.values() {
        if !object.present_on_battlefield() || object.controller != player {
            continue;
        }
        for (slot, ability) in txn.current_mana_abilities(object.id)? {
            let gained = if gains {
                mana_permanents::life_gained(&ability)
            } else {
                vec![]
            };
            let frees = banned
                && takes_any(txn, player, object.id, &ability.cost().terms, &holders)
                    .unwrap_or(true);
            if gained.is_empty() && !frees
                || (txn.validate_new_mana_costs(player, object.id, slot)).is_err()
            {
                continue;
            }
            banned &= !frees;
            let once = ability.taps_source() || ability.cost().terms.source_act(Sacrifice);
            let uses = if once {
                Some(1)
            } else {
                txn.mana_uses_left(object.id, slot, &ability)
            };
            for amount in gained {
                most = match (most, amount, uses) {
                    (Some(mut most), Some(mut amount), Some(uses))
                        if !txn.life_gain_replaced()? =>
                    {
                        amount.multiply(&Quantity::from(i64::from(uses)));
                        most.add(&amount);
                        Some(most)
                    }
                    _ => None,
                };
            }
        }
    }
    Ok(if banned { Some(Quantity::zero()) } else { most })
}

/// CR 605.3a, 611.3a: whether mana abilities `player` uses before a cast could
/// raise the power of one of these creatures; when unsure, they could. Their
/// riders only deal damage and gain life (`kir::mana_rider`).
pub(in crate::engine) fn power_may_rise(
    txn: &RulesTxn,
    player: PlayerId,
    creatures: &[ObjectId],
) -> Result<bool, String> {
    let board = BoardReads {
        reads_pt: true,
        counters_move: true,
        ..BoardReads::default()
    };
    let moves = |effect: &StaticEffect, holder| {
        damage_moves_counters(effect)
            || static_interference(effect, holder, board, |_| true, |_| Some(())).unwrap_or(true)
    };
    let rules = &txn.state.rules;
    for emblem in rules.emblems.iter().filter(|e| e.source.face().is_some()) {
        let (_, statics) = txn.emblem_abilities(emblem)?;
        if statics.iter().any(|s| moves(&s.effect, Holder::Stays)) {
            return Ok(true);
        }
    }
    let lasts = |effect| matches!(effect_end(txn, player, effect, true), EffectEnd::Never);
    if !rules.effects.iter().all(lasts) {
        return Ok(true);
    }
    for object in (rules.objects.values()).filter(|o| o.present_on_battlefield()) {
        let own = object.controller == player;
        let moved = |ability: &ManaAbility| {
            !moves_no_counter(&ability.cost().terms)
                || mana_permanents::steps_place_counters(ability)
                || mana_permanents::step_effects(ability.instructions()).0 == ManaSteps::Unknown
        };
        if own && (txn.current_mana_abilities(object.id)?.iter()).any(|(_, ability)| moved(ability))
        {
            return Ok(true);
        }
        // CR 604.3a: what defines its own size functions in every zone.
        let statics = txn.statics_in(object, FunctioningZone::Battlefield)?;
        for effect in statics.chain(txn.statics_in(object, FunctioningZone::Any)?) {
            let apart = !creatures.contains(&object.id)
                && (matches!(effect, StaticEffect::DefinePowerToughness { .. })
                    || own_change(effect, true).is_some());
            if !apart && (moves(effect, Holder::Bound) || own && holds_power_down(effect)) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether others could have more power once this static's holder leaves.
fn holds_power_down(effect: &StaticEffect) -> bool {
    let StaticEffect::Continuous(Lasting { changes, .. }) = effect else {
        return false;
    };
    changes.iter().any(|change| match change {
        Change::PowerToughness { power, .. } => power.as_fixed().is_none_or(|n| n.is_negative()),
        Change::SetPowerToughness { .. }
        | Change::SwitchPowerToughness
        | Change::RemoveAllAbilities
        | Change::Copy { .. } => true,
        _ => false,
    })
}

/// CR 602.5b, 122.1: how often a payment could use an ability that neither
/// taps nor sacrifices its source: as often as its limit still allows, and
/// while the counters it removes last. `None` when nothing bounds it.
pub(in crate::engine) fn uses_staying(
    txn: &RulesTxn,
    source: ObjectId,
    slot: mana_permanents::ManaSlot,
    ability: &ManaAbility,
    places_counters: bool,
) -> Option<usize> {
    let limit = (txn.mana_uses_left(source, slot, ability)).map(|left| left as usize);
    let paid = (ability.cost().terms.removed_counters())
        .filter(|_| !places_counters)
        .and_then(|(kind, n)| {
            let left = txn.current(source).ok()?.counter_count(kind);
            left.to_usize()?.checked_div(n.least().to_usize()?)
        });
    match (limit, paid) {
        (Some(limit), Some(paid)) => Some(paid.min(limit)),
        (limit, paid) => limit.or(paid),
    }
}

/// CR 118.3: how often a payment could tap or sacrifice what `costs` take
/// besides their source. `None` when that isn't bounded or may still grow.
fn uses_taking(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    costs: &Terms,
    board: BoardReads,
) -> Option<usize> {
    let cost = costs.things()?;
    if !matches!(cost.act, Tap | Sacrifice) || !cost.filters().all(|f| shrinks_only(f, board)) {
        return None;
    }
    let there = txn.eligible_cost_objects(player, source, cost, costs.taps_source());
    (there.ok()?.len()).checked_div(cost.n.fixed()?.to_usize()?)
}

/// CR 605.1b, 106.12a: the most every mana trigger together could add to one
/// activation of `source` that makes `output`, a tap of it if `taps`. A trigger is left out only when no
/// payment could make it match.
fn triggered_bound(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    output: &Bound,
    taps: bool,
    board: &BoardProduction,
) -> Option<Bound> {
    let mut sum = Bound::default();
    if board.triggers.is_empty() {
        return Some(sum);
    }
    let object = txn.current(source).ok()?;
    let facts = txn.object_facts(object);
    // A static that changes the source can leave with a sacrifice, so what
    // it is without one counts too.
    let printed = &txn.copiable_definition(source).ok()?.characteristics;
    for &(holder, ability) in &board.triggers {
        let (recipient, production) = ability.immediate_mana_output()?;
        let tap = ability.condition.event()?.happening()?;
        if tap.act != EventAct::TapsForMana {
            return None;
        }
        let (filter, activator) = (tap.thing(), tap.who.as_ref()?);
        let (produced, any_ability) = tap.production();
        let view = txn.seats(holder);
        let named = match produced {
            None => true,
            Some(ProducedType::Is { color }) => output.makes(*color),
            Some(ProducedType::Chosen { of }) => (of.answer_link())
                .and_then(|link| txn.kept(holder).value(link)?.color())
                .is_none_or(|color| output.makes(color)),
        };
        // Every other recipient is the player who taps their own source.
        if !named
            || !(taps || any_ability)
            || !player_in(activator, Some(player), view)
            || recipient.is_you() && holder.controller != player
        {
            continue;
        }
        let stable = tap_stable(filter, board.reads.counters_move);
        let matches = filter.0.iter().all(|atom| match atom {
            Atom::Is {
                object: Ref::AttachedTo,
            } => holder.attached_to == Some(AttachmentHost::Object(source)),
            Atom::Is {
                object: Ref::Source,
            } => holder.id == source,
            atom => {
                !stable
                    || matches_atom(&facts, view, atom) != Tri::No
                    || matches_atom(&CharacteristicsFacts(printed), view, atom) == Tri::Yes
            }
        });
        if !matches {
            continue;
        }
        let types: Vec<_> = (WUBRG.into_iter().chain([Color::C]))
            .filter(|&color| output.makes(color))
            .collect();
        let production = production.bind_color(|link| txn.kept(holder).value(link).cloned());
        sum.add(production_bound(
            txn,
            player,
            source,
            &production,
            &types,
            board,
        )?)?;
    }
    Some(sum)
}

/// More than any payment takes, for a count the payment may raise.
const UNSETTLED: usize = u32::MAX as usize;

/// The most one activation of `production` could add during the payment. What
/// may rise is as much, or any color, as it could be. `produced` are the types
/// the production it answers could add.
fn production_bound(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    production: &ManaProduction,
    produced: &[Color],
    board: &BoardProduction,
) -> Option<Bound> {
    let mut bound = Bound::default();
    for option in production.branches().flat_map(|branch| &branch.options) {
        let mut sum = Bound::default();
        for output in option {
            sum.add(output_bound(txn, player, source, output, produced, board)?)?;
        }
        bound.join(sum);
    }
    Some(bound)
}

fn output_bound(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    output: &ManaOutput,
    produced: &[Color],
    board: &BoardProduction,
) -> Option<Bound> {
    let reads = board.reads;
    let count = match output.amount.as_fixed() {
        Some(n) => n.to_usize()?,
        None if only_falls(&output.amount, reads) => Binder::sourced(player, Some(source))
            .amount(txn, &output.amount)
            .ok()?
            .to_usize()?,
        None => UNSETTLED,
    };
    let now = || {
        let one = ManaOutput {
            amount: Amount::fixed(1),
            ..output.clone()
        };
        txn.mana_colors(player, &ManaProduction::of([one]), Some(source))
            .ok()
    };
    let colors = match &output.colors {
        ManaColors::Listed { colors } => colors.clone(),
        ManaColors::Chosen { .. } => WUBRG.to_vec(),
        ManaColors::Produced {} => produced.to_vec(),
        ManaColors::CouldProduce { .. } if board.lands_read_pt => {
            WUBRG.into_iter().chain([Color::C]).collect()
        }
        // A placed counter, a size or a creature that stops being one could
        // add a member, so a set that isn't read the same either way counts
        // as every colour.
        ManaColors::Among { set } => {
            let steady = match set {
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } => {
                    (tap_stable(filter, true) || !reads.counters_move)
                        && !(reads.creatures_stop && admits_noncreature(filter))
                }
                // CR 701.21a: a sacrificed card can join a graveyard.
                _ => false,
            };
            if !steady || set_reads_pt(set) {
                WUBRG.to_vec()
            } else {
                now()?
            }
        }
        // CR 903.4f, 106.7: no colours, no mana.
        ManaColors::Commander {} | ManaColors::CouldProduce { .. } => now()?,
    };
    match output.split {
        ManaSplit::Each => Bound::fixed(&colors, count),
        ManaSplit::One => Some(Bound::one_of(&colors, count)),
        // Each unit can make its own choice. Allowing repeats for Different
        // can only overestimate what the player could produce.
        ManaSplit::Combination | ManaSplit::Different => Bound::one_of(&colors, 1).times(count),
    }
}

/// A number that tapping or sacrificing can only lower.
fn only_falls(amount: &Amount, board: BoardReads) -> bool {
    let falls = |ask: Ask<'_>| match ask {
        Ask::Things {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
            fact: OfThings::Number,
        } => shrinks_only(filter, board),
        Ask::Thing {
            object: Ref::Source,
            fact: OfThing::Counters(_),
        } => !board.counters_move,
        Ask::Player {
            who: PlayerExpr::Where {
                players, condition, ..
            },
            fact: OfPlayer::Number,
        } => players.is_opponents_of_you() && only_ends(condition, board),
        // One of the opponents counted above. A payer's mana abilities give
        // them no counters ([`ManaSteps`]), unless damage goes elsewhere.
        Ask::Player {
            who: PlayerExpr::Is {
                who: Ref::BoundVar { .. },
            },
            fact: OfPlayer::Counters,
        } => !board.counters_move,
        // CR 700.5: no payment adds a permanent with a mana cost.
        Ask::Player {
            fact: OfPlayer::Devotion(_),
            ..
        } => true,
        Ask::Things { .. }
        | Ask::Thing { .. }
        | Ask::Player { .. }
        | Ask::Past { .. }
        | Ask::Held(_) => false,
    };
    match amount.row() {
        Row::Fixed(_) => true,
        Row::Leaf(ask) => falls(ask),
        Row::Math(Math::Times(factor)) if factor.is_negative() => false,
        // What is taken away may fall too.
        Row::Math(Math::Difference | Math::Among(_)) => false,
        Row::Math(Math::Times(_) | Math::Fraction | Math::Sum(_) | Math::GreaterOf(_)) => {
            amount.parts().all(|part| only_falls(part, board))
        }
    }
}

/// CR 602.5, 605.3a: whether a payment can only end `condition`: false as it
/// starts, it stays false.
fn only_ends(condition: &Cond, board: BoardReads) -> bool {
    match condition {
        Cond::All { conditions } => conditions.iter().all(|c| only_ends(c, board)),
        Cond::Exists {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
        } => shrinks_only(filter, board),
        Cond::Compare {
            left,
            cmp: Cmp::AtLeast,
            right: Amount::Fixed { .. },
        } => only_falls(left, board),
        // CR 400.7: it is a new object each time it enters.
        condition => {
            *condition == Cond::source_entered()
                || cond_stable(condition, board.counters_move, &|_: &Pred| true)
        }
    }
}

/// Whether tapping or sacrificing can only take permanents from what `filter`
/// matches.
fn shrinks_only(filter: &Pred, board: BoardReads) -> bool {
    tap_stable(filter, board.counters_move)
        && !filter.needs().stats
        && !(board.creatures_stop && admits_noncreature(filter))
}

const WUBRG: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];
