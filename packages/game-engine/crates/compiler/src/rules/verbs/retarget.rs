//! CR 115.7a/d: change an existing spell's announced targets.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use kir::RetargetMode;

pub(super) fn choose_new(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectChooseNewTargets,
) -> Result<Instruction, Failure> {
    if effect.timing != ast::EffectChooseNewTargetsTiming::Resolution || effect.optional.is_none() {
        return Err(step("retarget", "choice"));
    }
    lower(cx, &effect.who, &effect.what, RetargetMode::ChooseNew)
}

pub(super) fn change_all(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectChangeTargets,
) -> Result<Instruction, Failure> {
    if effect.scope != ast::EffectChangeTargetsScope::All {
        return Err(step("retarget", "scope"));
    }
    lower(cx, &effect.who, &effect.what, RetargetMode::ChangeAll)
}

fn lower(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    what: &ast::ObjectRef,
    mode: RetargetMode,
) -> Result<Instruction, Failure> {
    if cx.context != Context::Spell || !matches!(who, ast::PlayerRef::You(_)) {
        return Err(step("retarget", "controller"));
    }
    let ast::ObjectRef::Target(target) = what else {
        return Err(step("retarget", "operand:spell_only"));
    };
    if target.filter.cls != Some(ast::ObjectFilterCls::Spell) {
        return Err(step("retarget", "operand:spell_only"));
    }
    if target.filter.single_target.is_some() != (mode == RetargetMode::ChangeAll) {
        return Err(step("retarget", "target_count"));
    }
    let slot = counter::bind_stack_target(cx, what)?;
    Ok(cx.act(Verb::RetargetSpell {
        what: Ref::Target { slot },
        mode,
    }))
}
