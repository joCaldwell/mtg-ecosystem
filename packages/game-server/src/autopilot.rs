//! Answers a human seat asked the host to give for it, so a routine run of
//! decisions costs the client one round trip: finishing a spell's payment
//! with core's payment advice (auto-pay), and the passes and empty combat
//! declarations its priority stops make (packages/game/web/src/decisions/
//! priority-stops.ts `autoPass` and `declareNothing`). The host passes only
//! where those stops certainly pass; yields, trigger rules and everything
//! else stay with the client. Volatile host memory: a restarted worker
//! forgets it and the client answers as before. Every answer goes through
//! the seat's own validated command path.
use crate::protocol::{PassStops, StackRule};
use mtg_core::mana_advice::{PaymentAdvice, payment_advice};
use mtg_core::{
    Action, Answer, Candidate, Decision, DecisionToken, ManaAbilityIdentity, ObjectHandle,
    Observation, PayAnswer, PayStep, Reason, Shape, StackHandle, TurnStep, Viewer,
};

#[derive(Default)]
pub struct Autopilot {
    pub stops: Option<PassStops>,
    /// The decision open when the stops arrived: the client may be answering it.
    pub skip: Option<DecisionToken>,
    pub pay: Option<Paying>,
}
/// An auto-pay in progress: the spell, and the activation sent last while
/// its mana ability or color choice may still follow.
pub struct Paying {
    pub stack: StackHandle,
    step: Option<(
        ObjectHandle,
        ManaAbilityIdentity,
        Option<mtg_contracts::Color>,
    )>,
}
impl Paying {
    pub fn new(stack: StackHandle) -> Self {
        Self { stack, step: None }
    }
}

impl Autopilot {
    /// The answer the seat asked for at this observation, if any. A payment
    /// it cannot continue ends the auto-pay and leaves the decision to the seat.
    pub fn answer(
        &mut self,
        catalog: &mtg_contracts::Catalog,
        observation: &Observation,
    ) -> Option<Answer> {
        let decision = observation.decision.as_ref()?;
        if decision.player != observation.view.viewer || self.skip.as_ref() == Some(&decision.id) {
            return None;
        }
        if let Some(paying) = &mut self.pay {
            match pay(paying, catalog, observation, decision) {
                Some(answer) => return Some(answer),
                None => self.pay = None,
            }
        }
        let stops = self.stops.as_ref()?;
        match decision.reason {
            Reason::Priority => passes(stops, observation, decision)
                .then(|| offered_pass(decision))
                .flatten(),
            Reason::Attackers | Reason::Blockers => declare_nothing(stops, decision),
            _ => None,
        }
    }
}

/// The decision this outer payment needs next: the planned source's mana
/// ability or color, else core's advice for the payment decision.
fn pay(
    paying: &mut Paying,
    catalog: &mtg_contracts::Catalog,
    observation: &Observation,
    decision: &Decision<Viewer>,
) -> Option<Answer> {
    let entry = observation
        .view
        .stack
        .iter()
        .find(|row| row.handle.as_ref() == Some(&paying.stack))?;
    if entry.cast_complete {
        return None;
    }
    match &decision.reason {
        Reason::ManaAbility { source } => {
            let (planned, ability, _) = paying.step.as_ref()?;
            if source != planned {
                return None;
            }
            pick_one(
                decision,
                |c| matches!(c, Candidate::ManaAbility { ability: offered } if offered == ability),
            )
        }
        Reason::ManaColor {
            source: Some(source),
        } => {
            let (planned, _, color) = paying.step.as_ref()?;
            let color = (*color)?;
            if source != planned {
                return None;
            }
            pick_one(
                decision,
                |c| matches!(c, Candidate::Color { color: offered } if *offered == color),
            )
        }
        _ => {
            paying.step = None;
            match payment_advice(catalog, observation)? {
                PaymentAdvice::Answer { stack, answer } => {
                    (stack == paying.stack).then_some(answer)
                }
                PaymentAdvice::Plan { stack, activations } => {
                    let first = activations
                        .into_iter()
                        .next()
                        .filter(|_| stack == paying.stack)?;
                    let Shape::Pay {
                        step: PayStep::Produce { sources },
                        ..
                    } = &decision.shape
                    else {
                        return None;
                    };
                    let offered: Vec<u32> = sources
                        .iter()
                        .copied()
                        .filter(|&index| {
                            matches!(decision.candidates.get(index as usize),
                                Some(Candidate::Action { action: Action::ActivateMana { object } }) if *object == first.source)
                        })
                        .collect();
                    let [source] = offered.as_slice() else {
                        return None;
                    };
                    paying.step = Some((first.source, first.ability, first.color));
                    Some(Answer::Pay {
                        pay: PayAnswer::Activate { source: *source },
                    })
                }
            }
        }
    }
}

