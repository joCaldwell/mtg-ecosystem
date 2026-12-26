//! Binding nonmana cost terms into a payment batch and pruning equivalent payment orders.
use super::{ILLEGAL_ORDER, PaymentBinding, has_cards_on_top, life_cost_event, object_cost_event};
use crate::engine::chosen_cost::counters::{self, Taken};
use crate::engine::history_query::{HistoryFact, HistoryId, HistoryLedger};
use crate::engine::replacement::OrderAnswer;
use crate::engine::{
    Act, BatchCause, Candidate, CommittedBatch, CounterAmount, CounterCost, Decision, EventGroup,
    EventId, LockedTerm, ObjectId, OccurrenceId, OccurrenceResult, PlayerId, ProposedEvent,
    Quantity, Reason, Rules, RulesState, RulesTxn, Shared, TraceEvidence, TraceMode, capacities,
    chosen_cost,
};
use mtg_contracts::{CostN, CostTerm, On};
use std::sync::Arc;

#[derive(Clone)]
pub(in crate::engine) struct BoundCostTerm {
    player: PlayerId,
    /// `None` for an ability no object is the source of (CR 114.5).
    pub(in crate::engine) source: Option<ObjectId>,
    pub(in crate::engine) term: LockedTerm,
    pub(in crate::engine) selected: Vec<ObjectId>,
    pub(in crate::engine) taken: Vec<Taken>,
}

impl BoundCostTerm {
    /// CR 118.3: the object the cost names.
    pub(in crate::engine) fn subject(&self) -> Result<ObjectId, String> {
        Ok(self.source.ok_or("a cost without its source")?)
    }

    /// CR 601.2f: the locked number of a term that isn't things.
    fn number(&self) -> Result<&Quantity, String> {
        let number = self.term.number().and_then(CostN::fixed);
        Ok(number.ok_or("a cost whose number isn't locked")?)
    }

    /// CR 602.2b, 702.122b. Only this chosen term can qualify the actual taps.
    pub(in crate::engine) fn bind_contributions(
        &self,
        txn: &RulesTxn,
        cause: &BatchCause,
        events: &mut [OccurrenceResult],
    ) -> Result<(), String> {
        let Some(cost) = self.term.things().filter(|c| c.together.is_some()) else {
            return Ok(());
        };
        // Only a keyword ability's taps can count for more than they are.
        if cost.act != Act::Tap || !matches!(cause, BatchCause::AbilityActivation { .. }) {
            return Ok(());
        }
        let BatchCause::AbilityActivation {
            stack_id,
            player,
            source,
            ability,
            ..
        } = cause
        else {
            return Err("total power outside activation".into());
        };
        let entry = txn.entry(*stack_id)?;
        let program = txn.entry_activated(entry)?;
        if self.player != *player
            || self.source != Some(*source)
            || entry.controller != *player
            || entry.source != Some(*source)
            || entry.kind.activated() != Some(*ability)
            || entry.copy_of.is_some()
            || program.cost().terms.things() != Some(cost)
            || self.selected.len() != events.len()
        {
            return Err("unbound total power payment".into());
        }
        let label = program.keyword;
        for (&object, event) in self.selected.iter().zip(events) {
            if event.proposed != (ProposedEvent::Tap { object })
                || event.actual.object != Some(object)
                || event.actual.tapped != Some(true)
            {
                return Err("missing contribution tap".into());
            }
            let before = event
                .before
                .objects
                .iter()
                .find(|f| f.object == object)
                .ok_or("missing pre-tap facts")?;
            let member = EventId {
                occurrence: event.id.clone(),
                member: 0,
            };
            event.actual.contribution = Some(Box::new(chosen_cost::contribution::bind(
                txn, before, label, *stack_id, member,
            )?));
        }
        Ok(())
    }

    pub(in crate::engine) fn player_debit(
        &self,
    ) -> Option<(
        PlayerId,
        Option<ObjectId>,
        mtg_contracts::kir::PlayerCounterKind,
        &Quantity,
    )> {
        match &self.term {
            CostTerm::Player { kind, n } => Some((self.player, self.source, *kind, n.fixed()?)),
            _ => None,
        }
    }

