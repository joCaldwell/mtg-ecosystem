//! Finite staples. Pinned CR 115.1, 400.7, 603.5, 603.10a, 608.2b,
//! 701.8a-b, 701.23a-b/e, 701.24a-b and 903.9a-b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{AbsentReason, Amount, EventObjectRole, Ref, Resolved, Stat};

impl RulesTxn {
    #[inline]
    pub(crate) fn creature_or_planeswalker(&self, id: ObjectId) -> Result<bool, String> {
        creature_or_planeswalker(self, id)
    }

    #[inline]
    pub(crate) fn object_target_legal(
        &self,
        entry: &StackInstance,
        slot: usize,
        object: ObjectId,
    ) -> Result<bool, String> {
        object_target_legal(self, entry, slot, object)
    }

    #[inline]
    pub(super) fn object_target_legal_for(
        &self,
        entry: &StackInstance,
        object: ObjectId,
        spec: &mtg_contracts::TargetSpec,
        pick: Option<PlayerId>,
    ) -> Result<bool, String> {
        object_target_legal_for(self, entry, object, spec, pick)
    }

    /// CR 601.2b-c: the entry's target criteria before X is announced.
    #[inline]
    pub(super) fn object_target_legal_before_x(
        &self,
        entry: &StackInstance,
        object: ObjectId,
        spec: &mtg_contracts::TargetSpec,
    ) -> Result<bool, String> {
        object_target_legal_before_x(self, entry, object, spec)
    }

    #[inline]
    fn entry_target_legal(
        &self,
        entry: &StackInstance,
        object: ObjectId,
        spec: &mtg_contracts::TargetSpec,
        x: XBound<'_>,
        pick: Option<PlayerId>,
    ) -> Result<bool, String> {
        entry_target_legal(self, entry, object, spec, x, pick)
    }

    /// CR 115.1, 601.2c, 608.2b: whether `object` is a legal target of an
    /// object domain for `controller`, with `source` the targeting
    /// characteristics (last known once the source has left) and
    /// `source_object` its identity, which a controlled-creature target and
    /// "another" exclude. Announcement before the stack entry exists and
    /// the resolution recheck share this test, reading `binding`. A missing
    /// object is not legal; a failed layer read is an error.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub(super) fn object_target_legal_by(
        &self,
        object: ObjectId,
        controller: PlayerId,
        source: &Characteristics,
        source_object: Option<ObjectId>,
        spec: &mtg_contracts::TargetSpec,
        x: XBound<'_>,
        binding: removal::TargetBinding<'_>,
    ) -> Result<bool, String> {
        object_target_legal_by(
            self,
            object,
            controller,
            source,
            source_object,
            spec,
            x,
            binding,
        )
    }
}

