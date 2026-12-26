//! Which choice of objects "those creatures", "that card" and "the rest"
//! name (CR 608.2c).
use super::*;
use crate::rules::{ObjectChoice, acted_operand, object_choice};

/// The choice of objects that the mention at `path`, the object an
/// instruction acts on, reads, and which of its objects it names. The choice
/// is the instruction before, past others that read it and leave the chosen
/// objects where they are.
pub(super) fn choice_read(paths: &AbilityPaths<'_>, path: &str) -> Option<ResolvedRef> {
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
            let part = part(&printed, what)?;
            return Some(ResolvedRef::Past(part(format!("{before}{}", printed.at))));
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
pub(super) fn just_chosen(paths: &AbilityPaths<'_>, path: &str) -> Option<ResolvedRef> {
    let step = discourse::mode_step(path)?;
    let before = before(paths, step)?;
    let printed = object_choice(paths.effect(&before)?)?;
    let part = part(&printed, paths.object(path)?)?;
    Some(ResolvedRef::Past(part(format!("{before}{}", printed.at))))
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

/// CR 608.2c-d: the one choice of objects made before `path` in its block.
fn only<'a>(paths: &'a AbilityPaths<'_>, path: &str) -> Option<(String, ObjectChoice<'a>)> {
    let mut step = discourse::mode_step(path)?.to_owned();
    let mut found = None;
    while let Some(earlier) = before(paths, &step) {
        if let Some(printed) = paths.effect(&earlier).and_then(object_choice) {
            if found.is_some() {
                return None;
            }
            found = Some((format!("{earlier}{}", printed.at), printed));
        }
        step = earlier;
    }
    found
}

/// CR 608.2c: "all other permanents" after one choice are all but the chosen.
pub(super) fn left_out(paths: &AbilityPaths<'_>, path: &str) -> Option<ResolvedRef> {
    let (choice, _) = only(paths, path)?;
    Some(ResolvedRef::Past(Past::Picked(choice)))
}

/// The choice an "each [kind] chosen this way" at `path` names, whose own
/// words print the same kind.
pub(super) fn this_way(paths: &AbilityPaths<'_>, path: &str) -> Option<ResolvedRef> {
    let filter = crate::operands::group_filter(paths.object(path)?)?;
    let Some(ast::ObjectRelation::EventResult(relation)) = filter.relation.as_deref() else {
        return None;
    };
    let read = ["cls", "types", "relation"];
    if relation.event != ast::ObjectRelationEventResultEvent::Choose
        || relation.scope != ast::ObjectRelationEventResultScope::ThisWay
        || relation.period.is_some()
        || relation.who.is_some()
        || !(crate::operands::present_fields(filter).iter()).all(|field| read.contains(field))
    {
        return None;
    }
    let (choice, printed) = only(paths, path)?;
    (filter.types.is_none() || filter.types == printed.filter()?.types)
        .then_some(ResolvedRef::Past(Past::Picked(choice)))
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
fn part(printed: &ObjectChoice<'_>, what: &ast::ObjectRef) -> Option<fn(String) -> Past> {
    if printed.pool().is_some() {
        let number = match what {
            ast::ObjectRef::Rest(_) => return Some(Past::Rest),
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
        return (number == printed.single()).then_some(Past::Picked);
    }
    let filter = printed.filter()?;
    let agrees = match crate::operands::each_of(what).unwrap_or(what) {
        ast::ObjectRef::Rest(_) => return Some(Past::Rest),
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
    agrees.then_some(Past::Picked)
}
