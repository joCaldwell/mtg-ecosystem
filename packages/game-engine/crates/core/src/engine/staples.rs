//! Finite staples. Pinned CR 115.1, 400.7, 603.5, 603.10a, 608.2b,
//! 701.8a-b, 701.23a-b/e, 701.24a-b and 903.9a-b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{AbsentReason, Amount, Ref, Resolved, Stat};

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
    ) -> Result<bool, String> {
        object_target_legal_for(self, entry, object, spec)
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
    ) -> Result<bool, String> {
        entry_target_legal(self, entry, object, spec, x)
    }

    /// CR 115.1, 601.2c, 608.2b: whether `object` is a legal target of an
    /// object domain for `controller`, with `source` the targeting
    /// characteristics (last known once the source has left) and
    /// `source_object` its identity, which a controlled-creature target and
    /// "another" exclude. Announcement before the stack entry exists and
    /// the resolution recheck share this test, reading a trigger's frozen
    /// `event` binding. A missing object is not legal; a failed layer read
    /// is an error.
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
        event: Option<&triggers::EventBinding>,
    ) -> Result<bool, String> {
        object_target_legal_by(
            self,
            object,
            controller,
            source,
            source_object,
            spec,
            x,
            event,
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
    let slot = if program.variable_target_count().is_some() {
        0
    } else {
        slot
    };
    match program.targets.get(slot) {
        Some(spec) => txn.object_target_legal_for(entry, object, spec),
        None => Ok(false),
    }
}
fn object_target_legal_for(
    txn: &RulesTxn,
    entry: &StackInstance,
    object: ObjectId,
    spec: &mtg_contracts::TargetSpec,
) -> Result<bool, String> {
    txn.entry_target_legal(entry, object, spec, XBound::Entry(entry.x.as_ref()))
}
fn object_target_legal_before_x(
    txn: &RulesTxn,
    entry: &StackInstance,
    object: ObjectId,
    spec: &mtg_contracts::TargetSpec,
) -> Result<bool, String> {
    txn.entry_target_legal(entry, object, spec, XBound::Unannounced)
}
fn entry_target_legal(
    txn: &RulesTxn,
    entry: &StackInstance,
    object: ObjectId,
    spec: &mtg_contracts::TargetSpec,
    x: XBound<'_>,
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
        entry.kind.event_binding().ok(),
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
    event: Option<&triggers::EventBinding>,
) -> Result<bool, String> {
    if txn.protected_from(object, source) != Ok(false) {
        return Ok(false);
    }
    let measured;
    let spec = match spec.filter.as_ref().and_then(|f| f.predicate.as_ref()) {
        Some(predicate) if predicate.computed_bounds().next().is_some() => {
            match predicate
                .measured(&mut |value| target_bound(txn, source_object, source, x, value))?
            {
                Resolved::Present(predicate) => {
                    let mut fixed = spec.clone();
                    if let Some(filter) = &mut fixed.filter {
                        filter.predicate = Some(predicate);
                    }
                    measured = fixed;
                    &measured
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
            txn.permanent_target_legal(object, controller, source_object, spec, event)?
        }
        TargetDomain::GraveyardCard { .. }
        | TargetDomain::OwnGraveyardCreatureCard
        | TargetDomain::OwnGraveyardCard => txn
            .current(object)
            .is_ok_and(|o| txn.graveyard_target_legal_for(o, controller, spec)),
        TargetDomain::AnyDamageTarget => {
            txn.creature_or_planeswalker(object)? && txn.targetable_by(object, controller)?
        }
        TargetDomain::PlayerOrPlaneswalker => {
            txn.is_battlefield_planeswalker(object) && txn.targetable_by(object, controller)?
        }
        _ => false,
    })
}

/// CR 601.2b-c, 608.2b: a target bound read when the target is chosen and
/// again as the entry starts to resolve: X as announced (`None` before
/// it is), or the source's own stat, as it is now or, once it has left,
/// from `source`, its last known characteristics (CR 113.7a). A source
/// with no identity (a copy not yet on the stack) reads `source`. CR 107.2:
/// an object with no power or toughness has 0.
fn target_bound(
    txn: &RulesTxn,
    source_object: Option<ObjectId>,
    source: &Characteristics,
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
            let current = source_object.and_then(|id| txn.current_source_facts(id).ok());
            let c = current
                .as_ref()
                .map_or(source, |facts| &facts.characteristics);
            match stat {
                Stat::Power => c.power.clone().unwrap_or_default(),
                Stat::Toughness => c.toughness.clone().unwrap_or_default(),
                Stat::ManaValue => source_object
                    .map_or_else(|| c.printed_mana_value(), |id| txn.mana_value_of(id, c)),
            }
        }
        Amount::Sum { terms } => {
            let mut total = Quantity::zero();
            for term in terms {
                match target_bound(txn, source_object, source, x, term)? {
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
            target_bound(txn, source_object, source, x, minuend)?,
            target_bound(txn, source_object, source, x, subtrahend)?,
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
        _ => return Err("unaudited target bound".into()),
    })))
}
