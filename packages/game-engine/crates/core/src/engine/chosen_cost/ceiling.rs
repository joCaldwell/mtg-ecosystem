//! CR 106.1, 601.2g-h, 605.3a: the most mana a player could make for one
//! payment. An upper bound for viewer hints only: it may count mana that
//! can't all be made together, never less than can.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::production::{
    BoardReads, Holder, admits_noncreature, damage_moves_counters, gives_mana_from_graveyard,
    moves_no_counter, own_change, pred_reads_pt, set_reads_pt, static_interference, tap_stable,
};
use crate::query::{CharacteristicsFacts, PlayerView, Tri, matches_atom, player_in};
use mana::{BoardProduction, board_interference};
use mtg_contracts::CostTerm;
use mtg_contracts::kir::{
    Amount, Atom, Change, EventPattern, Lasting, Node, PlayerAction, PlayerRestriction,
    ProducedType, Ref, SetExpr, StaticEffect, StaticRule, Until, Verb, ZoneExpr,
};
use payments::ManaUse;
use std::{cell::RefCell, rc::Rc};

/// The most mana that could pay for the symbols of each set of the six
/// kinds (CR 106.1), indexed by the set's bit mask; the full set's entry
/// also bounds the whole cost. A source counts once in a set, however many
/// of its kinds it offers, so kinds that rely on one source are seen to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::engine) struct Bound([usize; 1 << 6]);

impl Default for Bound {
    fn default() -> Self {
        Self([0; 1 << 6])
    }
}

/// The set of every kind.
const FULL: usize = (1 << 6) - 1;

fn set_of(colors: &[Color]) -> usize {
    (colors.iter()).fold(0, |set, &color| set | 1 << color as usize)
}

impl Bound {
    /// `n` mana, each of any one of `colors`.
    fn any_of(colors: &[Color], n: usize) -> Self {
        let offered = set_of(colors);
        Self(std::array::from_fn(|set| {
            n * usize::from(set & offered != 0)
        }))
    }

    /// This output made `n` times.
    fn times(mut self, n: usize) -> Option<Self> {
        for made in &mut self.0 {
            *made = made.checked_mul(n)?;
        }
        Some(self)
    }

    /// Whether some of it could be of `color`.
    fn makes(&self, color: Color) -> bool {
        self.0[set_of(&[color])] > 0
    }

    /// Exactly `symbols`, `n` times over.
    fn fixed(symbols: &[Color], n: usize) -> Option<Self> {
        let mut bound = Self::default();
        for &color in symbols {
            bound.add(Self::any_of(&[color], n))?;
        }
        Some(bound)
    }

    /// CR 702.51a, 702.126a: one tap that pays for a symbol of `colors` or
    /// for generic mana.
    pub(in crate::engine) fn tap(colors: &[Color]) -> Self {
        let mut bound = Self::any_of(colors, 1);
        bound.0[FULL] = 1;
        bound
    }

    /// This output once `price` of the whole is spent on it. Only the total
    /// is net: the input can be of other colours.
    fn net_of(mut self, price: usize) -> Self {
        self.0[FULL] = self.0[FULL].saturating_sub(price);
        self
    }

    /// The larger of two alternatives, per set.
    fn join(&mut self, other: Self) {
        for (max, n) in self.0.iter_mut().zip(other.0) {
            *max = (*max).max(n);
        }
    }

    pub(in crate::engine) fn add(&mut self, other: Self) -> Option<()> {
        for (sum, n) in self.0.iter_mut().zip(other.0) {
            *sum = sum.checked_add(n)?;
        }
        Some(())
    }

