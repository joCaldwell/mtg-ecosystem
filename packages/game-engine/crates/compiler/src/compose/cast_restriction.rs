//! CR 506.8, 601.3: "Cast this spell only [during a window] [and only if
//! condition]", and the window an activation prints.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{
    HistoryAggregate, HistoryCombatRole, HistoryEvent, HistoryPlayer, HistoryQuery, HistoryWindow,
    Pred,
};
use mtg_contracts::{CastRestriction, PlayWindow, TurnWindow, WindowStep};

fn reject(what: &str) -> Failure {
    unsupported("static", format!("static:cast-restriction:{what}"))
}

/// `Some` when `effect` restricts when this spell may be cast.
pub(super) fn lower(effect: &ast::StaticEffect) -> Option<Result<CastRestriction, Failure>> {
    let ast::StaticEffect::CastRestriction(restriction) = effect else {
        return None;
    };
    Some(restricted(restriction))
}

fn restricted(source: &ast::StaticEffectCastRestriction) -> Result<CastRestriction, Failure> {
    let ast::StaticEffectCastRestriction {
        what: _,
        windows,
        condition,
    } = source;
    let window = match windows.as_deref() {
        None => None,
        Some([one]) => Some(window(one)?),
        Some(_) => return Err(reject("windows")),
    };
    let condition = condition
        .as_deref()
        .map(|clause| match clause {
            ast::Condition::WasAttacked(attacked) => was_attacked(attacked, window),
            clause => printed_alternative::announced(&uncounted(clause), "/condition", &reject),
        })
        .transpose()?;
    let restriction = CastRestriction { window, condition };
    if !restriction.admitted() {
        return Err(reject("form"));
    }
    Ok(restriction)
}

/// CR 601.2i: "another spell" is any the turn's history has: this one is no
/// part of it before it is cast.
fn uncounted(clause: &ast::Condition) -> ast::Condition {
    let mut clause = clause.clone();
    if let ast::Condition::CastCount(casts) = &mut clause {
        casts.what.other = None;
    }
    clause
}

/// CR 508.1b, 508.6: "if you've been attacked this step": a creature was
/// declared as an attacker attacking the player. The step is this combat's
/// only one with such a declaration.
fn was_attacked(
    clause: &ast::ConditionWasAttacked,
    window: Option<PlayWindow>,
) -> Result<kir::Cond, Failure> {
    let step = PlayWindow::steps(WindowStep::DeclareAttackers, WindowStep::DeclareAttackers);
    let ast::ConditionWasAttacked {
        who,
        during: ast::LitThisStep::ThisStep,
    } = clause;
    if !matches!(**who, ast::PlayerRef::You(_)) || window != Some(step) {
        return Err(reject("condition:was-attacked"));
    }
    let query = HistoryQuery {
        window: HistoryWindow::Combat,
        player: HistoryPlayer::Any,
        event: HistoryEvent::CombatDeclaration {
            role: HistoryCombatRole::Attacker,
            participant: Pred::default(),
            defender: Some(HistoryPlayer::Controller),
            counterpart: None,
            candidate: false,
        },
        aggregate: HistoryAggregate::Exists {},
    };
    Ok(query.compare(kir::Cmp::AtLeast, 1.into()))
}

fn window(window: &ast::CastWindow) -> Result<PlayWindow, Failure> {
    use ast::{CastTimingPoint as Point, CastWindowDuring as During};
    let ast::CastWindow {
        turn,
        during,
        before,
        after,
    } = window;
    let turn = turn.map(|turn| match turn {
        ast::CastWindowTurn::Your => TurnWindow::Controller,
        ast::CastWindowTurn::Opponent => TurnWindow::Opponent,
    });
    let one = |step| Ok((Some(step), Some(step)));
    let until = |point| match point {
        Point::Combat => Ok(WindowStep::PrecombatMain),
        Point::AttackersDeclared => Ok(WindowStep::BeginningOfCombat),
        Point::BlockersDeclared => Ok(WindowStep::DeclareAttackers),
        Point::CombatDamageStep => Ok(WindowStep::DeclareBlockers),
        Point::UpkeepStep => Err(reject("window")),
    };
    let (from, to) = match (during, *before, after) {
        (None, None, None) => (None, None),
        (None, Some(point), None) => (None, Some(until(point)?)),
        (None, None, Some(Point::Combat)) => (Some(WindowStep::PostcombatMain), None),
        (None, None, Some(Point::UpkeepStep)) => (Some(WindowStep::Draw), None),
        (Some(During::Combat), None, None) => (
            Some(WindowStep::BeginningOfCombat),
            Some(WindowStep::EndOfCombat),
        ),
        (Some(During::Combat), Some(point), None) if point != Point::Combat => {
            (Some(WindowStep::BeginningOfCombat), Some(until(point)?))
        }
        (Some(During::DeclareAttackers), None, None) => one(WindowStep::DeclareAttackers)?,
        (Some(During::DeclareBlockers), None, None) => one(WindowStep::DeclareBlockers)?,
        (Some(During::Upkeep), None, None) => one(WindowStep::Upkeep)?,
        (Some(During::EndStep), None, None) => one(WindowStep::End)?,
        // CR 506.8f: "after blockers are declared" also asks whether that
        // step was skipped.
        _ => return Err(reject("window")),
    };
    Ok(PlayWindow { turn, from, to })
}

/// CR 506.8g, 602.5: the window an activation's timing prints.
pub(super) fn activation(timing: &ast::ActivationRestrictionTiming) -> Option<PlayWindow> {
    use ast::{ActivationRestrictionTimingBefore as Before, PhaseName as Phase};
    let ast::ActivationRestrictionTiming {
        turn,
        phase,
        before,
        after: None,
    } = timing
    else {
        return None;
    };
    let turn = match turn {
        None => None,
        Some(ast::ActivationRestrictionTimingTurn::Your) => Some(TurnWindow::Controller),
        Some(ast::ActivationRestrictionTimingTurn::Opponent) => Some(TurnWindow::Opponent),
        Some(_) => return None,
    };
    let one = |step| (Some(step), Some(step));
    let (from, to) = match (phase, before) {
        (None, None) => (None, None),
        (None, Some(Before::DeclareAttackers)) => (None, Some(WindowStep::BeginningOfCombat)),
        (None, Some(Before::DeclareBlockers)) => (None, Some(WindowStep::DeclareAttackers)),
        (Some(Phase::Combat), None) => (
            Some(WindowStep::BeginningOfCombat),
            Some(WindowStep::EndOfCombat),
        ),
        (Some(Phase::Upkeep), None) => one(WindowStep::Upkeep),
        (Some(Phase::DrawStep), None) => one(WindowStep::Draw),
        (Some(Phase::DeclareAttackers), None) => one(WindowStep::DeclareAttackers),
        (Some(Phase::DeclareBlockers), None) => one(WindowStep::DeclareBlockers),
        (Some(Phase::EndOfCombat), None) => one(WindowStep::EndOfCombat),
        (Some(Phase::EndStep), None) => one(WindowStep::End),
        _ => return None,
    };
    Some(PlayWindow { turn, from, to })
}