    pub(in crate::engine) fn pays_source_counters(&self) -> bool {
        matches!(
            self.term,
            CostTerm::Counters {
                put: false,
                on: On::The(_),
                ..
            } | CostTerm::Loyalty { .. }
        )
    }

    /// The same proposals identify the chosen term at settlement and in its receipt.
    pub(super) fn chosen_events<'a>(
        &'a self,
        txn: &'a RulesTxn,
        action: Act,
    ) -> impl Iterator<Item = Result<ProposedEvent, String>> + 'a {
        self.selected
            .iter()
            .map(move |&object| object_cost_event(txn, self.player, object, action, self.source))
    }

    /// The events it proposes.
    pub(in crate::engine) fn proposed(&self, txn: &RulesTxn) -> Result<Vec<ProposedEvent>, String> {
        match self.group(txn)? {
            EventGroup::Occurrence { proposed } => Ok(vec![proposed]),
            EventGroup::Simultaneous { occurrences } => Ok(occurrences),
            EventGroup::Ordered { .. } => Err("a cost of several steps".into()),
        }
    }

    /// CR 601.2h: a cost with a random element, or one that moves cards out
    /// of the library, is paid after all others.
    fn paid_last(&self) -> bool {
        matches!(self.term, CostTerm::Top { .. })
            || (self.term.things()).is_some_and(|cost| cost.random)
    }

    /// CR 701.4a, 701.43a: beholding and exerting change nothing another cost
    /// could need, and only a permanent that is still there can do either, so
    /// no other order is better.
    fn paid_first(&self) -> bool {
        let act = match &self.term {
            CostTerm::The { act, .. } => Some(*act),
            term => term.things().map(|things| things.act),
        };
        matches!(act, Some(Act::Behold | Act::Exert))
    }

    fn group(&self, txn: &RulesTxn) -> Result<EventGroup, String> {
        let player = self.player;
        let proposed = match &self.term {
            CostTerm::Tap => ProposedEvent::Tap {
                object: self.subject()?,
            },
            CostTerm::The { act, .. } => {
                object_cost_event(txn, player, self.subject()?, *act, self.source)?
            }
            CostTerm::Things(cost) => {
                return Ok(EventGroup::Simultaneous {
                    occurrences: self
                        .chosen_events(txn, cost.act)
                        .collect::<Result<_, _>>()?,
                });
            }
            &CostTerm::RevealChoice { link } => ProposedEvent::RevealChoice {
                object: self.subject()?,
                link,
            },
            CostTerm::Player { kind, .. } => ProposedEvent::RemovePlayerCounters {
                player,
                counter: *kind,
                amount: self.number()?.clone(),
            },
            CostTerm::Life(_) => life_cost_event(player, self.number()?.clone()),
            CostTerm::Top { exile: true, .. } => {
                let top = txn.library_prefix(player, self.number()?)?;
                return Ok(EventGroup::Simultaneous {
                    occurrences: top
                        .iter()
                        .map(|id| object_cost_event(txn, player, *id, Act::Exile, self.source))
                        .collect::<Result<_, _>>()?,
                });
            }
            CostTerm::Top { exile: false, .. } => txn
                .mill_event(player, self.number()?)
                .map_err(|error| error.to_string())?,
            CostTerm::Loyalty { .. } => ProposedEvent::PayCounterCost {
                object: self.subject()?,
                cost: CounterCost::Loyalty {
                    change: self.term.loyalty().ok_or("unlocked loyalty cost")?,
                },
            },
            // CR 601.2h: all at once, one event for each permanent.
            term if term.takes_counters() => {
                let off = counters::objects(&self.taken).into_iter().map(|object| {
                    let rows = self.taken.iter().filter(|row| row.object == object);
                    let counters = rows.map(|row| {
                        Ok::<_, String>(CounterAmount {
                            counter: row.kind.clone().ok_or(ILLEGAL_ORDER)?,
                            amount: row.count.clone(),
                        })
                    });
                    Ok::<_, String>(ProposedEvent::PayCounterCost {
                        object,
                        cost: CounterCost::Remove {
                            counters: counters.collect::<Result<_, _>>()?,
                        },
                    })
                });
                return Ok(EventGroup::Simultaneous {
                    occurrences: off.collect::<Result<_, _>>()?,
                });
            }
            CostTerm::Counters { put, on, kind, .. } => {
                let object = match on {
                    On::The(_) => self.subject()?,
                    On::One(_) | On::Among(_) => *self
                        .selected
                        .first()
                        .ok_or("missing counter cost subject")?,
                };
                let counters = CounterAmount {
                    counter: kind.named().ok_or(ILLEGAL_ORDER)?.clone(),
                    amount: self.number()?.clone(),
                };
                ProposedEvent::PayCounterCost {
                    object,
                    cost: match put {
                        true => CounterCost::Place { counters },
                        false => CounterCost::Remove {
                            counters: vec![counters],
                        },
                    },
                }
            }
        };
        Ok(EventGroup::Occurrence { proposed })
    }

    pub(in crate::engine) fn check(
        &self,
        txn: &RulesTxn,
        group: &EventGroup,
    ) -> Result<(), String> {
        self.payable(txn)?;
        if self.group(txn)? != *group {
            return Err("cost term settlement evidence mismatch".into());
        }
        Ok(())
    }

    /// CR 118.3: whether it can be paid as chosen. What replaces the payment
    /// is settled as it is made.
    fn payable(&self, txn: &RulesTxn) -> Result<(), String> {
        if let CostTerm::Things(cost) = &self.term {
            // CR 601.2h: bind the chosen tap predicate before the batch.
            // In each position, the same subject must still be able to tap.
            let payable = if cost.act == Act::Tap {
                self.selected.iter().all(|&id| {
                    txn.current(id).is_ok_and(|object| {
                        object.present_on_battlefield()
                            && object.controller == self.player
                            && !object.tapped
                    })
                })
            } else {
                txn.chosen_cost_payable(self.player, self.source, cost, false, &self.selected)?
            };
            if !payable {
                return Err(ILLEGAL_ORDER.into());
            }
        } else if self.term.counters_on_chosen().is_some() {
            let payer = (self.player, self.source);
            let payable = match self.selected.as_slice() {
                _ if self.term.takes_counters() => {
                    counters::pays(txn, payer, &self.term, &self.taken)?
                }
                [id] => counters::placeable(txn, payer, &self.term, *id)?,
                _ => false,
            };
            if !payable {
                return Err(ILLEGAL_ORDER.into());
            }
        } else if let CostTerm::Top { n, .. } = &self.term {
            if !n
                .fixed()
                .is_some_and(|n| has_cards_on_top(txn, self.player, n))
            {
                return Err(ILLEGAL_ORDER.into());
            }
        } else if !matches!(&self.term, CostTerm::Life(CostN::Is(life)) if txn.can_pay_life(self.player, life)?)
            && !matches!(&self.term, CostTerm::Player { kind, n: CostN::Is(n) } if txn.can_pay_counters(self.player, *kind, n))
        {
            let source = self.source.ok_or(ILLEGAL_ORDER)?;
            txn.check_cost_term(self.player, source, Some(source), &self.term)?;
        }
        Ok(())
    }
}

