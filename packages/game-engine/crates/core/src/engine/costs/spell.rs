//! Constructing, quoting, and locking spell casting costs from routes, options, and targets.

use super::validate::{base_option, base_symbols, entry_symbols, repeats_mana_cost, spell_symbols};
use super::{CostLock, OpenCut, Price, locked_activation_total};
use crate::engine::cast::BasePrice;
use crate::engine::{
    CardFace, CardId, CastRole, CastZone, Decision, Definition, FaceDownCast, Frame, ManaCost,
    ObjectId, PlayPrice, PlayerId, Quantity, Rules, RulesTxn, Shape, SlotRole, StackInstance, Zone,
    cast, casting, optional_costs, stack_costs, targets::Picks, zero_mana_cost,
};
use mtg_contracts::SpendOnly;

impl RulesTxn {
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

    #[inline]
    pub(in crate::engine) fn construct_spell_cost(
        &self,
        source: ObjectId,
        cast: &cast::CastFacts,
        declared: &cast::Declaration,
        lock: &CostLock,
    ) -> Result<ManaCost, String> {
        construct_spell_cost(self, source, cast, declared, lock)
    }

    /// CR 601.2b, 601.2f: the total `entry` would lock at, had it also
    /// announced what `declare` writes, and what its
    /// targets or an open pick could still take off.
    #[inline]
    pub(in crate::engine) fn quote_declared(
        &self,
        entry: &StackInstance,
        declare: impl FnOnce(&mut cast::Declaration),
    ) -> Result<(ManaCost, OpenCut), String> {
        quote_declared_impl(self, entry, declare)
    }

    /// CR 601.2c, 601.2f, 602.2b: what the announced spell or ability would
    /// lock at with each candidate of `decision` as its one target, and what
    /// an open pick could still take off. Empty unless `decision` asks for at
    /// most one target in all and the total waits on it.
    #[inline]
    pub(in crate::engine) fn target_prices(
        &self,
        decision: &Decision<Rules>,
    ) -> Result<Vec<(ManaCost, OpenCut)>, String> {
        target_prices(self, decision)
    }

    /// CR 601.2f, 602.2b: what the targets of the announced spell or ability
    /// can change of its total.
    pub(in crate::engine) fn targets_cut(&self, entry: &StackInstance) -> Result<OpenCut, String> {
        let source = entry.source_id()?;
        if entry.kind.is_spell() {
            return self.open_target_cut(source, entry.controller, entry.cast_facts()?.from);
        }
        let ability = self.entry_activated(entry)?;
        Ok((self.activation_cost_lock(source, entry.controller, Some(ability), &[])?).1)
    }

    #[inline]
    pub(in crate::engine) fn lock_spell_cost(&mut self) -> Result<(), String> {
        lock_spell_cost(self)
    }
}

#[inline]
fn quote_declared_impl(
    txn: &RulesTxn,
    entry: &StackInstance,
    declare: impl FnOnce(&mut cast::Declaration),
) -> Result<(ManaCost, OpenCut), String> {
    let mut quoted = entry.clone();
    declare(&mut quoted.declaration);
    match optional_costs::as_announced(txn, entry, &quoted.declaration)? {
        Some(aura) => quote_declared(&aura, quoted),
        None => quote_declared(txn, quoted),
    }
}

fn target_prices(
    txn: &RulesTxn,
    decision: &Decision<Rules>,
) -> Result<Vec<(ManaCost, OpenCut)>, String> {
    let (Frame::Targets { .. }, Shape::Pick { slots, .. }) =
        (&txn.state.rules.frame, &decision.shape)
    else {
        return Ok(vec![]);
    };
    let [slot] = slots.as_slice() else {
        return Ok(vec![]);
    };
    let entry = txn.top()?;
    let (SlotRole::Target { spec }, 1) = (&slot.role, slot.max) else {
        return Ok(vec![]);
    };
    // The targets chosen before count too; one still to come leaves the total
    // open.
    if decision.player != entry.controller
        || *spec as usize != entry.targets.groups().len()
        || *spec as usize + 1 != txn.program_for(entry)?.targets.len()
    {
        return Ok(vec![]);
    }
    let source = entry.source_id()?;
    let spell = entry.kind.is_spell();
    if txn.targets_cut(entry)? == OpenCut::None {
        return Ok(vec![]);
    }
    (decision.candidates.iter())
        .map(|candidate| {
            let mut picks = entry.targets.clone();
            picks.0.extend(Picks::quoted(candidate)?.0);
            if spell {
                let mut quoted = entry.clone();
                quoted.targets = picks;
                return quote_declared(txn, quoted);
            }
            let ability = txn.entry_activated(entry)?;
            let targets = picks.priced(txn);
            let (lock, _) =
                txn.activation_cost_lock(source, entry.controller, Some(ability), &targets)?;
            let declared = &entry.declaration;
            let cost = (ability.cost()).announced_mana(&declared.hybrid, declared.x.as_ref());
            Ok((locked_activation_total(cost, lock.as_ref())?, OpenCut::None))
        })
        .collect()
}