fn creature_or_planeswalker(txn: &RulesTxn, id: ObjectId) -> Result<bool, String> {
    txn.is_permanent_damage_recipient(id)
}
fn object_target_legal(
    txn: &RulesTxn,
    entry: &StackInstance,
    slot: usize,
    object: ObjectId,
) -> Result<bool, String> {
    let Ok(program) = txn.program_for(entry) else {
        return Ok(false);
    };
    // CR 601.2c: every member of a variable occurrence reads its one spec;
    // a per-player member also reads the player it was picked for.
    let (spec, pick) = match program.variable_target_count() {
        None => (slot, None),
        Some(
            mtg_contracts::kir::VariableTargetCount::Any
            | mtg_contracts::kir::VariableTargetCount::X
            | mtg_contracts::kir::VariableTargetCount::Computed { .. },
        ) => (0, None),
        Some(mtg_contracts::kir::VariableTargetCount::PerPlayer { .. }) => {
            match entry.declaration.target_players.get(slot) {
                Some(&player) => (0, Some(player)),
                None => return Ok(false),
            }
        }
    };
    match program.targets.get(spec) {
        Some(spec) => txn.object_target_legal_for(entry, object, spec, pick),
        None => Ok(false),
    }
}
fn object_target_legal_for(
    txn: &RulesTxn,
    entry: &StackInstance,
    object: ObjectId,
    spec: &mtg_contracts::TargetSpec,
    pick: Option<PlayerId>,
) -> Result<bool, String> {
    txn.entry_target_legal(
        entry,
        object,
        spec,
        XBound::Entry(entry.declaration.x.as_ref()),
        pick,
    )
}
fn object_target_legal_before_x(
    txn: &RulesTxn,
    entry: &StackInstance,
    object: ObjectId,
    spec: &mtg_contracts::TargetSpec,
) -> Result<bool, String> {
    txn.entry_target_legal(entry, object, spec, XBound::Unannounced, None)
}
fn entry_target_legal(
    txn: &RulesTxn,
    entry: &StackInstance,
    object: ObjectId,
    spec: &mtg_contracts::TargetSpec,
    x: XBound<'_>,
    pick: Option<PlayerId>,
) -> Result<bool, String> {
    let Ok(source) = txn.targeting_characteristics(entry) else {
        return Ok(false);
    };
    txn.object_target_legal_by(
        object,
        entry.controller,
        &source,
        Some(entry.source_id()?),
        spec,
        x,
        removal::TargetBinding {
            entry: Some(entry),
            pick,
        },
    )
}
#[allow(clippy::too_many_arguments)]
fn object_target_legal_by(
    txn: &RulesTxn,
    object: ObjectId,
    controller: PlayerId,
    source: &Characteristics,
    source_object: Option<ObjectId>,
    spec: &mtg_contracts::TargetSpec,
    x: XBound<'_>,
    binding: removal::TargetBinding<'_>,
) -> Result<bool, String> {
    if txn.target_barred(object, controller, source) != Ok(false) {
        return Ok(false);
    }
    let known;
    let predicate = spec.filter.as_ref().and_then(|f| f.predicate.as_ref());
    let spec = match predicate {
        Some(predicate)
            if predicate.computed_bounds().next().is_some() || predicate.reads_source_type() =>
        {
            let stats = BoundSource {
                facts: source,
                object: source_object,
                entry: binding.entry,
            };
            let chosen = predicate
                .reads_source_type()
                .then(|| linked_type(txn, source_object, binding.entry))
                .flatten();
            let linked = predicate.with_source_choice(chosen.as_ref());
            match linked.measured(&mut |value| target_bound(txn, stats, x, value))? {
                Resolved::Present(predicate) => {
                    let mut fixed = spec.clone();
                    if let Some(filter) = &mut fixed.filter {
                        filter.predicate = Some(predicate);
                    }
                    known = fixed;
                    &known
                }
                Resolved::Absent(_) => return Ok(false),
            }
        }
        _ => spec,
    };
    Ok(match spec.domain {
        TargetDomain::BattlefieldPermanent
        | TargetDomain::ControlledBattlefieldPermanent
        | TargetDomain::StackOrBattlefield => {
            txn.permanent_target_legal(object, controller, source_object, spec, binding)?
        }
        TargetDomain::GraveyardCard { .. }
        | TargetDomain::OwnGraveyardCreatureCard
        | TargetDomain::OwnGraveyardCard => txn.current(object).is_ok_and(|o| {
            txn.graveyard_target_legal_for(o, controller, source_object, spec, binding)
        }),
        TargetDomain::AnyDamageTarget => {
            txn.creature_or_planeswalker(object)? && txn.targetable_by(object, controller)?
        }
        TargetDomain::PlayerOrPlaneswalker => {
            txn.is_battlefield_planeswalker(object) && txn.targetable_by(object, controller)?
        }
        _ => false,
    })
}

/// CR 113.7a, 607.2d, 608.2b: the creature type the source chose as it
/// entered, read from the source as it is now or, once it has left, as it
/// last existed. `None` when it chose none.
fn linked_type(
    txn: &RulesTxn,
    source_object: Option<ObjectId>,
    entry: Option<&StackInstance>,
) -> Option<mtg_contracts::kir::PickedValue> {
    match entry {
        Some(entry) => txn.source_facts(entry),
        None => txn.current_source_facts(source_object?),
    }
    .ok()?
    .entry_selection?
    .chosen_type()
}

