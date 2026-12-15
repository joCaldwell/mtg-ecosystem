//! Answers a human seat asked the host to give for it, so a routine run of
//! decisions costs the client no round trip: running a spell's payment from
//! the client's plan or core's payment advice (auto-pay), and the passes and
//! empty combat declarations its priority stops, yields and Always pass
//! rules make. This is the only place that decides them; the client sends
//! the settings and draws `PilotStatus`. Never a pass while the seat has
//! mana in its pool unless the seat asks (`answer`). Volatile host memory: a
//! restarted worker forgets it and reports no status until the client sends
//! the stops again. Every answer goes through the seat's own validated
//! command path.
use crate::protocol::{
    AbilityKey, DeclareWhy, PassRule, PassStops, PassYield, PilotAbility, PilotPass,
    PilotStackEntry, PilotStatus, PilotVerdict, PilotWhy, PlannedMana, RuleWhose, StackRule,
    StopWhy, TriggerKey, Verdict, YieldUntil,
};
use mtg_contracts::Color;
use mtg_core::mana_advice::{PaymentAdvice, payment_advice};
use mtg_core::{
    Action, ActivatedAbilityIdentity, Answer, Candidate, Decision, DecisionToken, GrantedAbilityId,
    ManaHint, ManaPool, ObjectHandle, Observation, PayAnswer, PayStep, PermittedView, PlayerId,
    Reason, Shape, StackHandle, TapPick, TurnStep, Viewer, VisibleEffect, VisibleEntityTarget,
    VisibleStackEntry, VisibleTriggerAbility,
};
use std::collections::VecDeque;

#[derive(Default)]
pub struct Autopilot {
    pub stops: Option<PassStops>,
    /// The decision open when the stops arrived: the player may be
    /// answering it, so only `asked` answers it.
    pub skip: Option<DecisionToken>,
    /// The decision the seat asked the host to answer now.
    pub asked: Option<DecisionToken>,
    pub pay: Option<Paying>,
    pub paused: Paused,
    /// This turn's answers, oldest first.
    pub passed: Vec<PilotPass>,
    /// The seat took a cost announcement back: it makes the next one.
    pub backed: bool,
}
/// The yields the safety valve paused and the stack items that targeted
/// the seat there: a paused yield passes nothing until none of those items
/// is on the stack, however it left (resolved, countered, fizzled, exiled).
#[derive(Default)]
pub struct Paused {
    by: Vec<Option<String>>,
    yields: Vec<PassYield>,
}

/// An auto-pay in progress: the stack entry it pays for and the
/// activations still to run, in order.
pub struct Paying {
    pub stack: StackHandle,
    /// Reserve before activating, then verify the next offer reflects those picks.
    pub taps: Vec<TapPick>,
    sent_taps: Option<Vec<ObjectHandle>>,
    /// Whether the entry was still being put on the stack when the run began.
    casting: Option<bool>,
    /// Set once the run spends: the payment is then done.
    spent: bool,
    /// Each step with the mana and reversibility its option showed when
    /// the run began, if offered then: a changed option hands back.
    plan: VecDeque<(PlannedMana, Option<Shown>)>,
    /// The pool when the run began: the run spends the mana it produced
    /// first and keeps this floating where it can.
    kept: ManaPool,
}
impl Paying {
    fn new(
        stack: StackHandle,
        plan: Vec<PlannedMana>,
        taps: Vec<TapPick>,
        observation: &Observation,
    ) -> Self {
        let decision = observation.decision.as_ref();
        let plan = (plan.into_iter())
            .map(|step| {
                let shown = decision.and_then(|decision| shown(decision, &step));
                (step, shown)
            })
            .collect();
        let kept = match decision.map(|decision| &decision.shape) {
            Some(Shape::Pay { pool, .. }) => pool.clone(),
            _ => ManaPool {
                unrestricted: Default::default(),
                restricted: vec![],
            },
        };
        Self {
            stack,
            taps,
            sent_taps: None,
            casting: None,
            spent: false,
            plan,
            kept,
        }
    }
}

/// What an option adds and whether it reverses.
type Shown = (Vec<Color>, bool);

