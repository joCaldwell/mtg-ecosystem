//! CR 106.1, 601.2g-h, 605.3a: the most mana a player could make for one
//! payment. An upper bound for viewer hints only: it may count mana that
//! can't all be made together, never less than can.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::production::{BoardReads, moves_no_counter, pred_reads_pt, tap_stable};
use mana::board_interference;
use mtg_contracts::kir::{Amount, Ref, SetExpr, ZoneExpr};
use payments::ManaUse;
use std::{cell::RefCell, rc::Rc};

type Bound = (usize, [usize; 6]);

/// CR 106.6: what each source could add, kept apart by the rule on where
/// its mana may be spent, so each purchase counts only what it may use.
pub(in crate::engine) struct ManaCeiling {
    pool: Bound,
    restricted_pool: Vec<(usize, Bound)>,
    /// One row per tap or sacrifice; true when it is the tap.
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
                add(&mut supply.all, output)?;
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
        add(&mut self.all, output)
    }

    // CR 602.2b, 601.2h: a source tapped for an ability's cost can't also
    // tap for mana; what it adds by sacrifice alone stays counted.
    pub(in crate::engine) fn reserving(&self, source: ObjectId) -> Bound {
        self.taps
            .get(&source)
            .map_or(self.all, |&tap| without(self.all, tap))
    }
}

fn without(mut all: Bound, (total, colors): Bound) -> Bound {
    all.0 -= total;
    for (available, n) in all.1.iter_mut().zip(colors) {
        *available -= n;
    }
    all
}

