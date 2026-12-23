//! "That player skips their next untap step" (CR 614.10).
use super::*;
use kir::{SkipDuring, SkipTimes, TurnPart};

/// The part of the game a printed skip names.
pub(in crate::rules) fn part(what: &ast::SkippableTime) -> Option<TurnPart> {
    match what {
        ast::SkippableTime::Turn(_) => Some(TurnPart::Turn),
        ast::SkippableTime::Phase(what) => {
            (what.phase == ast::ConditionCurrentPhasePhase::Combat).then_some(TurnPart::Combat)
        }
        ast::SkippableTime::Step(what) => Some(match what.step {
            ast::SkippableTimeStepStep::Untap => TurnPart::Untap,
            ast::SkippableTimeStepStep::Upkeep => TurnPart::Upkeep,
            ast::SkippableTimeStepStep::Draw => TurnPart::Draw,
        }),
    }
}

/// CR 614.10a: a fixed number of the next ones, or all of the player's next
/// turn.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    step_ast: &ast::EffectSkipTime,
) -> Result<Instruction, Failure> {
    let ast::EffectSkipTime {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        who,
        what,
        occurrences,
        during,
    } = step_ast;
    if optional.is_some()
        || decided_by.is_some()
        || starting_with.is_some()
        || for_each.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
    {
        return Err(step("skip-time", "qualified"));
    }
    let what = part(what).ok_or_else(|| step("skip-time", "what"))?;
    let times = match &**occurrences {
        ast::EffectSkipTimeOccurrences::Next(next) => SkipTimes::Next {
            count: fixed_count(&next.count)
                .filter(|count| *count > 0)
                .ok_or_else(|| step("skip-time", "count"))?,
        },
        ast::EffectSkipTimeOccurrences::All(_) => SkipTimes::All,
    };
    let during = match (duration.as_deref(), during) {
        (None, None) => SkipDuring::Any,
        (Some(ast::Duration::ThisTurn(_)), None) => SkipDuring::ThisTurn,
        // "Their next turn" is the skipping player's.
        (None, Some(next)) if next.whose == *who => SkipDuring::NextTurn,
        _ => return Err(step("skip-time", "during")),
    };
    let player = pilot_player(cx, who)?;
    Ok(cx.act(Verb::Skip {
        player,
        what,
        times,
        during,
    }))
}
