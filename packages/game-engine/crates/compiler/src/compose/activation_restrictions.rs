//! CR 602.1b, 602.5, 602.5b-d, 307.5 and 508.1 (2026-11-06). The printed
//! restriction is a permission gate, separate from the cost and effect.
//! "Activate only if [condition]" reads the current game state as the
//! activation begins (CR 602.5). The block account proves the restriction
//! sentence is printed exactly when the typed restriction is present; this
//! module lowers that typed reading or rejects it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::AbilityActivatedKeyword as Label;
use kir::Cond;
use mtg_contracts::{Limit, PlayWindow, TurnWindow};

fn reject() -> Failure {
    unsupported("restriction", "unsupported activation restriction")
}

/// Binds a printed player path ("/restriction/condition/who") to a kernel
/// player through the block's resolution.
pub(super) use condition::PlayerAt;

#[derive(Default)]
struct Terms {
    timing: Option<SpellTiming>,
    window: Option<PlayWindow>,
    limit: Option<Limit>,
    condition: Option<Cond>,
}

pub(super) fn lower(
    label: Option<Label>,
    source: Option<&ast::ActivationRestriction>,
    player: &PlayerAt<'_>,
) -> Result<(SpellTiming, Option<ActivationRestriction>), Failure> {
    let mut terms = Terms::default();
    match label {
        None => {}
        // CR 702.177a, 702.193a: "Activate only once".
        Some(Label::Exhaust | Label::PowerUp) => terms.limit = Some(Limit::Once {}),
        // CR 702.142a: "Activate only if this creature attacked this turn
        // and only once each turn."
        Some(Label::Boast) => {
            terms.limit = Some(Limit::EachTurn { times: 1 });
            terms.condition = Some(turn_facts::source_attacked());
        }
        Some(Label::Forecast) => {
            return Err(unsupported("compose.block", "unread_ability_field:keyword"));
        }
    }
    if let Some(ast::ActivationRestriction::AllOf(group)) = source {
        require(group.restrictions.len() >= 2)?;
        for (i, term) in group.restrictions.iter().enumerate() {
            lower_term(
                &format!("/restriction/restrictions/{i}"),
                term,
                &mut terms,
                player,
            )?;
        }
    } else if let Some(source) = source {
        lower_term("/restriction", source, &mut terms, player)?;
    }
    let timing = terms.timing.unwrap_or(SpellTiming::Instant);
    let restriction = (terms.window.is_some()
        || terms.limit.is_some()
        || terms.condition.is_some())
    .then_some(ActivationRestriction {
        window: terms.window,
        limit: terms.limit,
        condition: terms.condition,
    });
    Ok((timing, restriction))
}

/// CR 602.5b, 605.1: the printed restriction of a mana ability, whose `timing`
/// and `restriction` are what [`lower`] made of `source`.
pub(super) fn mana_gate(
    source: Option<&ast::ActivationRestriction>,
    timing: SpellTiming,
    restriction: Option<ActivationRestriction>,
) -> ManaGate {
    use ast::ActivationRestriction as R;
    let instant = match source {
        Some(R::AllOf(group)) => (group.restrictions.iter()).any(|r| matches!(r, R::Instant(_))),
        source => matches!(source, Some(R::Instant(_))),
    };
    let timing = (instant || timing != SpellTiming::Instant).then_some(timing);
    let Some(restriction) = restriction else {
        return ManaGate {
            timing,
            ..ManaGate::default()
        };
    };
    ManaGate {
        limit: restriction.limit,
        window: restriction.window,
        timing,
        condition: restriction.condition,
    }
}

fn lower_term(
    path: &str,
    term: &ast::ActivationRestriction,
    terms: &mut Terms,
    player: &PlayerAt<'_>,
) -> Result<(), Failure> {
    use ast::ActivationRestriction as R;
    let window = match term {
        R::OnceEachTurn(_) if terms.limit.is_none() => {
            terms.limit = Some(Limit::EachTurn { times: 1 });
            return Ok(());
        }
        // CR 602.5b: "no more than N times each turn".
        R::ActivationLimit(limit) if terms.limit.is_none() => {
            let ast::ActivationRestrictionActivationLimit { maximum, period } = limit.as_ref();
            // CR 602.5b: "activate only once".
            if *period == ast::ActivationRestrictionActivationLimitPeriod::Object {
                require(*maximum == 1)?;
                terms.limit = Some(Limit::Once {});
                return Ok(());
            }
            require(*period == ast::ActivationRestrictionActivationLimitPeriod::Turn)?;
            let times = u32::try_from(*maximum).map_err(|_| reject())?;
            require(times >= 2)?;
            terms.limit = Some(Limit::EachTurn { times });
            return Ok(());
        }
        // CR 602.5b: read only on a mana ability ([`mana_gate`]); any other is
        // activated with priority anyway.
        R::Instant(_) if terms.timing.is_none() && terms.window.is_none() => {
            terms.timing = Some(SpellTiming::Instant);
            return Ok(());
        }
        R::Sorcery(_) if terms.timing.is_none() && terms.window.is_none() => {
            terms.timing = Some(SpellTiming::MainPhase);
            return Ok(());
        }
        R::Timing(timing) => cast_restriction::activation(timing).ok_or_else(reject)?,
        R::Condition(clause)
            if matches!(clause.condition.as_ref(), ast::Condition::NotYourTurn(_)) =>
        {
            PlayWindow::on_turn(TurnWindow::Opponent)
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
    let vars = crate::compose::vars::VarIds::default();
    let set = |filter: &ast::ObjectFilter, controller: Option<PlayerExpr>| {
        condition::public_set(filter, &you, controller, &vars, reject)
    };
    let site = condition::Site {
        you: you.clone(),
        resolved: Some(player),
        event_pattern: None,
        set: &set,
        amount: None,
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
        // CR 602.5: "only if this permanent is a creature", as it is now.
        object: Some(&|_, what, was| {
            if was == condition::Read::Was {
                Err(reject())
            } else if crate::references::names_source(what) {
                Ok(kir::Ref::Source)
            } else if crate::references::names_attached_host(what) {
                Ok(kir::Ref::AttachedTo)
            } else {
                Err(reject())
            }
        }),
        asker: Some(kir::Asker::PERMANENT),
        leaf: None,
        vars: &vars,
        defending: None,
    };
    condition::lower(&site, path, clause)
}

fn require(ok: bool) -> Result<(), Failure> {
    ok.then_some(()).ok_or_else(reject)
}
