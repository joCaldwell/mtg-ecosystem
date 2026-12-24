//! CR 118.7/118.9d, 601.2f-h, 903.8 (frozen 2026-11-06):
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//! Tax is a historical fact authenticated by accepted-input replay.
//! Never validate a locked total by consulting the later battlefield.
//!
//! Child modules:
//! - `spell`: constructing, quoting, and locking spell casting costs from routes, options, and targets.
//! - `validate`: hybrid symbol resolution and snapshot validation of locked spell and activation costs.
use super::*;
use mtg_contracts::kir::{Amount, CostChange, ManaChange};

mod spell;
mod validate;

pub(crate) use spell::price_cast;
pub(super) use spell::{base_price, opened_or_transformed, opening_option, stack_base_cost};
pub(super) use validate::{
    PriceSymbols, base_symbols, copied_hybrid, entry_symbols, most_symbol_payments,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CostLock {
    increases: Quantity,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    static_changes: Vec<LockedChange>,
    /// CR 601.2f, 602.2b: the life a computed activation life cost pays,
    /// fixed as the total locks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    life: Option<Quantity>,
}

/// CR 601.2f, 602.2b: keep the maker of the evaluated change even if
/// paying the cost moves it to a different zone (CR 400.7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LockedChange {
    pub source: ObjectId,
    pub handles: [Option<publish::StoredObjectHandle>; 4],
    pub change: ManaChange,
}

impl LockedChange {
    pub(super) fn capture(txn: &RulesTxn, source: ObjectId, change: ManaChange) -> Self {
        Self {
            source,
            handles: publish::visibility::disclosed_object_handles(txn, source),
            change,
        }
    }

    /// CR 118.7, 601.2f: `change` as `maker` makes it now, for `targets`
    /// target instances whose objects are `chosen`; none when it doesn't
    /// apply. What a change that waits on the targets can still do joins
    /// `open`.
    pub(super) fn made(
        txn: &RulesTxn,
        maker: &Object,
        change: &CostChange,
        targets: u32,
        chosen: &[ObjectId],
        open: &mut OpenCut,
    ) -> Result<Option<Self>, String> {
        let mut by = change.by.clone();
        let waits = change.targets.is_some()
            || matches!(change.for_each, Some(Amount::SpellTargets { .. }))
            || change.reads_target();
        if waits {
            *open = std::mem::take(open).max(OpenCut::of(&by));
        }
        if let Some(wanted) = &change.targets
            && !txn.chosen_target_in(wanted, maker, chosen)?
        {
            return Ok(None);
        }
        if change.own_mana_cost {
            let values = &txn.copiable_definition(maker.id)?.characteristics;
            // CR 202.1b, 118.6: an object can have no mana cost.
            if values.front_face_mana_value.is_none() {
                *by.mana_mut() = values.mana_cost.clone();
            }
        }
        if let Some(amount) = &change.for_each {
            let times = match amount {
                // CR 115.3: target instances, beyond the first few.
                Amount::SpellTargets { beyond } => {
                    Quantity::from(i64::from(targets.saturating_sub(*beyond)))
                }
                // Before the targets it changes nothing yet.
                _ if change.reads_target() => match chosen {
                    [target] => target_amount(txn, *target, amount)?,
                    _ => return Ok(None),
                },
                // CR 107.1b: less than none is none.
                _ => (txn.cost_amount(maker, amount)?)
                    .ok_or("invalid cost change multiplier")?
                    .max(Quantity::zero()),
            };
            let mana = by.mana_mut();
            *mana = mana.times(&times)?;
        }
        Ok(Some(Self::capture(txn, maker.id, by)))
    }

    /// CR 611.2f: a change a resolved rule makes, named by its source as the
    /// rule was installed.
    pub(super) fn installed(origin: &EffectOrigin, change: ManaChange) -> Self {
        Self {
            source: origin.source,
            handles: std::array::from_fn(|seat| origin.source_handles.get(seat).cloned()),
            change,
        }
    }
}

