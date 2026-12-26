//! Hybrid symbol resolution and snapshot validation of locked spell and activation costs.
use crate::engine::cast::BasePrice;
use crate::engine::{
    CardFace, CastOption, CastRole, ColorHybridSymbol, Definition, Frame, HybridPayment, ObjectId,
    Quantity, RulesTxn, StackInstance, StackKind, Zone, cast, casting, optional_costs, stack_costs,
    zero_mana_cost,
};
use mtg_contracts::kir::CostTerm;

impl RulesTxn {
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
    pub(crate) fn validate_cost_lock(&self, entry: &StackInstance) -> Result<(), String> {
        validate_cost_lock(self, entry)
    }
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
        StackKind::Activated { .. } => txn.entry_activated(entry)?.cost().hybrid().into(),
        _ => std::borrow::Cow::Borrowed(&[]),
    })
}

/// CR 107.3a-b, 107.4e-f, 118.9: the symbols of a cast's base price whose
/// values the caster announces. The mana cost's count only if it is paid.
#[derive(Clone, Copy, Default)]
pub(in crate::engine) struct PriceSymbols<'d> {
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
        Self::of(option.cost())
    }

    fn of(cost: &'d mtg_contracts::kir::Cost) -> Self {
        Self {
            x: cost.xs(),
            hybrid: cost.hybrid(),
        }
    }
}

pub(in crate::engine) fn base_symbols<'d>(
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
        _ if base.is_mana_cost(txn, permission) => {
            definition
                .characteristics
                .payable_cost()
                .ok_or("missing printed mana cost")?;
            PriceSymbols::mana_cost(definition)
        }
        BasePrice::Effect(price) => PriceSymbols::of(price.cost()),
        BasePrice::Permission => (permission.and_then(|id| txn.permission_cost(id)))
            .map_or_else(PriceSymbols::default, |price| {
                PriceSymbols::of(price.cost())
            }),
        _ => PriceSymbols::default(),
    })
}

/// [`base_symbols`] of a spell on the stack. A copy repeats the choices made
/// for its original (CR 707.10), so it has those of its announced price.
pub(in crate::engine) fn entry_symbols<'d>(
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
    // CR 601.2b: while the player is choosing the mandatory alternative
    // there are no printed symbols to announce. No payment can lock yet.
    if entry.declaration.options.is_none()
        && entry.payment.lock.is_none()
        && cast.base.is_mana_cost(txn, permission)
        && definition.characteristics.payable_cost().is_none()
        && txn
            .required_option(entry)?
            .is_some_and(|options| !options.is_empty())
    {
        return Ok(PriceSymbols::default());
    }
    base_symbols(txn, source, definition, &cast.base, permission)
}

/// CR 107.3a: the options of its own card a cast pays: its base price, when
/// that is one, and what it announced.
fn used_options<'d>(
    txn: &'d RulesTxn,
    source: ObjectId,
    definition: &'d Definition,
    base: Option<&'d BasePrice>,
    chosen: &'d [cast::ChosenOption],
) -> Result<impl Iterator<Item = &'d CastOption>, String> {
    let base = match base {
        Some(BasePrice::Option { face, option }) => {
            Some(base_option(txn, source, definition, (*face, option))?)
        }
        _ => None,
    };
    let chosen = chosen.iter().filter(|row| row.times > 0);
    Ok(base
        .into_iter()
        .chain(chosen.filter_map(|row| row.option.resolve(definition))))
}

/// CR 107.3a: whether something beside the base mana has an X: a cost of every
/// cast, or an option this one uses.
fn options_have_x(
    txn: &RulesTxn,
    source: ObjectId,
    definition: &Definition,
    base: Option<&BasePrice>,
    chosen: &[cast::ChosenOption],
) -> Result<bool, String> {
    Ok(definition.required_costs_announce_x()
        || used_options(txn, source, definition, base, chosen)?
            .any(|option| option.cost().announces_x()))
}

/// CR 107.3a-b: whether the price a cast pays has an X, in its mana or in
/// what else it takes.
pub(super) fn has_x(
    txn: &RulesTxn,
    source: ObjectId,
    definition: &Definition,
    cast: &cast::CastFacts,
    chosen: &[cast::ChosenOption],
) -> Result<bool, String> {
    let symbols = base_symbols(
        txn,
        source,
        definition,
        &cast.base,
        cast.permission.as_ref(),
    )?;
    Ok(symbols.x > 0 || options_have_x(txn, source, definition, Some(&cast.base), chosen)?)
}

