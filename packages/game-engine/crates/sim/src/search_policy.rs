//! Stateless rollout policy. Each call receives only the simulated chooser's
//! current permitted observation and the immutable public catalog.
use super::announced::{ability_program, spell_program};
use super::search_candidates::{self, ActionPlan, TargetPlan};
use mtg_contracts::{Catalog, Quantity, SpellProgram};
use mtg_core::{
    Action, ActivatedAbilityIdentity, Answer, Candidate, Decision, Flag, Observation, PayAnswer,
    PayStep, PlayerTargetEntity, Reason, Shape, TurnStep, Viewer,
};

pub const ROLLOUT_POLICY: &str = "foundations-current-view-development-v1";
fn selected_program<'a>(
    catalog: &'a Catalog,
    observation: &Observation,
) -> Option<&'a SpellProgram> {
    let entry = observation.view.stack.last()?;
    if let Some(trigger) = &entry.triggered {
        let mtg_core::VisibleTriggerAbility::Intrinsic { index } = &trigger.ability else {
            return None;
        };
        let ability = search_candidates::definition(catalog, trigger.oracle_id.as_deref()?)
            .ok()?
            .triggered
            .get(usize::try_from(*index).ok()?)?;
        ability_program(entry, &ability.program, ability.modal.as_ref())
    } else if let Some(ability) = &entry.ability {
        let ActivatedAbilityIdentity::Printed { index } = ability.ability else {
            return None;
        };
        let ability = search_candidates::definition(catalog, &ability.oracle_id)
            .ok()?
            .activated
            .get(usize::try_from(index).ok()?)?;
        ability_program(entry, &ability.program, ability.modal.as_ref())
    } else {
        let object = observation
            .view
            .objects
            .iter()
            .find(|o| Some(&o.handle) == entry.spell.as_ref())?;
        let definition = search_candidates::definition(catalog, object.values_oracle_id()).ok()?;
        spell_program(entry, definition)
    }
}
pub fn initial_action(plan: &ActionPlan) -> Action<Viewer> {
    match plan {
        ActionPlan::Pass => Action::Pass,
        ActionPlan::PlayLand { object } => Action::PlayLand {
            under: None,
            object: object.clone(),
        },
        ActionPlan::Cast { card, .. } => Action::Cast { card: card.clone() },
        ActionPlan::Activate {
            object, ability, ..
        } => Action::ActivateAbility {
            object: object.clone(),
            ability: ActivatedAbilityIdentity::Printed { index: *ability },
        },
    }
}
pub fn choose(
    catalog: &Catalog,
    observation: &Observation,
    check: &mut dyn FnMut() -> Result<(), String>,
) -> Result<Answer, String> {
    check()?;
    let view = &observation.view;
    let request = observation
        .decision
        .as_ref()
        .ok_or("rollout observation has no decision")?;
    let d = request;
    let beneficial =
        selected_program(catalog, observation).is_some_and(search_candidates::beneficial);
    Ok(match (&d.reason, &d.shape) {
        (Reason::Priority, _) => {
            let mut action = Action::Pass;
            if view.active == Some(view.viewer)
                && view.stack.is_empty()
                && matches!(
                    view.turn.step,
                    TurnStep::PrecombatMain | TurnStep::PostcombatMain
                )
            {
                let plans = search_candidates::generate(catalog, observation, check)?;
                if let Some(c) = plans
                    .candidates
                    .iter()
                    .find(|c| !matches!(c.plan, ActionPlan::Pass))
                {
                    action = initial_action(&c.plan);
                }
            }
            d.pick_one(&Candidate::Action { action })?
        }
        (Reason::CommanderReturn { .. }, _) => crate::policy::flag(d, Flag::CommandZone)?,
        (Reason::OpeningHand { .. }, _) => crate::policy::flag(d, Flag::Keep)?,
        (Reason::StayTapped, _) => crate::policy::stay_tapped(view, d),
        // CR 508.1g: exert every attacker that can be.
        (Reason::OptionalAttackCosts, Shape::Pick { slots, .. }) => Answer::Pick {
            picks: slots.iter().map(|s| s.allowed.clone()).collect(),
        },
        // CR 103.6: take every opening-hand action, first offered card first.
        (Reason::OpeningHandAction, Shape::Pick { slots, .. }) => Answer::Pick {
            picks: slots
                .iter()
                .map(|s| s.allowed.iter().take(1).copied().collect())
                .collect(),
        },
        (
            _,
            Shape::Pay {
                cost,
                pool,
                step: PayStep::Spend { .. },
                ..
            },
        ) => crate::mana_spend::pool_spend_answer(cost, pool).ok_or("cannot spend rollout cost")?,
        (
            _,
            Shape::Pay {
                cost,
                pool,
                step: PayStep::Produce { .. },
                ..
            },
        ) => {
            if search_candidates::spend(cost, &pool.available()).is_none()
                && let Some((sources, _)) = search_candidates::funding(catalog, observation, cost)
                && let Some(object) = sources.first()
            {
                crate::policy::payment_source(d, object.clone())?
            } else {
                Answer::Pay {
                    pay: PayAnswer::Finish {
                        undo_on_failure: true,
                    },
                }
            }
        }
        (_, Shape::Order { items, min, .. }) => Answer::Order {
            order: items.iter().take(*min as usize).copied().collect(),
        },
        (
            _,
            Shape::Distribute {
                default_amounts, ..
            }
            | Shape::CombatDistribute {
                default_amounts, ..
            },
        ) => Answer::Distribute {
            amounts: default_amounts.clone(),
        },
        (Reason::Targets { .. }, Shape::Pick { slots, rules }) => {
            let mut picks = Vec::<Vec<u32>>::new();
            for (slot_index, slot) in slots.iter().enumerate() {
                let legal=slot.allowed.iter().copied().filter(|i| !rules.iter().any(|r|matches!(r,mtg_core::JointRule::Distinct{slots} if slots.contains(&(slot_index as u32)) && slots.iter().any(|s|picks.get(*s as usize).is_some_and(|p|p.contains(i))))));
                let i = legal
                    .clone()
                    .find(|i| match &d.candidates[*i as usize] {
                        Candidate::Player { player } => (*player == view.viewer) == beneficial,
                        Candidate::Object { object } => view.objects.iter().any(|o| {
                            o.handle == *object && (o.controller == view.viewer) == beneficial
                        }),
                        _ => false,
                    })
                    .or_else(|| legal.clone().next())
                    .ok_or("empty rollout target domain")?;
                // CR 115.3: a counted group slot names `min` distinct objects.
                let mut pick = vec![i];
                pick.extend(
                    legal
                        .filter(|j| *j != i)
                        .take((slot.min as usize).saturating_sub(1)),
                );
                picks.push(pick);
            }
            Answer::Pick { picks }
        }
        (Reason::Attackers, Shape::Declare(problem)) => crate::policy::plan_attacks(
            problem,
            |n| matches!(&d.candidates[problem.rows[n].subject as usize],Candidate::Object{object} if view.objects.iter().any(|o|o.handle==*object && o.characteristics.as_ref().and_then(|c|c.power.as_ref()).is_some_and(|p|p>&Quantity::zero()))),
            |n| {
                let mut defenders = problem.rows[n].allowed.clone();
                defenders.sort_by_key(|i| match d.candidates[*i as usize] {
                    Candidate::Player { player } => view.seating().distance(view.viewer, player),
                    _ => usize::MAX,
                });
                defenders
            },
            |_| true,
        ),
        (Reason::Blockers, Shape::Declare(problem)) => problem.default_answer(),
        (
            Reason::Discard
            | Reason::ResolveDiscard
            | Reason::LegendRule { .. }
            | Reason::UntapStep { .. },
            Shape::Pick { slots, .. },
        ) => Answer::Pick {
            picks: slots
                .iter()
                .map(|s| {
                    s.allowed
                        .iter()
                        .rev()
                        .take(s.min as usize)
                        .copied()
                        .collect()
                })
                .collect(),
        },
        (
            Reason::Replacement { .. } | Reason::OrderCosts | Reason::Sacrifice,
            Shape::Pick { slots, .. },
        ) => Answer::Pick {
            picks: slots
                .iter()
                .map(|s| s.allowed.iter().take(s.min as usize).copied().collect())
                .collect(),
        },
        _ => return Err("outside foundations rollout policy".into()),
    })
}
pub fn target_answer(targets: &TargetPlan, d: &Decision<Viewer>) -> Result<Answer, String> {
    let offered: Vec<_> = match targets {
        TargetPlan::None => vec![],
        TargetPlan::Objects { objects } => objects
            .iter()
            .cloned()
            .map(|object| Candidate::Object { object })
            .collect(),
        TargetPlan::Players { players } => players
            .iter()
            .copied()
            .map(|player| Candidate::Player { player })
            .collect(),
        TargetPlan::Entities { entities } => entities
            .iter()
            .map(|e| match e {
                PlayerTargetEntity::Player { player } => Candidate::Player { player: *player },
                PlayerTargetEntity::Object { object } => Candidate::Object {
                    object: object.clone(),
                },
            })
            .collect(),
    };
    let answer = Answer::Pick {
        picks: offered
            .iter()
            .map(|row| {
                d.index(row)
                    .map(|i| vec![i])
                    .ok_or("target outside decision")
            })
            .collect::<Result<_, _>>()?,
    };
    d.shape.check(&answer)?;
    Ok(answer)
}
