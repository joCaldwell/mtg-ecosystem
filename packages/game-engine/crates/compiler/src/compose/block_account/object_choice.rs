//! Which choice of objects "those creatures", "that card" and "the rest"
//! name (CR 608.2c).
use super::*;
use crate::rules::{acted_operand, object_choice};

/// Whether the choice printed at `path` is read by the instruction right
/// after it, which is what admits a choice of objects
/// (`rules::verbs::choose_object::keep`).
pub(super) fn read_choice(tree: &Tree<'_>, path: &str) -> bool {
    let effect = |step: &str| {
        tree.nodes(step).find_map(|node| match node {
            ast::AbilityNode::Effect(effect) => Some(effect),
            _ => None,
        })
    };
    // A choice that is the whole body of "for each player" is read after it.
    let instruction = match path.strip_suffix("/effects/0/steps/0") {
        Some(each) if effect(each).is_some_and(|each| object_choice(each).is_some()) => each,
        _ => path,
    };
    let Some((sentence, step)) = instruction.rsplit_once("/steps/") else {
        return false;
    };
    let next = step
        .parse::<usize>()
        .ok()
        .map(|step| format!("{sentence}/steps/{}", step + 1))
        .filter(|next| effect(next).is_some())
        .or_else(|| {
            let (list, index) = sentence.rsplit_once('/')?;
            Some(format!(
                "{list}/{}/steps/0",
                index.parse::<usize>().ok()? + 1
            ))
        });
    let Some(printed) = effect(instruction).and_then(object_choice) else {
        return false;
    };
    next.as_deref()
        .and_then(effect)
        .and_then(acted_operand)
        .is_some_and(|what| role(&printed, what).is_some())
}

/// The choice of objects that the mention at `path`, the object an
/// instruction acts on, reads, and which of its objects it names. The choice
/// is the instruction before, past others that read it and leave the chosen
/// objects where they are.
pub(super) fn choice_read(
    paths: &AbilityPaths<'_>,
    path: &str,
) -> Option<(String, StepResultRole)> {
    let (sentence, rest) = path.rsplit_once("/steps/")?;
    let index = rest.split('/').next()?;
    let step = &format!("{sentence}/steps/{index}");
    let effect = paths.effect(step)?;
    let what = acted_operand(effect)?;
    let mut operand = operand_path(step, effect);
    let each = crate::operands::each_of(what).is_some();
    if each {
        operand.push_str("/filter/fromAmong");
    }
    // CR 611.2b: the "it" of the bound of a rule on "each of" them is each
    // of them.
    let bound = each
        && matches!(effect, ast::Effect::CombatRule(_))
        && path == format!("{step}/rule/condition/what")
        && matches!(paths.object(path), Some(ast::ObjectRef::It(_)));
    if path != operand && !bound {
        return None;
    }
    let mut before = before(paths, step)?;
    loop {
        let effect = paths.effect(&before)?;
        if let Some(printed) = object_choice(effect) {
            return Some((format!("{before}{}", printed.at), role(&printed, what)?));
        }
        let stays = matches!(effect, ast::Effect::PutCounters(_) | ast::Effect::Goad(_))
            || matches!(acted_operand(effect), Some(ast::ObjectRef::Rest(_)));
        if !stays {
            return None;
        }
        let read = match acted_operand(effect).and_then(crate::operands::each_of) {
            Some(_) => format!("{}/filter/fromAmong", operand_path(&before, effect)),
            None => operand_path(&before, effect),
        };
        choice_read(paths, &read)?;
        before = self::before(paths, &before)?;
    }
}

/// Where the instruction at `step` prints its [`acted_operand`].
fn operand_path(step: &str, effect: &ast::Effect) -> String {
    match effect {
        ast::Effect::PutCounters(_) => format!("{step}/on"),
        _ => format!("{step}/what"),
    }
}

/// The instruction before `step`, in its sentence or ending the one before.
fn before(paths: &AbilityPaths<'_>, step: &str) -> Option<String> {
    previous_step(step).or_else(|| {
        let (sentence, _) = step.rsplit_once("/steps/")?;
        let prior = prior_sentence(sentence)?;
        let last = paths.sentence(&prior)?.steps.len().checked_sub(1)?;
        Some(format!("{prior}/steps/{last}"))
    })
}

/// CR 608.2c: what `what` names of a choice: its rest, or the chosen
/// objects when the mention agrees with the choice in number and noun.
fn role(printed: &crate::rules::ObjectChoice<'_>, what: &ast::ObjectRef) -> Option<StepResultRole> {
    let filter = printed.filter()?;
    let agrees = match crate::operands::each_of(what).unwrap_or(what) {
        ast::ObjectRef::Rest(_) => return Some(StepResultRole::Remainder),
        ast::ObjectRef::It(_) => printed.single(),
        ast::ObjectRef::Them(_) => !printed.single(),
        ast::ObjectRef::That(that) => {
            let noun = &that.filter;
            let card = filter.zone.is_some();
            (that.plural.is_none() == printed.single())
                && match crate::operands::present_fields(noun).as_slice() {
                    ["cls"] => {
                        noun.cls
                            == Some(if card {
                                ast::ObjectFilterCls::Card
                            } else {
                                ast::ObjectFilterCls::Permanent
                            })
                    }
                    ["types"] => !card && noun.types == filter.types,
                    _ => false,
                }
        }
        _ => false,
    };
    agrees.then_some(StepResultRole::Selection)
}
