//! Finite staples. Pinned CR 115.1, 400.7, 603.5, 603.10a, 608.2b,
//! 701.8a-b, 701.23a-b/e, 701.24a-b and 903.9a-b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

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
    /// characteristics and `source_object` its identity, which a
    /// controlled-creature target and "another" exclude. Announcement before
    /// the stack entry exists and the resolution recheck share this test.
    /// A missing object is not legal; a failed layer read is an error.
    #[inline]
    pub(super) fn object_target_legal_by(
        &self,
        object: ObjectId,
        controller: PlayerId,
        source: &Characteristics,
        source_object: Option<ObjectId>,
        spec: &mtg_contracts::TargetSpec,
        x: XBound<'_>,
    ) -> Result<bool, String> {
        object_target_legal_by(self, object, controller, source, source_object, spec, x)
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
    let Ok(source) = txn.targeting_source(entry, spec.requires_source_power()) else {
        return Ok(false);
    };
    txn.object_target_legal_by(
        object,
        entry.controller,
        &source,
        Some(entry.source_id()?),
        spec,
        x,
    )
}
fn object_target_legal_by(
    txn: &RulesTxn,
    object: ObjectId,
    controller: PlayerId,
    source: &Characteristics,
    source_object: Option<ObjectId>,
    spec: &mtg_contracts::TargetSpec,
    x: XBound<'_>,
) -> Result<bool, String> {
    if txn.protected_from(object, source) != Ok(false) {
        return Ok(false);
    }
    Ok(match spec.domain {
        TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent => txn
            .permanent_target_legal(
                object,
                controller,
                source_object,
                source.power.as_ref(),
                spec,
            )?,
        TargetDomain::GraveyardCard { .. }
        | TargetDomain::OwnGraveyardCreatureCard
        | TargetDomain::OwnGraveyardCard => txn
            .current(object)
            .is_ok_and(|o| txn.graveyard_target_legal_for(o, controller, spec, x)),
        TargetDomain::AnyDamageTarget | TargetDomain::CreatureOrPlaneswalker => {
            txn.creature_or_planeswalker(object)? && txn.targetable_by(object, controller)?
        }
        TargetDomain::PlayerOrPlaneswalker => {
            txn.is_battlefield_planeswalker(object) && txn.targetable_by(object, controller)?
        }
        // CR 109.2: "creature you control" means a creature permanent on the battlefield.
        TargetDomain::ControlledBattlefieldCreature => {
            txn.is_battlefield_creature(object)?
                && txn
                    .current(object)
                    .is_ok_and(|o| o.controller == controller && Some(o.id) != source_object)
                && if spec.filter.is_some() {
                    txn.permanent_target_legal(
                        object,
                        controller,
                        source_object,
                        source.power.as_ref(),
                        spec,
                    )?
                } else {
                    txn.targetable_by(object, controller)?
                }
        }
        TargetDomain::BlockingBattlefieldCreature => {
            txn.is_blocking_creature(object)? && txn.targetable_by(object, controller)?
        }
        // CR 109.2: "target creature" means a creature permanent on the battlefield.
        _ => txn.is_battlefield_creature(object)? && txn.targetable_by(object, controller)?,
    })
}
