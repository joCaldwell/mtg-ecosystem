//! CR 608.2b, 611.2c, 514.2: a temporary combat restriction follows either
//! the legal target incarnation or the current members of a stated class.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::super::*;
use mtg_contracts::kir::{CombatProhibitionScope as Scope, CombatRequirement, SetExpr, Until};

impl RulesTxn {
    /// The stored restrictions one resolving `RestrictCombat` creates: none,
    /// one, or one per legal member of a variable occurrence.
    #[inline]
    pub(in crate::engine) fn combat_prohibition_kinds(
        &self,
        frame: &Resolving,
        affects: &Scope<SetExpr>,
        restriction: CombatRequirement,
    ) -> Result<Vec<ResolvedEffectKind>, String> {
        combat_prohibition_kinds(self, frame, affects, restriction)
    }

    #[inline]
    pub(in crate::engine) fn kernel_restrict_combat(
        &mut self,
        frame: Resolving,
        affects: &Scope<SetExpr>,
        restriction: CombatRequirement,
        until: &Until,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_restrict_combat(self, frame, affects, restriction, until, source_block)
    }
}

fn combat_prohibition_kinds(
    txn: &RulesTxn,
    frame: &Resolving,
    affects: &Scope<SetExpr>,
    restriction: CombatRequirement,
) -> Result<Vec<ResolvedEffectKind>, String> {
    let kind = |affects| ResolvedEffectKind::CombatProhibition {
        affects,
        restriction,
    };
    let object = match affects {
        Scope::Target {
            target: SetExpr::One { object },
        } => object,
        // CR 601.2c, 608.2b, 611.2c: each legal member of a variable
        // occurrence still on the battlefield is restricted alone, as a
        // counted occurrence restricts each member.
        Scope::Target {
            target: SetExpr::Targets { slots },
        } => {
            return Ok(txn
                .legal_kernel_object_targets(frame, slots)?
                .into_iter()
                .filter(|object| txn.is_battlefield_object(*object))
                .map(|target| kind(Scope::Target { target }))
                .collect());
        }
        Scope::Creatures {} => return Ok(vec![kind(Scope::Creatures {})]),
        Scope::CreaturesWithoutFlying {} => {
            return Ok(vec![kind(Scope::CreaturesWithoutFlying {})]);
        }
        Scope::Target { .. } => return Err("unaudited combat prohibition target".into()),
    };
    let object = match object {
        Ref::Target { slot } => {
            let slot = *slot as usize;
            if frame.legal_targets.get(slot) != Some(&true) {
                return Ok(vec![]);
            }
            // CR 608.2b, 400.7: the saved legality is the printed filter's
            // recheck as resolution starts; the bound incarnation must still
            // be on the battlefield. Whether it is a creature is read when
            // it would attack or block (CR 611.2c, 508.1a, 509.1a).
            *txn.bound_object_target(txn.entry(frame.stack_id)?, slot)
                .ok_or("missing combat prohibition target")?
        }
        // CR 611.2c, 400.7: the ability's own source, while that
        // incarnation remains on the battlefield. The affected object is
        // fixed now; the rule asks it to be a creature only when it would
        // attack or block (CR 508.1a, 509.1a), not when the effect begins.
        Ref::Source => txn.entry(frame.stack_id)?.source_id()?,
        // CR 301.5f, 303.4m, 608.2h: the host the source is attached
        // to, or was attached to when it left; nothing when that host
        // is no longer the same battlefield object (CR 400.7). As for
        // the source, CR 611.2c fixes the host whether or not it is a
        // creature now.
        Ref::AttachedTo => match txn.source_host(txn.entry(frame.stack_id)?)? {
            Some(object) => object,
            None => return Ok(vec![]),
        },
        _ => return Err("unaudited combat prohibition target".into()),
    };
    Ok(if txn.is_battlefield_object(object) {
        vec![kind(Scope::Target { target: object })]
    } else {
        vec![]
    })
}
fn kernel_restrict_combat(
    txn: &mut RulesTxn,
    frame: Resolving,
    affects: &Scope<SetExpr>,
    restriction: CombatRequirement,
    until: &Until,
    source_block: u32,
) -> Result<(), String> {
    let mut kinds = txn.combat_prohibition_kinds(&frame, affects, restriction)?;
    match kinds.len() {
        0 => txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None }),
        1 => txn.commit_resolved_effect(frame, kinds.remove(0), until, source_block),
        _ => {
            let mut outcomes = Vec::with_capacity(kinds.len());
            for kind in kinds {
                let actual =
                    txn.create_resolved_effect((&frame, &[]), kind, until, source_block)?;
                outcomes.push(InstructionOutcome::Effect {
                    actual: Some(actual),
                });
            }
            txn.finish_instruction(frame, InstructionOutcome::Kernel { outcomes })
        }
    }
}
