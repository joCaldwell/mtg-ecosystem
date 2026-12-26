//! Answers a human seat asked the host to give for it, so a routine run of
//! decisions costs the client no round trip: running a spell's payment from
//! the client's plan or core's payment advice (auto-pay), and the passes and
//! empty combat declarations its priority stops, yields and Always pass
//! rules make, and the yes or no it always gives a trigger's question. This is the only place that decides them; the client sends
//! the settings and draws `PilotStatus`. Never a pass that loses mana the
//! seat could still use unless the seat asks (`answer`). Among people no pass
//! depends on what a hand holds, since how fast it comes would tell (`install`).
//! Volatile host memory: a
//! restarted worker forgets it and reports no status until the client sends
//! the stops again. Every answer goes through the seat's own validated
//! command path.
use crate::protocol::{
    AbilityKey, DeclareWhy, PassRule, PassStops, PassYield, PilotAbility, PilotNamed, PilotPass,
    PilotQuestion, PilotStackEntry, PilotStatus, PilotVerdict, PilotWhy, PlannedMana, ReservePick,
    RuleWhose, StackRule, StopWhy, TriggerKey, TriggerQuestion, Verdict, YieldUntil,
};
use mtg_contracts::{ClauseAt, Color, HybridOutcome, HybridPayment};
use mtg_core::mana_advice::{PaymentAdvice, payment_advice, surely_made};
use mtg_core::{
    Action, ActivatedAbilityIdentity, Answer, BorrowedPosition, Candidate, Decision,
    DecisionSourceKind, DecisionToken, Flag, GrantedAbilityId, ManaHint, ManaRun, ObjectHandle,
    Observation, PayAnswer, PayStep, PaymentAnchor, PermittedView, PlayerId, Reason, Shape,
    Staging, TapPick, TurnStep, Viewer, VisibleEffectKind, VisibleStackEntry, VisibleStackTarget,
    VisibleTriggerAbility,
};
use std::collections::VecDeque;

#[derive(Default)]
pub struct Autopilot {
    pub stops: Option<PassStops>,
    /// Somebody else at the table is a person too, who can see how fast this
    /// seat passes. Set by the host with the stops, never by the client.
    pub company: bool,
    /// The decision open when the stops arrived: the player may be
    /// answering it, so only `asked` answers it.
    pub skip: Option<DecisionToken>,
    /// The branched practice match's initial decision: never auto-passed by
    /// stops, rules or yields unless the player explicitly asks to answer it.
    pub hold_initial: Option<DecisionToken>,
    /// The decision the seat asked the host to answer now.
    pub asked: Option<DecisionToken>,
    pub pay: Option<Paying>,
    pub paused: Paused,
    /// This turn's answers, oldest first.
    pub passed: Vec<PilotPass>,
    /// The seat took a cost announcement back: it makes the next one.
    pub backed: bool,
    /// The questions triggers asked the seat this game.
    pub asks: Vec<PilotQuestion>,
}
/// The yields the safety valve paused and the stack items that targeted
/// the seat there: a paused yield passes nothing until none of those items
/// is on the stack, however it left (resolved, countered, fizzled, exiled).
#[derive(Default)]
pub struct Paused {
    by: Vec<Option<String>>,
    yields: Vec<PassYield>,
}