/// CR 601.2f, 602.2b: what a cast or an activation costs, by what each part
/// comes from. The parts stay apart until the total locks.
pub(super) struct Price {
    /// The base price, with its X and the chosen hybrid payments.
    pub base: ManaCost,
    /// The mana its modes and other terms add.
    pub terms: Vec<ManaCost>,
    /// The mana each chosen option adds, for every time it was chosen.
    pub options: Vec<(cast::OptionRef, ManaCost)>,
    /// What the objects picked for its options take off its generic mana.
    pub less: Quantity,
    pub only: Option<mtg_contracts::SpendOnly>,
}

impl Price {
    /// An activation, or a cast nothing adds to.
    pub(super) fn of(base: ManaCost) -> Self {
        Self {
            base,
            terms: vec![],
            options: vec![],
            less: Quantity::zero(),
            only: None,
        }
    }

    /// The increases follow the additional costs and the reductions follow
    /// the increases (CR 601.2f).
    pub(super) fn total(self, lock: Option<&CostLock>) -> Result<ManaCost, String> {
        let mut total = self.base;
        for cost in (self.terms.into_iter()).chain(self.options.into_iter().map(|(_, mana)| mana)) {
            total.add(&cost);
        }
        if let Some(lock) = lock {
            if lock.increases.is_negative() {
                return Err("negative locked increase".into());
            }
            total.generic.add(&lock.increases);
            apply_static_cost_changes(&mut total, &lock.static_changes)?;
        }
        total.reduce(&self.less);
        Ok(mtg_contracts::SpendOnly::total(self.only.as_ref(), total))
    }
}

// CR 601.2f, 118.7a-d. Increases apply first. Generic reductions only
// subtract generic mana. A colored or colorless reduction consumes its own
// requirement first; any excess then reduces generic mana, except under a
// colored-only reduction, whose excess reduces nothing. CR 601.2f lets the
// player order reductions; this order gives the lowest total, so no order
// is offered: floored ones (which leave one mana in a cost that had any)
// first, then colored-only ones while the colored symbols they match are
// still there, then the rest, which share the zero floor.
/// CR 601.2c, 601.2f: `amount` of the one object an ability targets.
fn target_amount(txn: &RulesTxn, target: ObjectId, amount: &Amount) -> Result<Quantity, String> {
    let object = txn.current(target)?;
    let value = match amount {
        Amount::Total { stat, .. } => txn.total_stat([target].into_iter(), *stat)?,
        Amount::Distinct { characteristic, .. } => {
            txn.distinct_among(&[object], *characteristic, effects::ReadAt::Now)?
        }
        Amount::CountersOn {
            counter: Some(counter),
            ..
        } => object.counter_count(counter),
        _ => return Err("a cost change reads a target's unknown number".into()),
    };
    Ok(value.max(Quantity::zero()))
}

fn apply_static_cost_changes(cost: &mut ManaCost, changes: &[LockedChange]) -> Result<(), String> {
    for LockedChange { change, .. } in changes {
        if let ManaChange::Increase { mana } = change {
            if mana.generic.is_negative() {
                return Err("negative static cost increase".into());
            }
            cost.add(mana);
        }
    }
    for LockedChange { change, .. } in changes {
        if let ManaChange::Reduce {
            mana, floor: true, ..
        } = change
        {
            if mana.generic.is_negative() || !mana.colored.is_empty() {
                return Err("invalid floored cost reduction".into());
            }
            // The mana in the cost: its generic amount plus one for each
            // other symbol (CR 118.7).
            let mut most = cost.reducible();
            if most.is_positive() && most == cost.total() {
                most.subtract(&1.into());
            }
            cost.reduce(&mana.generic.clone().min(most));
        }
    }
    for colored_first in [true, false] {
        for LockedChange { change, .. } in changes {
            let ManaChange::Reduce {
                mana,
                floor: false,
                colored_only,
            } = change
            else {
                continue;
            };
            if *colored_only != colored_first {
                continue;
            }
            if mana.generic.is_negative() || *colored_only && mana.generic != Quantity::zero() {
                return Err("invalid static cost reduction".into());
            }
            cost.reduce(&mana.generic);
            for color in &mana.colored {
                if let Some(index) = cost.colored.iter().position(|c| c == color) {
                    cost.colored.remove(index);
                } else if !colored_only {
                    cost.reduce(&1.into());
                }
            }
        }
    }
    Ok(())
}