// CR 601.2h, 602.2b: compare the quote with the most the player could
// produce. A surplus in one colour cannot cover another colour's deficit.
pub(in crate::engine) fn bound_short(
    cost: &ManaCost,
    (total, mut colors): Bound,
    grave: usize,
) -> Option<bool> {
    let generic = cost.generic.to_usize()?.saturating_sub(grave);
    Some(
        generic.saturating_add(cost.colored.len()) > total
            || cost.colored.iter().any(|c| {
                let n = &mut colors[*c as usize];
                if *n == 0 {
                    return true;
                }
                *n -= 1;
                false
            }),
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
        join(bound, output);
    }

    fn best(&self, permitted: impl Fn(usize) -> bool) -> Bound {
        let mut best = self.unrestricted;
        for (&rule, &output) in &self.restricted {
            if permitted(rule) {
                join(&mut best, output);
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

/// The most each colour and all sources together could add. A source
/// counts its best tapping ability plus its best that only sacrifices it,
/// whatever condition, rider or extra cost those have. A flexible ability
/// counts toward every colour it could make. Restricted pool units and
/// abilities (CR 106.6) stay apart by rule for [`ManaCeiling::for_use`];
/// every purchase shares this one production scan. A cost that
/// moves counters (CR 122.1) is counted too, at its best output; then no
/// count or static that reads counters is trusted. `None` (no hint) when
/// production could rise during the payment or isn't bounded.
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
    let board = board_interference(txn, false, counters_move).ok()??;
    let account = &txn.state.rules.players[player.0 as usize];
    let mut pool = Bound::default();
    for (&color, amount) in &account.mana {
        let n = amount.to_usize()?;
        add(&mut pool, (n, unit(color, n)))?;
    }
    let mut optimistic = pool;
    let mut rules = vec![];
    let mut restricted_pool = vec![];
    for unit_in_pool in &account.restricted_mana {
        let n = unit_in_pool.amount.to_usize()?;
        let output = (n, unit(unit_in_pool.color, n));
        add(&mut optimistic, output)?;
        let rule = rule_index(&mut rules, unit_in_pool.restriction.clone());
        restricted_pool.push((rule, output));
    }
    let mut groups = vec![];
    for (id, abilities) in sources {
        // CR 602.5: a published ban outlasts this payment.
        if txn.activation_forbidden(player, id, true).ok()? {
            continue;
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
            tap.free.include((1, unit(color, 1)), None);
        }
        for (slot, ability) in abilities {
            let taps_source = ability.taps_source();
            if !taps_source && !ability.costs.has_source_object_cost(Sacrifice) {
                return None;
            }
            // Tapped, summoning sick or used up: unusable all payment.
            if (taps_source && !tappable)
                || (ability.restriction.is_some()
                    && (slot.printed().is_none() || txn.mana_slot_used(id, slot)))
            {
                continue;
            }
            let output = production_bound(txn, player, id, &ability.production, board)?;
            let rule = match &ability.spend_restriction {
                Some(rule) => Some(rule_index(
                    &mut rules,
                    mana_permanents::bound_spend_rule(txn, id, rule).ok()?,
                )),
                None => None,
            };
            let group = if taps_source {
                &mut tap
            } else {
                &mut sacrifice
            };
            if ability.costs.mana().is_none() && ability.hybrid_mana.is_empty() {
                group.free.include(output, rule);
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
                group
                    .priced
                    .push((price, (output.0.saturating_sub(amount), output.1), rule));
            }
        }
        for (taps, group) in [(true, tap), (false, sacrifice)] {
            let best = group.best(None)?.best(|_| true);
            if best != Bound::default() {
                add(&mut optimistic, best)?;
                groups.push((id, taps, group, best));
            }
        }
    }
    // CR 605.3a,c: exclude every alternative using this same tap or
    // sacrifice. Other priced sources may fund it, even cyclically here:
    // the ceiling deliberately makes no assumptions about activation order.
    let mut funds_mana = vec![false; rules.len()];
    let mut outputs = vec![];
    for (id, taps, group, best) in groups {
        // CR 605.3a,c: exclude every alternative using this same tap or
        // sacrifice. Other priced sources may fund it, even cyclically here:
        // the ceiling deliberately makes no assumptions about activation order.
        if !rules.is_empty() && !group.priced.is_empty() {
            let use_on = txn.activation_mana_use(id, None);
            for (funds, rule) in funds_mana.iter_mut().zip(&rules) {
                *funds |= use_on.as_ref().map_or(true, |use_on| use_on.permits(rule));
            }
        }
        outputs.push((id, taps, group.best(Some(without(optimistic, best)))?));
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

/// The most one activation of `production` could add now, if tapping
/// and sacrificing can only lower it.
fn production_bound(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    production: &ManaProduction,
    board: BoardReads,
) -> Option<Bound> {
    let count = |amount: &Amount| match amount.as_fixed() {
        Some(n) => n.to_usize(),
        None => {
            lowers_only(amount, board)?;
            txn.immediate_mana_count(player, Some(source), amount)
                .ok()?
                .to_usize()
        }
    };
    let each = |colors: &[Color], n: usize| {
        let mut bound = (n * usize::from(!colors.is_empty()), [0; 6]);
        for &color in colors {
            bound.1[color as usize] = n;
        }
        bound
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
        ManaProduction::Fixed { symbols } => tally(symbols)?,
        ManaProduction::Bundles { options } => {
            let mut bound = (0, [0; 6]);
            for option in options {
                join(&mut bound, tally(option)?);
            }
            bound
        }
        ManaProduction::Repeated { symbols, count: n } => {
            let n = count(n)?;
            let (total, colors) = tally(symbols)?;
            (total.checked_mul(n)?, colors.map(|c| c * n))
        }
        ManaProduction::Combination { colors, count: n } => each(&any(colors), count(n)?),
        ManaProduction::Choose { colors, amount, .. } => each(&any(colors), count(amount)?),
        ManaProduction::AnyColor | ManaProduction::SourceChosenColor => each(&WUBRG, 1),
        // CR 903.4f, 106.7: no colours, no mana.
        ManaProduction::CommanderColor | ManaProduction::LandsCouldProduce { .. } => {
            each(&txn.mana_colors(player, production, Some(source)).ok()?, 1)
        }
        // One mana of each colour in the set (CAP-272 resolves it from the
        // full state); an unreadable set gives no hint.
        // A placed counter could add a member, so only a set read the
        // same either way stands while counters move.
        ManaProduction::EachColorAmong { set } => {
            if board.counters_move
                && !matches!(set, SetExpr::Matching { filter, .. } if tap_stable(filter, true))
            {
                return None;
            }
            tally(&txn.mana_colors(player, production, Some(source)).ok()?)?
        }
        // CR 700.5: one colour, as many as the devotion to it.
        ManaProduction::ChooseDevotion {} => {
            let mut bound = (0, [0; 6]);
            for color in WUBRG {
                let n = txn.devotion(player, &[color]).ok()?.to_usize()?;
                join(&mut bound, (n, unit(color, n)));
            }
            bound
        }
        ManaProduction::Instead {
            original,
            replacement,
            ..
        } => {
            let mut bound = production_bound(txn, player, source, original, board)?;
            join(
                &mut bound,
                production_bound(txn, player, source, replacement, board)?,
            );
            bound
        }
        ManaProduction::EventProducedType {} => return None,
    })
}

/// A count that tapping or sacrificing can only lower.
fn lowers_only(amount: &Amount, board: BoardReads) -> Option<()> {
    match amount {
        Amount::Fixed { .. } => Some(()),
        Amount::Count {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
        } => (tap_stable(filter, board.counters_move) && !pred_reads_pt(filter)).then_some(()),
        Amount::CountersOn {
            object: Ref::Source,
            ..
        } => (!board.counters_move).then_some(()),
        Amount::Times { of, .. } => lowers_only(of, board),
        _ => None,
    }
}

const WUBRG: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

fn unit(color: Color, n: usize) -> [usize; 6] {
    let mut colors = [0; 6];
    colors[color as usize] = n;
    colors
}

fn tally(symbols: &[Color]) -> Option<Bound> {
    let mut bound = (0, [0; 6]);
    for &color in symbols {
        add(&mut bound, (1, unit(color, 1)))?;
    }
    Some(bound)
}

/// The larger of two alternatives, per total and per colour.
fn join(bound: &mut Bound, other: Bound) {
    bound.0 = bound.0.max(other.0);
    for (max, n) in bound.1.iter_mut().zip(other.1) {
        *max = (*max).max(n);
    }
}

fn add(bound: &mut Bound, other: Bound) -> Option<()> {
    bound.0 = bound.0.checked_add(other.0)?;
    for (sum, n) in bound.1.iter_mut().zip(other.1) {
        *sum = sum.checked_add(n)?;
    }
    Some(())
}