/// An auto-pay in progress: the payment it pays for and the activations
/// still to run, in order.
pub struct Paying {
    pub anchor: PaymentAnchor,
    /// Reserve before activating, then verify the next offer reflects those picks.
    pub taps: Vec<TapPick>,
    sent_taps: Option<Vec<ObjectHandle>>,
    /// Whether a stack anchor's entry was still being put on the stack when
    /// the run began.
    casting: Option<bool>,
    /// Set once the run spends: the payment is then done.
    spent: bool,
    /// Each step with the mana and reversibility its option showed when
    /// the run began, if offered then: a changed option hands back.
    plan: VecDeque<(PlannedMana, Option<Shown>)>,
    /// What the mana may pay: the seat's picks, then the mana the run made,
    /// then what floated when it began.
    mana: ManaRun,
    /// The hybrid announcement of the step just activated: the next
    /// decision may only be that activation's hybrid pick (CR 107.4e).
    announcing: Option<Vec<HybridPayment>>,
}
impl Paying {
    fn new(
        anchor: PaymentAnchor,
        plan: Vec<PlannedMana>,
        taps: Vec<TapPick>,
        mana: ManaRun,
        observation: &Observation,
    ) -> Self {
        let decision = observation.decision.as_ref();
        let plan = (plan.into_iter())
            .map(|step| {
                let shown = decision.and_then(|decision| shown(decision, &step));
                (step, shown)
            })
            .collect();
        Self {
            anchor,
            taps,
            sent_taps: None,
            casting: None,
            spent: false,
            plan,
            mana,
            announcing: None,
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
    /// Takes the seat's stops. Among people (`company`) an idle skip would tell
    /// them that the seat holds nothing to play, so it is off whatever was sent.
    pub fn install(&mut self, stops: PassStops, company: bool) {
        let idle = stops.idle && !company;
        self.stops = Some(PassStops { idle, ..stops });
        self.company = company;
    }
    /// The answer the seat asked for at this observation, if any, and the
    /// pass to log once it is accepted. A payment it cannot continue ends
    /// the auto-pay and leaves the decision to the seat.
    pub fn answer(&mut self, observation: &Observation) -> Option<(Answer, Option<PilotPass>)> {
        let decision = observation.decision.as_ref()?;
        let asked = self.asked.as_ref() == Some(&decision.id);
        if decision.player != observation.view.viewer
            || (!asked
                && (self.skip.as_ref() == Some(&decision.id)
                    || self.hold_initial.as_ref() == Some(&decision.id)))
        {
            return None;
        }
        let question = self.note(observation);
        if let Some(paying) = &mut self.pay {
            // CR 605.4a: a tap may ask for a color. The seat picks one that
            // can matter to it, then the run goes on.
            if let Reason::ManaColor { source, .. } = &decision.reason {
                let answer = paying.mana.name(source.as_ref(), decision)?;
                return Some((answer, None));
            }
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
            let Some(ManaHint::CostOutcomes { short, .. }) = &decision.mana_hint else {
                return None;
            };
            let only = short.len() + 1 == decision.candidates.len();
            let why = PilotWhy::Announce { only };
            return Some((answer, Some(logged(observation, why))));
        }
        if let Some(answer) = decline(self.stops.as_ref()?, decision) {
            return Some((answer, Some(logged(observation, PilotWhy::Unpaid))));
        }
        if let Some(question) = question {
            let stops = self.stops.as_ref()?;
            let rule = (stops.answers.iter()).find(|rule| rule.question == question)?;
            let answer = flag_answer(decision, rule.accept).filter(|_| !stops.full)?;
            let accept = rule.accept;
            let why = PilotWhy::Answer { question, accept };
            return Some((answer, Some(logged(observation, why))));
        }
        let why = match self.judge(observation, decision)? {
            Verdict::Pass { why } if asked || !self.floating(observation, decision) => why,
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
            PilotWhy::Declare { .. } => match &decision.shape {
                Shape::Declare(problem) => problem.default_answer(),
                _ => return None,
            },
            _ => offered_pass(decision)?,
        };
        Some((answer, Some(logged(observation, why))))
    }
    /// The question a trigger asks the seat now, noted as asked. One trigger
    /// asking anew, after a step back, is no second time.
    fn note(&mut self, observation: &Observation) -> Option<TriggerQuestion> {
        let (question, id) = question(observation)?;
        match self.asks.iter_mut().find(|ask| ask.question == question) {
            Some(ask) => ask.again |= ask.by != id,
            None => {
                if self.asks.len() == LOGGED {
                    self.asks.remove(0);
                }
                self.asks.push(PilotQuestion {
                    question: question.clone(),
                    by: id,
                    again: false,
                });
            }
        }
        Some(question)
    }
    fn judge(&mut self, observation: &Observation, decision: &Decision<Viewer>) -> Option<Verdict> {
        verdict(
            self.stops.as_mut()?,
            &mut self.paused,
            observation,
            decision,
        )
    }
    /// Whether passing loses mana the seat could still use: the step ends with
    /// it, and something offered is more than `only_pass_offered`. Among people
    /// what is offered would tell, so any mana a pass can lose counts. The one rule.
    fn floating(&self, observation: &Observation, decision: &Decision<Viewer>) -> bool {
        let view = &observation.view;
        let mutes = self.stops.as_ref().map_or(&[][..], |stops| &stops.mutes);
        let mut players = view.players.iter();
        matches!(decision.reason, Reason::Priority)
            && (players.find(|player| player.player == view.viewer))
                .is_some_and(|player| player.mana.iter().any(|mana| mana.emptying))
            && if self.company {
                view.stack.is_empty()
            } else {
                !only_pass_offered(decision, view, mutes)
            }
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
            (
                PilotWhy::Answer { question, accept },
                PilotWhy::Answer {
                    question: other,
                    accept: said,
                },
            ) => question == other && accept == said,
            (PilotWhy::Answer { .. }, _) | (_, PilotWhy::Answer { .. }) => false,
            // A trigger passed, then not paid for, is no second refusal.
            (PilotWhy::Unpaid, why) | (why, PilotWhy::Unpaid) if *why != PilotWhy::Unpaid => false,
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
            if self.hold_initial.as_ref() == Some(&decision.id) {
                return None;
            }
            Some(PilotVerdict {
                token: decision.id.clone(),
                verdict: self.judge(observation, decision)?,
                floating: self.floating(observation, decision),
            })
        });
        self.stops.as_ref()?;
        if let Some(observation) = observation {
            self.note(observation);
        }
        let questions = self.asks.clone();
        let stops = self.stops.as_mut()?;
        let Some(observation) = observation else {
            return Some(PilotStatus {
                yields: stops.yields.clone(),
                stack: vec![],
                run: None,
                open: None,
                abilities: vec![],
                questions,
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
            questions,
            passed: (self.passed.iter())
                .filter(|p| p.turn == view.turn.number)
                .cloned()
                .collect(),
        })
    }
}

/// Passes kept in the log per turn.
const LOGGED: usize = 64;

/// A log line for an answer at this observation: the top stack object, or
/// the step with none.
fn logged(observation: &Observation, why: PilotWhy) -> PilotPass {
    let view = &observation.view;
    let declare = matches!(why, PilotWhy::Declare { .. });
    let top = view.stack.last().filter(|_| !declare);
    let until = match &why {
        PilotWhy::Yield {
            until: YieldUntil::Object { id, .. },
        } => (view.stack.iter()).find(|e| item_id(e).as_ref() == Some(id)),
        _ => None,
    };
    PilotPass {
        turn: view.turn.number,
        step: view.turn.step,
        own: view.turn_owner == view.viewer,
        object: top.and_then(item_id),
        named: top.map(|e| named(e, view)),
        until: until.map(|e| named(e, view)),
        why,
        times: 0,
    }
}
/// What names this entry, only as the seat's own view shows it.
pub(crate) fn named(entry: &VisibleStackEntry, view: &PermittedView) -> PilotNamed {
    let row = |handle: &ObjectHandle| view.objects.iter().find(|o| o.handle == *handle);
    let mut named = PilotNamed::default();
    let object = if let Some(spell) = &entry.spell {
        let object = row(spell);
        named.oracle_id = object.filter(|o| !o.face_down).map(|o| o.oracle_id.clone());
        object
    } else if let Some(a) = &entry.ability {
        named.oracle_id = Some(a.oracle_id.clone());
        named.source_oracle_id = a.source_oracle_id.clone();
        named.source_name = a.source_name.clone();
        named.creator_oracle_id = a.creator_oracle_id.clone();
        a.source.current.as_ref().and_then(row)
    } else if let Some(t) = &entry.triggered {
        named.oracle_id = t.oracle_id.clone();
        named.source_name = t.source_name.clone();
        named.creator_oracle_id = t.creator_oracle_id.clone();
        match &t.ability {
            VisibleTriggerAbility::Rule { .. } | VisibleTriggerAbility::Room { .. } => {
                named.label = t.ability.trigger_name();
            }
            VisibleTriggerAbility::Emblem { label } => named.emblem = Some(label.clone()),
            VisibleTriggerAbility::Intrinsic { .. } if t.oracle_id.is_none() => {
                named.label = t.text.clone();
            }
            _ => {}
        }
        if named.label.is_some() || named.emblem.is_some() {
            return named;
        }
        (t.source.as_ref())
            .and_then(|s| s.current.as_ref())
            .and_then(row)
    } else {
        None
    };
    // The client's `namedApart`: a source that has turned face down or become
    // a copy of another card since no longer shows what the entry names.
    let lent = (named.oracle_id.as_deref()).filter(|_| named.source_name.is_none());
    let card = (named.source_oracle_id.as_deref())
        .or(lent)
        .filter(|card| !card.is_empty());
    let shown =
        object.filter(|o| card.is_none_or(|card| !o.face_down && o.values_oracle_id() == card));
    let Some(object) = shown else { return named };
    match &object.token {
        _ if object.face_down => named.face_down = true,
        Some(token) if object.copied_oracle_id.is_none() => {
            named.oracle_id = None;
            named.source_name = Some(token.name.clone());
            named.creator_oracle_id = token.creator_oracle_id.clone();
        }
        // The card shown, when it is not the entry's: a copy's.
        _ => {
            if card != Some(object.values_oracle_id()) {
                named = PilotNamed {
                    oracle_id: Some(object.values_oracle_id().into()),
                    ..PilotNamed::default()
                };
            }
            named.names = object.names.clone();
        }
    }
    named
}

/// The decision this payment needs next: once the mana covers the cost at
/// hand ([`ManaRun`]), finish and spend it; otherwise activate the next
/// planned source with its chosen option and output. A cast or activation
/// ends once its entry is on the stack; any payment ends once it has spent,
/// when its anchor's payment is no longer the one asked, or when the plan no
/// longer matches.
fn pay(
    paying: &mut Paying,
    observation: &Observation,
    decision: &Decision<Viewer>,
) -> Option<Answer> {
    if let PaymentAnchor::Stack { stack } = &paying.anchor {
        let entry =
            (observation.view.stack.iter()).find(|row| row.handle.as_ref() == Some(stack))?;
        let casting = *paying.casting.get_or_insert(!entry.cast_complete);
        if casting && entry.cast_complete {
            return None;
        }
    }
    if paying.spent {
        return None;
    }
    // CR 107.4e, 602.2b: the planned activation announces its hybrid
    // symbols as planned; core still checks the pick. Any other pick, or a
    // planned announcement it does not offer, is the seat's.
    let announcing = paying.announcing.take();
    if let Reason::ManaCostChoices = decision.reason {
        return hybrid_pick(decision, &HybridOutcome::of(announcing?));
    }
    let (Reason::Mana { source } | Reason::SpendMana { source }) = &decision.reason else {
        return None;
    };
    let Shape::Pay {
        anchor,
        cost,
        pool,
        step,
        ..
    } = &decision.shape
    else {
        return None;
    };
    // The run's own payment, or a mana ability's cost met on the way.
    if source.is_none() && anchor.as_ref() != Some(&paying.anchor) {
        return None;
    }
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
    paying.mana.reached(source.as_ref());
    let finish = PayAnswer::Finish {
        undo_on_failure: true,
    };
    let sources = match step {
        // The pool may have but one way to pay that takes mana the seat keeps.
        PayStep::Spend { forced: _ } => {
            let pay = paying.mana.spend(source.as_ref(), cost, pool)?;
            paying.spent = source.is_none();
            return Some(Answer::Pay { pay });
        }
        PayStep::Produce { .. } if paying.mana.covers(source.as_ref(), cost, pool, false) => {
            return Some(Answer::Pay { pay: finish });
        }
        PayStep::Produce { sources, .. } => sources,
    };
    let Some((next, expected)) = paying.plan.pop_front() else {
        let covered = paying.mana.covers(source.as_ref(), cost, pool, true);
        return covered.then_some(Answer::Pay { pay: finish });
    };
    let now = shown(decision, &next)?;
    if expected.is_some_and(|expected| expected != now) {
        return None;
    }
    let offered = sources.iter().find(|offer| {
        matches!(decision.candidates.get(offer.candidate as usize),
            Some(Candidate::Action { action: Action::ActivateMana { object } }) if *object == next.source)
    })?;
    // What the seat picked for the source's cost must still be offered.
    let takes = (next.takes.iter())
        .map(|object| {
            let object = object.clone();
            decision.index(&Candidate::Object { object })
        })
        .collect::<Option<Vec<_>>>()?;
    if !takes.is_empty() {
        let option = offered.options.get(next.option as usize)?;
        option.takes.as_ref().filter(|offer| offer.admits(&takes))?;
    }
    paying.mana.activated(&next.source);
    paying.announcing = (!next.hybrid.is_empty()).then_some(next.hybrid);
    Some(Answer::Pay {
        pay: PayAnswer::Activate {
            source: offered.candidate,
            option: Some(next.option),
            output: next.output,
            takes,
        },
    })
}

/// The offered hybrid pick that announces `planned`, if any.
fn hybrid_pick(decision: &Decision<Viewer>, planned: &HybridOutcome) -> Option<Answer> {
    let Shape::Pick { slots, .. } = &decision.shape else {
        return None;
    };
    let [slot] = slots.as_slice() else {
        return None;
    };
    let pick = slot.allowed.iter().copied().find(|&index| {
        matches!(decision.candidates.get(index as usize),
            Some(Candidate::CostOutcome { cost, life }) if planned.announces(cost, life))
    })?;
    Some(Answer::Pick {
        picks: vec![vec![pick]],
    })
}

/// The seat's own plan for a payment: its activations and taps, and, when it
/// pays by hand, the only reserve mana it spends.
pub struct SeatPlan {
    pub plan: Vec<PlannedMana>,
    pub taps: Vec<TapPick>,
    pub reserve: Option<Vec<ReservePick>>,
}

/// The seat's activations for a payment it asked the host to run: the
/// client's own plan, else core's advice. None when neither applies, or when
/// a pick can't pay what it was picked for.
pub fn plan(
    catalog: &mtg_contracts::Catalog,
    observation: &Observation,
    client: Option<SeatPlan>,
) -> Option<Paying> {
    let decision = observation.decision.as_ref()?;
    let Shape::Pay { pool, .. } = &decision.shape else {
        return None;
    };
    let unpicked = ManaRun::unpicked(Some(pool));
    let made = surely_made(catalog, observation);
    if let Some(SeatPlan {
        plan,
        taps,
        reserve,
    }) = client
    {
        let open = matches!(decision.reason, Reason::Mana { source: None })
            && matches!(
                decision.shape,
                Shape::Pay {
                    step: PayStep::Produce { .. },
                    ..
                }
            );
        let Shape::Pay {
            anchor: Some(anchor),
            ..
        } = &decision.shape
        else {
            return None;
        };
        if !open {
            return None;
        }
        let mana = match Staging::new(decision, &plan, &taps, reserve.as_deref(), &made) {
            Some(staging) => ManaRun::new(&staging),
            None if reserve.is_none()
                && (plan.iter()).all(|step| step.pays.is_none() && step.takes.is_empty()) =>
            {
                unpicked
            }
            None => return None,
        };
        return Some(Paying::new(anchor.clone(), plan, taps, mana, observation));
    }
    let (anchor, plan, taps) = match payment_advice(catalog, observation)? {
        PaymentAdvice::Answer { anchor, .. } => (anchor, vec![], vec![]),
        PaymentAdvice::Plan {
            anchor,
            activations,
            taps,
            ..
        } => (
            anchor,
            activations.into_iter().map(Into::into).collect(),
            taps,
        ),
    };
    // It pays as the preview of the same plan shows.
    let mana = Staging::new(decision, &plan, &taps, None, &made)
        .map_or(unpicked, |staging| ManaRun::new(&staging));
    Some(Paying::new(anchor, plan, taps, mana, observation))
}

/// The pass of a one-choice priority pick.
#[doc(hidden)]
pub fn offered_pass(decision: &Decision<Viewer>) -> Option<Answer> {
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
                Ok(why) => Verdict::Pass { why },
                Err(why) => Verdict::Stop { why },
            })
        }
        Reason::Attackers | Reason::Blockers => Some(Verdict::Pass {
            why: PilotWhy::Declare {
                why: declare(stops, decision)?,
                attack: matches!(decision.reason, Reason::Attackers),
            },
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

/// Only passing, mana abilities, actions marked short by core
/// (`ManaHint::ShortCasts`, read as sent), or activations of abilities the
/// seat muted are offered.
fn only_pass_offered(
    decision: &Decision<Viewer>,
    view: &PermittedView,
    mutes: &[AbilityKey],
) -> bool {
    let short = match &decision.mana_hint {
        Some(ManaHint::ShortCasts { candidates, .. }) => candidates.as_slice(),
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
    let gained_key = |object: &ObjectHandle, index: u32| {
        let gained = find(object)?.gained_abilities.get(index as usize)?;
        let oracle = gained.oracle_id.clone();
        Some(match gained.location {
            mtg_core::GainedAbilityLocation::Activated { index } => {
                AbilityKey::Printed { oracle, index }
            }
            mtg_core::GainedAbilityLocation::Triggered { .. } => return None,
            // A place on a face is either a grant's or a copy exception's.
            mtg_core::GainedAbilityLocation::Exception { at } => match at {
                ClauseAt::Static {
                    static_ability,
                    change,
                } => AbilityKey::Granted {
                    oracle,
                    static_ability,
                    change,
                },
                ClauseAt::Step { step, change } => AbilityKey::Effect {
                    oracle,
                    step,
                    change,
                },
                ClauseAt::Followup { .. } => return None,
            },
        })
    };
    let key = match ability {
        ActivatedAbilityIdentity::Exception { .. } => return None,
        ActivatedAbilityIdentity::Printed { index } => AbilityKey::Printed {
            oracle: card(object)?,
            index: *index,
        },
        ActivatedAbilityIdentity::Gained { index } => gained_key(object, *index)?,
        // CR 113.10, 607.2a: a borrowed ability keys as its own card's, as a
        // copy's does; its mana abilities never use the stack.
        ActivatedAbilityIdentity::Granted {
            grant: GrantedAbilityId::Borrowed {
                member, position, ..
            },
        } => match position {
            BorrowedPosition::Gained { index } => gained_key(member, *index)?,
            BorrowedPosition::Exception { .. } => return None,
            BorrowedPosition::Activated { index } => AbilityKey::Printed {
                oracle: card(member)?,
                index: *index,
            },
            BorrowedPosition::Given {
                place,
                change,
                inner: None,
            } => match place {
                mtg_core::GivenPlace::Static(index) => AbilityKey::Granted {
                    oracle: card(member)?,
                    static_ability: *index,
                    change: *change,
                },
                mtg_core::GivenPlace::Effect(step) => AbilityKey::Effect {
                    oracle: card(member)?,
                    step: *step,
                    change: *change,
                },
            },
            BorrowedPosition::Given { inner: Some(_), .. }
            | BorrowedPosition::Mana { .. }
            | BorrowedPosition::Intrinsic { .. } => return None,
        },
        ActivatedAbilityIdentity::Granted {
            grant:
                GrantedAbilityId::Static {
                    grantor,
                    static_ability,
                    change,
                    inner: None,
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
                    inner: None,
                },
        } => AbilityKey::Effect {
            oracle: view.effects.iter().find_map(|e| {
                (e.kind == VisibleEffectKind::Continuous && &e.handle == effect)
                    .then(|| e.origin.oracle_id.clone())
            })?,
            step: *step,
            change: *change,
        },
        // A quote inside a quote has no key of its own.
        ActivatedAbilityIdentity::Granted { .. } => return None,
    };
    let (AbilityKey::Printed { oracle, .. }
    | AbilityKey::Granted { oracle, .. }
    | AbilityKey::Effect { oracle, .. }) = &key;
    (!oracle.is_empty()).then_some(key)
}

/// CR 601.2b: outside Full control, announce the cost outcome core names; it
/// pays no life and the next decision offers Back to it.
fn announce(stops: &PassStops, decision: &Decision<Viewer>) -> Option<Answer> {
    let Some(ManaHint::CostOutcomes {
        announce: Some(i), ..
    }) = &decision.mana_hint
    else {
        return None;
    };
    (!stops.full && matches!(decision.reason, Reason::ManaCostChoices)).then(|| Answer::Pick {
        picks: vec![vec![*i]],
    })
}

/// CR 118.12: outside Full control, the refusal of an optional payment core
/// marks as one the seat has no mana for, only where that is all it is asked.
fn decline(stops: &PassStops, decision: &Decision<Viewer>) -> Option<Answer> {
    let Shape::Pick { slots, .. } = &decision.shape else {
        return None;
    };
    let ([slot], Reason::OptionalEffect, Some(ManaHint::Insufficient)) =
        (slots.as_slice(), &decision.reason, &decision.mana_hint)
    else {
        return None;
    };
    let refusal = slot.allowed.iter().copied().find(|&index| {
        matches!(
            decision.candidates.get(index as usize),
            Some(Candidate::Flag {
                flag: Flag::Decline
            })
        )
    })?;
    let answer = Answer::Pick {
        picks: vec![vec![refusal]],
    };
    let alone = !stops.full && !decision.cancel && decision.back.is_none();
    (alone && decision.check(&answer).is_ok()).then_some(answer)
}

/// CR 608.2d: the bare yes or no a trigger on top of the stack asks the seat,
/// and that trigger's id. Not one about its targets or with a price, nor one
/// another object asks meanwhile.
fn question(observation: &Observation) -> Option<(TriggerQuestion, Option<String>)> {
    let (view, decision) = (&observation.view, observation.decision.as_ref()?);
    let context = observation.decision_context.as_ref()?;
    let (entry, source) = (view.stack.last()?, context.source.as_ref()?);
    let asks = decision.player == view.viewer
        && matches!(decision.reason, Reason::OptionalEffect)
        && !decision.cancel
        && decision.back.is_none()
        && decision.candidates.len() == 2
        && entry.targets.is_empty()
        && source.kind == DecisionSourceKind::Triggered
        && (entry.triggered.as_ref()?.oracle_id.as_ref()).is_none_or(|o| *o == source.oracle_id);
    if !asks {
        return None;
    }
    let label = |flag| {
        let at = (decision.candidates.iter())
            .position(|c| matches!(c, Candidate::Flag { flag: offered } if *offered == flag))?;
        context.candidates.get(at)
    };
    let (yes, no) = (label(Flag::Accept)?, label(Flag::Decline)?);
    if yes.priced {
        return None;
    }
    // A granted trigger's key names its grantor, not the card that has it.
    let key = trigger_key(entry, view).filter(|k| matches!(k, TriggerKey::Intrinsic { .. }))?;
    let question = TriggerQuestion {
        key,
        prompt: context.prompt.clone(),
        yes: yes.text.clone(),
        no: no.text.clone(),
    };
    Some((question, item_id(entry)))
}

/// The yes or the no of a yes-or-no question.
fn flag_answer(decision: &Decision<Viewer>, accept: bool) -> Option<Answer> {
    let said = if accept { Flag::Accept } else { Flag::Decline };
    let at = (decision.candidates.iter())
        .position(|c| matches!(c, Candidate::Flag { flag } if *flag == said))?;
    let answer = Answer::Pick {
        picks: vec![vec![u32::try_from(at).ok()?]],
    };
    decision.check(&answer).is_ok().then_some(answer)
}

/// An empty attack or block declaration, only where declaring none is
/// legal (core's feasibility check: requirements, CR 508.1d): nothing can be
/// declared; or, for attackers outside Full control, a turn-long yield or no
/// combat stop kept on the seat's turn. Blocks are never skipped while a
/// creature could block.
fn declare(stops: &PassStops, decision: &Decision<Viewer>) -> Option<DeclareWhy> {
    let Shape::Declare(problem) = &decision.shape else {
        return None;
    };
    if problem.default.iter().flatten().any(|row| !row.is_empty()) {
        return None;
    }
    if problem.rows.iter().all(|row| row.allowed.is_empty()) {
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
        VisibleTriggerAbility::Gained { ability } => {
            let oracle = ability.oracle_id.clone();
            match ability.location {
                mtg_core::GainedAbilityLocation::Activated { .. } => None,
                mtg_core::GainedAbilityLocation::Triggered { index } => {
                    Some(TriggerKey::Intrinsic { oracle, index })
                }
                mtg_core::GainedAbilityLocation::Exception { at } => match at {
                    ClauseAt::Static {
                        static_ability,
                        change,
                    } => Some(TriggerKey::Granted {
                        oracle,
                        static_ability,
                        change,
                    }),
                    ClauseAt::Step { step, change } => Some(TriggerKey::Effect {
                        oracle,
                        step,
                        change,
                    }),
                    ClauseAt::Followup { .. } => None,
                },
            }
        }
        VisibleTriggerAbility::Intrinsic { index } => Some(TriggerKey::Intrinsic {
            oracle: t.oracle_id.clone()?,
            index: *index,
        }),
        VisibleTriggerAbility::Rule { label, .. } => Some(TriggerKey::Rule {
            label: label.clone(),
        }),
        VisibleTriggerAbility::Granted {
            grant:
                GrantedAbilityId::Effect {
                    step,
                    change,
                    inner: None,
                    ..
                },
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
                    inner: None,
                },
            ..
        } => Some(TriggerKey::Granted {
            oracle: oracle_of(grantor)?,
            static_ability: *static_ability,
            change: *change,
        }),
        // Only activated abilities are borrowed, and a quote inside a quote
        // has no key of its own.
        VisibleTriggerAbility::Granted { .. } => None,
        // The public label identifies the creating line, not a unique
        // trigger on it: no pass key.
        VisibleTriggerAbility::Followup { .. }
        | VisibleTriggerAbility::Room { .. }
        | VisibleTriggerAbility::Emblem { .. } => None,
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
    let mut player = false;
    let mut objects: Vec<String> = vec![];
    let mut object = |handle: &str| {
        if controls(handle) && !objects.iter().any(|o| o == handle) {
            objects.push(handle.into());
        }
    };
    for t in &entry.targets {
        match t {
            VisibleStackTarget::Player { player: p } => player |= *p == viewer,
            VisibleStackTarget::Object { object: t } => {
                t.current.iter().for_each(|h| object(&h.0));
            }
            VisibleStackTarget::Stack { current, .. } => {
                current.iter().for_each(|h| object(&h.0));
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
