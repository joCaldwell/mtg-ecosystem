//! Answers a human seat asked the host to give for it, so a routine run of
//! decisions costs the client one round trip: finishing a spell's payment
//! with core's payment advice (auto-pay), and the passes and empty combat
//! declarations its priority stops make (packages/game/web/src/decisions/
//! priority-stops.ts `autoPass` and `declareNothing`), its yields and its
//! Always pass rules. The host passes only where those certainly pass; Full
//! control and everything else stay with the client. Volatile host memory:
//! a restarted worker forgets it and the client answers as before. Every answer goes through
//! the seat's own validated command path.
use crate::protocol::{PassRule, PassStops, RuleWhose, StackRule, TriggerKey, YieldUntil};
use mtg_core::mana_advice::{PaymentAdvice, payment_advice};
use mtg_core::{
    Action, Answer, Candidate, Decision, DecisionToken, GrantedAbilityId, ManaAbilityIdentity,
    ObjectHandle, Observation, PayAnswer, PayStep, PermittedView, PlayerId, Reason, Shape,
    StackHandle, TurnStep, Viewer, VisibleEntityTarget, VisibleStackEntry, VisibleTriggerAbility,
};

#[derive(Default)]
pub struct Autopilot {
    pub stops: Option<PassStops>,
    /// The decision open when the stops arrived: the client may be answering it.
    pub skip: Option<DecisionToken>,
    pub pay: Option<Paying>,
}
/// An auto-pay in progress: the stack entry it pays for, and the activation
/// sent last while its mana ability or color choice may still follow.
pub struct Paying {
    pub stack: StackHandle,
    /// Whether the entry was still being put on the stack when the run began.
    casting: Option<bool>,
    /// Set once the run spends: the payment is then done.
    spent: bool,
    step: Option<(
        ObjectHandle,
        ManaAbilityIdentity,
        Option<mtg_contracts::Color>,
    )>,
}
impl Paying {
    pub fn new(stack: StackHandle) -> Self {
        Self {
            stack,
            casting: None,
            spent: false,
            step: None,
        }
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
        let stops = self.stops.as_mut()?;
        match decision.reason {
            Reason::Priority => passes(stops, observation, decision)
                .then(|| offered_pass(decision))
                .flatten(),
            Reason::Attackers | Reason::Blockers => declare_nothing(stops, decision),
            _ => None,
        }
    }
    /// Drops the yields whose condition ended in this view, as the client
    /// does on every observation, so none revives at a later decision.
    pub fn expire(&mut self, view: &PermittedView) {
        if let Some(stops) = self.stops.as_mut().filter(|s| !s.yields.is_empty()) {
            let items = stack_items(view);
            let rules = &stops.rules;
            stops
                .yields
                .retain(|y| yield_holds(&y.until, view, &items, rules));
        }
    }
}