/// The rest of the batch is a permutation of the nonmana terms. This value
/// is derived from the invocation, the locked mana allocation and the exact
/// chosen subjects each time it is used.
#[derive(Clone)]
pub(in crate::engine) struct BoundPayment {
    player: PlayerId,
    cause: BatchCause,
    fixed: Vec<ProposedEvent>,
    /// What the payer does for the cost, in the same batch.
    then: Vec<ProposedEvent>,
    pub(super) terms: Vec<BoundCostTerm>,
    observed_tap: Option<ObjectId>,
}

impl BoundPayment {
    pub(in crate::engine) fn new(
        terms: &[LockedTerm],
        source: impl Into<Option<ObjectId>>,
        player: PlayerId,
        cause: BatchCause,
        fixed: Vec<ProposedEvent>,
        additional_life: Quantity,
        mut binding: PaymentBinding,
    ) -> Self {
        // CR 400.7, 601.2h: a chosen subject is bound before ordering.
        // Every admitted term acts on that incarnation. An action seeking
        // a predecessor's newly created or moved object must reject in KIR.
        let mut terms = terms.to_vec();
        if additional_life > Quantity::zero() {
            terms.push(CostTerm::Life(CostN::Is(additional_life)));
        }
        let source = source.into();
        // CR 201.5a: a cost that names the grantor acts on it.
        let grantor = match &cause {
            BatchCause::AbilityActivation { ability, .. } => super::grantor_of(ability),
            _ => None,
        };
        let mut selected = binding.selected.into_iter();
        Self {
            player,
            cause,
            fixed,
            then: vec![],
            observed_tap: None,
            terms: terms
                .into_iter()
                .map(|term| BoundCostTerm {
                    player,
                    source: match term {
                        CostTerm::The {
                            what: mtg_contracts::kir::Ref::Grantor,
                            ..
                        } => grantor,
                        _ => source,
                    },
                    selected: if term.things().is_some() || term.counters_on_chosen().is_some() {
                        selected.next().unwrap_or_default()
                    } else {
                        vec![]
                    },
                    taken: match term.takes_counters() {
                        true => std::mem::take(&mut binding.taken),
                        false => vec![],
                    },
                    term,
                })
                .collect(),
        }
    }