/// CR 601.2b-c, 601.2f: what a change that waits on a later choice can still
/// do to a quoted total.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::engine) enum OpenCut {
    #[default]
    None,
    /// Only raise it.
    Rise,
    /// Take off at most this much generic mana.
    UpTo(Quantity),
    /// Take off generic mana alone (CR 118.7a).
    Generic,
    /// Colored mana too.
    Any,
}

impl OpenCut {
    pub fn of(change: &ManaChange) -> Self {
        match change {
            ManaChange::Reduce { mana, .. } if mana.colored.is_empty() => Self::Generic,
            ManaChange::Reduce { .. } => Self::Any,
            ManaChange::Increase { .. } => Self::Rise,
        }
    }

    /// This and a further choice that takes off at most `less` generic mana.
    pub fn and(self, less: &Quantity) -> Self {
        match self {
            Self::None | Self::Rise if !less.is_zero() => Self::UpTo(less.clone()),
            Self::UpTo(mut most) => {
                most.add(less);
                Self::UpTo(most)
            }
            _ => self,
        }
    }

    /// A total no later choice can go below; none when no such total is known.
    pub fn least(&self, mut total: ManaCost) -> Option<ManaCost> {
        match self {
            Self::None | Self::Rise => {}
            Self::UpTo(less) => total.reduce(less),
            Self::Generic => total.reduce(&total.reducible()),
            Self::Any => return None,
        }
        Some(total)
    }
}

impl CostLock {
    /// CR 903.8, 601.2f: commander tax and the changes in lock order.
    pub(super) fn reasons(&self) -> (&Quantity, &[LockedChange]) {
        (&self.increases, &self.static_changes)
    }

    /// CR 118.7: the most mana that its reductions can take off a cost.
    pub(super) fn most_off(&self) -> Quantity {
        let mut most = Quantity::zero();
        for LockedChange { change, .. } in &self.static_changes {
            if let ManaChange::Reduce { mana, .. } = change {
                most.add(&mana.total());
            }
        }
        most
    }

    /// CR 601.2f, 602.2b: an activation's own changes, read once as its
    /// total is determined. An activation pays no commander tax.
    pub(super) fn activation(static_changes: Vec<LockedChange>) -> Self {
        Self {
            increases: Quantity::zero(),
            static_changes,
            life: None,
        }
    }

    pub(super) fn life(&self) -> Option<&Quantity> {
        self.life.as_ref()
    }

    pub(super) fn set_life(&mut self, life: Option<Quantity>) {
        self.life = life;
    }
}

fn mana_ability_lock(
    txn: &RulesTxn,
    activator: PlayerId,
    source: ObjectId,
    ability: &ManaAbility,
) -> Result<Option<CostLock>, String> {
    if ability.cost().base().is_none() && ability.cost().hybrid().is_empty() {
        return Ok(None);
    }
    Ok(activation_cost_lock(txn, source, activator, None, &[])?.0)
}

fn mana_ability_quote(
    txn: &RulesTxn,
    activator: PlayerId,
    source: ObjectId,
    ability: &ManaAbility,
) -> Result<Option<ManaCost>, String> {
    let Some(lock) = mana_ability_lock(txn, activator, source, ability)? else {
        return Ok(ability.cost().base().cloned());
    };
    locked_activation_total(ability.cost().base_mana(), Some(&lock)).map(Some)
}

/// CR 601.2f, 602.2b: the fixed mana `activator` would announce for
/// `ability` of `source` now; none while X, a hybrid choice or a
/// target-dependent reduction still decides it.
fn activation_quote(
    txn: &RulesTxn,
    source: ObjectId,
    activator: PlayerId,
    ability: &mtg_contracts::ActivatedAbility,
) -> Result<Option<ManaCost>, String> {
    let bound = txn.activation_bound(source, activator, ability)?;
    Ok(bound.and_then(|(cost, open)| (open == OpenCut::None).then_some(cost)))
}

fn activation_bound(
    txn: &RulesTxn,
    source: ObjectId,
    activator: PlayerId,
    ability: &mtg_contracts::ActivatedAbility,
) -> Result<Option<(ManaCost, OpenCut)>, String> {
    if ability.cost().xs() > 0 || !ability.cost().hybrid().is_empty() {
        return Ok(None);
    }
    let (lock, open) = activation_cost_lock(txn, source, activator, Some(ability), &[])?;
    let total = locked_activation_total(ability.cost().base_mana(), lock.as_ref())?;
    Ok(Some((total, open)))
}

