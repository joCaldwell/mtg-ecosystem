//! CR 118.12, 701.4a, 701.59a, 701.61a: "you may collect evidence 4" asks for
//! the same payment as "you may pay {4}": a keyword action that is always a
//! cost is read as one wherever a text prints it as a step.
use super::*;

pub(super) fn read_actions_as_costs(abilities: &mut [ast::Ability]) {
    for ability in abilities {
        ability.rewrite_step_lists(|_, list| {
            if let ast::StepList::Steps(steps) = list {
                steps.iter_mut().for_each(paid);
            }
        });
    }
}

fn paid(step: &mut ast::Effect) {
    macro_rules! pay {
        ($action:ident, $cost:expr) => {
            ast::EffectPayCost {
                optional: $action.optional,
                decided_by: $action.decided_by.clone(),
                starting_with: $action.starting_with.clone(),
                for_each: $action.for_each.clone(),
                for_each_beyond: $action.for_each_beyond,
                for_each_vote: $action.for_each_vote.clone(),
                duration: $action.duration.clone(),
                who: $action.who.clone(),
                costs: vec![$cost],
                times: None,
                variable_constraints: None,
            }
        };
    }
    let pay = match step {
        ast::Effect::CollectEvidence(action) => {
            let amount = action.amount.clone();
            pay!(
                action,
                ast::Cost::CollectEvidence(Box::new(ast::CostCollectEvidence { amount }))
            )
        }
        ast::Effect::Variant53(action) if action.effect == ast::EffectVariant53Effect::Forage => {
            pay!(action, ast::Cost::Forage(Box::new(ast::CostForage {})))
        }
        ast::Effect::Behold(action) => pay!(
            action,
            ast::Cost::Behold(Box::new(ast::CostBehold {
                quality: action.quality.clone(),
                count: action.count.clone(),
                exile: None,
            }))
        ),
        _ => return,
    };
    *step = ast::Effect::PayCost(Box::new(pay));
}
