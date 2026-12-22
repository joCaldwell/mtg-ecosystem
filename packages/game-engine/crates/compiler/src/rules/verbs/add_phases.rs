//! "After this phase, there is an additional combat phase" (CR 500.8).
use super::*;
use mtg_contracts::kir::{Cond, PhaseKind};

/// CR 500.8, 505.1a: whole combat or main phases added directly after the
/// current phase, or after the current main phase. Another anchor, an added
/// beginning phase or upkeep, or a count other than one is refused by name.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    step_ast: &ast::EffectAddPhases,
) -> Result<Instruction, Failure> {
    let ast::EffectAddPhases {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        after,
        sequence,
    } = step_ast;
    if optional.is_some()
        || decided_by.is_some()
        || starting_with.is_some()
        || for_each.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
    {
        return Err(step("add-phases", "qualified"));
    }
    let during = match after.as_ref() {
        ast::EffectAddPhasesAfter::Current(current) => current.kind.map(|kind| match kind {
            ast::ConditionCurrentPhasePhase::Main => PhaseKind::Main,
            ast::ConditionCurrentPhasePhase::Combat => PhaseKind::Combat,
        }),
        ast::EffectAddPhasesAfter::Ordinal(_) => return Err(step("add-phases", "ordinal phase")),
    };
    let phases = sequence
        .iter()
        .map(|item| match item {
            ast::EffectAddPhasesSequenceItem::Variant0(item)
                if fixed_count(&item.count) == Some(1) =>
            {
                match item.phase {
                    ast::EffectAddPhasesSequenceItemVariant0Phase::Main => Ok(PhaseKind::Main),
                    ast::EffectAddPhasesSequenceItemVariant0Phase::Combat => Ok(PhaseKind::Combat),
                    ast::EffectAddPhasesSequenceItemVariant0Phase::Beginning => {
                        Err(step("add-phases", "beginning phase"))
                    }
                }
            }
            ast::EffectAddPhasesSequenceItem::Variant0(_) => Err(step("add-phases", "phase count")),
            ast::EffectAddPhasesSequenceItem::OnlyStep(_) => {
                Err(step("add-phases", "added upkeep"))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    if phases.is_empty() {
        return Err(step("add-phases", "no phase"));
    }
    let add = Verb::AddPhases { phases };
    let Some(phase) = during else {
        return Ok(cx.act(add));
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::If {
            condition: Cond::CurrentPhase { phase },
            then: Box::new(kir::Node::Do(add)),
            otherwise: None,
        },
    })
}
