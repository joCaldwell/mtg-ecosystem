//! CR 707.10c: "you may choose new targets for the copy", printed as the
//! step or lone sentence right after the copy, is the copy's own retarget
//! choice. It joins that copy only as the last item of its list, so no
//! archive path moves; any other form keeps its step and refuses as before.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn join_copy_retargets(abilities: &mut [ast::Ability]) {
    for ability in abilities {
        ability.rewrite_step_lists(|_, list| match list {
            ast::StepList::Steps(steps) => {
                if let [.., copy, step] = steps.as_mut_slice()
                    && join(copy, step)
                {
                    steps.pop();
                }
            }
            ast::StepList::Sentences(sentences) => {
                if let [.., previous, last] = sentences.as_mut_slice()
                    && let ast::Sentence {
                        condition: None,
                        condition_kind: None,
                        condition_position: None,
                        steps,
                        otherwise: None,
                        bindings: None,
                        after_conditional,
                    } = last
                    && let [step] = steps.as_slice()
                    // The copy result exists only where the copy did, so an
                    // unresolved scope after a conditional copy ("If you do,
                    // copy that spell.") joins it too. A copy with an
                    // "otherwise" branch has more than one copy step.
                    && (after_conditional.is_none() || previous.condition.is_some())
                    && previous.otherwise.is_none()
                    && let Some(copy) = previous.steps.last_mut()
                    && join(copy, step)
                {
                    sentences.pop();
                }
            }
        });
    }
}

/// Sets an optional retarget by the copier on a copy that has none.
fn join(copy: &mut ast::Effect, step: &ast::Effect) -> bool {
    let (ast::Effect::CopyStackObject(copy), ast::Effect::ChooseNewTargets(step)) = (copy, step)
    else {
        return false;
    };
    let ast::EffectChooseNewTargets {
        optional: Some(_),
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        what,
        who,
        timing: ast::EffectChooseNewTargetsTiming::CopyCreation,
    } = step.as_ref()
    else {
        return false;
    };
    if copy.retarget.is_some()
        || *who != copy.who
        || !matches!(what.as_ref(), ast::ObjectRef::CopyResult(_))
    {
        return false;
    }
    copy.retarget = Some(Box::new(ast::EffectCopyStackObjectRetarget {
        who: who.clone(),
        optional: Some(ast::True),
    }));
    true
}