    /// This sum without `part`, which was added to it.
    fn without(mut self, part: Self) -> Self {
        for (sum, n) in self.0.iter_mut().zip(part.0) {
            *sum -= n;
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
    /// it is the tap.
    groups: Vec<(ObjectId, bool, Outputs)>,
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
        // CR 605.3a: mana this purchase can't spend might still fund a
        // filter whose output it can. That net output then understates the
        // gain, so keep the wide bound.
        if permitted
            .iter()
            .zip(&self.funds_mana)
            .any(|(permitted, funds)| *funds && !permitted)
        {
            return None;
        }
        if let Some(sum) = self.sums.borrow().get(&permitted) {
            return Some(sum.clone());
        }
        let sum = Rc::new(self.sum(&permitted)?);
        self.sums.borrow_mut().insert(permitted, sum.clone());
        Some(sum)
    }

    fn sum(&self, permitted: &[bool]) -> Option<Supply> {
        let mut supply = Supply {
            all: self.pool,
            ..Supply::default()
        };
        for &(rule, output) in &self.restricted_pool {
            if permitted[rule] {
                supply.all.add(output)?;
            }
        }
        for (id, taps, outputs) in &self.groups {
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
            self.taps.insert(id, output);
        }
        self.all.add(output)
    }

    // CR 602.2b, 601.2h: a source tapped for an ability's cost can't also
    // tap for mana; what it adds by sacrifice alone stays counted.
    pub(in crate::engine) fn reserving(&self, source: ObjectId) -> Bound {
        self.taps
            .get(&source)
            .map_or(self.all, |&tap| self.all.without(tap))
    }
}

// CR 601.2h, 602.2b: compare the quote with the most the player could
// produce. The symbols of every set of the cost's colours need that many
// mana of those colours: a surplus outside the set cannot cover them.
pub(in crate::engine) fn bound_short(
    cost: &ManaCost,
    available: Bound,
    grave: usize,
) -> Option<bool> {
    let generic = cost.generic.to_usize()?.saturating_sub(grave);
    let needed = Bound::fixed(&cost.colored, 1)?;
    let colors = set_of(&cost.colored);
    Some(
        generic.saturating_add(cost.colored.len()) > available.0[FULL]
            || (1..=FULL)
                .filter(|set| set & !colors == 0)
                .any(|set| needed.0[set] > available.0[set]),
    )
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
        let mut best = self.unrestricted;
        for (&rule, &output) in &self.restricted {
            if permitted(rule) {
                best.join(output);
            }
        }
        best
    }
}

/// Alternatives that consume the same tap or the same sacrifice.
#[derive(Default)]
struct Alternatives {
    free: Outputs,
    priced: Vec<(ManaCost, Bound, Option<usize>)>,
}

