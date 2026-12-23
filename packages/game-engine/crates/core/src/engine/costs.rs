//! CR 118.7/118.9d, 601.2f-h, 903.8 (frozen 2026-11-06):
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//! Tax is a historical fact authenticated by accepted-input replay.
//! Never validate a locked total by consulting the later battlefield.
use super::*;
use cast::BasePrice;
use mtg_contracts::kir::{PermissionMana, SpellCostChange};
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
    pub change: SpellCostChange,
}

impl LockedChange {
    pub(super) fn capture(txn: &RulesTxn, source: ObjectId, change: SpellCostChange) -> Self {
        Self {
            source,
            handles: publish::visibility::disclosed_object_handles(txn, source),
            change,
        }
    }

    /// CR 611.2f: a change a resolved rule makes, named by its source as the
    /// rule was installed.
    pub(super) fn installed(origin: &EffectOrigin, change: SpellCostChange) -> Self {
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
}

impl Price {
    /// An activation, or a cast nothing adds to.
    pub(super) fn of(base: ManaCost) -> Self {
        Self {
            base,
            terms: vec![],
            options: vec![],
            less: Quantity::zero(),
        }
    }

    /// The increases follow the additional costs and the reductions follow
    /// the increases (CR 601.2f).
    pub(super) fn total(self, lock: Option<&CostLock>) -> Result<ManaCost, String> {
        let mut total = self.base;
        for cost in (self.terms.into_iter()).chain(self.options.into_iter().map(|(_, mana)| mana)) {
            total.generic.add(&cost.generic);
            total.colored.extend(cost.colored);
        }
        if let Some(lock) = lock {
            if lock.increases.is_negative() {
                return Err("negative locked increase".into());
            }
            total.generic.add(&lock.increases);
            apply_static_cost_changes(&mut total, &lock.static_changes)?;
        }
        total.generic.subtract(&self.less);
        total.generic = std::mem::take(&mut total.generic).max(Quantity::zero());
        Ok(total)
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
fn apply_static_cost_changes(cost: &mut ManaCost, changes: &[LockedChange]) -> Result<(), String> {
    for LockedChange { change, .. } in changes {
        if let SpellCostChange::Increase { mana } = change {
            if mana.generic.is_negative() {
                return Err("negative static cost increase".into());
            }
            cost.generic.add(&mana.generic);
            cost.colored.extend_from_slice(&mana.colored);
        }
    }
    for LockedChange { change, .. } in changes {
        if let SpellCostChange::Reduce {
            mana, floor: true, ..
        } = change
        {
            if mana.generic.is_negative() || !mana.colored.is_empty() {
                return Err("invalid floored cost reduction".into());
            }
            // The mana in the cost: its generic amount plus one for each
            // other symbol (CR 118.7).
            let keep = if cost.colored.is_empty() && cost.generic > Quantity::zero() {
                Quantity::from(1)
            } else {
                Quantity::zero()
            };
            cost.generic.subtract(&mana.generic);
            cost.generic = std::mem::take(&mut cost.generic).max(keep);
        }
    }
    for colored_first in [true, false] {
        for LockedChange { change, .. } in changes {
            let SpellCostChange::Reduce {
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
            cost.generic.subtract(&mana.generic);
            for color in &mana.colored {
                if let Some(index) = cost.colored.iter().position(|c| c == color) {
                    cost.colored.remove(index);
                } else if !colored_only {
                    cost.generic.subtract(&1.into());
                }
            }
        }
    }
    cost.generic = std::mem::take(&mut cost.generic).max(Quantity::zero());
    Ok(())
}

impl CostLock {
    /// CR 903.8, 601.2f: commander tax and the changes in lock order.
    pub(super) fn reasons(&self) -> (&Quantity, &[LockedChange]) {
        (&self.increases, &self.static_changes)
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
    if ability.costs.mana().is_none() && ability.hybrid_mana.is_empty() {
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
        return Ok(ability.costs.mana().cloned());
    };
    locked_activation_total(ability.costs.fixed_mana(), Some(&lock)).map(Some)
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
    if ability.x_mana > 0 || !ability.hybrid_mana.is_empty() {
        return Ok(None);
    }
    match activation_cost_lock(txn, source, activator, Some(ability), &[])? {
        (_, true) => Ok(None),
        (lock, false) => {
            locked_activation_total(ability.cost.fixed_mana(), lock.as_ref()).map(Some)
        }
    }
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

    /// CR 601.2c, 601.2f: whether a static reduction to `source`'s cost
    /// counts its targets, so a quote before they are announced is the
    /// highest the cost can be, not what it locks at.
    #[inline]
    pub(super) fn cost_reduced_by_targets(
        &self,
        source: ObjectId,
        caster: PlayerId,
        from: Zone,
    ) -> Result<bool, String> {
        cost_reduced_by_targets(self, source, caster, from)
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

    /// CR 601.2c, 601.2f, 115.3: the total the top spell would lock at if
    /// the open target choice adds `adding` targets to those already
    /// announced. Only the spell's controller may ask, and only while one of
    /// its target choices is open; target choices still to come read zero.
    #[inline]
    pub fn quote_announced_targets_cost(
        &self,
        viewer: PlayerId,
        adding: u32,
    ) -> Result<ManaCost, String> {
        quote_announced_targets_cost(self, viewer, adding)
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

    /// CR 601.2f, 602.2b: the activated ability's own cost changes that
    /// apply now, each multiplied by its count, read from `source` as its
    /// statics are, then each battlefield static's change to what
    /// `activator` pays for it with `targets` chosen. `None` is a mana
    /// ability (CR 605.1a), which has no own changes, keyword or targets.
    /// The flag says a reduction waits on the chosen targets.
    #[inline]
    pub(super) fn activation_cost_lock(
        &self,
        source: ObjectId,
        activator: PlayerId,
        ability: Option<&mtg_contracts::ActivatedAbility>,
        targets: &[ObjectId],
    ) -> Result<(Option<CostLock>, bool), String> {
        activation_cost_lock(self, source, activator, ability, targets)
    }

    /// CR 107.4e-f, 601.2b, 602.2b: the hybrid symbols this entry's spell or
    /// activated ability announces.
    #[inline]
    pub(crate) fn entry_hybrid_symbols<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Result<std::borrow::Cow<'a, [ColorHybridSymbol]>, String> {
        entry_hybrid_symbols(self, entry)
    }

    #[inline]
    pub(super) fn construct_spell_cost(
        &self,
        source: ObjectId,
        cast: &cast::CastFacts,
        declared: &cast::Declaration,
        lock: &CostLock,
    ) -> Result<ManaCost, String> {
        construct_spell_cost(self, source, cast, declared, lock)
    }

    /// CR 601.2b, 601.2f: the total `entry` would lock at, had it also
    /// announced what `declare` writes and no targets yet, and whether its
    /// targets could lower it.
    #[inline]
    pub(in crate::engine) fn quote_declared(
        &self,
        entry: &StackInstance,
        declare: impl FnOnce(&mut cast::Declaration),
    ) -> Result<(ManaCost, bool), String> {
        quote_declared_impl(self, entry, declare)
    }

    #[inline]
    pub(super) fn lock_spell_cost(&mut self) -> Result<(), String> {
        lock_spell_cost(self)
    }

    #[inline]
    pub(crate) fn validate_cost_lock(&self, entry: &StackInstance) -> Result<(), String> {
        validate_cost_lock(self, entry)
    }
}

#[inline]
fn quote_declared_impl(
    txn: &RulesTxn,
    entry: &StackInstance,
    declare: impl FnOnce(&mut cast::Declaration),
) -> Result<(ManaCost, bool), String> {
    let mut quoted = entry.clone();
    declare(&mut quoted.declaration);
    quote_declared(txn, quoted)
}

#[inline]
fn cost_reduced_by_targets(
    txn: &RulesTxn,
    source: ObjectId,
    caster: PlayerId,
    from: Zone,
) -> Result<bool, String> {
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
    txn.cost_reduced_by_targets(ObjectId { face, ..object }, viewer, from)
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
) -> Result<(Option<CostLock>, bool), String> {
    let changes = ability.map_or(&[][..], |ability| &ability.cost_changes);
    let (statics, reduced_by_targets) = txn.static_activation_changes(
        source,
        activator,
        ability.is_none(),
        ability.and_then(|ability| ability.keyword),
        targets,
    )?;
    if changes.is_empty() && statics.is_empty() {
        return Ok((None, reduced_by_targets));
    }
    let object = txn.current(source)?;
    let mut locked = Vec::new();
    let mut reduced_by_targets = reduced_by_targets;
    for change in changes {
        if !txn.condition_holds(object, change.condition.as_ref())? {
            continue;
        }
        // CR 601.2c, 602.2b: "if it targets [a permanent]" reads the
        // targets this activation chose; before them the quote is a bound.
        if let Some(wanted) = &change.targets {
            reduced_by_targets |= matches!(change.change, SpellCostChange::Reduce { .. });
            if !txn.chosen_target_in(wanted, object, targets)? {
                continue;
            }
        }
        let mut applied = change.change.clone();
        if let Some(amount) = &change.multiplier {
            let count = txn
                .cost_amount(object, amount)?
                .ok_or("invalid activation cost multiplier")?;
            let mana = applied.mana_mut();
            *mana = mana.times(&count)?;
        }
        locked.push(LockedChange::capture(txn, source, applied));
    }
    locked.extend(statics);
    Ok((Some(CostLock::activation(locked)), reduced_by_targets))
}
fn entry_hybrid_symbols<'txn>(
    txn: &'txn RulesTxn,
    entry: &'txn StackInstance,
) -> Result<std::borrow::Cow<'txn, [ColorHybridSymbol]>, String> {
    Ok(match entry.kind {
        StackKind::Spell => {
            let definition = txn.stack_definition(entry)?;
            let base = entry_symbols(txn, entry)?;
            spell_symbols(txn, definition, base, entry.declaration.chosen())
        }
        StackKind::Activated { .. } => (&*txn.entry_activated(entry)?.hybrid_mana).into(),
        _ => std::borrow::Cow::Borrowed(&[]),
    })
}

/// CR 107.3a-b, 107.4e-f, 118.9: the symbols of a cast's base price whose
/// values the caster announces. The mana cost's count only if it is paid.
#[derive(Clone, Copy, Default)]
pub(super) struct PriceSymbols<'d> {
    pub x: u8,
    pub hybrid: &'d [ColorHybridSymbol],
}

impl<'d> PriceSymbols<'d> {
    fn mana_cost(definition: &'d Definition) -> Self {
        Self {
            x: definition.characteristics.mana_cost_x,
            hybrid: &definition.characteristics.hybrid_mana,
        }
    }

    fn option(option: &'d CastOption) -> Self {
        Self {
            x: option.x,
            hybrid: &option.hybrid,
        }
    }
}

pub(super) fn base_symbols<'d>(
    txn: &'d RulesTxn,
    source: ObjectId,
    definition: &'d Definition,
    base: &'d BasePrice,
    permission: Option<&casting::PlayPermissionId>,
) -> Result<PriceSymbols<'d>, String> {
    Ok(match base {
        BasePrice::Option { face, option } => {
            PriceSymbols::option(base_option(txn, source, definition, (*face, option))?)
        }
        _ if base.is_mana_cost(txn, permission) => PriceSymbols::mana_cost(definition),
        _ => PriceSymbols::default(),
    })
}

/// [`base_symbols`] of a spell on the stack. A copy repeats the choices made
/// for its original (CR 707.10), so it has those of its announced price.
pub(super) fn entry_symbols<'d>(
    txn: &'d RulesTxn,
    entry: &'d StackInstance,
) -> Result<PriceSymbols<'d>, String> {
    let definition = txn.stack_definition(entry)?;
    let Some(cast) = &entry.cast else {
        let mut chosen = (entry.declaration.chosen().iter())
            .filter_map(|row| row.option.resolve(definition))
            .filter(|option| option.alternative());
        return Ok(chosen
            .next()
            .map_or_else(|| PriceSymbols::mana_cost(definition), PriceSymbols::option));
    };
    let (source, permission) = (entry.source_id()?, cast.permission.as_ref());
    base_symbols(txn, source, definition, &cast.base, permission)
}