    /// CR 116.2, 508.1k, 509.1g: what the payer does right after paying.
    pub(in crate::engine) fn then(mut self, events: Vec<ProposedEvent>) -> Self {
        self.then = events;
        self
    }

    /// CR 106.12a: production after payment uses the source's facts
    /// at its tap. Orders that change those retained facts are distinct.
    pub(in crate::engine) fn observing_tap(mut self, source: ObjectId) -> Self {
        self.observed_tap = Some(source);
        self
    }

    /// CR 601.2h: this payment in `order`, where each cost that takes all of
    /// something takes what the costs before it leave.
    pub(in crate::engine) fn bound_in(&self, txn: &RulesTxn, order: &[u8]) -> Result<Self, String> {
        let mut bound = self.clone();
        for (position, &index) in order.iter().enumerate() {
            let term = &self.terms[index as usize].term;
            if !(term.things()).is_some_and(|cost| cost.takes_all()) {
                continue;
            }
            let mut fork = txn.fork();
            // What stops an earlier cost here stops it again at settlement.
            if bound.settle(&mut fork, &order[..position]).is_err() {
                break;
            }
            let (terms, selected): (Vec<_>, Vec<_>) = (bound.terms.iter())
                .map(|bound| (bound.term.clone(), bound.selected.clone()))
                .unzip();
            let payer = (self.player, bound.terms[index as usize].source);
            bound.terms[index as usize].selected =
                chosen_cost::left_for(&fork, payer, &terms, &selected, index as usize)?;
        }
        Ok(bound)
    }

    /// CR 118.3: each of its costs can still be paid as it was chosen.
    pub(in crate::engine) fn stands(&self, txn: &RulesTxn) -> bool {
        // What a cost that takes all of something takes is read as it is paid.
        let mut chosen = (self.terms.iter())
            .filter(|bound| !(bound.term.things()).is_some_and(|cost| cost.takes_all()));
        chosen.all(|term| term.payable(txn).is_ok())
    }

