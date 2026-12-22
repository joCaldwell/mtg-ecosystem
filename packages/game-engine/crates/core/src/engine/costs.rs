//! CR 118.7/118.9d, 601.2f-h, 903.8 (frozen 2026-11-06):
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//! Tax is a historical fact authenticated by accepted-input replay.
//! Never validate a locked total by consulting the later battlefield.
use super::*;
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
}

#[derive(Default)]
pub(super) struct SpellCostChoices<'a> {
    pub optional: &'a [String],
    pub mode_mask: Option<u8>,
    /// CR 608.2g, 118.9: what the effect casting this spell pays in place
    /// of its mana cost.
    pub cost: PlayCost,
    /// CR 611.2a, 702.143a: the permission it is cast under, if any.
    pub permission: Option<casting::PlayPermissionId>,
}
/// Pure construction: substitute only base, then the X part
/// ([`mtg_contracts::x_part`]), additionals and increases.
pub fn total_cost(
    mut base: ManaCost,
    x_part: &Quantity,
    additionals: &[ManaCost],
    increases: &Quantity,
) -> ManaCost {
    base.generic.add(x_part);
    for cost in additionals {
        base.generic.add(&cost.generic);
        base.colored.extend_from_slice(&cost.colored);
    }
    base.generic.add(increases);
    base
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
    mut cost: ManaCost,
    lock: Option<&CostLock>,
) -> Result<ManaCost, String> {
    if let Some(lock) = lock {
        if lock.increases != Quantity::zero() {
            return Err("activation cost lock with tax".into());
        }
        apply_static_cost_changes(&mut cost, &lock.static_changes)?;
    }
    Ok(cost)
}