/// The offered source a step names, and what its option adds (the chosen
/// output, else every output) and whether it reverses.
fn shown(decision: &Decision<Viewer>, step: &PlannedMana) -> Option<Shown> {
    let Shape::Pay {
        step: PayStep::Produce { sources, .. },
        ..
    } = &decision.shape
    else {
        return None;
    };
    let offered = sources.iter().find(|offer| {
        matches!(decision.candidates.get(offer.candidate as usize),
            Some(Candidate::Action { action: Action::ActivateMana { object } }) if *object == step.source)
    })?;
    let option = offered.options.get(step.option as usize)?;
    let mana = match step.output {
        Some(output) => option.outputs.get(output as usize)?.clone(),
        None => option.outputs.concat(),
    };
    Some((mana, option.reversible))
}

impl Autopilot {
    /// The answer the seat asked for at this observation, if any, and the
    /// pass to log once it is accepted. A payment it cannot continue ends
    /// the auto-pay and leaves the decision to the seat.
    pub fn answer(&mut self, observation: &Observation) -> Option<(Answer, Option<PilotPass>)> {
        let decision = observation.decision.as_ref()?;
        let asked = self.asked.as_ref() == Some(&decision.id);
        if decision.player != observation.view.viewer
            || (!asked && self.skip.as_ref() == Some(&decision.id))
        {
            return None;
        }
        if let Some(paying) = &mut self.pay {
            match pay(paying, observation, decision) {
                Some(answer) => return Some((answer, None)),
                None => self.pay = None,
            }
        }
        if matches!(decision.mana_hint, Some(ManaHint::CostOutcomes { .. }))
            && std::mem::take(&mut self.backed)
        {
            self.skip = Some(decision.id.clone());
            return None;
        }
        if let Some(answer) = announce(self.stops.as_ref()?, decision) {
            return Some((answer, Some(logged(observation, PilotWhy::Announce))));
        }
        let why = match self.judge(observation, decision)? {
            Verdict::Pass { why, floating } if asked || !floating => why,
            // A yield taken at a forced stop passes that decision.
            Verdict::Stop { .. } if asked => {
                let taken = (self.stops.as_ref()?)
                    .yields
                    .iter()
                    .find(|y| y.at.as_ref() == Some(&decision.id))?;
                PilotWhy::Yield {
                    until: taken.until.clone(),
                }
            }
            _ => return None,
        };
        let answer = match &why {
            PilotWhy::Declare { .. } => Answer::Pick {
                picks: vec![vec![]; pick_slots(decision)],
            },
            _ => offered_pass(decision)?,
        };
        Some((answer, Some(logged(observation, why))))
    }
    fn judge(&mut self, observation: &Observation, decision: &Decision<Viewer>) -> Option<Verdict> {
        verdict(
            self.stops.as_mut()?,
            &mut self.paused,
            observation,
            decision,
        )
    }
    /// Drops the yields whose condition ended in this view, so none
    /// revives at a later decision, and resumes paused ones whose
    /// targeting items left.
    pub fn expire(&mut self, view: &PermittedView) {
        if let Some(stops) = self.stops.as_mut() {
            expire(stops, &mut self.paused, view, &stack_items(view));
        }
    }
    /// Logs an accepted answer: one line per stack object, rule, step or
    /// declaration this turn, counted.
    pub fn record(&mut self, pass: PilotPass) {
        let same = |a: &PilotPass, b: &PilotPass| match (&a.why, &b.why) {
            (PilotWhy::Rule { key, .. }, PilotWhy::Rule { key: other, .. }) => key == other,
            (PilotWhy::Rule { .. }, _) | (_, PilotWhy::Rule { .. }) => false,
            (PilotWhy::Declare { attack, .. }, PilotWhy::Declare { attack: other, .. }) => {
                attack == other
            }
            (PilotWhy::Declare { .. }, _) | (_, PilotWhy::Declare { .. }) => false,
            _ => a.object == b.object && (a.object.is_some() || a.step == b.step),
        };
        self.passed.retain(|p| p.turn == pass.turn);
        let times = (self.passed.iter().position(|p| same(p, &pass)))
            .map_or(0, |at| self.passed.remove(at).times);
        if self.passed.len() == LOGGED {
            self.passed.remove(0);
        }
        self.passed.push(PilotPass {
            times: times + 1,
            ..pass
        });
    }
    /// What the seat's autopilot holds and decides at this observation;
    /// None while it holds no stops.
    pub fn status(&mut self, observation: Option<&Observation>) -> Option<PilotStatus> {
        let open = observation.and_then(|observation| {
            let decision =
                (observation.decision.as_ref()).filter(|d| d.player == observation.view.viewer)?;
            Some(PilotVerdict {
                token: decision.id.clone(),
                verdict: self.judge(observation, decision)?,
            })
        });
        let stops = self.stops.as_mut()?;
        let Some(observation) = observation else {
            return Some(PilotStatus {
                yields: stops.yields.clone(),
                stack: vec![],
                run: None,
                open: None,
                abilities: vec![],
                passed: self.passed.clone(),
            });
        };
        let view = &observation.view;
        let items = stack_items(view);
        expire(stops, &mut self.paused, view, &items);
        let run = items.last().and_then(|top| {
            let key = top.key.as_ref()?;
            let count = (items.iter().rev())
                .take_while(|i| i.controller == top.controller && i.key.as_ref() == Some(key))
                .count();
            (count >= 2).then_some(count as u32)
        });
        Some(PilotStatus {
            yields: stops.yields.clone(),
            stack: (items.into_iter())
                .map(|i| PilotStackEntry {
                    id: i.id,
                    key: i.key,
                })
                .collect(),
            run,
            open,
            abilities: abilities(observation),
            passed: (self.passed.iter())
                .filter(|p| p.turn == view.turn.number)
                .cloned()
                .collect(),
        })
    }
}