    /// CR 101.4, 608.2f: several players' payments, each in its order, whose
    /// first costs are paid at once, then their second ones.
    pub(in crate::engine) fn settle_together(
        txn: &mut RulesTxn,
        payments: &[(Self, &[u8])],
    ) -> Result<Option<CommittedBatch>, String> {
        let mut children: Vec<_> = (payments.iter().flat_map(|(payment, _)| &payment.fixed))
            .map(|proposed| EventGroup::Occurrence {
                proposed: proposed.clone(),
            })
            .collect();
        let most = payments.iter().map(|(_, order)| order.len()).max();
        for position in 0..most.unwrap_or(0) {
            let mut occurrences = vec![];
            for (payment, order) in payments {
                let Some(&index) = order.get(position) else {
                    continue;
                };
                match payment.terms[index as usize].group(txn)? {
                    EventGroup::Occurrence { proposed } => occurrences.push(proposed),
                    EventGroup::Simultaneous { occurrences: more } => occurrences.extend(more),
                    EventGroup::Ordered { .. } => return Err("a cost of several steps".into()),
                }
            }
            if !occurrences.is_empty() {
                children.push(EventGroup::Simultaneous { occurrences });
            }
        }
        let (Some((first, _)), false) = (payments.first(), children.is_empty()) else {
            return Ok(None);
        };
        let proof = vec![None; children.len()];
        (txn.commit_ordered_payment_batch(first.cause.clone(), children, &proof)).map(Some)
    }

    pub(in crate::engine) fn settle(
        &self,
        txn: &mut RulesTxn,
        order: &[u8],
    ) -> Result<Option<CommittedBatch>, String> {
        let mut children = vec![];
        let mut proof = vec![];
        for proposed in &self.fixed {
            children.push(EventGroup::Occurrence {
                proposed: proposed.clone(),
            });
            proof.push(None);
        }
        for &index in order {
            let term = &self.terms[index as usize];
            // CR 118.3: "all" of nothing is paid without an event.
            if term.selected.is_empty() && (term.term.things()).is_some_and(|cost| cost.takes_all())
            {
                continue;
            }
            if let CostTerm::Top { exile: false, .. } = &term.term {
                // CR 616.1: its payer may have to order what replaces it.
                let settled = txn.mill_event(term.player, term.number()?);
                txn.defer_replacement(settled)?;
            }
            children.push(term.group(txn)?);
            proof.push(Some(term.clone()));
        }
        // Only the whole payment is followed by what it is for.
        if order.len() == self.terms.len() {
            if let ([], [only]) = (children.as_slice(), self.then.as_slice()) {
                let group = EventGroup::Occurrence {
                    proposed: only.clone(),
                };
                return txn.commit_batch(self.cause.clone(), group).map(Some);
            }
            for proposed in &self.then {
                children.push(EventGroup::Occurrence {
                    proposed: proposed.clone(),
                });
                proof.push(None);
            }
        }
        if children.is_empty() {
            return Ok(None);
        }
        (txn.commit_ordered_payment_batch(self.cause.clone(), children, &proof)).map(Some)
    }