/// CR 707.10: the payments of hybrid symbols a copy of `entry` repeats. One
/// made for the option that opened the graveyard is not: the copy was not
/// cast from there.
pub(super) fn copied_hybrid(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Vec<HybridPayment>, String> {
    let opened = casting::opened_graveyard(txn, entry);
    let own = opened.is_none_or(|option| option.role != CastRole::Instead);
    Ok((own.then_some(&entry.declaration.hybrid)).map_or_else(Vec::new, Clone::clone))
}

/// The option of `face` that is the base price.
fn base_option<'d>(
    txn: &'d RulesTxn,
    source: ObjectId,
    definition: &'d Definition,
    (face, option): (CardFace, &'d cast::OptionRef),
) -> Result<&'d CastOption, String> {
    let owner = if face == source.face {
        definition
    } else {
        txn.card_definition(source.card)?
    };
    (option.resolve(owner)).ok_or_else(|| "foreign base price option".into())
}

/// CR 107.3b, 118.9: the hybrid symbols of the `base` price, then the mana
/// cost's for each payment of an option that repeats it (CR 601.2b).
fn spell_symbols<'d>(
    txn: &RulesTxn,
    definition: &'d Definition,
    base: PriceSymbols<'d>,
    chosen: &[cast::ChosenOption],
) -> std::borrow::Cow<'d, [ColorHybridSymbol]> {
    let symbols = &definition.characteristics.hybrid_mana;
    let repeats = (chosen.iter())
        .filter(|row| !symbols.is_empty() && repeats_mana_cost(txn, &row.option))
        .map(|row| row.times as usize);
    match repeats.sum() {
        0 => base.hybrid.into(),
        times => [base.hybrid, &symbols.repeat(times)].concat().into(),
    }
}