/// CR 601.2f, 602.2b: the announced activation total after its locked
/// changes (no lock: the announced total itself).
pub(super) fn locked_activation_total(
    cost: ManaCost,
    lock: Option<&CostLock>,
) -> Result<ManaCost, String> {
    if lock.is_some_and(|lock| lock.increases != Quantity::zero()) {
        return Err("activation cost lock with tax".into());
    }
    Price::of(cost).total(lock)
}

pub fn entry_cost_lock_charge(entry: &StackInstance) -> usize {
    entry
        .payment
        .lock
        .as_ref()
        .map_or(0, stored_history::payload_charge)
}

impl RulesTxn {
    #[inline]
    pub(crate) fn cost_lock_charge(&self) -> usize {
        cost_lock_charge(self)
    }

    /// CR 601.2f: the tax and static changes for `source`'s total cost
    /// with `targets` announced target instances (the count the lock
    /// reads after CR 601.2c, zero in every quote before it) and the X
    /// announced or quoted (CR 601.2b, 202.3e).
    #[inline]
    pub(super) fn cost_lock_inputs(
        &self,
        source: ObjectId,
        caster: PlayerId,
        from: Zone,
        targets: u32,
        chosen: &[ObjectId],
        x: Option<&Quantity>,
    ) -> Result<CostLock, String> {
        cost_lock_inputs(self, source, caster, from, targets, chosen, x)
    }

    /// CR 601.2c, 601.2f: what a static reduction to `source`'s cost that
    /// reads its targets can still take off, so a quote before they are
    /// announced is the highest the cost can be, not what it locks at.
    #[inline]
    pub(super) fn open_target_cut(
        &self,
        source: ObjectId,
        caster: PlayerId,
        from: Zone,
    ) -> Result<OpenCut, String> {
        open_target_cut(self, source, caster, from)
    }

    /// CR 601.2c, 601.2f: whether a static reduction to this cast counts
    /// its targets. When it does, a cast quote made before targets are
    /// announced is only the highest the total can lock at, so it must not
    /// decide whether the cast is offered.
    #[inline]
    pub fn cast_cost_reduced_by_targets(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        face: CardFace,
    ) -> Result<bool, String> {
        cast_cost_reduced_by_targets(self, viewer, card, face)
    }

    /// CR 601.2f, 602.2b, 605.1a: a priced mana ability's lock, taken as
    /// its activation begins; none for an ability without mana.
    #[inline]
    pub(super) fn mana_ability_lock(
        &self,
        activator: PlayerId,
        source: ObjectId,
        ability: &ManaAbility,
    ) -> Result<Option<CostLock>, String> {
        mana_ability_lock(self, activator, source, ability)
    }

    /// The fixed mana a priced mana ability of `source` would cost
    /// `activator` now; none for an ability without mana.
    #[inline]
    pub(super) fn mana_ability_quote(
        &self,
        activator: PlayerId,
        source: ObjectId,
        ability: &ManaAbility,
    ) -> Result<Option<ManaCost>, String> {
        mana_ability_quote(self, activator, source, ability)
    }

    #[inline]
    pub(super) fn activation_quote(
        &self,
        source: ObjectId,
        activator: PlayerId,
        ability: &mtg_contracts::ActivatedAbility,
    ) -> Result<Option<ManaCost>, String> {
        activation_quote(self, source, activator, ability)
    }

    /// The same quote before targets are chosen, with what a reduction that
    /// waits on them can still take off.
    #[inline]
    pub(super) fn activation_bound(
        &self,
        source: ObjectId,
        activator: PlayerId,
        ability: &mtg_contracts::ActivatedAbility,
    ) -> Result<Option<(ManaCost, OpenCut)>, String> {
        activation_bound(self, source, activator, ability)
    }

    /// CR 601.2f, 602.2b: the activated ability's own cost changes that
    /// apply now, each multiplied by its count, read from `source` as its
    /// statics are, then each battlefield static's change to what
    /// `activator` pays for it with `targets` chosen. `None` is a mana
    /// ability (CR 605.1a), which has no own changes, keyword or targets.
    /// The cut is what a reduction waiting on the chosen targets can take off.
    #[inline]
    pub(super) fn activation_cost_lock(
        &self,
        source: ObjectId,
        activator: PlayerId,
        ability: Option<&mtg_contracts::ActivatedAbility>,
        targets: &[ObjectId],
    ) -> Result<(Option<CostLock>, OpenCut), String> {
        activation_cost_lock(self, source, activator, ability, targets)
    }
}

