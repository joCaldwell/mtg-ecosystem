//! CR 115.1a/c/d, 601.2c, 602.2b, 603.3d: "choose target ..." announces a
//! target group in the enclosing spell or ability's own program. It
//! contributes antecedents but no instruction at resolution.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// Announces the targets `s` declares, wherever it stands; `false` when it
/// is another instruction.
pub(super) fn declare(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<bool, Failure> {
    use ast::ConditionTargetsTarget::{ObjectRef, PlayerRef};
    let declaration = match s {
        // "Choose target creature you control and target creature you don't".
        ast::Effect::Simultaneous(both)
            if (both.steps.iter()).all(|step| matches!(step, ast::Effect::DeclareTarget(_))) =>
        {
            reads_only(s, &["steps"])?;
            for step in &both.steps {
                declare(cx, step)?;
            }
            return Ok(true);
        }
        ast::Effect::DeclareTarget(declaration) => declaration,
        ast::Effect::ForEach(each) => return target_group::declare_each(cx, each),
        _ => return Ok(false),
    };
    reads_only(s, &["what"])?;
    match declaration.what.as_ref() {
        // CR 601.2b-c: a count the payments fix is read as the targets are
        // announced.
        ObjectRef(object) if let Some(count) = target_group::paid_count(object) => {
            let count = cx.number(count)?;
            if count.per_payment().is_none_or(|count| count.base == 0) {
                return Err(step("declare-target", "count"));
            }
            let occurrence = crate::operands::target_occurrence(object)?;
            let things = targets::aimed_at(cx, object, None)?;
            let previous = cx
                .group
                .replace((occurrence.id.into(), TargetNumber::computed(count, false)));
            let bound = targets::bind(cx, object, things, None);
            cx.group = previous;
            bound?;
        }
        ObjectRef(object) => {
            let requirement = match &**object {
                ast::ObjectRef::Target(_) => TargetRequirement::Permanent,
                ast::ObjectRef::AnyTarget(_) => TargetRequirement::DamageRecipient,
                _ => return Err(step("declare-target", "what")),
            };
            zoned_target(cx, object, requirement)?;
        }
        PlayerRef(player) => match &**player {
            ast::PlayerRef::TargetOpponent(_) | ast::PlayerRef::TargetPlayer(_) => {
                cx.doer(player)?;
            }
            other => return Err(operand("declare_target_player", variant(other))),
        },
    }
    Ok(true)
}