/// CR 702.56a: whether each payment of this option is the spell's mana cost.
fn repeats_mana_cost(txn: &RulesTxn, option: &cast::OptionRef) -> bool {
    matches!(option, cast::OptionRef::Granted(given) if given.own_mana(txn))
}

/// The most payments of `option` whose hybrid symbols one question can still
/// list ([`ColorHybridSymbol::MAX_OUTCOMES`]); none when it brings none.
pub(super) fn most_symbol_payments(
    txn: &RulesTxn,
    entry: &StackInstance,
    option: &cast::OptionRef,
) -> Result<Option<u32>, String> {
    let definition = txn.stack_definition(entry)?;
    if definition.characteristics.hybrid_mana.is_empty() || !repeats_mana_cost(txn, option) {
        return Ok(None);
    }
    let base = entry_symbols(txn, entry)?;
    let mut row = cast::ChosenOption::once(option.clone());
    loop {
        let symbols = spell_symbols(txn, definition, base, std::slice::from_ref(&row));
        if mtg_contracts::hybrid_outcomes(&symbols).is_err() {
            return Ok(Some(row.times - 1));
        }
        row.times += 1;
    }
}

/// CR 601.3b: the option of the cast face that lets it be cast from this
/// zone, with no other card's permission.
pub(super) fn opening_option<'d>(
    txn: &RulesTxn,
    card: CardId,
    definition: &'d Definition,
    from: Zone,
    permission: Option<&casting::PlayPermissionId>,
) -> Result<Option<optional_costs::PrintedOption<'d>>, String> {
    Ok(match (from, permission) {
        (Zone::Graveyard { .. }, None) => definition.opening(CastZone::Graveyard),
        // CR 702.143a: its own special action put it there.
        (Zone::Exile, Some(casting::PlayPermissionId::Exile(designation))) => {
            let action = &txn.physical_definition(card)?.hand_exile;
            (action.as_ref())
                .is_some_and(|action| action.designation() == Some(*designation))
                .then(|| definition.opening(CastZone::Exile))
                .flatten()
        }
        _ => None,
    })
}