    /// The orders that differ, each with the costs that are paid first and
    /// last. Those are left out of the comparison: what the last ones take is
    /// not known yet.
    pub(in crate::engine) fn orders(&self, txn: &RulesTxn) -> Vec<Vec<u8>> {
        fn permutations(prefix: &mut Vec<u8>, remaining: u8, out: &mut Vec<Vec<u8>>) {
            if remaining == 0 {
                out.push(prefix.clone());
            }
            for index in 0..u8::BITS as u8 {
                let bit = 1 << index;
                if remaining & bit != 0 {
                    prefix.push(index);
                    permutations(prefix, remaining ^ bit, out);
                    prefix.pop();
                }
            }
        }
        let term = |index: &u8| &self.terms[usize::from(*index)];
        let (first, ordered): (Vec<_>, Vec<_>) =
            (0..self.terms.len() as u8).partition(|index| term(index).paid_first());
        let (last, ordered): (Vec<_>, Vec<_>) = ordered
            .into_iter()
            .partition(|index| term(index).paid_last());
        debug_assert!(self.terms.len() < u8::BITS as usize);
        let mut permutations_in_order = vec![];
        let free = ordered.iter().fold(0, |free, index| free | 1 << index);
        permutations(&mut vec![], free, &mut permutations_in_order);
        let whole = |order: Vec<u8>| [first.clone(), order, last.clone()].concat();
        if permutations_in_order.len() == 1 {
            return permutations_in_order.into_iter().map(whole).collect();
        }

        let mut representatives = vec![];
        let mut proved = vec![];
        for order in permutations_in_order {
            // The same orders whatever was answered, so a replay asks alike.
            let mut fork = trial(txn, None);
            match self.settle_in(&mut fork, &order) {
                Ok(occurrences) => {
                    let mut history = std::mem::replace(
                        &mut fork.rules_mut().history,
                        txn.state.rules.history.clone(),
                    );
                    // CR 603.3b: the controller orders waiting triggers at
                    // placement. Only forget positions in this proof's batch.
                    let batch = txn.state.rules.next_batch_id;
                    let erase_position = |id: &mut OccurrenceId| {
                        if id.batch == batch {
                            id.path.clear();
                        }
                    };
                    for trigger in &mut fork.rules_mut().pending_triggers {
                        trigger.visit_occurrences(&erase_position);
                    }
                    for row in &mut history.records[txn.state.rules.history.records.len()..] {
                        if let HistoryId::Actual(id) | HistoryId::Declaration(id) = &mut row.id {
                            erase_position(&mut id.occurrence);
                            id.member = 0;
                        }
                        // CR 122.1: what was counted reads what the holder is,
                        // never whether another cost had already tapped it.
                        if let HistoryFact::CountersChanged {
                            holder: Some(holder),
                            ..
                        } = &mut row.fact
                        {
                            holder.tapped = false;
                        }
                    }
                    // Evidence bytes vary with the order of otherwise equal
                    // occurrences. The fork already checked the capacity,
                    // so that trace accounting is not a payment outcome.
                    fork.rules_mut().retained_auxiliary_charge =
                        txn.state.rules.retained_auxiliary_charge;
                    // CR 404.2: a card keeps its place in a graveyard, but no
                    // admitted text reads it. CR 111.7, 704.5d: a token there
                    // ceases to exist.
                    let tokens = fork.state.rules.tokens.clone();
                    for pile in fork.rules_mut().graveyards.iter_mut() {
                        pile.retain(|id| !tokens.contains_key(&id.card));
                        pile.sort_unstable();
                    }
                    let outcome = OrderOutcome {
                        state: fork.state.rules,
                        history,
                        occurrences,
                    };
                    if proved
                        .iter()
                        .any(|prior: &OrderOutcome| prior.equivalent(&outcome, self.observed_tap))
                    {
                        continue;
                    }
                    proved.push(outcome);
                }
                settled @ Err(_) if out_of_order(&fork, &settled) => continue,
                // No equivalence proof when replacement settlement is waiting
                // for a choice or a capacity bound prevents us checking it.
                Err(_) => {
                    if fork.replacement_request.is_some() && !self.payable_answered(txn, &order) {
                        continue;
                    }
                }
            }
            representatives.push(whole(order));
        }
        representatives
    }

    fn settle_in(&self, txn: &mut RulesTxn, order: &[u8]) -> Result<Vec<OccurrenceResult>, String> {
        let batch = self.bound_in(txn, order)?.settle(txn, order)?;
        Ok(batch.map_or_else(Vec::new, |batch| batch.occurrences))
    }

    /// CR 601.2h, 616.1: whether answers to the replacement questions of
    /// `order` let every cost in it be paid. Each trial gives all of them
    /// the answer at the same place in their lists.
    fn payable_answered(&self, txn: &RulesTxn, order: &[u8]) -> bool {
        let (mut place, mut places) = (0, 1);
        while place < places {
            let mut answers: Vec<OrderAnswer> = vec![];
            loop {
                let mut fork = trial(txn, Some(answers.clone().into()));
                let settled = self.settle_in(&mut fork, order);
                let Some(request) = fork.replacement_request.take() else {
                    if out_of_order(&fork, &settled) {
                        break;
                    }
                    return true;
                };
                let offered = request.answers();
                let Some(chosen) = offered.get(place).or(offered.last()).cloned() else {
                    return true;
                };
                places = places.max(offered.len());
                answers.push(OrderAnswer {
                    request: *request,
                    chosen,
                });
            }
            place += 1;
        }
        false
    }

