//! CR 115.1a/c/d, 601.2c, 602.2b, 603.3d. A leading declaration
//! announces targets in the enclosing spell or ability's own program.
//! It contributes antecedents but no instruction at resolution.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn announce<'a>(
    cx: &mut StepCx<'_>,
    sentences: &mut std::iter::Peekable<std::slice::Iter<'a, ast::Sentence>>,
) -> Result<Option<&'a ast::ObjectRef>, Failure> {
    let Some(&sentence) = sentences.peek() else {
        return Ok(None);
    };
    let [action @ ast::Effect::DeclareTarget(declaration)] = sentence.steps.as_slice() else {
        return Ok(None);
    };
    reads_only(action, &["what"])?;
    let reject = || step("declare-target", "mandatory_permanent");
    if !cx.program.targets.is_empty()
        || sentence.condition.is_some()
        || sentence.condition_kind.is_some()
        || sentence.condition_position.is_some()
        || sentence.otherwise.is_some()
        || sentence.after_conditional.is_some()
        || !sentence.bindings.as_ref().is_none_or(Vec::is_empty)
    {
        return Err(reject());
    }
    use ast::AmountCounterCountOn::{ObjectRef, PlayerRef};
    let group = match declaration.what.as_ref() {
        // The later instruction acting on “the chosen cards” announces a
        // mandatory counted group.
        ObjectRef(object) if target_group::counted(object) => Some(object.as_ref()),
        // CR 601.2b-c: a count the payments fix is read as the targets are
        // announced.
        ObjectRef(object) if let Some(count) = target_group::paid_count(object) => {
            let count = pilot_amount(cx, count)?;
            if count.per_payment().is_none_or(|count| count.base == 0) {
                return Err(reject());
            }
            let ast::ObjectRef::AnyTarget(target) = &**object else {
                return Err(reject());
            };
            let selection = target.selection_id.as_deref().unwrap_or("");
            let slot = crate::operands::bind_target(
                cx.program,
                cx.slots,
                selection,
                TargetDomain::AnyDamageTarget,
            )?;
            cx.program.targets[slot as usize].number = TargetNumber::computed(count, false);
            Some(object.as_ref())
        }
        ObjectRef(object) if matches!(**object, ast::ObjectRef::Target(_)) => {
            zoned_target(cx, object, TargetRequirement::Permanent)?;
            None
        }
        ObjectRef(_) => return Err(reject()),
        PlayerRef(player) => {
            match &**player {
                ast::PlayerRef::TargetOpponent(_) | ast::PlayerRef::TargetPlayer(_) => {
                    pilot_player(cx, player)?;
                }
                other => return Err(operand("declare_target_player", variant(other))),
            }
            None
        }
    };
    if (cx.program.targets.iter()).any(|target| target.number.is_optional()) {
        return Err(reject());
    }
    sentences.next();
    Ok(group)
}