/// CR 118.9a, 601.2b: the one price a cast of `source` from `from` pays,
/// given its permission, what the effect casting it states and the options
/// chosen so far. A printed graveyard route applies only without a grant.
pub(super) fn base_price(
    txn: &RulesTxn,
    source: ObjectId,
    from: Zone,
    permission: Option<&casting::PlayPermissionId>,
    effect: &PlayCost,
    chosen: &[cast::ChosenOption],
) -> Result<BasePrice, String> {
    let face_down = txn.is_face_down(source);
    let definition = txn.proposal_definition(source, face_down)?;
    let permission_cost = permission.and_then(|id| txn.permission_cost(id));
    let opened = opening_option(txn, source.card, definition, from, permission)?;
    let option = |face, key| BasePrice::Option {
        face,
        option: cast::OptionRef::Printed(key),
    };
    let own = (definition.alternative())
        .map(|(key, _)| cast::OptionRef::Printed(key))
        .filter(|own| chosen.iter().any(|row| row.option == *own));
    // CR 118.9, 702.74a: an announced alternative cost replaces the
    // mana cost of a hand or command-zone cast.
    if own.is_some()
        && (optional_costs::alternative_cost_in_zone(txn, definition, from, permission).is_none()
            || (from == Zone::Exile && opened.is_some()))
    {
        return Err("alternative cost announced outside its casting route".into());
    }
    let mut taken = own.into_iter().chain(chosen.iter().filter_map(|row| {
        let given = matches!(&row.option, cast::OptionRef::Granted(given)
            if given.option.alternative());
        given.then(|| row.option.clone())
    }));
    let alternative = taken.next().map(|option| BasePrice::Option {
        face: source.face,
        option,
    });
    let second = || Err("a second alternative cost for one cast".to_owned());
    if taken.next().is_some() || alternative.is_some() && (face_down || !effect.is_printed()) {
        return second();
    }
    Ok(match from {
        _ if !effect.is_printed() => BasePrice::Effect(effect.clone()),
        _ if face_down => BasePrice::FaceDown,
        // CR 118.9, 118.9a, 702.34a: a permission's own alternative cost
        // replaces the mana cost and excludes every other.
        _ if permission_cost.is_some()
            || (matches!(from, Zone::Graveyard { .. }) && permission.is_some()) =>
        {
            match permission_cost.and_then(|cost| cost.alternative.as_ref()) {
                None => alternative.unwrap_or_default(),
                Some(_) if alternative.is_some() => return second(),
                Some(_) => BasePrice::Permission,
            }
        }
        // CR 702.127a: the half's own mana cost.
        Zone::Graveyard { .. } if definition.only_from_graveyard => alternative.unwrap_or_default(),
        _ => match opened_or_transformed(txn, source, from, opened)? {
            // CR 118.9, 702.34a, 702.138a, 702.143a, 702.146a: the
            // option's cost replaces the mana cost.
            Some((_, (_, cost))) if cost.role == CastRole::Instead && alternative.is_some() => {
                return second();
            }
            Some((face, (key, cost))) if cost.role == CastRole::Instead => option(face, key),
            // CR 118.8, 702.81a, 702.133a: it adds to the mana cost.
            Some(_) => alternative.unwrap_or_default(),
            None if matches!(from, Zone::Graveyard { .. }) => {
                return Err("graveyard cast without an option that allows it".into());
            }
            None => alternative.unwrap_or_default(),
        },
    })
}

