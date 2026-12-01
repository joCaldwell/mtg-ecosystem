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
    pub(super) fn regeneration_target(
        &self,
        frame: &Resolving,
        what: &SetExpr,
    ) -> Result<Option<ObjectId>, String> {
        let entry = self.entry(frame.stack_id)?;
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
                *self
                    .bound_object_target(entry, *slot as usize)
                    .ok_or("missing regeneration target")?
            }
            SetExpr::One {
                object: Ref::AttachedTo,
            } => match self.source_host(entry)? {
                Some(host) => host,
                None => return Ok(None),
            },
            _ => return Err("regeneration requires one permanent".into()),
        };
        Ok(self
            .current(target)
            .is_ok_and(|o| o.present_on_battlefield())
            .then_some(target))
    }

    pub(super) fn remove_regeneration_shields(&mut self, object: ObjectId) {
        self.rules_mut().effects.retain(|effect| {
            !matches!(effect.kind, ResolvedEffectKind::RegenerationShield { target } if target == object)
        });
    }

    pub(super) fn apply_regeneration(
        &mut self,
        object: ObjectId,
        shield: EffectId,
    ) -> Result<EventFacts, String> {
        let o = self
            .rules_mut()
            .objects
            .get_mut(&object.card)
            .ok_or("missing regeneration object")?;
        o.tapped = true;
        o.marked_damage = Quantity::zero();
        // CR 704.5h checks damage since the preceding SBA observation.
        // The SBA wave separately consumes its checked deathtouch windows.
        self.remove_from_combat(object);
        self.rules_mut().effects.retain(|e| e.id != shield);
        Ok(EventFacts {
            object: Some(object),
            replacement: Some(shield),
            prevented: true,
            ..Default::default()
        })
    }
}
