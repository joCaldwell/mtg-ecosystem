//! CR 608.2c, 614.15: "Creatures you control get +1/+1. If ..., those
//! creatures get +2/+2 instead." Only one half happens, so "those creatures"
//! are the ones the other half's words describe. "As long as you control
//! exactly one creature, that creature gets ...": the one is all of them.
use super::*;

pub(super) fn describe_restated_groups(abilities: &mut [ast::Ability]) {
    for ability in abilities {
        ability.rewrite_step_lists(|_, list| {
            if let ast::StepList::Steps(steps) = list {
                steps.iter_mut().for_each(describe);
            }
        });
        if let ast::Ability::Static(fixed) = ability
            && let ast::StaticEffect::Conditional(conditional) = &mut *fixed.effect
        {
            describe_the_one(conditional);
        }
    }
}

fn describe_the_one(conditional: &mut ast::StaticEffectConditional) {
    let ast::Condition::Compare(compare) = &*conditional.condition else {
        return;
    };
    let ast::Amount::Count(count) = &*compare.value else {
        return;
    };
    let one = matches!(&*compare.comparison.value, ast::Amount::Fixed(n) if n.value == 1);
    if let ast::StaticEffect::Modify(modify) = &mut *conditional.effect
        && let ast::ObjectRef::That(that) = &*modify.what
        && that.plural.is_none()
        && crate::operands::present_fields(&that.filter) == ["types"]
        && that.filter.types == count.of.types
        && compare.comparison.op == ast::ComparisonOp::Eq
        && one
        && matches!(count.who.as_deref(), Some(ast::PlayerRef::You(_)))
        && count.of.control.is_none()
    {
        let mut filter = count.of.clone();
        filter.control = Some(ast::ObjectFilterControl::You);
        *modify.what = ast::ObjectRef::Each(Box::new(ast::ObjectRefEach { filter }));
    }
}

fn describe(step: &mut ast::Effect) {
    if let ast::Effect::MoveZone(put) = step {
        related::rest_of_those(&mut put.what);
    }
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