/// Passes kept in the log per turn.
const LOGGED: usize = 64;

fn pick_slots(decision: &Decision<Viewer>) -> usize {
    match &decision.shape {
        Shape::Pick { slots, .. } => slots.len(),
        _ => 0,
    }
}

/// A log line for an answer at this observation: the top stack object's id
/// and card as the seat sees them, else the step.
fn logged(observation: &Observation, why: PilotWhy) -> PilotPass {
    let view = &observation.view;
    let declare = matches!(why, PilotWhy::Declare { .. });
    let top = view.stack.last().filter(|_| !declare);
    PilotPass {
        turn: view.turn.number,
        step: view.turn.step,
        own: view.turn_owner == view.viewer,
        object: top.and_then(item_id),
        oracle: top.and_then(|e| {
            (e.triggered.as_ref().and_then(|t| t.oracle_id.clone()))
                .or_else(|| e.ability.as_ref().map(|a| a.oracle_id.clone()))
                .or_else(|| {
                    let spell = e.spell.as_ref()?;
                    let object = view.objects.iter().find(|o| o.handle == *spell)?;
                    Some(object.oracle_id.clone())
                })
        }),
        why,
        times: 0,
    }
}

/// The decision this payment needs next: once the mana the run produced
/// covers the cost at hand (the whole pool, for a planned source's own
/// cost or once the plan is done), finish and spend it, the run's mana
/// first; otherwise activate the next planned source with its chosen
/// option and output. A cast or activation ends once its entry is on the stack; any
/// payment ends once it has spent, or when the plan no longer matches.
fn pay(
    paying: &mut Paying,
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
    let (Reason::Mana { source } | Reason::SpendMana { source }) = &decision.reason else {
        return None;
    };
    let Shape::Pay { cost, pool, step } = &decision.shape else {
        return None;
    };
    if !paying.taps.is_empty() {
        let (None, PayStep::Produce { tapped, .. }) = (source, step) else {
            return None;
        };
        // Rebuilding the offer can drop reserved mana sources and renumber
        // candidates. Match the same objects and symbols in answer order.
        let object = |pick: &TapPick| match decision.candidates.get(pick.candidate as usize)? {
            Candidate::Object { object } => Some(object.clone()),
            _ => None,
        };
        if let Some(sent) = paying.sent_taps.take() {
            if !tapped.iter().map(object).eq(sent.into_iter().map(Some))
                || !tapped
                    .iter()
                    .map(|p| p.pay)
                    .eq(paying.taps.iter().map(|p| p.pay))
            {
                return None;
            }
        } else if *tapped != paying.taps {
            paying.sent_taps = Some(paying.taps.iter().map(object).collect::<Option<_>>()?);
            return Some(Answer::Pay {
                pay: PayAnswer::Tap {
                    picks: paying.taps.clone(),
                },
            });
        }
        paying.taps.clear();
    }
    // A mana ability's own cost (`source`) is paid the plain way; the
    // entry's cost spends the run's mana before what floated at its start.
    let covered = match source {
        None => pool.since(&paying.kept).spend(cost).is_some(),
        Some(_) => pool.spend(cost).is_some(),
    };
    let finish = PayAnswer::Finish {
        undo_on_failure: true,
    };
    let sources = match step {
        PayStep::Spend { forced } => {
            let spend = match (forced, source) {
                (Some(forced), _) => forced.clone(),
                (None, None) => pool.spend_keeping(cost, &paying.kept)?,
                // Match the planner: preserve eligible scoped mana for the outer purchase.
                (None, Some(_)) => mtg_contracts::mana_spend::spend(cost, &pool.unrestricted)
                    .map(|unrestricted| PayAnswer::Spend { unrestricted })
                    .or_else(|| pool.spend(cost))?,
            };
            paying.spent = source.is_none();
            // A source's own cost may take floating mana: what is left of
            // it is all the run still keeps.
            let (unrestricted, restricted) = match &spend {
                PayAnswer::Spend { unrestricted } => (unrestricted.clone(), vec![]),
                PayAnswer::SpendRestricted {
                    unrestricted,
                    restricted,
                } => (unrestricted.clone(), restricted.clone()),
                _ => Default::default(),
            };
            let spent = ManaPool {
                unrestricted,
                restricted,
            };
            paying.kept = paying.kept.since(&spent);
            return Some(Answer::Pay { pay: spend });
        }
        PayStep::Produce { .. } if covered => return Some(Answer::Pay { pay: finish }),
        PayStep::Produce { sources, .. } => sources,
    };
    let Some((next, expected)) = paying.plan.pop_front() else {
        return pool.spend(cost).map(|_| Answer::Pay { pay: finish });
    };
    let now = shown(decision, &next)?;
    if expected.is_some_and(|expected| expected != now) {
        return None;
    }
    let offered = sources.iter().find(|offer| {
        matches!(decision.candidates.get(offer.candidate as usize),
            Some(Candidate::Action { action: Action::ActivateMana { object } }) if *object == next.source)
    })?;
    Some(Answer::Pay {
        pay: PayAnswer::Activate {
            source: offered.candidate,
            option: Some(next.option),
            output: next.output,
        },
    })
}