    /// CR 601.2h, 733.1: whether the answers now given to its replacement
    /// questions leave a cost of `order` that can't be paid.
    pub(in crate::engine) fn answered_unpayable(&self, txn: &RulesTxn, order: &[u8]) -> bool {
        let Some(answers) = &txn.replacement_answers else {
            return false;
        };
        let mut fork = trial(txn, Some(answers.clone()));
        let settled = self.settle_in(&mut fork, order);
        out_of_order(&fork, &settled)
    }

    pub(in crate::engine) fn decision(
        &self,
        txn: &RulesTxn,
        orders: Vec<Vec<u8>>,
    ) -> Decision<Rules> {
        txn.pick(
            self.player,
            Reason::OrderCosts,
            orders
                .into_iter()
                .map(|order| Candidate::CostTerm { order })
                .collect(),
            1,
            1,
        )
    }
}

/// A fork that settles a payment only to learn how it ends.
fn trial(txn: &RulesTxn, answers: Option<Arc<[OrderAnswer]>>) -> RulesTxn {
    let mut fork = txn.fork();
    fork.rules_mut().room = capacities::LAST_ROOM;
    fork.in_rule_step = true;
    fork.trace = TraceEvidence::new(TraceMode::Off);
    fork.actual_journal = None;
    fork.replacement_answers = answers;
    fork
}

/// Whether `trial` stopped at a cost that can't be paid at its place.
fn out_of_order(trial: &RulesTxn, settled: &Result<Vec<OccurrenceResult>, String>) -> bool {
    settled.as_ref().is_err_and(|error| error == ILLEGAL_ORDER)
        && trial.replacement_request.is_none()
        && trial.state.rules.typed_fault.is_none()
}

struct OrderOutcome {
    state: RulesState,
    history: Shared<HistoryLedger>,
    occurrences: Vec<OccurrenceResult>,
}

impl OrderOutcome {
    fn equivalent(&self, other: &Self, observed_tap: Option<ObjectId>) -> bool {
        // All trigger captures, witness lineage and pre-payment history
        // still compare exactly.
        let base = self.state.history.records.len();
        self.state == other.state
            && self.history.combat == other.history.combat
            && self.history.records[..base] == other.history.records[..base]
            && same_members(
                &self.history.records[base..],
                &other.history.records[base..],
                PartialEq::eq,
            )
            && same_members(&self.occurrences, &other.occurrences, |a, b| {
                a.proposed == b.proposed
                    && a.actual == b.actual
                    && a.quantities == b.quantities
                    && a.counter_changes == b.counter_changes
                    && match a.proposed {
                        ProposedEvent::Tap { object } if observed_tap == Some(object) => {
                            a.before.objects.iter().find(|fact| fact.object == object)
                                == b.before.objects.iter().find(|fact| fact.object == object)
                        }
                        _ => true,
                    }
                    && a.actual.moves().all(|movement| {
                        let departure = movement.previous;
                        a.before.objects.iter().find(|o| o.object == departure)
                            == b.before.objects.iter().find(|o| o.object == departure)
                    })
            })
    }
}

fn same_members<T>(a: &[T], b: &[T], equal: impl Fn(&T, &T) -> bool) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut matched = vec![false; b.len()];
    a.iter().all(|member| {
        let Some(index) = b
            .iter()
            .enumerate()
            .position(|(i, candidate)| !matched[i] && equal(member, candidate))
        else {
            return false;
        };
        matched[index] = true;
        true
    })
}

pub(in crate::engine) fn validate_order_representative(
    orders: &[Vec<u8>],
    selected: Option<&[u8]>,
) -> Result<(), String> {
    if !selected.map_or(orders.len() > 1, |order| {
        orders.iter().any(|offered| offered == order)
    }) {
        return Err("cost order was not offered".into());
    }
    Ok(())
}

/// Preserve a selected representative if it is still payable. An order
/// that becomes unique after a departure can resume without a new offer.
pub(in crate::engine) fn refresh_order(orders: &[Vec<u8>], selected: &mut Option<Vec<u8>>) -> bool {
    if validate_order_representative(orders, selected.as_deref()).is_ok() {
        return false;
    }
    *selected = match orders {
        [only] => Some(only.clone()),
        _ => None,
    };
    true
}
