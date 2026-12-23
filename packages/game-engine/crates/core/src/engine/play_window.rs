//! CR 506.8, 601.3, 602.5: the one reader of when a printed window lets a
//! player cast a spell or activate an ability.
use super::*;
use mtg_contracts::{PlayWindow, TurnWindow, WindowStep};

/// The turn steps a window's step stands for, the first and the last.
fn steps(step: WindowStep) -> (TurnStep, TurnStep) {
    let one = match step {
        WindowStep::Upkeep => TurnStep::Upkeep,
        WindowStep::Draw => TurnStep::Draw,
        WindowStep::PrecombatMain => TurnStep::PrecombatMain,
        WindowStep::BeginningOfCombat => TurnStep::BeginningCombat,
        WindowStep::DeclareAttackers => TurnStep::DeclareAttackers,
        WindowStep::DeclareBlockers => TurnStep::DeclareBlockers,
        WindowStep::CombatDamage => {
            return (TurnStep::FirstStrikeDamage, TurnStep::CombatDamage);
        }
        WindowStep::EndOfCombat => TurnStep::EndCombat,
        WindowStep::PostcombatMain => TurnStep::PostcombatMain,
        WindowStep::End => TurnStep::End,
    };
    (one, one)
}

/// Whether `window` is open to `player` now.
pub(super) fn open(txn: &RulesTxn, player: PlayerId, window: &PlayWindow) -> bool {
    let rules = &txn.state.rules;
    let step = rules.turn.step;
    let whose = window.turn.is_none_or(|turn| match turn {
        TurnWindow::Controller => rules.active == Some(player),
        // CR 102.1: with no active player it is no one's turn.
        TurnWindow::Opponent => rules.active.is_some_and(|active| active != player),
    });
    let in_span = window.from.is_none_or(|from| steps(from).0 <= step)
        && window.to.is_none_or(|to| step <= steps(to).1);
    // CR 500.8: a combat phase of this turn is already over.
    let combat_over = rules.turn.schedule.combats() > usize::from(step.phase() == Phase::Combat);
    whose
        && match window.from {
            _ if window.before_combat_point() => in_span && !combat_over,
            Some(WindowStep::PostcombatMain) if window.to.is_none() => in_span || combat_over,
            _ => in_span,
        }
}

/// CR 601.3: whether the spell's own text lets `player` begin to cast it now.
/// It holds under every permission, so also for a cast an instruction makes.
pub(super) fn allows_cast(
    txn: &RulesTxn,
    player: PlayerId,
    values: &Characteristics,
    definition: &Definition,
) -> Result<bool, String> {
    let Some(restriction) = &definition.cast_restriction else {
        return Ok(true);
    };
    if !(restriction.window.as_ref()).is_none_or(|window| open(txn, player, window)) {
        return Ok(false);
    }
    let context = modal::announcement_context(player, Some(values));
    (restriction.condition.as_ref()).map_or(Ok(true), |cond| txn.evaluate_condition(&context, cond))
}