/// The seat's activations for a payment it asked the host to run: the
/// client's own plan, else core's advice. None when neither applies.
pub fn plan(
    catalog: &mtg_contracts::Catalog,
    observation: &Observation,
    client: Option<(Vec<PlannedMana>, Vec<TapPick>)>,
) -> Option<Paying> {
    if let Some((plan, taps)) = client {
        let decision = observation.decision.as_ref()?;
        let open = matches!(decision.reason, Reason::Mana { source: None })
            && matches!(
                decision.shape,
                Shape::Pay {
                    step: PayStep::Produce { .. },
                    ..
                }
            );
        let stack = observation.view.stack.last()?.handle.clone()?;
        return open.then(|| Paying::new(stack, plan, taps, observation));
    }
    let (stack, plan, taps) = match payment_advice(catalog, observation)? {
        PaymentAdvice::Answer { stack, .. } => (stack, vec![], vec![]),
        PaymentAdvice::Plan {
            stack,
            activations,
            taps,
        } => (
            stack,
            activations
                .into_iter()
                .map(|step| PlannedMana {
                    source: step.source,
                    option: step.option,
                    output: step.output,
                })
                .collect(),
            taps,
        ),
    };
    Some(Paying::new(stack, plan, taps, observation))
}

/// Mana the seat would lose as this step ends, as the view states it: the
/// host passes priority over it only when asked. The one pool notion.
fn floating(observation: &Observation) -> bool {
    let view = &observation.view;
    view.players
        .iter()
        .find(|player| player.player == view.viewer)
        .is_some_and(|player| !player.emptying_mana.is_empty())
}

/// The pass of a one-choice priority pick.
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

/// The verdict on the seat's priority or combat declaration, with yields
/// expired first. Priority, in order: Full control; a step without priority
/// stops; the safety valve (another player's top object targets the seat or
/// its objects, unless a matching rule has Stop if targeted off: it pauses
/// every yield but one chosen at this decision); an unpaused yield; on a stack, a
/// matching rule, then the stack rule; on an empty stack, the step and
/// its condition. Idle skips ordinary stack and step stops, the attacked
/// stop after blocks included.
fn verdict(
    stops: &mut PassStops,
    paused: &mut Paused,
    observation: &Observation,
    decision: &Decision<Viewer>,
) -> Option<Verdict> {
    let view = &observation.view;
    let items = stack_items(view);
    expire(stops, paused, view, &items);
    match decision.reason {
        Reason::Priority => {
            offered_pass(decision)?;
            Some(match priority(stops, paused, view, &items, decision) {
                Ok(why) => Verdict::Pass {
                    why,
                    floating: floating(observation),
                },
                Err(why) => Verdict::Stop { why },
            })
        }
        Reason::Attackers | Reason::Blockers => Some(Verdict::Pass {
            why: PilotWhy::Declare {
                why: declare(stops, decision)?,
                attack: matches!(decision.reason, Reason::Attackers),
            },
            floating: false,
        }),
        _ => None,
    }
}