/// The option that opened the zone, with the face that lists it: disturb is
/// on the front face of the back face it casts (CR 702.146a).
pub(super) fn opened_or_transformed<'t>(
    txn: &'t RulesTxn,
    source: ObjectId,
    from: Zone,
    opened: Option<optional_costs::PrintedOption<'t>>,
) -> Result<Option<(CardFace, optional_costs::PrintedOption<'t>)>, String> {
    Ok(match opened {
        Some(option) => Some((source.face, option)),
        None if matches!(from, Zone::Graveyard { .. }) && source.face == CardFace::Back => {
            (txn.card_definition(source.card)?.transformed_cast())
                .map(|option| (CardFace::Front, option))
        }
        None => None,
    })
}

/// The mana of a cast's base price before its X and hybrid symbols
/// ([`base_symbols`]).
pub(super) fn base_mana(
    txn: &RulesTxn,
    source: ObjectId,
    definition: &Definition,
    cast: &cast::CastFacts,
    declared: &cast::Declaration,
) -> Result<ManaCost, String> {
    // CR 107.3b: X is 0 when the price paid has none, unless an additional
    // cost announces one (CR 107.3a). The hybrid symbols are checked with the
    // options that can bring them too.
    let symbols = base_symbols(
        txn,
        source,
        definition,
        &cast.base,
        cast.permission.as_ref(),
    )?;
    let no_mana_x = symbols.x > 0
        || definition.required_costs_announce_x()
        || (declared.x.as_ref()).is_none_or(|x| *x == Quantity::zero());
    let printed = || definition.characteristics.mana_cost.clone();
    Ok(match &cast.base {
        BasePrice::Printed => printed(),
        BasePrice::Effect(_) if txn.is_face_down(source) || !no_mana_x => {
            return Err("a resolution cast's alternative pays no X or face-down cost".into());
        }
        BasePrice::Effect(PlayCost::Alternative { mana }) => mana.clone(),
        BasePrice::Effect(_) => zero_mana_cost(),
        BasePrice::FaceDown if !no_mana_x => {
            return Err("a face-down cast announces no X".into());
        }
        // CR 702.37a, c: a face-down spell pays {3}.
        BasePrice::FaceDown => FaceDownCast::cast_cost(),
        BasePrice::Permission => {
            let cost = (cast.permission.as_ref())
                .and_then(|id| txn.permission_cost(id))
                .and_then(|cost| cost.alternative.as_ref())
                .ok_or("missing permission price")?;
            match cost {
                PermissionMana::OwnManaCost
                    if definition.characteristics.front_face_mana_value.is_some() =>
                {
                    return Err("a face without a mana cost pays none".into());
                }
                PermissionMana::OwnManaCost => printed(),
                PermissionMana::Cost(_) if !no_mana_x => {
                    return Err("a stated alternative cost announces no X".into());
                }
                PermissionMana::Cost(mana) => mana.clone(),
            }
        }
        BasePrice::Option { .. } if !no_mana_x => {
            return Err("a stated alternative cost announces no X".into());
        }
        BasePrice::Option { face, option } => {
            base_option(txn, source, definition, (*face, option))?.mana_paid()
        }
    })
}

