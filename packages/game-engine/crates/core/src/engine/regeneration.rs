//! Create and perform regeneration shields (CR 701.19, 506.4, 704.5h).
//! Replacement selection belongs to the common replacement settlement.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Ref, SetExpr};

pub(super) fn creates_shield(event: &ProposedEvent) -> bool {
    matches!(event, ProposedEvent::CreateEffect { effect } if matches!(effect.kind, ResolvedEffectKind::RegenerationShield { .. }))
}

pub(super) fn destruction_object(e: &ProposedEvent) -> Option<ObjectId> {
    match e {
        ProposedEvent::DestroyPermanent { object }
        | ProposedEvent::StateBasedGraveyard {
            object,
            reason: CreatureLossReason::LethalDamage | CreatureLossReason::Deathtouch,
        } => Some(*object),
        _ => None,
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn regeneration_target(
        &self,
        frame: &Resolving,
        what: &SetExpr,
    ) -> Result<Option<ObjectId>, String> {
        regeneration_target(self, frame, what)
    }

    #[inline]
    pub(super) fn remove_object_bound_effects(&mut self, object: ObjectId) {
        remove_object_bound_effects(self, object)
    }

    #[inline]
    pub(super) fn apply_regeneration(
        &mut self,
        object: ObjectId,
        shield: EffectId,
    ) -> Result<EventFacts, String> {
        apply_regeneration(self, object, shield)
    }
}

fn regeneration_target(
    txn: &RulesTxn,
    frame: &Resolving,
    what: &SetExpr,
) -> Result<Option<ObjectId>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let target = match what {
        SetExpr::One {
            object: Ref::Source,
        } => entry.source_id()?,
        SetExpr::One {
            object: Ref::Target { slot },
        } => {
            if frame.legal_targets.get(*slot as usize) != Some(&true) {
                return Ok(None);
            }
            *txn.bound_object_target(entry, *slot as usize)
                .ok_or("missing regeneration target")?
        }
        SetExpr::One {
            object: Ref::AttachedTo,
        } => match txn.source_host(entry)? {
            Some(host) => host,
            None => return Ok(None),
        },
        _ => return Err("regeneration requires one permanent".into()),
    };
    Ok(txn
        .current(target)
        .is_ok_and(|o| o.present_on_battlefield())
        .then_some(target))
}
/// CR 400.7, 611.2c: a regeneration shield, an untap skip or a copy effect
/// acts only on the incarnation it bound, so it ends as that incarnation
/// moves, one still waiting for its "as long as" bound included.
fn remove_object_bound_effects(txn: &mut RulesTxn, object: ObjectId) {
    let bound = |effect: &ResolvedEffect| {
        matches!(effect.kind,
            ResolvedEffectKind::RegenerationShield { target }
            | ResolvedEffectKind::UntapSkip { target, .. }
            | ResolvedEffectKind::Copy { target, .. } if target == object)
    };
    let rules = txn.rules_mut();
    rules.effects.retain(|effect| !bound(effect));
    rules.pending_effects.retain(|effect| !bound(effect));
}
fn apply_regeneration(
    txn: &mut RulesTxn,
    object: ObjectId,
    shield: EffectId,
) -> Result<EventFacts, String> {
    let o = txn
        .rules_mut()
        .objects
        .get_mut(&object.card)
        .ok_or("missing regeneration object")?;
    o.tapped = true;
    o.marked_damage = Quantity::zero();
    // CR 704.5h checks damage since the preceding SBA observation.
    // The SBA wave separately consumes its checked deathtouch windows.
    txn.remove_from_combat(object);
    txn.rules_mut().effects.retain(|e| e.id != shield);
    Ok(EventFacts {
        object: Some(object),
        replacement: Some(shield),
        prevented: true,
        ..Default::default()
    })
}