#[inline]
fn open_target_cut(
    txn: &RulesTxn,
    source: ObjectId,
    caster: PlayerId,
    from: Zone,
) -> Result<OpenCut, String> {
    Ok(txn
        .static_cost_changes(source, caster, from, 0, &[], None)?
        .1)
}

#[inline]
fn cast_cost_reduced_by_targets(
    txn: &RulesTxn,
    viewer: PlayerId,
    card: &ObjectHandle,
    face: CardFace,
) -> Result<bool, String> {
    let object = txn.resolve_handle(viewer, card)?;
    // CR 601.2a: a spell on the stack was cast from its entry's zone; a
    // card not yet cast would be cast from where it is.
    let from = match txn.current(object)?.zone {
        zone @ Zone::Stack => txn
            .state
            .rules
            .stack
            .iter()
            .find(|entry| {
                entry.kind.is_spell() && entry.source_id().is_ok_and(|s| s.card == object.card)
            })
            .ok_or("spell without a stack entry")?
            .cast_zone()
            .unwrap_or(zone),
        zone => zone,
    };
    let cut = txn.open_target_cut(ObjectId { face, ..object }, viewer, from)?;
    Ok(cut > OpenCut::Rise)
}

fn cost_lock_charge(txn: &RulesTxn) -> usize {
    // Every invocation has one owner: its stack entry, or the detached
    // table while a frame still resolves it.
    let rules = &txn.state.rules;
    rules
        .stack
        .iter()
        .chain(rules.detached.values())
        .fold(0usize, |n, entry| {
            n.saturating_add(entry_cost_lock_charge(entry))
                .saturating_add(
                    entry
                        .payment
                        .receipt
                        .as_deref()
                        .map_or(0, stored_history::payload_charge),
                )
                .saturating_add(
                    entry
                        .declaration
                        .convoked_by
                        .iter()
                        .map(stored_history::payload_charge)
                        .sum(),
                )
        })
}

fn cost_lock_inputs(
    txn: &RulesTxn,
    source: ObjectId,
    caster: PlayerId,
    from: Zone,
    targets: u32,
    chosen: &[ObjectId],
    x: Option<&Quantity>,
) -> Result<CostLock, String> {
    let increases = if matches!(from, Zone::Command { .. }) {
        if from != (Zone::Command { owner: caster }) {
            return Err("unsupported command-zone casting permission".into());
        }
        txn.state.rules.commanders.tax(source.card, caster)?
    } else {
        Quantity::zero()
    };
    let (static_changes, _) = txn.static_cost_changes(source, caster, from, targets, chosen, x)?;
    Ok(CostLock {
        increases,
        static_changes,
        life: None,
    })
}

fn activation_cost_lock(
    txn: &RulesTxn,
    source: ObjectId,
    activator: PlayerId,
    ability: Option<&mtg_contracts::ActivatedAbility>,
    targets: &[ObjectId],
) -> Result<(Option<CostLock>, OpenCut), String> {
    let changes = ability.map_or(&[][..], |ability| &ability.cost_changes);
    let (statics, mut open) = txn.static_activation_changes(
        source,
        activator,
        ability.is_none(),
        ability.and_then(|ability| ability.keyword),
        targets,
    )?;
    if changes.is_empty() && statics.is_empty() {
        return Ok((None, open));
    }
    let object = txn.current(source)?;
    let mut locked = Vec::new();
    for change in changes {
        let holds = match &change.when {
            // CR 702.193b: read as the activation reads its own permission.
            Some(c @ mtg_contracts::kir::Cond::Measured { .. }) => {
                txn.activation_condition_check(activator, source, c).is_ok()
            }
            c => txn.condition_holds(object, c.as_ref(), effects::ReadAt::Now)?,
        };
        if !holds {
            continue;
        }
        locked.extend(LockedChange::made(
            txn, object, change, 0, targets, &mut open,
        )?);
    }
    locked.extend(statics);
    Ok((Some(CostLock::activation(locked)), open))
}