pub fn entry_cost_lock_charge(entry: &StackInstance) -> usize {
    entry
        .cost_lock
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

    #[inline]
    pub(super) fn validate_hybrid_colors(
        &self,
        source: ObjectId,
        colors: &[HybridPayment],
    ) -> Result<(), String> {
        validate_hybrid_colors(self, source, colors)
    }

    /// CR 107.4e-f, 601.2b, 602.2b: the hybrid symbols this entry's spell or
    /// activated ability announces.
    #[inline]
    pub(crate) fn entry_hybrid_symbols(
        &self,
        entry: &StackInstance,
    ) -> Result<&[ColorHybridSymbol], String> {
        entry_hybrid_symbols(self, entry)
    }

    #[inline]
    pub(super) fn construct_spell_cost(
        &self,
        source: ObjectId,
        from: Zone,
        x: Option<&Quantity>,
        choices: SpellCostChoices<'_>,
        hybrid: Option<&[HybridPayment]>,
        lock: &CostLock,
    ) -> Result<ManaCost, String> {
        construct_spell_cost(self, source, from, x, choices, hybrid, lock)
    }

    /// CR 601.2b, 601.2f: the total `entry` would lock at with `hybrid`
    /// announced and no targets yet, and whether its targets could lower it.
    #[inline]
    pub(in crate::engine) fn hybrid_quote(
        &self,
        entry: &StackInstance,
        hybrid: &[HybridPayment],
    ) -> Result<(ManaCost, bool), String> {
        hybrid_quote(self, entry, hybrid)
    }

    /// CR 118.9, 601.2b, 601.2f: the total `entry` would lock with just
    /// this alternative cost announced, before its targets.
    #[inline]
    pub(in crate::engine) fn alternative_cost_quote(
        &self,
        entry: &StackInstance,
        cost: &OptionalCostDeclaration,
    ) -> Result<ManaCost, String> {
        alternative_cost_quote(self, entry, cost)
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
        Zone::Stack => {
            txn.state
                .rules
                .stack
                .iter()
                .find(|entry| {
                    entry.kind.is_spell() && entry.source_id().is_ok_and(|s| s.card == object.card)
                })
                .ok_or("spell without a stack entry")?
                .cast_from
        }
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
                        .paid_costs
                        .as_deref()
                        .map_or(0, stored_history::payload_charge),
                )
                .saturating_add(
                    entry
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
fn validate_hybrid_colors(
    txn: &RulesTxn,
    source: ObjectId,
    colors: &[HybridPayment],
) -> Result<(), String> {
    stack_costs::validate_hybrid_choice(
        &txn.proposal_definition(source, txn.is_face_down(source))?
            .characteristics
            .hybrid_mana,
        colors,
    )
}
fn entry_hybrid_symbols<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Result<&'txn [ColorHybridSymbol], String> {
    Ok(match entry.kind {
        // CR 118.9, 608.2g: a cast without its mana cost pays no symbol.
        StackKind::Spell if casting::replaces_mana_cost(txn, entry) => &[],
        StackKind::Spell => &txn.stack_definition(entry)?.characteristics.hybrid_mana,
        StackKind::Activated { .. } => &txn.entry_activated(entry)?.hybrid_mana,
        _ => &[],
    })
}

/// The cost route of a specific cast proposal (CR 601.2b, 118.9).
pub(super) enum CastRoute {
    Resolution,
    FaceDown,
    Permission,
    Aftermath,
    Retrace,
    JumpStart,
    Escape,
    Disturb,
    Flashback,
    Foretell,
    Ordinary,
}

/// Select the base mana before increases, reductions and additional costs
/// (CR 601.2f). A printed graveyard route applies only without a grant.
pub(super) fn cast_route(
    txn: &RulesTxn,
    source: ObjectId,
    from: Zone,
    definition: &Definition,
    choices: &SpellCostChoices<'_>,
    x: Option<&Quantity>,
    hybrid: Option<&[HybridPayment]>,
) -> Result<(CastRoute, ManaCost), String> {
    use CastRoute::*;
    let permission_cost = (choices.permission.as_ref()).and_then(|id| txn.permission_cost(id));
    // CR 118.9, 702.143a: a foretold card cast from exile pays its
    // foretell cost rather than its mana cost.
    let granted = match choices.permission {
        Some(casting::PlayPermissionId::Exile(designation)) if from == Zone::Exile => txn
            .physical_definition(source.card)?
            .hand_exile
            .as_ref()
            .filter(|action| action.designation() == Some(designation))
            .and_then(|action| action.cast_cost().cloned()),
        _ => None,
    };
    // CR 118.9, 702.74a: an announced alternative cost replaces the
    // mana cost of a hand or command-zone cast.
    let alternative = if let Some(cost) = definition
        .alternative_cost
        .as_ref()
        .filter(|cost| choices.optional.contains(&cost.identity))
    {
        if optional_costs::alternative_cost_in_zone(
            txn,
            definition,
            from,
            choices.permission.as_ref(),
        )
        .is_none()
            || granted.is_some()
            || !choices.cost.is_printed()
            || x.is_some()
            || hybrid.is_some()
        {
            return Err("alternative cost announced outside its casting route".into());
        }
        // CR 118.9: the alternative's mana term replaces the mana
        // cost; with none ("without paying its mana cost", or only
        // life and objects) nothing is paid in its place.
        Some(
            cost.mana_term()
                .cloned()
                .unwrap_or_else(mana_permanents::zero_mana_cost),
        )
    } else {
        None
    };
    let printed = || definition.characteristics.mana_cost.clone();
    Ok(match from {
        // CR 118.9a/d, 107.3b: a resolving effect's alternative replaces
        // only the mana cost: its X is 0 and no hybrid is paid. An X only
        // an additional cost has is announced as usual (CR 107.3a).
        _ if !choices.cost.is_printed() => {
            if txn.is_face_down(source)
                || hybrid.is_some()
                || (definition.announces_x() && x.is_some_and(|x| *x != Quantity::zero()))
            {
                return Err(
                    "a resolution cast's alternative pays no X, hybrid or face-down cost".into(),
                );
            }
            (
                Resolution,
                match &choices.cost {
                    PlayCost::Alternative { mana } => mana.clone(),
                    _ => zero_mana_cost(),
                },
            )
        }
        // CR 702.37a, c: a face-down spell pays {3}.
        _ if txn.is_face_down(source) => {
            if x.is_some() || hybrid.is_some() {
                return Err("a face-down cast announces no X or hybrid".into());
            }
            (FaceDown, FaceDownCast::cast_cost())
        }
        // CR 118.9, 118.9a, 702.34a: a permission's own alternative cost
        // replaces the mana cost and excludes every other; one that exiles
        // the spell is flashback.
        _ if permission_cost.is_some()
            || (matches!(from, Zone::Graveyard { .. }) && choices.permission.is_some()) =>
        {
            let route = if casting::uses_flashback(permission_cost, None) {
                Flashback
            } else {
                Permission
            };
            match permission_cost.and_then(|cost| cost.alternative.as_ref()) {
                None => (route, alternative.unwrap_or_else(printed)),
                Some(_) if alternative.is_some() => {
                    return Err("a second alternative cost for one cast".into());
                }
                Some(PermissionMana::OwnManaCost)
                    if definition.characteristics.front_face_mana_value.is_some() =>
                {
                    return Err("a face without a mana cost pays none".into());
                }
                Some(PermissionMana::OwnManaCost) => (route, printed()),
                // CR 107.3b: the mana cost's X is 0 when it isn't paid.
                Some(PermissionMana::Cost(_))
                    if hybrid.is_some()
                        || (definition.announces_x()
                            && x.is_some_and(|x| *x != Quantity::zero())) =>
                {
                    return Err("a stated alternative cost announces no X or hybrid".into());
                }
                Some(PermissionMana::Cost(mana)) => (route, mana.clone()),
            }
        }
        // CR 702.127a, 702.81a, 702.133a: each uses this face's mana
        // cost. Retrace and jump-start handle discards separately.
        Zone::Graveyard { .. } if definition.aftermath => (Aftermath, printed()),
        Zone::Graveyard { .. } if definition.retrace => (Retrace, printed()),
        Zone::Graveyard { .. } if definition.has_graveyard_discard() => (JumpStart, printed()),
        // CR 702.138a, 702.146a, 702.34a: the route supplies the mana cost.
        Zone::Graveyard { .. } => {
            if let Some(escape) = &definition.escape {
                if x.is_some() || hybrid.is_some() {
                    return Err("escape cost announces no X or hybrid".into());
                }
                (Escape, escape.mana.clone())
            } else if source.face == CardFace::Back
                && let Some(cost) = txn.card_definition(source.card)?.transformed_cast_cost()
            {
                (Disturb, cost.clone())
            } else {
                if x.is_some() || hybrid.is_some() {
                    return Err("flashback cost announces no X or hybrid".into());
                }
                (
                    Flashback,
                    definition
                        .flashback
                        .clone()
                        .ok_or("graveyard cast without flashback")?,
                )
            }
        }
        _ => match granted {
            Some(mana) => (Foretell, mana),
            None => (Ordinary, alternative.unwrap_or_else(printed)),
        },
    })
}

fn construct_spell_cost(
    txn: &RulesTxn,
    source: ObjectId,
    from: Zone,
    x: Option<&Quantity>,
    choices: SpellCostChoices<'_>,
    hybrid: Option<&[HybridPayment]>,
    lock: &CostLock,
) -> Result<ManaCost, String> {
    // CR 601.2f, 708.4: the spell as proposed, face down when cast so.
    let definition = txn.proposal_definition(source, txn.is_face_down(source))?;
    if !casting::allows_cast_origin(source.face, definition, from) {
        return Err("spell cannot be cast from that zone".into());
    }
    let program = definition
        .spell
        .as_ref()
        .ok_or("missing spell cost program")?;
    if lock.increases.is_negative() {
        return Err("negative locked increase".into());
    }
    optional_costs::validate_cost_selections(
        program
            .optional_additional_costs
            .iter()
            .chain(&definition.alternative_cost),
        choices.optional,
    )?;
    let mut additional = vec![];
    if let Some(mask) = choices.mode_mask {
        let modal = definition
            .modal_spell
            .as_ref()
            .filter(|modal| modal.selections.contains_key(&mask))
            .ok_or("unknown mode selection for spell cost")?;
        additional.extend(
            modal
                .selected_cost_terms(mask, false)?
                .into_iter()
                .filter_map(|term| match term {
                    CostTerm::Mana { cost } => Some(cost),
                    _ => None,
                }),
        );
    }
    let (_, mut cost) = cast_route(txn, source, from, definition, &choices, x, hybrid)?;
    for identity in choices.optional {
        if definition
            .alternative_cost
            .as_ref()
            .is_some_and(|cost| cost.identity == *identity)
        {
            continue;
        }
        additional.extend(
            program
                .optional_additional_costs
                .iter()
                .find(|c| c.identity == *identity)
                .ok_or("foreign additional cost")?
                .mana_term()
                .cloned(),
        );
    }
    if let Some(colors) = hybrid {
        txn.validate_hybrid_colors(source, colors)?;
        for choice in colors {
            choice.add_to(&mut cost);
        }
    }
    let mut cost = total_cost(
        cost,
        // CR 107.3i, 202.3e: each X in the mana cost adds the announced X.
        &mtg_contracts::x_part(definition.characteristics.mana_cost_x, x),
        &additional,
        &lock.increases,
    );
    apply_static_cost_changes(&mut cost, &lock.static_changes)?;
    Ok(cost)
}
fn hybrid_quote(
    txn: &RulesTxn,
    entry: &StackInstance,
    hybrid: &[HybridPayment],
) -> Result<(ManaCost, bool), String> {
    if !entry.kind.is_spell() {
        let cost = txn
            .entry_activated(entry)?
            .announced_cost(hybrid, entry.x.as_ref());
        return Ok((
            locked_activation_total(cost, entry.cost_lock.as_ref())?,
            false,
        ));
    }
    let mut quoted = entry.clone();
    quoted.hybrid_colors = hybrid.to_vec();
    let reducible =
        txn.cost_reduced_by_targets(entry.source_id()?, entry.controller, entry.cast_from)?;
    Ok((spell_lock_at(txn, &quoted, 0)?.1, reducible))
}
fn alternative_cost_quote(
    txn: &RulesTxn,
    entry: &StackInstance,
    cost: &OptionalCostDeclaration,
) -> Result<ManaCost, String> {
    let mut quoted = entry.clone();
    quoted.selected_additional_costs = Some(vec![cost.identity.clone()]);
    Ok(spell_lock_at(txn, &quoted, 0)?.1)
}
fn lock_spell_cost(txn: &mut RulesTxn) -> Result<(), String> {
    let entry = txn.top()?;
    if !entry.kind.is_spell() {
        return Ok(());
    }
    if entry.cost_lock.is_some() {
        return txn.validate_cost_lock(entry);
    }
    if !txn.entry_hybrid_symbols(entry)?.is_empty() {
        txn.validate_hybrid_colors(entry.source_id()?, &entry.hybrid_colors)?;
    }
    // CR 601.2c, 601.2f: the targets are announced; the total reads them.
    let targets = u32::try_from(txn.bound_target_count(entry)).map_err(|_| "target count")?;
    let (lock, total) = spell_lock_at(txn, entry, targets)?;
    let entry = txn
        .rules_mut()
        .stack
        .last_mut()
        .ok_or("missing lock entry")?;
    entry.total_cost = total;
    entry.cost_lock = Some(lock);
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
    if !open || entry.controller != viewer || !entry.kind.is_spell() || entry.cost_lock.is_some() {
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
    if !entry.kind.is_spell() || entry.cast_from == Zone::Stack {
        return Ok(None);
    }
    let source = entry.source_id()?;
    let face_down = txn.is_face_down(source);
    let definition = txn.proposal_definition(source, face_down)?;
    let (_, base) = cast_route(
        txn,
        source,
        entry.cast_from,
        definition,
        &SpellCostChoices {
            optional: entry.selected_additional_costs.as_deref().unwrap_or(&[]),
            mode_mask: entry.mode_mask,
            cost: entry.play_cost.clone(),
            permission: entry.play_permission.clone(),
        },
        entry.x.as_ref(),
        (!entry.hybrid_colors.is_empty()).then_some(entry.hybrid_colors.as_slice()),
    )?;
    Ok((face_down || base != definition.characteristics.mana_cost).then_some(base))
}

/// CR 601.2f: the lock and total for `entry` with `targets` announced.
fn spell_lock_at(
    txn: &RulesTxn,
    entry: &StackInstance,
    targets: u32,
) -> Result<(CostLock, ManaCost), String> {
    let chosen = entry_object_targets(entry);
    let lock = txn.cost_lock_inputs(
        entry.source_id()?,
        entry.controller,
        entry.cast_from,
        targets,
        &chosen,
        entry.x.as_ref(),
    )?;
    let total = txn.construct_spell_cost(
        entry.source_id()?,
        entry.cast_from,
        entry.x.as_ref(),
        SpellCostChoices {
            optional: entry.selected_additional_costs.as_deref().unwrap_or(&[]),
            mode_mask: entry.mode_mask,
            cost: entry.play_cost.clone(),
            permission: entry.play_permission.clone(),
        },
        (!entry.hybrid_colors.is_empty()).then_some(entry.hybrid_colors.as_slice()),
        &lock,
    )?;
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
        let valid_hybrid = entry.hybrid_colors.is_empty()
            || stack_costs::validate_hybrid_choice(symbols, &entry.hybrid_colors).is_ok();
        return if entry.cost_lock.is_none()
            && valid_hybrid
            && entry.paid.is_none()
            && entry.total_cost == zero_mana_cost()
            && entry.cast_from == Zone::Stack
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
    let unfinished =
        entry.paid.is_none() && matches!(frame, Frame::Fault { .. } | Frame::Finished { .. });
    if choosing && (!needs_choice || entry.paid.is_some())
        || (unfinished && !needs_choice && !entry.hybrid_colors.is_empty())
        || (!unfinished
            && (!entry.hybrid_colors.is_empty()) != (needs_choice && !choosing && !declaring))
    {
        return Err("hybrid announcement binding invariant".into());
    }
    if !entry.hybrid_colors.is_empty() {
        stack_costs::validate_hybrid_choice(symbols, &entry.hybrid_colors)?;
    }
    if !entry.kind.is_spell() {
        // CR 601.2b, 602.2b: an activation's X precedes its hybrid symbols.
        if !entry.hybrid_colors.is_empty()
            && entry.x.is_none()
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
        let announcing = entry.paid.is_none()
            && matches!(frame, Frame::ChooseModes {cast} | Frame::HybridCost {cast} | Frame::AnnounceX {cast} | Frame::AnnounceCounterRemoval {cast} | Frame::Targets {cast} | Frame::EntityTargets {cast} | Frame::Divide {cast} | Frame::StackTargets {cast} | Frame::PlayerTargets {cast} if cast.stack_id == entry.id);
        // CR 601.2f, 119.4: a computed life cost, and only one, locks a
        // number, never below 0.
        let life_locked = match &entry.cost_lock {
            Some(lock) if activation => {
                lock.life
                    .as_ref()
                    .is_none_or(|life| *life >= Quantity::zero())
                    && lock.life.is_some()
                        == txn.entry_activated(entry)?.cost.computed_life().is_some()
            }
            _ => true,
        };
        return match &entry.cost_lock {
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
    // CR 601.2b: optional additional costs, then X, then hybrid symbols are
    // announced in order, and the cost locks (CR 601.2f) only after all of
    // them. A game that ends mid-announcement keeps that prefix.
    let definition = txn.stack_definition(entry)?;
    let additional_pending = !txn.optional_cost_declarations(entry)?.is_empty()
        && entry.selected_additional_costs.is_none();
    let hybrid_pending = needs_choice && entry.hybrid_colors.is_empty();
    let x_pending = definition.cost_announces_x() && entry.x.is_none();
    if (!entry.hybrid_colors.is_empty() && additional_pending)
        || (entry.x.is_some() && additional_pending)
        || (!entry.hybrid_colors.is_empty() && x_pending)
        || (entry.cost_lock.is_some() && (additional_pending || hybrid_pending || x_pending))
    {
        return Err("spell announcement order invariant".into());
    }
    if let Some(lock) = &entry.cost_lock {
        if lock.life.is_some() {
            return Err("spell cost lock holds activation life".into());
        }
        if matches!(txn.underlying_mana_frame(&txn.state.rules.frame)?,
                Frame::ChooseModes {cast} | Frame::AdditionalCosts {cast} | Frame::HybridCost {cast} | Frame::AnnounceX {cast} | Frame::AnnounceCounterRemoval {cast} | Frame::Targets {cast} | Frame::EntityTargets {cast} | Frame::Divide {cast} | Frame::StackTargets {cast} | Frame::PlayerTargets {cast} if cast.stack_id == entry.id)
        {
            return Err("spell cost locked before announcement choices".into());
        }
        if (!matches!(entry.cast_from, Zone::Command { .. }) && lock.increases != Quantity::zero())
            || entry.total_cost
                != txn.construct_spell_cost(
                    entry.source_id()?,
                    entry.cast_from,
                    entry.x.as_ref(),
                    SpellCostChoices {
                        optional: entry.selected_additional_costs.as_deref().unwrap_or(&[]),
                        mode_mask: entry.mode_mask,
                        cost: entry.play_cost.clone(),
                        permission: entry.play_permission.clone(),
                    },
                    (!entry.hybrid_colors.is_empty()).then_some(entry.hybrid_colors.as_slice()),
                    lock,
                )?
        {
            return Err("locked spell total invariant".into());
        }
        return Ok(());
    }
    let frame = txn.underlying_mana_frame(&txn.state.rules.frame)?;
    // Only an unpaid entry may lack its lock: payment follows the lock.
    if entry.paid.is_none()
        && (matches!(frame,
            Frame::ChooseModes {cast} | Frame::AdditionalCosts {cast} | Frame::HybridCost {cast} | Frame::AnnounceX {cast} | Frame::AnnounceCounterRemoval {cast} | Frame::Targets {cast} | Frame::EntityTargets {cast} | Frame::Divide {cast} | Frame::StackTargets {cast} | Frame::PlayerTargets {cast} if cast.stack_id == entry.id)
            || matches!(frame, Frame::Fault { .. } | Frame::Finished { .. }))
    {
        return Ok(());
    }
    Err("missing spell cost lock".into())
}
