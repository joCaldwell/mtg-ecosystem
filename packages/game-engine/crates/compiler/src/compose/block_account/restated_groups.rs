//! CR 608.2c, 614.15: "Creatures you control get +1/+1. If ..., those
//! creatures get +2/+2 instead." Only one half happens, so "those creatures"
//! are the ones the other half's words describe.
use super::*;

pub(super) fn describe_restated_groups(abilities: &mut [ast::Ability]) {
    for ability in abilities {
        ability.rewrite_step_lists(|_, list| {
            if let ast::StepList::Steps(steps) = list {
                steps.iter_mut().for_each(describe);
            }
        });
    }
}

fn describe(step: &mut ast::Effect) {
    let ast::Effect::SelfReplacement(both) = step else {
        return;
    };
    let ast::EffectSelfReplacementOriginal::Effect(original) = &*both.original else {
        return;
    };
    let (ast::Effect::Pump(original), ast::EffectSelfReplacementInstead::Array(instead)) =
        (&**original, &mut *both.instead)
    else {
        return;
    };
    let ast::ObjectRef::Each(group) = &*original.what else {
        return;
    };
    for step in instead {
        if let ast::Effect::Pump(pump) = step
            && let ast::ObjectRef::That(those) = &*pump.what
            && those.plural.is_some()
            && crate::operands::present_fields(&those.filter) == ["types"]
            && those.filter.types == group.filter.types
        {
            pump.what = original.what.clone();
        }
    }
}