/// CR 601.2f: the one place a cast's price is put together.
fn spell_price(
    txn: &RulesTxn,
    source: ObjectId,
    cast: &cast::CastFacts,
    declared: &cast::Declaration,
) -> Result<Price, String> {
    // CR 601.2f, 708.4: the spell as proposed, face down when cast so.
    let definition = txn.proposal_definition(source, txn.is_face_down(source))?;
    if !casting::allows_cast_origin(source.face, definition, cast.from) {
        return Err("spell cannot be cast from that zone".into());
    }
    (definition.spell.as_ref()).ok_or("missing spell cost program")?;
    let chosen = declared.chosen();
    let nameable = optional_costs::nameable_options(definition, chosen);
    optional_costs::validate_cost_selections(&nameable, chosen)?;
    let mut price = Price::of(base_mana(txn, source, definition, cast, declared)?);
    // CR 107.3i, 202.3e: each X in the price adds the announced X.
    let base = base_symbols(
        txn,
        source,
        definition,
        &cast.base,
        cast.permission.as_ref(),
    )?;
    let x = mtg_contracts::x_part(base.x, declared.x.as_ref());
    price.base.generic.add(&x);
    price.less.add(
        &cast
            .picked
            .as_ref()
            .map_or_else(Quantity::zero, |pick| pick.less.clone()),
    );
    if let Some(colors) = declared.hybrid_choice() {
        let symbols = spell_symbols(txn, definition, base, chosen);
        stack_costs::validate_hybrid_choice(&symbols, colors)?;
        for choice in colors {
            choice.add_to(&mut price.base);
        }
    }
    if let Some(mask) = declared.modes {
        let modal = definition
            .modal_spell
            .as_ref()
            .filter(|modal| modal.selections.contains_key(&mask))
            .ok_or("unknown mode selection for spell cost")?;
        price.terms.extend(
            (modal.selected_cost_terms(mask, false)?.into_iter()).filter_map(|term| match term {
                CostTerm::Mana { cost } => Some(cost),
                _ => None,
            }),
        );
    }
    // CR 118.8, 601.2f: the mana every cast of the card adds.
    for option in definition.cast_options.iter().filter(|o| o.required()) {
        if let Some(mana) = &option.mana {
            let mut owed = mana.clone();
            let x = mtg_contracts::x_part(option.x, declared.x.as_ref());
            owed.generic.add(&x);
            price.terms.push(owed);
        }
    }
    for row in chosen {
        let option = row
            .option
            .resolve(definition)
            .ok_or("foreign additional cost")?;
        if let Some(picked) = &row.picked {
            price.less.add(&picked.less);
        }
        if let Some(mana) = option.mana.as_ref().filter(|_| option.announced_extra()) {
            let mut owed = zero_mana_cost();
            for _ in 0..row.times {
                owed.generic.add(&mana.generic);
                owed.colored.extend_from_slice(&mana.colored);
            }
            if repeats_mana_cost(txn, &row.option) {
                let mut part = mtg_contracts::x_part(
                    definition.characteristics.mana_cost_x,
                    declared.x.as_ref(),
                );
                part.multiply(&Quantity::from(i64::from(row.times)));
                owed.generic.add(&part);
            }
            price.options.push((row.option.clone(), owed));
        }
    }
    Ok(price)
}

/// CR 601.2f: the base price and the total of a cast as `declared`, before
/// any target is chosen.
pub(crate) fn price_cast(
    txn: &RulesTxn,
    source: ObjectId,
    caster: PlayerId,
    from: Zone,
    permission: Option<&casting::PlayPermissionId>,
    effect: &PlayCost,
    declared: &cast::Declaration,
) -> Result<(BasePrice, ManaCost), String> {
    let base = base_price(txn, source, from, permission, effect, declared.chosen())?;
    let cast = cast::CastFacts::new(from, permission.cloned(), base);
    let lock = txn.cost_lock_inputs(source, caster, from, 0, &[], declared.x.as_ref())?;
    let total = txn.construct_spell_cost(source, &cast, declared, &lock)?;
    Ok((cast.base, total))
}