/// What a target bound is read from: the targeting source's characteristics
/// (last known once it has left) and identity, and the stack entry once
/// there is one.
#[derive(Clone, Copy)]
struct BoundSource<'a> {
    facts: &'a Characteristics,
    object: Option<ObjectId>,
    entry: Option<&'a StackInstance>,
}

/// CR 601.2b-c, 608.2b: a target bound read when the target is chosen and
/// again as the entry starts to resolve: X as announced (`None` before
/// it is), the triggering spell's recorded mana value, or the source's own
/// stat, as it is now or, once it has left, from its last known
/// characteristics (CR 113.7a). A source with no identity (a copy not yet
/// on the stack) reads those too. CR 107.2: an object with no power or
/// toughness has 0.
fn target_bound(
    txn: &RulesTxn,
    source: BoundSource<'_>,
    x: XBound<'_>,
    value: &Amount,
) -> Result<Option<Resolved<Quantity>>, String> {
    if let Some(fixed) = value.as_fixed() {
        return Ok(Some(Resolved::Present(fixed.clone())));
    }
    Ok(Some(Resolved::Present(match value {
        value if value.is_announced_x() => match x {
            XBound::Unannounced => return Ok(None),
            XBound::Entry(None) => return Ok(Some(Resolved::Absent(AbsentReason::NotPerformed))),
            XBound::Entry(Some(x)) => x.clone(),
        },
        Amount::StatOf {
            object: Ref::Source,
            stat,
        } => {
            let current = source
                .object
                .and_then(|id| txn.current_source_facts(id).ok());
            let c = current
                .as_ref()
                .map_or(source.facts, |facts| &facts.characteristics);
            match stat {
                Stat::Power => c.power.clone().unwrap_or_default(),
                Stat::Toughness => c.toughness.clone().unwrap_or_default(),
                Stat::ManaValue => source
                    .object
                    .map_or_else(|| c.printed_mana_value(), |id| txn.mana_value_of(id, c)),
            }
        }
        // CR 202.3e: its X counts even once the spell has left the stack.
        Amount::StatOf {
            object:
                Ref::EventObject {
                    role: EventObjectRole::CastSpell,
                },
            stat: Stat::ManaValue,
        } => source
            .entry
            .ok_or("triggering spell outside its trigger")?
            .kind
            .cast_mana_value()?,
        Amount::Sum { terms } => {
            let mut total = Quantity::zero();
            for term in terms {
                match target_bound(txn, source, x, term)? {
                    Some(Resolved::Present(term)) => total.add(&term),
                    other => return Ok(other),
                }
            }
            total
        }
        Amount::Difference {
            minuend,
            subtrahend,
        } => match (
            target_bound(txn, source, x, minuend)?,
            target_bound(txn, source, x, subtrahend)?,
        ) {
            (Some(Resolved::Present(mut total)), Some(Resolved::Present(less))) => {
                total.subtract(&less);
                total
            }
            (Some(Resolved::Absent(reason)), _) | (_, Some(Resolved::Absent(reason))) => {
                return Ok(Some(Resolved::Absent(reason)));
            }
            _ => return Ok(None),
        },
        // CR 903.4f: read only as an activation's locked life cost.
        Amount::CommanderIdentityColors { .. } => {
            return Err("commander identity colors outside an activation's life cost".into());
        }
        _ => return Err("unaudited target bound".into()),
    })))
}

/// CR 601.2c, 101.4: a per-player pick's place in turn order from
/// `controller`, or `None` for a player outside the pick's set. The
/// admitted sets are each player and the controller's opponents.
pub(in crate::engine) fn per_player_rank(
    controller: PlayerId,
    players: &mtg_contracts::kir::PlayerExpr,
    player: PlayerId,
) -> Result<Option<u8>, String> {
    use mtg_contracts::kir::PlayerExpr;
    let rank = (player.0 + 4 - controller.0 % 4) % 4;
    match players {
        PlayerExpr::EachPlayer => Ok(Some(rank)),
        PlayerExpr::OpponentsOf { player: of } if of.is_you() => Ok((rank != 0).then_some(rank)),
        _ => Err("per-player pick outside the admitted player sets".into()),
    }
}
