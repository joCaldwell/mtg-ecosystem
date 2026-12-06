//! CR 608.2b, 611.2c, 514.2: a temporary combat restriction follows either
//! the legal target incarnation or the current members of a stated class.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::super::*;
use mtg_contracts::kir::{CombatProhibitionScope as Scope, CombatRequirement, Until};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn combat_prohibition_kind(
        &self,
        frame: &Resolving,
        affects: &Scope<Ref>,
        restriction: CombatRequirement,
    ) -> Result<Option<ResolvedEffectKind>, String> {
        combat_prohibition_kind(self, frame, affects, restriction)
    }

    #[inline]
    pub(in crate::engine) fn kernel_restrict_combat(
        &mut self,
        frame: Resolving,
        affects: &Scope<Ref>,
        restriction: CombatRequirement,
        until: &Until,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_restrict_combat(self, frame, affects, restriction, until, source_block)
    }
}

fn combat_prohibition_kind(
    txn: &RulesTxn,
    frame: &Resolving,
    affects: &Scope<Ref>,
    restriction: CombatRequirement,
) -> Result<Option<ResolvedEffectKind>, String> {
    let affects = match affects {
        Scope::Target {
            target: Ref::Target { slot },
        } => {
            let slot = *slot as usize;
            if frame.legal_targets.get(slot) != Some(&true) {
                return Ok(None);
            }
            let object = *txn
                .bound_object_target(txn.entry(frame.stack_id)?, slot)
                .ok_or("missing combat prohibition target")?;
            // CR 608.2b, 400.7: the saved legality is the printed filter's
            // recheck as resolution starts; the bound incarnation must still
            // be on the battlefield. Whether it is a creature is read when
            // it would attack or block (CR 611.2c, 508.1a, 509.1a).
            if !txn.is_battlefield_object(object) {
                return Ok(None);
            }
            Scope::Target { target: object }
        }
        // CR 611.2c, 400.7: the ability's own source, while that
        // incarnation remains on the battlefield. The affected object is
        // fixed now; the rule asks it to be a creature only when it would
        // attack or block (CR 508.1a, 509.1a), not when the effect begins.
        Scope::Target {
            target: Ref::Source,
        } => {
            let object = txn.entry(frame.stack_id)?.source_id()?;
            if !txn.is_battlefield_object(object) {
                return Ok(None);
            }
            Scope::Target { target: object }
        }
        // CR 301.5f, 303.4m, 608.2h: the host the source is attached
        // to, or was attached to when it left; nothing when that host
        // is no longer the same battlefield object (CR 400.7). As for
        // the source, CR 611.2c fixes the host whether or not it is a
        // creature now.
        Scope::Target {
            target: Ref::AttachedTo,
        } => {
            let Some(object) = txn.source_host(txn.entry(frame.stack_id)?)? else {
                return Ok(None);
            };
            if !txn.is_battlefield_object(object) {
                return Ok(None);
            }
            Scope::Target { target: object }
        }
        Scope::Creatures {} => Scope::Creatures {},
        Scope::CreaturesWithoutFlying {} => Scope::CreaturesWithoutFlying {},
        Scope::Target { .. } => return Err("unaudited combat prohibition target".into()),
    };
    Ok(Some(ResolvedEffectKind::CombatProhibition {
        affects,
        restriction,
    }))
}
fn kernel_restrict_combat(
    txn: &mut RulesTxn,
    frame: Resolving,
    affects: &Scope<Ref>,
    restriction: CombatRequirement,
    until: &Until,
    source_block: u32,
) -> Result<(), String> {
    match txn.combat_prohibition_kind(&frame, affects, restriction)? {
        Some(kind) => txn.commit_resolved_effect(frame, kind, until, source_block),
        None => txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None }),
    }
}
