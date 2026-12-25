//! Which choice of objects "those creatures", "that card" and "the rest"
//! name (CR 608.2c).
use super::*;
use crate::rules::{acted_operand, object_choice};

/// Whether the instruction at `path` is a public choice of objects. The words
/// after it that name them prove it is read (`rules::verbs::choices`).
pub(super) fn read_choice(tree: &Tree<'_>, path: &str) -> bool {
    let effect = |step: &str| {
        tree.nodes(step).find_map(|node| match node {
            ast::AbilityNode::Effect(effect) => Some(effect),
            _ => None,
        })
    };
    // A choice that is the whole body of "for each player" is that loop's.
    (path.strip_suffix("/effects/0/steps/0").into_iter())
        .chain([path])
        .any(|step| effect(step).is_some_and(|effect| object_choice(effect).is_some()))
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

/// The choice of objects right before the instruction that mentions one of
/// them at `path`, when the words agree with it in number and noun. Asked
/// only after the block's other antecedents left the mention without one.
pub(super) fn just_chosen(
    paths: &AbilityPaths<'_>,
    path: &str,
) -> Option<(String, StepResultRole)> {
    let step = discourse::mode_step(path)?;
    let before = before(paths, step)?;
    let printed = object_choice(paths.effect(&before)?)?;
    let role = role(&printed, paths.object(path)?)?;
    Some((format!("{before}{}", printed.at), role))
}

/// The choice "the chosen [noun]" at `path` names: the nearest one before it
/// that agrees in number.
pub(super) fn chosen(paths: &AbilityPaths<'_>, path: &str, plural: bool) -> Option<String> {
    let mut step = discourse::mode_step(path)?.to_owned();
    loop {
        step = before(paths, &step)?;
        if let Some(printed) = paths.effect(&step).and_then(object_choice) {
            return (printed.single() != plural).then(|| format!("{step}{}", printed.at));
        }
    }
}

/// CR 701.38b: the vote for objects before `path`, whose leaders it names.
pub(super) fn vote(paths: &AbilityPaths<'_>, path: &str) -> Option<String> {
    let step = before(paths, discourse::mode_step(path)?)?;
    matches!(paths.effect(&step)?, ast::Effect::Vote(vote)
        if matches!(&*vote.choices, ast::VoteChoices::Objects(_)))
    .then_some(step)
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
    if printed.pool().is_some() {
        let number = match what {
            ast::ObjectRef::Rest(_) => return Some(StepResultRole::Remainder),
            ast::ObjectRef::It(_) => true,
            ast::ObjectRef::Them(_) => false,
            ast::ObjectRef::That(that)
                if that.filter.cls == Some(ast::ObjectFilterCls::Card)
                    && crate::operands::present_fields(&that.filter) == ["cls"] =>
            {
                that.plural.is_none()
            }
            _ => return None,
        };
        return (number == printed.single()).then_some(StepResultRole::Selection);
    }
    let filter = printed.filter()?;
    let agrees = match crate::operands::each_of(what).unwrap_or(what) {
        ast::ObjectRef::Rest(_) => return Some(StepResultRole::Remainder),
        ast::ObjectRef::It(_) => printed.single(),
        ast::ObjectRef::Them(_) => !printed.single(),
        ast::ObjectRef::That(that) => {
            let noun = &that.filter;
            let fields = crate::operands::present_fields(noun);
            let card = (filter.zone.as_deref())
                .is_some_and(|zone| zone.zone != ast::Zone::Battlefield)
                || filter.cls == Some(ast::ObjectFilterCls::Card);
            let class = match noun.cls {
                Some(ast::ObjectFilterCls::Card) => card,
                Some(ast::ObjectFilterCls::Permanent) => !card,
                Some(cls) => filter.cls == Some(cls),
                None => !card,
            };
            (that.plural.is_none() == printed.single())
                && !fields.is_empty()
                && fields.iter().all(|field| ["cls", "types"].contains(field))
                && class
                && (noun.types.is_none() || noun.types == filter.types)
        }
        _ => false,
    };
    agrees.then_some(StepResultRole::Selection)
}