/// The decision this payment needs next: the planned source's mana ability
/// or color, else core's advice for the payment decision. A cast or
/// activation ends once its entry is on the stack; any payment ends once it
/// has spent.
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
    let casting = *paying.casting.get_or_insert(!entry.cast_complete);
    if paying.spent || (casting && entry.cast_complete) {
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
                    paying.spent =
                        matches!(&answer, Answer::Pay { pay } if pay.spending().is_some());
                    (stack == paying.stack).then_some(answer)
                }
                PaymentAdvice::Plan { stack, activations } => {
                    let first = activations
                        .into_iter()
                        .next()
                        .filter(|_| stack == paying.stack)?;
                    let Shape::Pay {
                        step: PayStep::Produce { sources, .. },
                        ..
                    } = &decision.shape
                    else {
                        return None;
                    };
                    let offered: Vec<u32> = sources
                        .iter()
                        .map(|source| source.candidate)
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
                        pay: PayAnswer::activate(*source),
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

/// priority-stops.ts `autoPass` without Full control (the client sends no
/// stops under it), in its order: the safety valve, a holding yield, a
/// matching rule, the stack rule, then an empty stack at a step with no
/// stop (or its condition unmet, or idle).
fn passes(stops: &mut PassStops, observation: &Observation, decision: &Decision<Viewer>) -> bool {
    let view = &observation.view;
    let items = stack_items(view);
    let rules = &stops.rules;
    stops
        .yields
        .retain(|y| yield_holds(&y.until, view, &items, rules));
    let step = view.turn.step;
    if matches!(step, TurnStep::Untap | TurnStep::Cleanup) {
        return false;
    }
    if let Some(top) = view.stack.last() {
        let item = items.last().expect("one item per entry");
        let rule = matching_rule(item, view.viewer, &stops.rules);
        if top.controller != view.viewer
            && targets_viewer(top, view)
            && rule.is_none_or(|r| r.stop_if_targeted)
        {
            stops.yields.retain(|y| y.at.as_ref() == Some(&decision.id));
            return false;
        }
        return !stops.yields.is_empty()
            || rule.is_some()
            || (stops.stack == StackRule::Others && top.controller == view.viewer);
    }
    if !stops.yields.is_empty() {
        return true;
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

/// A stack entry as the stops see it (priority-stops.ts `StackItem`).
struct Item {
    id: Option<String>,
    controller: PlayerId,
    key: Option<TriggerKey>,
}
fn stack_items(view: &PermittedView) -> Vec<Item> {
    view.stack
        .iter()
        .map(|e| Item {
            id: e
                .handle
                .as_ref()
                .map(|h| h.0.clone())
                .or_else(|| e.spell.as_ref().map(|h| h.0.clone())),
            controller: e.controller,
            key: trigger_key(e, view),
        })
        .collect()
}
/// priority-stops.ts `triggerKey`: a granted trigger's grantor or installer
/// keys it only while that object is visible.
fn trigger_key(entry: &VisibleStackEntry, view: &PermittedView) -> Option<TriggerKey> {
    let t = entry.triggered.as_ref()?;
    let oracle_of = |handle: &ObjectHandle| {
        view.objects
            .iter()
            .find(|o| o.handle == *handle)
            .map(|o| o.oracle_id.clone())
    };
    match &t.ability {
        VisibleTriggerAbility::Intrinsic { index } => Some(TriggerKey::Intrinsic {
            oracle: t.oracle_id.clone()?,
            index: *index,
        }),
        VisibleTriggerAbility::Rule { label } => Some(TriggerKey::Rule {
            label: label.clone(),
        }),
        VisibleTriggerAbility::Granted {
            grant: GrantedAbilityId::Effect { step, change, .. },
            installer,
        } => Some(TriggerKey::Effect {
            oracle: oracle_of(installer.as_ref()?)?,
            step: *step,
            change: *change,
        }),
        VisibleTriggerAbility::Granted {
            grant:
                GrantedAbilityId::Static {
                    grantor,
                    static_ability,
                    change,
                },
            ..
        } => Some(TriggerKey::Granted {
            oracle: oracle_of(grantor)?,
            static_ability: *static_ability,
            change: *change,
        }),
        // The public label identifies the creating line, not a unique
        // trigger on it. As in priority-stops.ts, offer no pass key.
        VisibleTriggerAbility::Followup {} | VisibleTriggerAbility::Emblem { .. } => None,
    }
}
fn matching_rule<'a>(item: &Item, viewer: PlayerId, rules: &'a [PassRule]) -> Option<&'a PassRule> {
    let key = item.key.as_ref()?;
    let mine = item.controller == viewer;
    rules.iter().find(|r| {
        r.key == *key
            && match r.whose {
                RuleWhose::Anyone => true,
                RuleWhose::Mine => mine,
                RuleWhose::Opponents => !mine,
            }
    })
}
/// priority-stops.ts `targetsOf`: targets only (CR 115), each resolved to
/// its current object's controller, or a stack object's controller.
fn targets_viewer(entry: &VisibleStackEntry, view: &PermittedView) -> bool {
    let viewer = view.viewer;
    let controls = |handle: &str| {
        view.objects
            .iter()
            .find(|o| o.handle.0 == handle)
            .map(|o| o.controller)
            .or_else(|| {
                view.stack
                    .iter()
                    .find(|e| {
                        e.handle.as_ref().is_some_and(|h| h.0 == handle)
                            || e.spell.as_ref().is_some_and(|h| h.0 == handle)
                    })
                    .map(|e| e.controller)
            })
            == Some(viewer)
    };
    entry.player_targets.contains(&viewer)
        || entry
            .targets
            .iter()
            .filter_map(|t| t.current.as_ref())
            .any(|h| controls(&h.0))
        || entry
            .stack_targets
            .iter()
            .filter_map(|t| t.current.as_ref())
            .any(|h| controls(&h.0))
        || entry.entity_targets.iter().any(|t| match t {
            VisibleEntityTarget::Player { player } => *player == viewer,
            VisibleEntityTarget::Object { object } => {
                object.current.as_ref().is_some_and(|h| controls(&h.0))
            }
        })
}
/// priority-stops.ts `newSince`: where the items put on the stack since
/// `covers` was taken begin.
fn new_since(covers: &[Option<String>], items: &[Item]) -> usize {
    let mut from = 0;
    for (i, item) in items.iter().enumerate() {
        match covers[from..].iter().position(|c| *c == item.id) {
            Some(found) => from += found + 1,
            None => return i,
        }
    }
    items.len()
}
/// priority-stops.ts `yieldHolds`.
fn yield_holds(
    until: &YieldUntil,
    view: &PermittedView,
    items: &[Item],
    rules: &[PassRule],
) -> bool {
    let (held, covers) = match until {
        YieldUntil::Turn { turn } => return view.turn.number == *turn,
        YieldUntil::Next { turn } => {
            return view.turn.number == *turn || view.turn_owner != view.viewer;
        }
        YieldUntil::Stack { covers } => (!items.is_empty(), covers),
        YieldUntil::Object { id, covers } => {
            (items.iter().any(|i| i.id.as_ref() == Some(id)), covers)
        }
        YieldUntil::Run { key, covers, count } => (
            items.last().is_some_and(|top| {
                let run = &covers[covers.len().saturating_sub(*count as usize)..];
                top.id.is_some() && run.contains(&top.id) && top.key.as_ref() == Some(key)
            }),
            covers,
        ),
    };
    held && !items[new_since(covers, items)..]
        .iter()
        .any(|i| i.controller != view.viewer && matching_rule(i, view.viewer, rules).is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// The moments in packages/game/fixtures/pass-moments.json pass here as
    /// they do in the client's `autoPass` (table-decisions.test.ts).
    #[test]
    fn host_passes_match_the_client_moments() {
        let opening: Value = serde_json::from_str(include_str!(
            "../../game/fixtures/foundations-opening/opening-seat0.json"
        ))
        .unwrap();
        let moments: Value =
            serde_json::from_str(include_str!("../../game/fixtures/pass-moments.json")).unwrap();
        let mut observation: Observation =
            serde_json::from_value(opening["resume"]["state"]["observation"].clone()).unwrap();
        observation.view.turn.step = TurnStep::End;
        observation.view.turn_owner = PlayerId(1);
        let decision = observation.decision.clone().unwrap();
        for case in moments["cases"].as_array().unwrap() {
            observation.view.stack = serde_json::from_value(case["stack"].clone()).unwrap();
            let mut stops: PassStops = serde_json::from_value(moments["stops"].clone()).unwrap();
            stops.yields = serde_json::from_value(case.get("yields").cloned().unwrap_or_default())
                .unwrap_or_default();
            stops.rules = serde_json::from_value(case.get("rules").cloned().unwrap_or_default())
                .unwrap_or_default();
            let pass = passes(&mut stops, &observation, &decision);
            assert_eq!(pass, case["pass"].as_bool().unwrap(), "{}", case["name"]);
        }
    }
}