/// CR 601.3b: the option of the cast face that lets it be cast from this
/// zone, with no other card's permission.
pub(in crate::engine) fn opening_option<'d>(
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
pub(in crate::engine) fn base_price(
    txn: &RulesTxn,
    source: ObjectId,
    from: Zone,
    permission: Option<&casting::PlayPermissionId>,
    effect: Option<&PlayPrice>,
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
    if taken.next().is_some() || alternative.is_some() && (face_down || effect.is_some()) {
        return second();
    }
    if let Some(effect) = effect {
        return Ok(BasePrice::Effect(effect.clone()));
    }
    Ok(match from {
        _ if face_down => BasePrice::FaceDown,
        // CR 118.9, 118.9a, 702.34a: a permission's own alternative cost
        // replaces the mana cost and excludes every other.
        _ if permission_cost.is_some()
            || (matches!(from, Zone::Graveyard { .. }) && permission.is_some()) =>
        {
            match permission_cost.filter(|cost| cost.replaces()) {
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
pub(in crate::engine) fn opened_or_transformed<'t>(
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
fn base_mana(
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
    let printed = || {
        definition
            .characteristics
            .payable_cost()
            .cloned()
            .ok_or("the spell has no mana cost")
    };
    Ok(match &cast.base {
        BasePrice::Printed => printed()?,
        BasePrice::Effect(_) if txn.is_face_down(source) || !no_mana_x => {
            return Err("a resolution cast pays an unasked X or a face-down cost".into());
        }
        BasePrice::Effect(price) if price.own_mana() => printed()?,
        BasePrice::Effect(price) => price.cost().base_mana(),
        BasePrice::FaceDown if !no_mana_x => {
            return Err("a face-down cast announces no X".into());
        }
        // CR 702.37a, c: a face-down spell pays {3}.
        BasePrice::FaceDown => FaceDownCast::cast_cost(),
        BasePrice::Permission => {
            let cost = (cast.permission.as_ref())
                .and_then(|id| txn.permission_cost(id))
                .filter(|cost| cost.replaces())
                .ok_or("missing permission price")?;
            if !cost.own_mana() {
                if !no_mana_x {
                    return Err("a stated alternative cost announces no X".into());
                }
                return Ok(cost.cost().base_mana());
            }
            printed()?
        }
        BasePrice::Option { .. } if !no_mana_x => {
            return Err("a stated alternative cost announces no X".into());
        }
        BasePrice::Option { face, option } => {
            base_option(txn, source, definition, (*face, option))?
                .cost()
                .base_mana()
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
    price.only = definition.spend_only;
    let add_x = |cost: &mut ManaCost, x| SpendOnly::add_x(definition.spend_only.as_ref(), cost, x);
    add_x(&mut price.base, x);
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
        price.terms.extend(modal.selected_cost(mask, false)?.mana);
    }
    // CR 118.8, 601.2f: the mana every cast of the card adds.
    for option in definition.cast_options.iter().filter(|o| o.required()) {
        if let Some(mana) = option.cost().base() {
            let mut owed = mana.clone();
            let x = mtg_contracts::x_part(option.cost().xs(), declared.x.as_ref());
            add_x(&mut owed, x);
            price.terms.push(owed);
        }
    }
    for row in chosen {
        let option = row
            .option
            .priced(definition)
            .ok_or("foreign additional cost")?;
        if let Some(picked) = &row.picked {
            price.less.add(&picked.less);
        }
        if let Some(less) = option.taken_once().filter(|_| row.times > 0) {
            price.less.add(&i64::from(less).into());
        }
        if let Some(mana) = option.cost().base().filter(|_| option.announced_extra()) {
            let mut owed = zero_mana_cost();
            for _ in 0..row.times {
                owed.add(mana);
            }
            if repeats_mana_cost(txn, &row.option) {
                let mut part = mtg_contracts::x_part(
                    definition.characteristics.mana_cost_x,
                    declared.x.as_ref(),
                );
                part.multiply(&Quantity::from(i64::from(row.times)));
                add_x(&mut owed, part);
            }
            price.options.push((row.option.clone(), owed));
        }
    }
    Ok(price)
}

/// CR 601.2f: price a declaration with a known number of target
/// occurrences, before the identities of the targets are chosen.
pub(crate) fn price_cast(
    txn: &RulesTxn,
    source: ObjectId,
    caster: PlayerId,
    from: Zone,
    permission: Option<&casting::PlayPermissionId>,
    effect: Option<&PlayPrice>,
    (declared, targets): (&cast::Declaration, u32),
) -> Result<(BasePrice, ManaCost), String> {
    let base = base_price(txn, source, from, permission, effect, declared.chosen())?;
    let cast = cast::CastFacts::new(from, permission.cloned(), base);
    let lock = txn.cost_lock_inputs(
        source,
        caster,
        (from, permission),
        targets,
        &[],
        (declared.x.as_ref(), declared.chosen()),
    )?;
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

fn quote_declared(
    txn: &RulesTxn,
    mut quoted: StackInstance,
) -> Result<(ManaCost, OpenCut), String> {
    if !quoted.kind.is_spell() {
        let declared = &quoted.declaration;
        let cost = txn
            .entry_activated(&quoted)?
            .cost()
            .announced_mana(&declared.hybrid, declared.x.as_ref());
        let lock = quoted.payment.lock.as_ref();
        return Ok((locked_activation_total(cost, lock)?, OpenCut::None));
    }
    let base = optional_costs::announced_base(txn, &quoted)?;
    let cast = quoted.cast.as_mut().ok_or("missing quoted cast")?;
    cast.base = base;
    let from = cast.from;
    let targets = u32::try_from(quoted.targets.count()).map_err(|_| "target count")?;
    let mut open = match targets {
        0 => txn.open_target_cut(quoted.source_id()?, quoted.controller, from)?,
        _ => OpenCut::None,
    };
    for slot in optional_costs::pick_slots(txn, &quoted)? {
        if slot.picked.is_none() {
            open = open.and(&optional_costs::most_reduction(txn, &quoted, slot.option)?);
        }
    }
    Ok((spell_lock_at(txn, &quoted, targets)?.1, open))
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
    if !crate::engine::proposals::timing_stands(txn, entry)? {
        return Err("target timing permission lost".into());
    }
    // CR 601.2c, 601.2f: the targets are announced; the total reads them.
    let targets = u32::try_from(entry.targets.count()).map_err(|_| "target count")?;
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

/// CR 601.2f: it reads only the targets already bound and reports no open
/// cut, so an "if it targets" reduction waiting on an unbound target is
/// left out and the quote overstates; overstating is safe.
fn quote_announced_targets_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    adding: u32,
) -> Result<ManaCost, String> {
    let open = matches!(txn.state.rules.frame, Frame::Targets { .. });
    let entry = txn.top()?;
    if !open || entry.controller != viewer || !entry.kind.is_spell() || entry.payment.lock.is_some()
    {
        return Err("no spell of this player is announcing targets".into());
    }
    let targets = u32::try_from(entry.targets.count())
        .ok()
        .and_then(|n| n.checked_add(adding))
        .ok_or("target count")?;
    Ok(spell_lock_at(txn, entry, targets)?.1)
}

/// CR 118.9, 601.2b, 601.2f: publish the announced base when it replaces
/// printed mana. A face-down cast never consults the hidden face for comparison.
pub(in crate::engine) fn stack_base_cost(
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
        SpendOnly::add_x(definition.spend_only.as_ref(), &mut base, x);
        for choice in entry.declaration.hybrid.iter().take(symbols.hybrid.len()) {
            choice.add_to(&mut base);
        }
    }
    Ok((face_down || Some(&base) != definition.characteristics.payable_cost()).then_some(base))
}

/// CR 601.2f: the lock and total for `entry` with `targets` announced.
fn spell_lock_at(
    txn: &RulesTxn,
    entry: &StackInstance,
    targets: u32,
) -> Result<(CostLock, ManaCost), String> {
    let chosen = entry.targets.priced(txn);
    let cast = entry.cast_facts()?;
    let source = entry.source_id()?;
    let lock = txn.cost_lock_inputs(
        source,
        entry.controller,
        (cast.from, entry.permission()),
        targets,
        &chosen,
        (entry.declaration.x.as_ref(), entry.declaration.chosen()),
    )?;
    let total = txn.construct_spell_cost(source, cast, &entry.declaration, &lock)?;
    Ok((lock, total))
}