fn construct_spell_cost(
    txn: &RulesTxn,
    source: ObjectId,
    cast: &cast::CastFacts,
    declared: &cast::Declaration,
    lock: &CostLock,
) -> Result<ManaCost, String> {
    spell_price(txn, source, cast, declared)?.total(Some(lock))
}
fn quote_declared(txn: &RulesTxn, mut quoted: StackInstance) -> Result<(ManaCost, bool), String> {
    if !quoted.kind.is_spell() {
        let declared = &quoted.declaration;
        let cost = txn
            .entry_activated(&quoted)?
            .announced_cost(&declared.hybrid, declared.x.as_ref());
        let lock = quoted.payment.lock.as_ref();
        return Ok((locked_activation_total(cost, lock)?, false));
    }
    let base = optional_costs::announced_base(txn, &quoted)?;
    let cast = quoted.cast.as_mut().ok_or("missing quoted cast")?;
    cast.base = base;
    let from = cast.from;
    let reducible = txn.cost_reduced_by_targets(quoted.source_id()?, quoted.controller, from)?
        || optional_costs::open_pick(txn, &quoted)?.is_some_and(|slot| slot.option.less.is_some());
    Ok((spell_lock_at(txn, &quoted, 0)?.1, reducible))
}
fn lock_spell_cost(txn: &mut RulesTxn) -> Result<(), String> {
    let entry = txn.top()?;
    if !entry.kind.is_spell() {
        return Ok(());
    }
    if entry.payment.lock.is_some() {
        return txn.validate_cost_lock(entry);
    }
    let symbols = txn.entry_hybrid_symbols(entry)?;
    if !symbols.is_empty() {
        stack_costs::validate_hybrid_choice(&symbols, &entry.declaration.hybrid)?;
    }
    // CR 601.2c, 601.2f: the targets are announced; the total reads them.
    let targets = u32::try_from(txn.bound_target_count(entry)).map_err(|_| "target count")?;
    let (lock, total) = spell_lock_at(txn, entry, targets)?;
    let entry = txn
        .rules_mut()
        .stack
        .last_mut()
        .ok_or("missing lock entry")?;
    entry.payment.total = total;
    entry.payment.lock = Some(lock);
    Ok(())
}
/// CR 601.2f: it reads only the targets already bound and sets no reducible
/// flag, so an "if it targets" reduction waiting on an unbound target is
/// left out and the quote overstates; overstating is safe.
fn quote_announced_targets_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    adding: u32,
) -> Result<ManaCost, String> {
    let open = matches!(
        txn.state.rules.frame,
        Frame::Targets { .. }
            | Frame::PlayerTargets { .. }
            | Frame::StackTargets { .. }
            | Frame::EntityTargets { .. }
    );
    let entry = txn.top()?;
    if !open || entry.controller != viewer || !entry.kind.is_spell() || entry.payment.lock.is_some()
    {
        return Err("no spell of this player is announcing targets".into());
    }
    let targets = u32::try_from(txn.bound_target_count(entry))
        .ok()
        .and_then(|n| n.checked_add(adding))
        .ok_or("target count")?;
    Ok(spell_lock_at(txn, entry, targets)?.1)
}
/// CR 118.9, 601.2b, 601.2f: publish the announced base when it replaces
/// printed mana. A face-down cast never consults the hidden face for comparison.
pub(super) fn stack_base_cost(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<ManaCost>, String> {
    let Some(cast) = &entry.cast else {
        return Ok(None);
    };
    let source = entry.source_id()?;
    let face_down = txn.is_face_down(source);
    let definition = txn.proposal_definition(source, face_down)?;
    let mut base = base_mana(txn, source, definition, cast, &entry.declaration)?;
    if let BasePrice::Option { .. } = &cast.base {
        let symbols = entry_symbols(txn, entry)?;
        let x = mtg_contracts::x_part(symbols.x, entry.declaration.x.as_ref());
        base.generic.add(&x);
        for choice in entry.declaration.hybrid.iter().take(symbols.hybrid.len()) {
            choice.add_to(&mut base);
        }
    }
    Ok((face_down || base != definition.characteristics.mana_cost).then_some(base))
}

/// CR 601.2f: the lock and total for `entry` with `targets` announced.
fn spell_lock_at(
    txn: &RulesTxn,
    entry: &StackInstance,
    targets: u32,
) -> Result<(CostLock, ManaCost), String> {
    let chosen = entry_object_targets(entry);
    let cast = entry.cast_facts()?;
    let source = entry.source_id()?;
    let lock = txn.cost_lock_inputs(
        source,
        entry.controller,
        cast.from,
        targets,
        &chosen,
        entry.declaration.x.as_ref(),
    )?;
    let total = txn.construct_spell_cost(source, cast, &entry.declaration, &lock)?;
    Ok((lock, total))
}
/// CR 115.1, 601.2c: the objects `entry` announced as targets so far.
pub(super) fn entry_object_targets(entry: &StackInstance) -> Vec<ObjectId> {
    entry
        .targets
        .iter()
        .copied()
        .chain(
            entry
                .entity_targets
                .iter()
                .filter_map(|target| match target {
                    TargetEntity::Object { object } => Some(*object),
                    TargetEntity::Player { .. } => None,
                }),
        )
        .collect()
}
fn validate_cost_lock(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    if txn.is_spell_copy(entry) {
        let symbols = txn.entry_hybrid_symbols(entry)?;
        // CR 118.9, 707.10: a copy repeats the choices made for its original,
        // which announced none when it was cast without its mana cost.
        let valid_hybrid = entry.declaration.hybrid.is_empty()
            || stack_costs::validate_hybrid_choice(&symbols, &entry.declaration.hybrid).is_ok();
        return if valid_hybrid
            && entry.payment == cast::Payment::owed(zero_mana_cost())
            && entry.cast.is_none()
        {
            Ok(())
        } else {
            Err("spell copy has casting or payment provenance".into())
        };
    }
    let symbols = txn.entry_hybrid_symbols(entry)?;
    let needs_choice = !symbols.is_empty();
    let frame = txn.underlying_mana_frame(&txn.state.rules.frame)?;
    let choosing = matches!(frame, Frame::HybridCost {cast} if cast.stack_id==entry.id);
    // CR 601.2b: modes, optional additional costs and X are announced
    // before hybrid symbols, so the symbols stay unchosen through them.
    let declaring = matches!(frame, Frame::ChooseModes {cast} | Frame::AdditionalCosts {cast} | Frame::AnnounceX {cast} if cast.stack_id==entry.id);
    // A game can end (CR 104.2a) while a spell is still being announced;
    // its unpaid entry then keeps whatever it had announced.
    let unfinished = entry.payment.paid.is_none()
        && matches!(frame, Frame::Fault { .. } | Frame::Finished { .. });
    if choosing && (!needs_choice || entry.payment.paid.is_some())
        || (unfinished && !needs_choice && !entry.declaration.hybrid.is_empty())
        || (!unfinished
            && (!entry.declaration.hybrid.is_empty()) != (needs_choice && !choosing && !declaring))
    {
        return Err("hybrid announcement binding invariant".into());
    }
    if !entry.declaration.hybrid.is_empty() {
        stack_costs::validate_hybrid_choice(&symbols, &entry.declaration.hybrid)?;
    }
    if !entry.kind.is_spell() {
        // CR 601.2b, 602.2b: an activation's X precedes its hybrid symbols.
        if !entry.declaration.hybrid.is_empty()
            && entry.declaration.x.is_none()
            && txn.entry_activated(entry)?.announces_x()
        {
            return Err("activation announcement order invariant".into());
        }
        // CR 601.2f, 602.2b: an activation's total locks after its targets.
        // A locked change is history (statics read when the total locked),
        // so only its shape is checked here; the locked total is checked
        // against it with the paid entry. A copy is never paid for and has
        // no lock (CR 707.10).
        let activation =
            matches!(entry.kind, StackKind::Activated { .. }) && entry.copy_of.is_none();
        let announcing = entry.payment.paid.is_none()
            && matches!(frame, Frame::ChooseModes {cast} | Frame::HybridCost {cast} | Frame::AnnounceX {cast} | Frame::AnnounceCounterRemoval {cast} | Frame::Targets {cast} | Frame::EntityTargets {cast} | Frame::Divide {cast} | Frame::StackTargets {cast} | Frame::PlayerTargets {cast} if cast.stack_id == entry.id);
        // CR 601.2f, 119.4: a computed life cost, and only one, locks a
        // number, never below 0.
        let life_locked = match &entry.payment.lock {
            Some(lock) if activation => {
                lock.life
                    .as_ref()
                    .is_none_or(|life| *life >= Quantity::zero())
                    && lock.life.is_some()
                        == txn.entry_activated(entry)?.cost.computed_life().is_some()
            }
            _ => true,
        };
        return match &entry.payment.lock {
            None if !activation || announcing || unfinished => Ok(()),
            Some(lock)
                if activation
                    && !announcing
                    && lock.increases == Quantity::zero()
                    && life_locked =>
            {
                Ok(())
            }
            _ => Err("activation cost lock invariant".into()),
        };
    }
    let cast = entry.cast_facts()?;
    if cast.base != optional_costs::announced_base(txn, entry)? {
        return Err("cast base price invariant".into());
    }
    // CR 601.2b: optional additional costs, then X, then hybrid symbols are
    // announced in order, and the cost locks (CR 601.2f) only after all of
    // them. A game that ends mid-announcement keeps that prefix.
    let definition = txn.stack_definition(entry)?;
    let additional_pending = !txn.optional_cost_declarations(entry)?.is_empty()
        && entry.declaration.options.is_none()
        || optional_costs::open_pick(txn, entry)?.is_some();
    let hybrid_pending = needs_choice && entry.declaration.hybrid.is_empty();
    let x_pending = definition.cost_announces_x() && entry.declaration.x.is_none();
    if (!entry.declaration.hybrid.is_empty() && additional_pending)
        || (entry.declaration.x.is_some() && additional_pending)
        || (!entry.declaration.hybrid.is_empty() && x_pending)
        || (entry.payment.lock.is_some() && (additional_pending || hybrid_pending || x_pending))
    {
        return Err("spell announcement order invariant".into());
    }
    if let Some(lock) = &entry.payment.lock {
        if lock.life.is_some() {
            return Err("spell cost lock holds activation life".into());
        }
        if matches!(txn.underlying_mana_frame(&txn.state.rules.frame)?,
                Frame::ChooseModes {cast} | Frame::AdditionalCosts {cast} | Frame::HybridCost {cast} | Frame::AnnounceX {cast} | Frame::AnnounceCounterRemoval {cast} | Frame::Targets {cast} | Frame::EntityTargets {cast} | Frame::Divide {cast} | Frame::StackTargets {cast} | Frame::PlayerTargets {cast} if cast.stack_id == entry.id)
        {
            return Err("spell cost locked before announcement choices".into());
        }
        if (!matches!(cast.from, Zone::Command { .. }) && lock.increases != Quantity::zero())
            || entry.payment.total
                != txn.construct_spell_cost(entry.source_id()?, cast, &entry.declaration, lock)?
        {
            return Err("locked spell total invariant".into());
        }
        return Ok(());
    }
    let frame = txn.underlying_mana_frame(&txn.state.rules.frame)?;
    // Only an unpaid entry may lack its lock: payment follows the lock.
    if entry.payment.paid.is_none()
        && (matches!(frame,
            Frame::ChooseModes {cast} | Frame::AdditionalCosts {cast} | Frame::HybridCost {cast} | Frame::AnnounceX {cast} | Frame::AnnounceCounterRemoval {cast} | Frame::Targets {cast} | Frame::EntityTargets {cast} | Frame::Divide {cast} | Frame::StackTargets {cast} | Frame::PlayerTargets {cast} if cast.stack_id == entry.id)
            || matches!(frame, Frame::Fault { .. } | Frame::Finished { .. }))
    {
        return Ok(());
    }
    Err("missing spell cost lock".into())
}