fn expire(stops: &mut PassStops, paused: &mut Paused, view: &PermittedView, items: &[Item]) {
    let rules = &stops.rules;
    (stops.yields).retain(|y| yield_holds(&y.until, view, items, rules));
    if !(paused.by.iter()).any(|by| items.iter().any(|i| i.id == *by)) {
        *paused = Paused::default();
    }
    (paused.yields).retain(|y| stops.yields.contains(y));
}

fn priority(
    stops: &PassStops,
    paused: &mut Paused,
    view: &PermittedView,
    items: &[Item],
    decision: &Decision<Viewer>,
) -> Result<PilotWhy, StopWhy> {
    if stops.full {
        return Err(StopWhy::Full);
    }
    let step = view.turn.step;
    if matches!(step, TurnStep::Untap | TurnStep::Cleanup) {
        return Err(StopWhy::Always);
    }
    let stop_or_idle = |why| {
        if stops.idle && only_pass_offered(decision, view, &stops.mutes) {
            Ok(PilotWhy::Idle)
        } else {
            Err(why)
        }
    };
    if let (Some(top), Some(item)) = (view.stack.last(), items.last()) {
        let rule = matching_rule(item, view.viewer, &stops.rules).cloned();
        let (player, objects) = targets(top, view);
        if top.controller != view.viewer
            && (player || !objects.is_empty())
            && rule.as_ref().is_none_or(|r| r.stop_if_targeted)
        {
            let pause: Vec<_> = (stops.yields.iter())
                .filter(|y| y.at.as_ref() != Some(&decision.id) && !paused.yields.contains(y))
                .cloned()
                .collect();
            paused.yields.extend(pause);
            if !paused.yields.is_empty() && !paused.by.contains(&item.id) {
                paused.by.push(item.id.clone());
            }
            return Err(StopWhy::Valve {
                paused: paused.yields.iter().map(|y| y.until.clone()).collect(),
                player,
                objects,
            });
        }
        if let Some(y) = unpaused(stops, paused) {
            return Ok(PilotWhy::Yield {
                until: y.until.clone(),
            });
        }
        if let Some(PassRule { key, whose, .. }) = rule {
            return Ok(PilotWhy::Rule { key, whose });
        }
        if stops.stack == StackRule::Always || top.controller != view.viewer {
            return stop_or_idle(StopWhy::Stack);
        }
        return Ok(PilotWhy::Own);
    }
    if let Some(y) = unpaused(stops, paused) {
        return Ok(PilotWhy::Yield {
            until: y.until.clone(),
        });
    }
    let own = view.turn_owner == view.viewer;
    if !(if own { &stops.own } else { &stops.others }).contains(&step) {
        return Ok(PilotWhy::Step);
    }
    let attacks = !view.combat.is_empty();
    let block_on = matches!(
        step,
        TurnStep::DeclareBlockers | TurnStep::FirstStrikeDamage | TurnStep::CombatDamage
    );
    let when_attacked = !own && block_on && stops.attacked;
    let met = if own {
        !block_on || attacks
    } else if when_attacked {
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
    if !met {
        return Ok(PilotWhy::Condition);
    }
    stop_or_idle(StopWhy::Stop)
}

fn unpaused<'a>(stops: &'a PassStops, paused: &Paused) -> Option<&'a PassYield> {
    (stops.yields.iter()).find(|y| !paused.yields.contains(y))
}

/// Only passing, mana abilities, casts and activations marked short by
/// core (`ManaHint::ShortCasts`, read as sent), or activations of abilities
/// the seat muted are offered.
fn only_pass_offered(
    decision: &Decision<Viewer>,
    view: &PermittedView,
    mutes: &[AbilityKey],
) -> bool {
    let short = match &decision.mana_hint {
        Some(ManaHint::ShortCasts { candidates }) => candidates.as_slice(),
        _ => &[],
    };
    decision.candidates.iter().enumerate().all(|(i, c)| {
        short.contains(&(i as u32))
            || matches!(
                c,
                Candidate::ManaAbility { .. }
                    | Candidate::Action {
                        action: Action::Pass | Action::ActivateMana { .. }
                    }
            )
            || candidate_key(c, view).is_some_and(|key| mutes.contains(&key))
    })
}