/// A one-slot pick of the single matching candidate.
fn pick_one(
    decision: &Decision<Viewer>,
    matches: impl Fn(&Candidate<Viewer>) -> bool,
) -> Option<Answer> {
    let found: Vec<u32> = (0..decision.candidates.len() as u32)
        .filter(|&i| matches(&decision.candidates[i as usize]))
        .collect();
    let (Shape::Pick { slots, .. }, [index]) = (&decision.shape, found.as_slice()) else {
        return None;
    };
    let [slot] = slots.as_slice() else {
        return None;
    };
    (slot.subject.is_none() && slot.min <= 1 && slot.max >= 1 && slot.allowed.contains(index)).then(
        || Answer::Pick {
            picks: vec![vec![*index]],
        },
    )
}

/// table-choice.ts `offeredPass`: the pass of a one-choice priority pick.
pub(crate) fn offered_pass(decision: &Decision<Viewer>) -> Option<Answer> {
    let Shape::Pick { slots, .. } = &decision.shape else {
        return None;
    };
    let [slot] = slots.as_slice() else {
        return None;
    };
    if slot.subject.is_some()
        || slot.role != mtg_core::SlotRole::Choice
        || slot.min != 1
        || slot.max != 1
    {
        return None;
    }
    let pass = slot.allowed.iter().copied().find(|&index| {
        matches!(
            decision.candidates.get(index as usize),
            Some(Candidate::Action {
                action: Action::Pass
            })
        )
    })?;
    Some(Answer::Pick {
        picks: vec![vec![pass]],
    })
}

const COMBAT: [TurnStep; 6] = [
    TurnStep::BeginningCombat,
    TurnStep::DeclareAttackers,
    TurnStep::DeclareBlockers,
    TurnStep::FirstStrikeDamage,
    TurnStep::CombatDamage,
    TurnStep::EndCombat,
];

/// priority-stops.ts `autoPass` without yields, trigger rules or the safety
/// valve: the viewer's own top object under the Others' stack rule, or an
/// empty stack at a step with no stop (or its condition unmet, or idle).
fn passes(stops: &PassStops, observation: &Observation, decision: &Decision<Viewer>) -> bool {
    let view = &observation.view;
    let step = view.turn.step;
    if matches!(step, TurnStep::Untap | TurnStep::Cleanup) {
        return false;
    }
    if let Some(top) = view.stack.last() {
        return stops.stack == StackRule::Others && top.controller == view.viewer;
    }
    let own = view.turn_owner == view.viewer;
    if !(if own { &stops.own } else { &stops.others }).contains(&step) {
        return true;
    }
    let attacks = !view.combat.is_empty();
    let block_on = matches!(
        step,
        TurnStep::DeclareBlockers | TurnStep::FirstStrikeDamage | TurnStep::CombatDamage
    );
    let met = if own {
        !block_on || attacks
    } else if block_on && stops.attacked {
        view.combat.iter().any(|a| {
            a.defender == view.viewer
                || a.planeswalker.as_ref().is_some_and(|p| {
                    view.objects
                        .iter()
                        .any(|o| o.handle == *p && o.controller == view.viewer)
                })
        })
    } else {
        step == TurnStep::BeginningCombat || !COMBAT.contains(&step) || attacks
    };
    !met || (stops.idle && only_pass_offered(decision))
}

fn only_pass_offered(decision: &Decision<Viewer>) -> bool {
    decision.candidates.iter().all(|c| {
        matches!(
            c,
            Candidate::ManaAbility { .. }
                | Candidate::Action {
                    action: Action::Pass | Action::ActivateMana { .. }
                }
        )
    })
}

/// priority-stops.ts `declareNothing` without yields: no attackers or
/// blockers when declaring none is legal and nothing can be declared, or
/// attackers with no combat stop kept on the viewer's turn.
fn declare_nothing(stops: &PassStops, decision: &Decision<Viewer>) -> Option<Answer> {
    let Shape::Pick { slots, rules } = &decision.shape else {
        return None;
    };
    let mut picks = vec![vec![]; slots.len()];
    if slots.iter().any(|slot| slot.min > 0)
        || !mtg_core::pick_feasible(slots, rules, &mut picks, slots.len())
    {
        return None;
    }
    let nothing = slots.iter().all(|slot| slot.allowed.is_empty());
    let skip = matches!(decision.reason, Reason::Attackers)
        && !stops.own.iter().any(|step| COMBAT.contains(step));
    (nothing || skip).then_some(Answer::Pick { picks })
}
