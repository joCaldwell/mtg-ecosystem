//! CR 602.1b, 602.5, 602.5b-d, 307.5 and 508.1 (2026-11-06). The printed
//! restriction is a permission gate, separate from the cost and effect.
//! "Activate only if [condition]" reads the current game state as the
//! activation begins (CR 602.5). The block account proves the restriction
//! sentence is printed exactly when the typed restriction is present; this
//! module lowers that typed reading or rejects it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::Cond;

fn reject() -> Failure {
    unsupported("restriction", "unsupported activation restriction")
}

/// Binds a printed player path ("/restriction/condition/who") to a kernel
/// player through the block's resolution.
pub(super) use condition::PlayerAt;

#[derive(Default)]
struct Terms {
    timing: Option<SpellTiming>,
    window: Option<ActivationWindow>,
    once_each_turn: bool,
    condition: Option<Cond>,
}

pub(super) fn lower(
    source: Option<&ast::ActivationRestriction>,
    player: &PlayerAt<'_>,
) -> Result<(SpellTiming, Option<ActivationRestriction>), Failure> {
    let Some(source) = source else {
        return Ok((SpellTiming::Instant, None));
    };
    if let ast::ActivationRestriction::ActivationLimit(limit) = source {
        // CR 602.5b: "no more than N times each turn"; once is its own term.
        let ast::ActivationRestrictionActivationLimit { maximum, period } = limit.as_ref();
        require(*period == ast::ActivationRestrictionActivationLimitPeriod::Turn)?;
        let n = u32::try_from(*maximum)
            .ok()
            .filter(|n| *n >= 2)
            .ok_or_else(reject)?;
        return Ok((
            SpellTiming::Instant,
            Some(ActivationRestriction {
                window: None,
                once_each_turn: false,
                times_each_turn: Some(n),
                condition: None,
            }),
        ));
    }
    let mut terms = Terms::default();
    if let ast::ActivationRestriction::AllOf(group) = source {
        require(group.restrictions.len() >= 2)?;
        for (i, term) in group.restrictions.iter().enumerate() {
            lower_term(
                &format!("/restriction/restrictions/{i}"),
                term,
                &mut terms,
                player,
            )?;
        }
    } else {
        lower_term("/restriction", source, &mut terms, player)?;
    }
    let timing = terms.timing.unwrap_or(SpellTiming::Instant);
    let restriction = (terms.window.is_some() || terms.once_each_turn || terms.condition.is_some())
        .then_some(ActivationRestriction {
            window: terms.window,
            once_each_turn: terms.once_each_turn,
            times_each_turn: None,
            condition: terms.condition,
        });
    Ok((timing, restriction))
}

fn lower_term(
    path: &str,
    term: &ast::ActivationRestriction,
    terms: &mut Terms,
    player: &PlayerAt<'_>,
) -> Result<(), Failure> {
    use ast::{ActivationRestriction as R, ActivationRestrictionTiming as Timing};
    use ast::{
        ActivationRestrictionTimingBefore::DeclareAttackers, ActivationRestrictionTimingTurn::Your,
    };
    let window = match term {
        R::OnceEachTurn(_) if !terms.once_each_turn => {
            terms.once_each_turn = true;
            return Ok(());
        }
        R::Sorcery(_) if terms.timing.is_none() && terms.window.is_none() => {
            terms.timing = Some(SpellTiming::MainPhase);
            return Ok(());
        }
        R::Timing(timing) => match timing.as_ref() {
            Timing {
                turn: Some(Your),
                phase: None,
                before: None,
                after: None,
            } => ActivationWindow::YourTurn,
            Timing {
                turn: Some(Your),
                phase: Some(ast::PhaseName::Upkeep),
                before: None,
                after: None,
            } => ActivationWindow::YourUpkeep,
            Timing {
                turn: Some(Your),
                phase: None,
                before: Some(DeclareAttackers),
                after: None,
            } => ActivationWindow::YourTurnBeforeAttackers,
            Timing {
                turn: None,
                phase: Some(ast::PhaseName::Combat),
                before: None,
                after: None,
            } => ActivationWindow::Combat,
            Timing {
                turn: None,
                phase: Some(ast::PhaseName::EndOfCombat),
                before: None,
                after: None,
            } => ActivationWindow::EndOfCombat,
            _ => return Err(reject()),
        },
        R::Condition(clause)
            if matches!(clause.condition.as_ref(), ast::Condition::NotYourTurn(_)) =>
        {
            ActivationWindow::NotYourTurn
        }
        R::Condition(clause) if terms.condition.is_none() => {
            terms.condition = Some(condition(
                &format!("{path}/condition"),
                &clause.condition,
                player,
            )?);
            return Ok(());
        }
        _ => return Err(reject()),
    };
    require(terms.window.is_none() && terms.timing.is_none())?;
    terms.window = Some(window);
    Ok(())
}

/// Lower one typed "if [condition]" read as the activation begins
/// ([`condition::lower`]), admitted at the activation site.
pub(super) fn condition(
    path: &str,
    clause: &ast::Condition,
    player: &PlayerAt<'_>,
) -> Result<Cond, Failure> {
    let you = PlayerExpr::you(kir::Context::Activated);
    let set = |filter: &ast::ObjectFilter, controller: Option<PlayerExpr>| {
        condition::public_set(filter, &you, controller, reject)
    };
    let site = condition::Site {
        you: you.clone(),
        resolved: Some(player),
        event_pattern: None,
        set: &set,
        amount: &|_, _| Err(reject()),
        reject: &|what| {
            if [
                "life_change:",
                "player_action_history:",
                "zone_change_history:",
            ]
            .iter()
            .any(|prefix| what.starts_with(prefix))
            {
                unsupported("restriction", what)
            } else {
                reject()
            }
        },
        object: None,
        at: condition::ReadAt::Source,
        leaf: None,
        vars: &crate::compose::vars::VarIds::default(),
    };
    let cond = condition::lower(&site, path, clause)?;
    kir::check_cond(kir::CondSite::Activation { source: true }, &cond).map_err(|_| reject())?;
    Ok(cond)
}

fn require(ok: bool) -> Result<(), Failure> {
    ok.then_some(()).ok_or_else(reject)
}