/// [`has_x`] of a spell on the stack.
pub(in crate::engine) fn entry_has_x(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<bool, String> {
    let definition = txn.stack_definition(entry)?;
    let base = entry.cast.as_ref().map(|cast| &cast.base);
    let (source, chosen) = (entry.source_id()?, entry.declaration.chosen());
    Ok(entry_symbols(txn, entry)?.x > 0 || options_have_x(txn, source, definition, base, chosen)?)
}

/// CR 107.3a: the nonmana terms a spell on the stack pays an X of.
pub(in crate::engine) fn x_terms(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Vec<CostTerm>, String> {
    let definition = txn.stack_definition(entry)?;
    let base = entry.cast.as_ref().map(|cast| &cast.base);
    let chosen = entry.declaration.chosen();
    let used = used_options(txn, entry.source_id()?, definition, base, chosen)?;
    Ok((definition.required_terms())
        .chain(used.flat_map(|option| option.cost().terms.iter()))
        .filter(|term| term.announces_x())
        .cloned()
        .collect())
}

/// CR 707.10: the payments of hybrid symbols a copy of `entry` repeats. One
/// made for the option that opened the graveyard is not: the copy was not
/// cast from there.
pub(in crate::engine) fn copied_hybrid(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Vec<HybridPayment>, String> {
    let opened = casting::opened_graveyard(txn, entry);
    let own = opened.is_none_or(|option| option.role != CastRole::Instead);
    Ok((own.then_some(&entry.declaration.hybrid)).map_or_else(Vec::new, Clone::clone))
}

/// The option of `face` that is the base price.
pub(super) fn base_option<'d>(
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
pub(super) fn spell_symbols<'d>(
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
        times => {
            let repeated = std::iter::repeat_n(symbols, times).flatten();
            let all: Vec<_> = base.hybrid.iter().chain(repeated).cloned().collect();
            all.into()
        }
    }
}

/// CR 702.56a: whether each payment of this option is the spell's mana cost.
pub(super) fn repeats_mana_cost(txn: &RulesTxn, option: &cast::OptionRef) -> bool {
    matches!(option, cast::OptionRef::Granted(given) if given.own_mana(txn))
}

/// The most payments of `option` whose hybrid symbols one question can still
/// list ([`ColorHybridSymbol::MAX_OUTCOMES`]); none when it brings none.
pub(in crate::engine) fn most_symbol_payments(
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
            && txn.entry_activated(entry)?.cost().announces_x()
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
            && matches!(frame, Frame::ChooseModes {cast} | Frame::HybridCost {cast} | Frame::AnnounceX {cast} | Frame::AnnounceCounterRemoval {cast} | Frame::Targets {cast} | Frame::Divide {cast} if cast.stack_id == entry.id);
        // CR 601.2f, 119.4: a computed life cost, and only one, locks a
        // number, never below 0.
        let life_locked = match &entry.payment.lock {
            Some(lock) if activation => {
                lock.life
                    .as_ref()
                    .is_none_or(|life| *life >= Quantity::zero())
                    && lock.life.is_some()
                        == txn
                            .entry_activated(entry)?
                            .cost()
                            .terms
                            .computed_life()
                            .is_some()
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
                Frame::ChooseModes {cast} | Frame::AdditionalCosts {cast} | Frame::HybridCost {cast} | Frame::AnnounceX {cast} | Frame::AnnounceCounterRemoval {cast} | Frame::Targets {cast} | Frame::Divide {cast} if cast.stack_id == entry.id)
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
            Frame::ChooseModes {cast} | Frame::AdditionalCosts {cast} | Frame::HybridCost {cast} | Frame::AnnounceX {cast} | Frame::AnnounceCounterRemoval {cast} | Frame::Targets {cast} | Frame::Divide {cast} if cast.stack_id == entry.id)
            || matches!(frame, Frame::Fault { .. } | Frame::Finished { .. }))
    {
        return Ok(());
    }
    Err("missing spell cost lock".into())
}