/// The seat's open priority decision's keyable activations, by candidate.
fn abilities(observation: &Observation) -> Vec<PilotAbility> {
    let view = &observation.view;
    let Some(decision) = (observation.decision.as_ref())
        .filter(|d| d.player == view.viewer && matches!(d.reason, Reason::Priority))
    else {
        return vec![];
    };
    (decision.candidates.iter().enumerate())
        .filter_map(|(i, c)| {
            Some(PilotAbility {
                candidate: i as u32,
                key: candidate_key(c, view)?,
            })
        })
        .collect()
}

/// An activation's ability key, read from the seat's view: a copy keys as
/// the card it copies (CR 707.2); none when the card, grantor or installer
/// has no card id shown (a token, a hidden object).
fn candidate_key(candidate: &Candidate<Viewer>, view: &PermittedView) -> Option<AbilityKey> {
    let Candidate::Action {
        action: Action::ActivateAbility { object, ability },
    } = candidate
    else {
        return None;
    };
    let find = |handle: &ObjectHandle| view.objects.iter().find(|o| o.handle == *handle);
    let card = |handle: &ObjectHandle| {
        find(handle).map(|o| (o.copied_oracle_id.clone()).unwrap_or_else(|| o.oracle_id.clone()))
    };
    let key = match ability {
        ActivatedAbilityIdentity::Printed { index } => AbilityKey::Printed {
            oracle: card(object)?,
            index: *index,
        },
        ActivatedAbilityIdentity::Gained { index } => {
            let gained = find(object)?.gained_abilities.get(*index as usize)?;
            AbilityKey::Printed {
                oracle: gained.oracle_id.clone(),
                index: gained.index,
            }
        }
        ActivatedAbilityIdentity::Granted {
            grant:
                GrantedAbilityId::Static {
                    grantor,
                    static_ability,
                    change,
                },
        } => AbilityKey::Granted {
            oracle: card(grantor)?,
            static_ability: *static_ability,
            change: *change,
        },
        ActivatedAbilityIdentity::Granted {
            grant:
                GrantedAbilityId::Effect {
                    effect,
                    step,
                    change,
                },
        } => AbilityKey::Effect {
            oracle: view.effects.iter().find_map(|e| match e {
                VisibleEffect::Continuous { handle, origin, .. } if handle == effect => {
                    Some(origin.oracle_id.clone())
                }
                _ => None,
            })?,
            step: *step,
            change: *change,
        },
    };
    let (AbilityKey::Printed { oracle, .. }
    | AbilityKey::Granted { oracle, .. }
    | AbilityKey::Effect { oracle, .. }) = &key;
    (!oracle.is_empty()).then_some(key)
}

/// CR 601.2b: outside Full control, announce the one cost outcome core
/// leaves payable; it pays no life and the next decision offers Back.
fn announce(stops: &PassStops, decision: &Decision<Viewer>) -> Option<Answer> {
    let Some(ManaHint::CostOutcomes { only: Some(i), .. }) = &decision.mana_hint else {
        return None;
    };
    (!stops.full && matches!(decision.reason, Reason::ManaCostChoices)).then(|| Answer::Pick {
        picks: vec![vec![*i]],
    })
}

/// An empty attack or block declaration, only where declaring none is
/// legal (core's feasibility check: requirements, CR 508.1d): nothing can be
/// declared; or, for attackers outside Full control, a turn-long yield or no
/// combat stop kept on the seat's turn. Blocks are never skipped while a
/// creature could block.
fn declare(stops: &PassStops, decision: &Decision<Viewer>) -> Option<DeclareWhy> {
    let Shape::Pick { slots, rules } = &decision.shape else {
        return None;
    };
    let mut picks = vec![vec![]; slots.len()];
    if slots.iter().any(|slot| slot.min > 0)
        || !mtg_core::pick_feasible(slots, rules, &mut picks, slots.len())
    {
        return None;
    }
    if slots.iter().all(|slot| slot.allowed.is_empty()) {
        return Some(DeclareWhy::None);
    }
    if !matches!(decision.reason, Reason::Attackers) || stops.full {
        return None;
    }
    let turn_long = (stops.yields.iter())
        .any(|y| matches!(y.until, YieldUntil::Turn { .. } | YieldUntil::Next { .. }));
    if turn_long {
        return Some(DeclareWhy::Yield);
    }
    (!stops.own.iter().any(|step| COMBAT.contains(step))).then_some(DeclareWhy::Stops)
}