impl Alternatives {
    fn best(&self, available: Option<Bound>) -> Option<Outputs> {
        let mut best = self.free.clone();
        for (price, output, rule) in &self.priced {
            if let Some(mana) = available
                && bound_short(price, mana, 0)?
            {
                continue;
            }
            best.include(*output, *rule);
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
/// sacrifices it, whatever condition, rider or extra cost those have, plus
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
        .any(|(_, ability)| !moves_no_counter(&ability.costs));
    let mut whole = board_interference(txn, false, counters_move).ok()??;
    whole.places_counters |= (sources.iter())
        .flat_map(|(_, abilities)| abilities)
        .flat_map(|(_, ability)| &ability.costs.0)
        .any(|term| matches!(term, CostTerm::PlaceCounters { .. }));
    whole.holding.retain(|object| object.controller == player);
    // One that gives more from the graveyard holds it back until it leaves.
    for &(id, _) in &sources {
        let object = txn.current(id).ok()?;
        for card in object.components() {
            if gives_mana_from_graveyard(txn.physical_definition(card.card).ok()?) {
                whole.holding.push(object);
            }
        }
    }
    let account = &txn.state.rules.players[player.0 as usize];
    let mut pool = Bound::default();
    for (&color, amount) in &account.mana {
        let n = amount.to_usize()?;
        pool.add(Bound::any_of(&[color], n))?;
    }
    let mut optimistic = pool;
    let mut rules = vec![];
    let mut restricted_pool = vec![];
    for unit_in_pool in &account.restricted_mana {
        let n = unit_in_pool.amount.to_usize()?;
        let output = Bound::any_of(&[unit_in_pool.color], n);
        optimistic.add(output)?;
        let rule = rule_index(&mut rules, unit_in_pool.restriction.clone());
        restricted_pool.push((rule, output));
    }
    let mut groups = vec![];
    for (id, abilities) in sources {
        source_ceiling_groups(
            txn,
            player,
            id,
            abilities,
            &whole,
            &mut rules,
            &mut optimistic,
            &mut groups,
        )?;
    }
    let mut funds_mana = vec![false; rules.len()];
    let mut outputs = vec![];
    for (id, taps, group, best) in groups {
        if !rules.is_empty() && !group.priced.is_empty() {
            let use_on = txn.activation_mana_use(id, None);
            for (funds, rule) in funds_mana.iter_mut().zip(&rules) {
                *funds |= use_on.as_ref().map_or(true, |use_on| use_on.permits(rule));
            }
        }
        // CR 605.3a,c: exclude every alternative using this same tap or
        // sacrifice. Other priced sources may fund it, even cyclically here:
        // the ceiling deliberately makes no assumptions about activation order.
        outputs.push((id, taps, group.best(Some(optimistic.without(best)))?));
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
    optimistic: &mut Bound,
    groups: &mut Vec<(ObjectId, bool, Alternatives, Bound)>,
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
        let mut output = Bound::any_of(&[color], 1);
        output.add(triggered_bound(txn, player, id, output, whole)?)?;
        tap.free.include(output, None);
    }
    let mut stays = vec![];
    for (slot, ability) in abilities {
        let taps_source = ability.taps_source();
        // Tapped, summoning sick or used up: unusable all payment.
        if (taps_source && !tappable)
            || (ability.limit.is_some()
                && (slot.printed().is_none() || txn.mana_slot_used(id, slot)))
        {
            continue;
        }
        if !whole.holding.is_empty() && takes_any(txn, player, id, &ability.costs, &whole.holding)?
        {
            return None;
        }
        let mut output = production_bound(txn, player, id, &ability.production, whole)?;
        let mut extra = Bound::default();
        let mut uses = 1;
        if taps_source {
            extra = triggered_bound(txn, player, id, output, whole)?;
            output.add(extra)?;
        } else if !ability.costs.has_source_object_cost(Sacrifice) {
            uses = uses_staying(txn, id, &ability, whole.places_counters)?;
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
        } else if ability.costs.has_source_object_cost(Sacrifice) {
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
        if ability.costs.mana().is_none() && ability.hybrid_mana.is_empty() {
            for (output, rule) in offers {
                group.free.include(output, rule);
            }
            continue;
        }
        // CR 107.4e-f, 601.2f: price each announcement before choosing
        // the best net output. Keep gross colours: the input can differ.
        let lock = txn.mana_ability_lock(player, id, &ability).ok()?;
        for outcome in mtg_contracts::hybrid_outcomes(&ability.hybrid_mana).ok()? {
            let mut price = ability.costs.fixed_mana();
            for payment in outcome.payments {
                payment.add_to(&mut price);
            }
            let price = costs::locked_activation_total(price, lock.as_ref()).ok()?;
            let amount = price.generic.to_usize()?.checked_add(price.colored.len())?;
            let spent = amount.checked_mul(uses)?;
            for &(output, rule) in &offers {
                (group.priced).push((price.clone(), output.net_of(spent), rule));
            }
        }
    }
    let once = [(true, tap), (false, sacrifice)];
    for (taps, group) in once
        .into_iter()
        .chain(stays.into_iter().map(|group| (false, group)))
    {
        let best = group.best(None)?.best(|_| true);
        if best != Bound::default() {
            optimistic.add(best)?;
            groups.push((id, taps, group, best));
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
    costs: &ActivationCost,
    holders: &[&Object],
) -> Option<bool> {
    for term in &costs.0 {
        let CostTerm::Object { cost } = term else {
            continue;
        };
        let taken = match cost {
            ObjectCost::Source { .. } => vec![source],
            ObjectCost::Chosen(cost) if !matches!(cost.action, Sacrifice | ReturnToHand) => {
                continue;
            }
            // CR 611.3a: power may move, and with it what the cost takes.
            ObjectCost::Chosen(cost) if pred_reads_pt(&cost.filter) => return Some(true),
            ObjectCost::Chosen(cost) => txn
                .eligible_cost_objects(player, source, cost, costs.taps_source(), true)
                .ok()?,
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
    let bans = effects::live_battlefield_rules(txn, None, |rule| {
        matches!(rule, StaticRule::PlayerRestriction(_))
    })?;
    let holders: Vec<&Object> = (bans.into_iter())
        .filter(|(source, rule)| {
            source.controller == player
                && matches!(rule, StaticRule::PlayerRestriction(PlayerRestriction {
                    player: who,
                    action: PlayerAction::LoseLife,
                }) if txn.static_player(who, player, player))
        })
        .map(|(source, _)| source)
        .collect();
    let mut banned = txn.player_restricted(player, PlayerAction::LoseLife)?;
    let gains = !txn.player_restricted(player, PlayerAction::GainLife)?;
    let mut most = Some(txn.state.rules.players[usize::from(player.0)].life.clone());
    for object in txn.state.rules.objects.values() {
        if !object.present_on_battlefield() || object.controller != player {
            continue;
        }
        for (slot, ability) in txn.current_mana_abilities(object.id)? {
            let gained: Vec<_> = (ability.riders.iter())
                .filter_map(|rider| match rider {
                    Node::Do(Verb::GainLife { amount, .. }) if gains => Some(amount.as_fixed()),
                    _ => None,
                })
                .collect();
            let frees = banned
                && takes_any(txn, player, object.id, &ability.costs, &holders).unwrap_or(true);
            if gained.is_empty() && !frees
                || (txn.validate_permanent_mana_costs(player, object.id, slot)).is_err()
            {
                continue;
            }
            banned &= !frees;
            let once = ability.taps_source() || ability.costs.has_source_object_cost(Sacrifice);
            for amount in gained {
                most = match (most, amount) {
                    (Some(mut most), Some(amount)) if once && !txn.life_gain_replaced()? => {
                        most.add(amount);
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
    if (rules.effects.iter()).any(|e| matches!(e.duration.until, Until::AsLongAs { .. })) {
        return Ok(true);
    }
    for object in (rules.objects.values()).filter(|o| o.present_on_battlefield()) {
        let own = object.controller == player;
        if own
            && (txn.current_mana_abilities(object.id)?.iter())
                .any(|(_, ability)| !moves_no_counter(&ability.costs))
        {
            return Ok(true);
        }
        // CR 604.3a: what defines its own size functions in every zone.
        let statics = txn.static_abilities_in(object, FunctioningZone::Battlefield)?;
        for effect in statics.chain(txn.static_abilities_in(object, FunctioningZone::Any)?) {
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
/// taps nor sacrifices its source: once if limited to once a turn, else
/// while the counters it removes last. `None` when nothing bounds it.
fn uses_staying(
    txn: &RulesTxn,
    source: ObjectId,
    ability: &ManaAbility,
    places_counters: bool,
) -> Option<usize> {
    let limit = ability.limit.map(|limit| limit.uses() as usize);
    let paid = (ability.costs.removed_counters())
        .filter(|_| !places_counters)
        .and_then(|cost| {
            let left = txn.current(source).ok()?.counter_count(&cost.kind);
            left.to_usize()?
                .checked_div(cost.amount.minimum().to_usize()?)
        });
    match (limit, paid) {
        (Some(limit), Some(paid)) => Some(paid.min(limit)),
        (limit, paid) => limit.or(paid),
    }
}

/// CR 605.1b, 106.12a: the most every mana trigger together could add to one
/// tap of `source` that makes `output`. A trigger is left out only when no
/// payment could make it match.
fn triggered_bound(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    output: Bound,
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
        let Some(EventPattern::BecomesTapped {
            object: filter,
            activator: Some(activator),
            produced,
            ..
        }) = ability.condition.event()
        else {
            return None;
        };
        let view = PlayerView {
            you: holder.controller,
            enchanted_player: holder.attached_to.and_then(AttachmentHost::player),
        };
        let chosen = (holder.entry_selection.as_ref()).and_then(EntrySelection::color);
        let named = match produced {
            None => true,
            Some(ProducedType::Is { color }) => output.makes(*color),
            Some(ProducedType::SourceChosen {}) => chosen.is_none_or(|color| output.makes(color)),
        };
        // Every other recipient is the player who taps their own source.
        if !named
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
        sum.add(match production.bind_color(chosen) {
            ManaProduction::EventProducedType {} => {
                let types: Vec<_> = (WUBRG.into_iter().chain([Color::C]))
                    .filter(|&color| output.makes(color))
                    .collect();
                Bound::any_of(&types, 1)
            }
            production => production_bound(txn, player, source, &production, board)?,
        })?;
    }
    Some(sum)
}

/// More than any payment takes, for a count the payment may raise.
const UNSETTLED: usize = u32::MAX as usize;

/// The most one activation of `production` could add during the payment. What
/// may rise is as much, or any color, as it could be.
fn production_bound(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    production: &ManaProduction,
    board: &BoardProduction,
) -> Option<Bound> {
    let reads = board.reads;
    let count = |amount: &Amount| match amount.as_fixed() {
        Some(n) => n.to_usize(),
        None if lowers_only(amount, reads) => txn
            .immediate_mana_count(player, Some(source), amount)
            .ok()?
            .to_usize(),
        None => Some(UNSETTLED),
    };
    // An unlisted choice may be any colour.
    let any = |colors: &[Color]| {
        if colors.is_empty() {
            WUBRG.to_vec()
        } else {
            colors.to_vec()
        }
    };
    Some(match production {
        ManaProduction::Fixed { symbols } => Bound::fixed(symbols, 1)?,
        ManaProduction::Bundles { options } => {
            let mut bound = Bound::default();
            for option in options {
                bound.join(Bound::fixed(option, 1)?);
            }
            bound
        }
        ManaProduction::Repeated { symbols, count: n } => Bound::fixed(symbols, count(n)?)?,
        ManaProduction::Combination { colors, count: n } => Bound::any_of(&any(colors), count(n)?),
        ManaProduction::Choose { colors, amount, .. } => {
            Bound::any_of(&any(colors), count(amount)?)
        }
        ManaProduction::AnyColor | ManaProduction::SourceChosenColor => Bound::any_of(&WUBRG, 1),
        ManaProduction::LandsCouldProduce { .. } if board.lands_read_pt => Bound::any_of(
            &[Color::W, Color::U, Color::B, Color::R, Color::G, Color::C],
            1,
        ),
        // CR 903.4f, 106.7: no colours, no mana.
        ManaProduction::CommanderColor | ManaProduction::LandsCouldProduce { .. } => {
            Bound::any_of(&txn.mana_colors(player, production, Some(source)).ok()?, 1)
        }
        // One mana of each colour in the set (CAP-272 resolves it from the
        // full state). A placed counter or a size could add a member, so a
        // set that isn't read the same either way counts as every colour.
        ManaProduction::EachColorAmong { set } => {
            let steady =
                matches!(set, SetExpr::Matching { filter, .. } if tap_stable(filter, true));
            let may_grow = reads.creatures_stop
                && !matches!(set, SetExpr::Matching { filter, .. } if !admits_noncreature(filter));
            if reads.counters_move && !steady || may_grow || set_reads_pt(set) {
                return Bound::fixed(&WUBRG, 1);
            }
            Bound::fixed(&txn.mana_colors(player, production, Some(source)).ok()?, 1)?
        }
        // CR 700.5: one colour, as many as the devotion to it.
        ManaProduction::ChooseDevotion {} => {
            let mut bound = Bound::default();
            for color in WUBRG {
                let n = txn.devotion(player, &[color]).ok()?.to_usize()?;
                bound.join(Bound::any_of(&[color], n));
            }
            bound
        }
        ManaProduction::Instead {
            original,
            replacement,
            ..
        } => {
            let mut bound = production_bound(txn, player, source, original, board)?;
            bound.join(production_bound(txn, player, source, replacement, board)?);
            bound
        }
        ManaProduction::EventProducedType {} => return None,
    })
}

/// A count that tapping or sacrificing can only lower.
fn lowers_only(amount: &Amount, board: BoardReads) -> bool {
    match amount {
        Amount::Fixed { .. } => true,
        Amount::Count {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
        } => {
            tap_stable(filter, board.counters_move)
                && !pred_reads_pt(filter)
                && !(board.creatures_stop && admits_noncreature(filter))
        }
        Amount::CountersOn {
            object: Ref::Source,
            ..
        } => !board.counters_move,
        Amount::Times { of, .. } => lowers_only(of, board),
        _ => false,
    }
}

const WUBRG: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];