/// A stack entry as the stops see it: its id (the entry's handle, else its
/// spell's), controller and trigger key.
struct Item {
    id: Option<String>,
    controller: PlayerId,
    key: Option<TriggerKey>,
}
fn item_id(entry: &VisibleStackEntry) -> Option<String> {
    (entry.handle.as_ref().map(|h| h.0.clone()))
        .or_else(|| entry.spell.as_ref().map(|h| h.0.clone()))
}
fn stack_items(view: &PermittedView) -> Vec<Item> {
    view.stack
        .iter()
        .map(|e| Item {
            id: item_id(e),
            controller: e.controller,
            key: trigger_key(e, view),
        })
        .collect()
}
/// An entry's trigger key: a granted trigger's grantor or installer keys it
/// only while that object is visible.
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
        // trigger on it: no pass key.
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
/// What of the seat's an entry targets (CR 115; untargeted harm never
/// counts): the seat itself, and its objects by handle, each target
/// resolved to its current object's controller or a stack object's
/// controller (one that has left no longer counts).
fn targets(entry: &VisibleStackEntry, view: &PermittedView) -> (bool, Vec<String>) {
    let viewer = view.viewer;
    let controls = |handle: &str| {
        view.objects
            .iter()
            .find(|o| o.handle.0 == handle)
            .map(|o| o.controller)
            .or_else(|| {
                (view.stack.iter())
                    .find(|e| item_id(e).as_deref() == Some(handle))
                    .map(|e| e.controller)
            })
            == Some(viewer)
    };
    let mut player = entry.player_targets.contains(&viewer);
    let mut objects: Vec<String> = vec![];
    let mut object = |handle: &str| {
        if controls(handle) && !objects.iter().any(|o| o == handle) {
            objects.push(handle.into());
        }
    };
    for h in entry.targets.iter().filter_map(|t| t.current.as_ref()) {
        object(&h.0);
    }
    for h in entry
        .stack_targets
        .iter()
        .filter_map(|t| t.current.as_ref())
    {
        object(&h.0);
    }
    for t in &entry.entity_targets {
        match t {
            VisibleEntityTarget::Player { player: p } => player |= *p == viewer,
            VisibleEntityTarget::Object { object: o } => {
                if let Some(h) = o.current.as_ref() {
                    object(&h.0);
                }
            }
        }
    }
    (player, objects)
}
/// Where the items put on the stack since `covers` was taken begin: the
/// stack still holding, in order, items from `covers` (some may have left),
/// then new ones above them.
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
/// Whether a yield still holds: this turn; until the seat's next turn; a
/// non-empty stack; its object on the stack; or a run of its key on top.
/// Another player's object put on the stack since, which no rule passes,
/// ends a stack, object or run yield.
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

    /// The host's verdicts on the moments in tests/pass-moments.json: rules,
    /// the safety valve and a trigger-run yield; with mana in the pool it
    /// holds a pass back until the seat asks, and logs what it answered.
    #[test]
    fn host_verdicts_on_the_pass_moments() {
        let opening: Value = serde_json::from_str(include_str!(
            "../../game/fixtures/foundations-opening/opening-seat0.json"
        ))
        .unwrap();
        let moments: Value =
            serde_json::from_str(include_str!("../tests/pass-moments.json")).unwrap();
        let mut observation: Observation =
            serde_json::from_value(opening["resume"]["state"]["observation"].clone()).unwrap();
        observation.view.turn_owner = PlayerId(1);
        let opened = observation.decision.as_mut().unwrap();
        opened.reason = Reason::Priority;
        opened.candidates[0] = Candidate::Action {
            action: Action::ActivateMana {
                object: ObjectHandle("land".into()),
            },
        };
        opened.candidates[1] = Candidate::Action {
            action: Action::Pass,
        };
        let token = opened.id.clone();
        for case in moments["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            observation.view.turn.step =
                serde_json::from_value(case["step"].clone()).unwrap_or(TurnStep::End);
            observation.view.combat =
                serde_json::from_value(case["combat"].clone()).unwrap_or_default();
            observation.view.stack = serde_json::from_value(case["stack"].clone()).unwrap();
            let mut stops: PassStops = serde_json::from_value(moments["stops"].clone()).unwrap();
            stops.idle = case["idle"] == true;
            stops.yields = serde_json::from_value(case["yields"].clone()).unwrap_or_default();
            stops.rules = serde_json::from_value(case["rules"].clone()).unwrap_or_default();
            stops.mutes = serde_json::from_value(case["mutes"].clone()).unwrap_or_default();
            let pass = case["pass"].as_bool().unwrap();
            // A cast in hand core marks short (CR 601.2g-h) is nothing to play.
            let opened = observation.decision.as_mut().unwrap();
            opened.mana_hint = (case["short_cast"] == true).then(|| ManaHint::ShortCasts {
                candidates: vec![2],
            });
            opened.candidates.truncate(2);
            if opened.mana_hint.is_some() {
                opened.candidates.push(Candidate::Action {
                    action: Action::Cast {
                        card: ObjectHandle("bolt".into()),
                    },
                });
            }
            if case["activation"] == true {
                opened.candidates.push(Candidate::Action {
                    action: Action::ActivateAbility {
                        object: ObjectHandle("v0-o1".into()),
                        ability: ActivatedAbilityIdentity::Printed { index: 0 },
                    },
                });
            }
            let mut pilot = Autopilot {
                stops: Some(stops),
                ..Autopilot::default()
            };
            let status = pilot.status(Some(&observation)).unwrap();
            // The host offers the key it matches mutes against.
            let mutes = &pilot.stops.as_ref().unwrap().mutes;
            let offered: Vec<_> = status.abilities.iter().map(|a| a.key.clone()).collect();
            assert_eq!(&offered, mutes, "{name}");
            let verdict = status.open.unwrap();
            assert_eq!(verdict.token, token, "{name}");
            let passes = matches!(
                verdict.verdict,
                Verdict::Pass {
                    floating: false,
                    ..
                }
            );
            assert_eq!(passes, pass, "{name}");
            if name.starts_with("Pass all") {
                assert_eq!(status.run, Some(2), "{name}");
            }
            // With mana in the seat's pool the pass waits for the seat.
            let mut floating = observation.clone();
            let seat = floating.view.viewer;
            let player = floating.view.players.iter_mut().find(|p| p.player == seat);
            let mana = &mut player.unwrap().emptying_mana;
            mana.insert(Color::G, mtg_contracts::Quantity::from_u64(1));
            let held = pilot.status(Some(&floating)).unwrap().open.unwrap().verdict;
            assert_eq!(
                matches!(held, Verdict::Pass { floating: true, .. }),
                pass,
                "{name}"
            );
            assert_eq!(pilot.answer(&floating), None, "{name}");
            pilot.asked = Some(token.clone());
            let answered = pilot.answer(&floating);
            assert_eq!(answered.is_some(), pass, "{name}");
            if let Some((_, Some(logged))) = answered {
                pilot.record(logged);
                let passed = pilot.status(Some(&observation)).unwrap().passed;
                assert_eq!(passed.len(), 1, "{name}");
                assert_eq!(passed[0].times, 1, "{name}");
            }
            // The same pilot at a later view of the turn.
            if let Some(then) = case.get("then") {
                observation.view.stack = serde_json::from_value(then["stack"].clone()).unwrap();
                let open = pilot.status(Some(&observation)).unwrap().open.unwrap();
                let passes = matches!(open.verdict, Verdict::Pass { .. });
                assert_eq!(passes, then["pass"] == true, "{name}, then");
            }
        }
    }

    /// The host announces the one payable cost outcome outside Full control.
    #[test]
    fn host_announces_the_only_cost_outcome() {
        let opening: Value = serde_json::from_str(include_str!(
            "../../game/fixtures/foundations-opening/opening-seat0.json"
        ))
        .unwrap();
        let moments: Value =
            serde_json::from_str(include_str!("../tests/pass-moments.json")).unwrap();
        let mut observation: Observation =
            serde_json::from_value(opening["resume"]["state"]["observation"].clone()).unwrap();
        let decision = observation.decision.as_mut().unwrap();
        decision.reason = Reason::ManaCostChoices;
        decision.mana_hint = Some(ManaHint::CostOutcomes {
            short: vec![0],
            only: Some(1),
        });
        let stops: PassStops = serde_json::from_value(moments["stops"].clone()).unwrap();
        let mut pilot = Autopilot {
            stops: Some(stops),
            ..Autopilot::default()
        };
        let (answer, logged) = pilot.answer(&observation).unwrap();
        assert_eq!(
            answer,
            Answer::Pick {
                picks: vec![vec![1]]
            }
        );
        assert_eq!(logged.unwrap().why, PilotWhy::Announce);
        // After the seat's Back, the seat announces again itself.
        pilot.backed = true;
        assert_eq!(pilot.answer(&observation), None);
        assert_eq!(pilot.answer(&observation), None);
        pilot.skip = None;
        pilot.stops.as_mut().unwrap().full = true;
        assert_eq!(pilot.answer(&observation), None);
    }
}
