//! CR 601.2h, 602.2b, 605.3: check and settle spell and activation payments.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use history_query::{HistoryId, HistoryLedger};
use mtg_contracts::kir::CounterKind;
use payments::{AnnouncementCompleted, AnnouncementPayment};
use std::borrow::Cow;

impl RulesTxn {
    /// CR 107.14, 118.3. Only the live payer's energy can fund this cost.
    #[inline]
    pub(super) fn can_pay_counters(
        &self,
        player: PlayerId,
        counter: mtg_contracts::kir::PlayerCounterKind,
        amount: &Quantity,
    ) -> bool {
        can_pay_counters(self, player, counter, amount)
    }

    #[inline]
    pub(super) fn payment_order_label(&self, order: &[u8]) -> Option<String> {
        payment_order_label_impl(self, order)
    }

    #[inline]
    pub(super) fn check_activation_source_terms(
        &self,
        player: PlayerId,
        source: ObjectId,
        terms: &ActivationCost,
    ) -> Result<(), String> {
        check_activation_source_terms(self, player, source, terms)
    }

    #[inline]
    pub(super) fn counter_removal_balance(
        &self,
        player: PlayerId,
        source: ObjectId,
        cost: &RemoveCounterCost,
    ) -> Result<Quantity, String> {
        counter_removal_balance(self, player, source, cost)
    }

    #[inline]
    fn check_cost_term(
        &self,
        player: PlayerId,
        source: ObjectId,
        term: &CostTerm,
    ) -> Result<(), String> {
        check_cost_term(self, player, source, term)
    }
}

fn can_pay_counters(
    txn: &RulesTxn,
    player: PlayerId,
    counter: mtg_contracts::kir::PlayerCounterKind,
    amount: &Quantity,
) -> bool {
    counter == mtg_contracts::kir::PlayerCounterKind::Energy
        && *amount > Quantity::zero()
        && txn.player_counter_total(player, Some(counter)) >= *amount
}

fn payment_order_label_impl(txn: &RulesTxn, order: &[u8]) -> Option<String> {
    match &txn.state.rules.frame {
        Frame::ManaAbility { activation } => {
            payment_order_label(activation.ability.costs.0.iter(), order)
        }
        Frame::Payment {
            cast,
            order: Some(selection),
        } => {
            let payment = txn.stack_payment(cast, &selection.binding).ok()??;
            payment_order_label(payment.terms.iter().map(|term| &term.term), order)
        }
        _ => None,
    }
}
fn check_activation_source_terms(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    terms: &ActivationCost,
) -> Result<(), String> {
    for term in &terms.0 {
        txn.check_cost_term(player, source, term)?;
    }
    Ok(())
}
fn counter_removal_balance(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    cost: &RemoveCounterCost,
) -> Result<Quantity, String> {
    let object = txn.current(source).map_err(|_| ILLEGAL_ORDER)?;
    if !object.present_on_battlefield() || object.controller != player {
        return Err(ILLEGAL_ORDER.into());
    }
    Ok(object.counter_count(&cost.kind))
}

pub(super) fn counter_removal_offer(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    cost: &RemoveCounterCost,
) -> Result<Decision<Rules>, String> {
    let min = cost.amount.minimum().clone();
    let max = txn.counter_removal_balance(player, source, cost)?;
    if max < min {
        return Err("counter removal has no payable count".into());
    }
    Ok(txn.decision(
        player,
        Reason::CounterRemovalCost {
            source,
            counter: cost.kind.clone(),
        },
        vec![],
        Shape::Number {
            min,
            max: Some(max),
        },
    ))
}

/// CR 118.3, 601.2h: bind the announced quantity to the ordinary
/// counter cost. Zero has no payment occurrence or order slot.
pub(super) fn bind_counter_removal_terms<'a>(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    terms: &'a ActivationCost,
    count: Option<&Quantity>,
) -> Result<Cow<'a, ActivationCost>, String> {
    match (terms.chosen_counter_removal(), count) {
        (None, None) => Ok(Cow::Borrowed(terms)),
        (Some(cost), Some(count))
            if count >= cost.amount.minimum()
                && txn.counter_removal_balance(player, source, cost)? >= *count =>
        {
            Ok(Cow::Owned(ActivationCost(
                terms
                    .0
                    .iter()
                    .filter_map(|term| match term {
                        CostTerm::RemoveSourceCounters { .. } if *count == Quantity::zero() => None,
                        CostTerm::RemoveSourceCounters { cost } => {
                            Some(CostTerm::RemoveSourceCounters {
                                cost: RemoveCounterCost {
                                    kind: cost.kind.clone(),
                                    amount: CounterCostAmount::Fixed(count.clone()),
                                },
                            })
                        }
                        term => Some(term.clone()),
                    })
                    .collect(),
            )))
        }
        _ => Err(ILLEGAL_ORDER.into()),
    }
}

fn check_cost_term(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    term: &CostTerm,
) -> Result<(), String> {
    match term {
        CostTerm::TapSource if !txn.source_tap_payable(player, source)? => {
            Err(ILLEGAL_ORDER.into())
        }
        CostTerm::RemovePlayerCounters { counter, amount }
            if !txn.can_pay_counters(player, *counter, amount) =>
        {
            Err(ILLEGAL_ORDER.into())
        }
        CostTerm::PayLife { amount } if !txn.can_pay_life(player, amount)? => {
            Err(ILLEGAL_ORDER.into())
        }
        CostTerm::RemoveSourceCounters { cost } => {
            if txn.counter_removal_balance(player, source, cost)? < *cost.amount.minimum() {
                return Err(ILLEGAL_ORDER.into());
            }
            Ok(())
        }
        CostTerm::RemoveChosenCounters { .. } => {
            (!chosen_cost::counter_term_choices(txn, player, term).is_empty())
                .then_some(())
                .ok_or_else(|| ILLEGAL_ORDER.into())
        }
        CostTerm::PlaceCounters { subject, .. } => {
            let payable = match subject {
                CounterPlacementSubject::Source => txn.counter_cost_recipient(player, source, None),
                CounterPlacementSubject::Chosen { filter } => {
                    !txn.counter_cost_choices(player, filter).is_empty()
                }
            };
            payable.then_some(()).ok_or_else(|| ILLEGAL_ORDER.into())
        }
        CostTerm::Loyalty { change } => txn
            .loyalty_after_cost(player, source, change)
            .map(|_| ())
            .map_err(|_| ILLEGAL_ORDER.into()),
        CostTerm::Object {
            cost: ObjectCost::Source { action },
        } => {
            let allowed = match *action {
                // CR 602.2a, 702.49a: a hand card discards or reveals itself.
                ChosenCostAction::Discard | ChosenCostAction::Reveal => {
                    txn.hand_activation_source_payable(player, source)
                }
                ChosenCostAction::EXILE_FROM_GRAVEYARD => {
                    txn.graveyard_activation_source_payable(player, source)
                }
                ChosenCostAction::EXILE_FROM_BATTLEFIELD
                | ChosenCostAction::Sacrifice
                | ChosenCostAction::ReturnToHand => txn
                    .current(source)
                    .is_ok_and(|o| o.present_on_battlefield() && o.controller == player),
                ChosenCostAction::Exile { .. } | ChosenCostAction::Tap => false,
            };
            if !allowed {
                return Err(ILLEGAL_ORDER.into());
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn payment_order_label<'a>(
    terms: impl Iterator<Item = &'a CostTerm>,
    order: &[u8],
) -> Option<String> {
    let action_label = |action, source| match (action, source) {
        (ChosenCostAction::Discard, true) => "Discard this card",
        (ChosenCostAction::Discard, false) => "Discard",
        (ChosenCostAction::Exile { .. }, true) => "Exile this card",
        (ChosenCostAction::Exile { .. }, false) => "Exile",
        (ChosenCostAction::Reveal, true) => "Reveal this card",
        (ChosenCostAction::Reveal, false) => "Reveal",
        (ChosenCostAction::ReturnToHand, true) => "Return this permanent",
        (ChosenCostAction::ReturnToHand, false) => "Return",
        (ChosenCostAction::Sacrifice, true) => "Sacrifice this permanent",
        (ChosenCostAction::Sacrifice, false) => "Sacrifice",
        (ChosenCostAction::Tap, _) => "Tap chosen",
    };
    let labels = terms
        .filter_map(|term| {
            Some(match term {
                CostTerm::Mana { .. } => return None,
                CostTerm::TapSource => "Tap".into(),
                CostTerm::RemovePlayerCounters { amount, .. } => format!("Pay {amount} energy"),
                CostTerm::PayLife { amount } => format!("Pay {amount} life"),
                CostTerm::RemoveSourceCounters { .. } | CostTerm::RemoveChosenCounters { .. } => {
                    "Remove counters".into()
                }
                CostTerm::Loyalty { .. } => "Pay loyalty".into(),
                CostTerm::PlaceCounters { amount, .. } => format!("Put {amount} counters"),
                CostTerm::Object {
                    cost: ObjectCost::Source { action },
                } => action_label(*action, true).into(),
                CostTerm::Object {
                    cost: ObjectCost::Chosen(cost),
                } => action_label(cost.action, false).into(),
            })
        })
        .collect::<Vec<String>>();
    Some(
        order
            .iter()
            .map(|&i| labels.get(i as usize).map(String::as_str))
            .collect::<Option<Vec<_>>>()?
            .join(" → "),
    )
}

/// CR 601.2h: bind the payer's choice before enumerating payment orders.
/// Even a forced kind is bound when the printed cost leaves it open.
#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PaymentBinding {
    pub(super) selected: Vec<ObjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) counter: Option<CounterKind>,
}

impl PaymentBinding {
    pub(super) fn objects(selected: Vec<ObjectId>) -> Self {
        Self {
            selected,
            counter: None,
        }
    }
}

/// CR 601.2h: the exact selected subjects stay private. A choice stores one
/// complete order so a replacement request can replay the entire payment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaymentOrder {
    binding: PaymentBinding,
    order: Option<Vec<u8>>,
}

const ILLEGAL_ORDER: &str = "cost term cannot be paid in this order";

pub(super) fn object_cost_event(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    action: ChosenCostAction,
    source: Option<ObjectId>,
) -> Result<ProposedEvent, String> {
    Ok(match action {
        ChosenCostAction::Discard => ProposedEvent::DiscardCard { object, player },
        ChosenCostAction::Exile { .. } => ProposedEvent::Move {
            object,
            destination: Zone::Exile,
        },
        // CR 400.3: a returned permanent goes to its owner's hand.
        ChosenCostAction::ReturnToHand => ProposedEvent::Move {
            object,
            destination: Zone::Hand {
                owner: txn
                    .state
                    .rules
                    .cards
                    .get(&object.card)
                    .ok_or("missing returned cost card")?
                    .owner,
            },
        },
        ChosenCostAction::Sacrifice => ProposedEvent::Sacrifice { object, player },
        ChosenCostAction::Tap => ProposedEvent::Tap { object },
        // CR 701.20a: shown to every player.
        ChosenCostAction::Reveal => ProposedEvent::RevealFound {
            player,
            objects: vec![object],
            source,
        },
    })
}

pub(super) fn life_cost_event(player: PlayerId, amount: Quantity) -> ProposedEvent {
    ProposedEvent::LoseLife { player, amount }
}

#[derive(Clone)]
pub(super) struct BoundCostTerm {
    player: PlayerId,
    source: ObjectId,
    term: CostTerm,
    selected: Vec<ObjectId>,
    counter: Option<CounterKind>,
}

impl BoundCostTerm {
    /// CR 602.2b, 702.122b. Only this chosen term can qualify the actual taps.
    pub(super) fn bind_contributions(
        &self,
        txn: &RulesTxn,
        cause: &BatchCause,
        events: &mut [OccurrenceResult],
    ) -> Result<(), String> {
        let Some(cost) = self
            .term
            .chosen_object()
            .filter(|c| c.minimum_power.is_some())
        else {
            return Ok(());
        };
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
            || self.source != *source
            || entry.controller != *player
            || entry.source != Some(*source)
            || entry.kind.activated() != Some(*ability)
            || entry.copy_of.is_some()
            || program.cost.chosen() != Some(cost)
            || self.selected.len() != events.len()
        {
            return Err("unbound total power payment".into());
        }
        let label = program.keyword.ok_or("missing contribution label")?;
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
    pub(super) fn player_debit(
        &self,
    ) -> Option<(
        PlayerId,
        ObjectId,
        mtg_contracts::kir::PlayerCounterKind,
        &Quantity,
    )> {
        match &self.term {
            CostTerm::RemovePlayerCounters { counter, amount } => {
                Some((self.player, self.source, *counter, amount))
            }
            _ => None,
        }
    }
    pub(super) fn pays_source_counters(&self) -> bool {
        matches!(
            self.term,
            CostTerm::RemoveSourceCounters { .. } | CostTerm::Loyalty { .. }
        )
    }

    fn group(&self, txn: &RulesTxn) -> Result<EventGroup, String> {
        let player = self.player;
        let source = self.source;
        let proposed = match &self.term {
            CostTerm::TapSource => ProposedEvent::Tap { object: source },
            CostTerm::Object {
                cost: ObjectCost::Source { action },
            } => object_cost_event(txn, player, source, *action, Some(source))?,
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } => {
                return Ok(EventGroup::Simultaneous {
                    occurrences: self
                        .selected
                        .iter()
                        .map(|&o| object_cost_event(txn, player, o, cost.action, Some(source)))
                        .collect::<Result<_, _>>()?,
                });
            }
            CostTerm::RemovePlayerCounters { counter, amount } => {
                ProposedEvent::RemovePlayerCounters {
                    player,
                    counter: *counter,
                    amount: amount.clone(),
                }
            }
            CostTerm::PayLife { amount } => life_cost_event(player, amount.clone()),
            CostTerm::RemoveSourceCounters { cost } => ProposedEvent::PayCounterCost {
                object: source,
                cost: CounterCost::Remove {
                    counters: CounterAmount {
                        counter: cost.kind.clone(),
                        amount: cost.amount.fixed().expect("removal count is bound").clone(),
                    },
                },
            },
            CostTerm::Loyalty { change } => ProposedEvent::PayCounterCost {
                object: source,
                cost: CounterCost::Loyalty {
                    change: change.clone(),
                },
            },
            CostTerm::PlaceCounters {
                subject,
                counter,
                amount,
            } => ProposedEvent::PayCounterCost {
                object: match subject {
                    CounterPlacementSubject::Source => source,
                    CounterPlacementSubject::Chosen { .. } => self.selected[0],
                },
                cost: CounterCost::Place {
                    counters: CounterAmount {
                        counter: counter.clone(),
                        amount: amount.clone(),
                    },
                },
            },
            // CR 601.2h: one event removes the counters from the chosen
            // permanent. With no printed kind, the payer picks one present.
            CostTerm::RemoveChosenCounters {
                counter, amount, ..
            } => {
                let object = *self
                    .selected
                    .first()
                    .ok_or("missing counter cost subject")?;
                let counter = counter
                    .as_ref()
                    .or(self.counter.as_ref())
                    .ok_or(ILLEGAL_ORDER)?
                    .clone();
                ProposedEvent::PayCounterCost {
                    object,
                    cost: CounterCost::Remove {
                        counters: CounterAmount {
                            counter,
                            amount: amount.clone(),
                        },
                    },
                }
            }
            CostTerm::Mana { .. } => unreachable!("mana has a fixed position in payment"),
        };
        Ok(EventGroup::Occurrence { proposed })
    }

    pub(super) fn check(&self, txn: &RulesTxn, group: &EventGroup) -> Result<(), String> {
        if let CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        } = &self.term
        {
            // CR 601.2h: bind the chosen tap predicate before the batch.
            // In each position, the same subject must still be able to tap.
            let payable = if cost.action == ChosenCostAction::Tap {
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
        } else if self.term.chosen_counter_subject().is_some() {
            if !matches!(self.selected.as_slice(), [id] if chosen_cost::counter_term_recipient(txn, self.player, *id, &self.term, self.counter.as_ref()))
            {
                return Err(ILLEGAL_ORDER.into());
            }
        } else {
            txn.check_cost_term(self.player, self.source, &self.term)?;
        }
        if self.group(txn)? != *group {
            return Err("cost term settlement evidence mismatch".into());
        }
        Ok(())
    }
}

/// The rest of the batch is a permutation of the nonmana terms. This value
/// is derived from the invocation, the locked mana allocation and the exact
/// chosen subjects each time it is used.
pub(super) struct BoundPayment {
    player: PlayerId,
    cause: BatchCause,
    fixed: Vec<ProposedEvent>,
    terms: Vec<BoundCostTerm>,
    observed_tap: Option<ObjectId>,
}

impl BoundPayment {
    pub(super) fn new(
        terms: &[CostTerm],
        source: ObjectId,
        player: PlayerId,
        cause: BatchCause,
        fixed: Vec<ProposedEvent>,
        additional_life: Quantity,
        mut binding: PaymentBinding,
    ) -> Self {
        // CR 400.7, 601.2h: a chosen subject is bound before ordering.
        // Every admitted term acts on that incarnation. An action seeking
        // a predecessor's newly created or moved object must reject in KIR.
        let mut terms = terms
            .iter()
            .filter(|t| !matches!(t, CostTerm::Mana { .. }))
            .cloned()
            .collect::<Vec<_>>();
        if additional_life > Quantity::zero() {
            terms.push(CostTerm::PayLife {
                amount: additional_life,
            });
        }
        Self {
            player,
            cause,
            fixed,
            observed_tap: None,
            terms: terms
                .into_iter()
                .map(|term| BoundCostTerm {
                    player,
                    source,
                    selected: if term.chosen_object().is_some()
                        || term.chosen_counter_subject().is_some()
                    {
                        std::mem::take(&mut binding.selected)
                    } else {
                        vec![]
                    },
                    counter: if matches!(term, CostTerm::RemoveChosenCounters { .. }) {
                        binding.counter.take()
                    } else {
                        None
                    },
                    term,
                })
                .collect(),
        }
    }

    /// CR 106.12a: production after payment uses the source's facts
    /// at its tap. Orders that change those retained facts are distinct.
    pub(super) fn observing_tap(mut self, source: ObjectId) -> Self {
        self.observed_tap = Some(source);
        self
    }

    pub(super) fn settle(
        &self,
        txn: &mut RulesTxn,
        order: &[u8],
    ) -> Result<Vec<OccurrenceResult>, String> {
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
            children.push(term.group(txn)?);
            proof.push(Some(term.clone()));
        }
        if children.is_empty() {
            return Ok(vec![]);
        }
        Ok(txn
            .commit_ordered_payment_batch(self.cause.clone(), children, &proof)?
            .occurrences)
    }

    pub(super) fn orders(&self, txn: &RulesTxn) -> Vec<Vec<u8>> {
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
        // A cast admits at most one spell term and one graveyard term.
        // Activations admit at most six nonmana terms (two with energy). A Phyrexian
        // payment combines its symbols into at most one additional term.
        debug_assert!(self.terms.len() < u8::BITS as usize);
        let mut permutations_in_order = vec![];
        permutations(
            &mut vec![],
            (1 << self.terms.len()) - 1,
            &mut permutations_in_order,
        );
        if permutations_in_order.len() == 1 {
            return permutations_in_order;
        }

        let mut representatives = vec![];
        let mut proved = vec![];
        for order in permutations_in_order {
            let mut fork = txn.fork();
            fork.in_rule_step = true;
            fork.trace = TraceEvidence::new(TraceMode::Off);
            fork.actual_journal = None;
            fork.replacement_answers = Arc::from([]);
            match self.settle(&mut fork, &order) {
                Ok(occurrences) => {
                    let history = std::mem::replace(
                        &mut fork.rules_mut().history,
                        txn.state.rules.history.clone(),
                    );
                    // Evidence bytes vary with the order of otherwise equal
                    // occurrences. The fork already checked the capacity,
                    // so that trace accounting is not a payment outcome.
                    fork.rules_mut().retained_auxiliary_charge =
                        txn.state.rules.retained_auxiliary_charge;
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
                Err(error)
                    if error == ILLEGAL_ORDER
                        && fork.replacement_request.is_none()
                        && fork.state.rules.typed_fault.is_none() =>
                {
                    continue;
                }
                // No equivalence proof when replacement settlement is waiting
                // for a choice or a capacity bound prevents us checking it.
                Err(_) => {}
            }
            representatives.push(order);
        }
        representatives
    }

    pub(super) fn decision(&self, txn: &RulesTxn, orders: Vec<Vec<u8>>) -> Decision<Rules> {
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

struct OrderOutcome {
    state: RulesState,
    history: HistoryLedger,
    occurrences: Vec<OccurrenceResult>,
}

impl OrderOutcome {
    fn equivalent(&self, other: &Self, observed_tap: Option<ObjectId>) -> bool {
        // Pending triggers (including their captures and witness lineage)
        // belong to the post-state. Only actual occurrence order is erased.
        let base = self.state.history.records.len();
        self.state == other.state
            && self.history.combat == other.history.combat
            && self.history.records[..base] == other.history.records[..base]
            && same_members(
                &self.history.records[base..],
                &other.history.records[base..],
                |a, b| {
                    let same_id = match (&a.id, &b.id) {
                        (HistoryId::Actual(a), HistoryId::Actual(b))
                        | (HistoryId::Declaration(a), HistoryId::Declaration(b)) => {
                            a.occurrence.batch == b.occurrence.batch
                        }
                        _ => a.id == b.id,
                    };
                    same_id
                        && a.turn == b.turn
                        && a.combat == b.combat
                        && a.player == b.player
                        && a.fact == b.fact
                },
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

impl RulesTxn {
    #[inline]
    fn stack_activation_payment(
        &self,
        cast: &Casting,
        binding: &PaymentBinding,
    ) -> Result<Option<BoundPayment>, String> {
        stack_activation_payment(self, cast, binding)
    }

    #[inline]
    fn complete_stack_payment(
        &mut self,
        cast: &Casting,
        payment: &BoundPayment,
        order: &[u8],
    ) -> Result<AnnouncementPayment, String> {
        complete_stack_payment(self, cast, payment, order)
    }

    #[cfg(any(test, feature = "testkit"))]
    #[inline]
    pub(crate) fn pay_announcement_costs(
        &mut self,
        cast: &Casting,
        binding: &PaymentBinding,
    ) -> Result<AnnouncementPayment, String> {
        pay_announcement_costs(self, cast, binding)
    }

    #[inline]
    pub(super) fn start_stack_payment(
        &mut self,
        cast: Casting,
        binding: &PaymentBinding,
    ) -> Result<(), String> {
        start_stack_payment(self, cast, binding)
    }

    #[inline]
    fn stack_payment(
        &self,
        cast: &Casting,
        binding: &PaymentBinding,
    ) -> Result<Option<BoundPayment>, String> {
        stack_payment(self, cast, binding)
    }

    #[inline]
    pub(super) fn payment_order_decision(
        &self,
        cast: &Casting,
        order: &PaymentOrder,
    ) -> Result<Option<Decision<Rules>>, String> {
        payment_order_decision(self, cast, order)
    }

    #[inline]
    pub(super) fn validate_payment_order(
        &self,
        cast: &Casting,
        selection: &PaymentOrder,
    ) -> Result<(), String> {
        validate_payment_order(self, cast, selection)
    }

    /// CR 800.4a: a departure can remove a bound subject or a continuous
    /// effect that made two payment orders distinct.
    #[inline]
    pub(super) fn revalidate_payment_order_departure(&mut self) -> Result<(), String> {
        revalidate_payment_order_departure(self)
    }

    #[inline]
    pub(super) fn payment_order_step(
        &mut self,
        cast: Casting,
        selection: PaymentOrder,
    ) -> Result<(), String> {
        payment_order_step(self, cast, selection)
    }
}

fn stack_activation_payment(
    txn: &RulesTxn,
    cast: &Casting,
    binding: &PaymentBinding,
) -> Result<Option<BoundPayment>, String> {
    let stack = txn.top()?;
    let StackKind::Activated { ability, .. } = stack.kind else {
        return Err("activation payment requires a stack ability".into());
    };
    // CR 601.2f, 602.2b: an X count pays the announced X.
    let terms = txn
        .stack_cost_terms(stack)
        .ok_or("missing activation terms")?
        .locked(stack.x.as_ref())?;
    let player = stack.controller;
    let source = stack.source_id()?;
    if stack.id != cast.stack_id || stack.paid.is_some() || cast.origin.is_spell() {
        return Err("activation payment binding invariant".into());
    }
    txn.validate_cost_lock(stack)?;
    let announcement = stack.counter_removal.as_ref();
    if terms.chosen_counter_removal().is_some() != announcement.is_some()
        || announcement.is_some_and(|removal| removal.paid.is_some())
    {
        return Err("counter removal payment binding invariant".into());
    }
    let Ok(terms) = bind_counter_removal_terms(
        txn,
        player,
        source,
        &terms,
        announcement.map(|removal| &removal.count),
    ) else {
        return Ok(None);
    };
    let cost = txn.mana_due(stack, cast)?;
    let life = payments::phyrexian_life(&stack.hybrid_colors);
    if !txn.can_pay_life(player, &life)?
        || !txn.can_pay_announced(stack, &cost)?
        || txn
            .check_activation_source_terms(player, source, &terms)
            .is_err()
    {
        return Ok(None);
    }
    txn.check_sacrifice_payment(stack, cast)?;
    let counter_term = terms
        .0
        .iter()
        .find(|term| term.chosen_counter_subject().is_some());
    if binding.counter.is_some()
        != matches!(
            counter_term,
            Some(CostTerm::RemoveChosenCounters { counter: None, .. })
        )
    {
        return Err("activation payment counter kind invariant".into());
    }
    let selected = binding.selected.as_slice();
    let subjects = match terms.chosen() {
        Some(chosen) if chosen.action == ChosenCostAction::Sacrifice && selected.is_empty() => {
            cast.sacrifices.as_slice()
        }
        Some(_) if cast.sacrifices.is_empty() => selected,
        None if selected.is_empty() || counter_term.is_some() => selected,
        _ => return Err("activation payment subject invariant".into()),
    };
    if let Some(term) = counter_term
        && !matches!(subjects, [id] if chosen_cost::counter_term_recipient(txn, player, *id, term, binding.counter.as_ref()))
    {
        return Ok(None);
    }
    if let Some(chosen) = terms.chosen() {
        // Reserve the source for its symbol even if the written tap
        // would otherwise accept it before the symbol is attempted.
        if chosen.action == ChosenCostAction::Tap
            && terms.taps_source()
            && subjects.contains(&source)
        {
            return Err("activation's source cannot pay two tap costs".into());
        }
        if !txn.chosen_cost_payable(player, source, chosen, terms.taps_source(), subjects)? {
            return Err("chosen-object cost is not payable".into());
        }
    }
    let spending = cast
        .spending
        .clone()
        .ok_or("missing explicit activation mana allocation")?;
    let restricted = cast.spending_restricted.clone();
    txn.validate_announced_allocation(stack, &cost, &spending, &restricted)?;
    let mana = (cost != zero_mana_cost()).then_some(ProposedEvent::PayManaSelected {
        player,
        cost,
        spending,
        restricted,
    });
    Ok(Some(BoundPayment::new(
        &terms.0,
        source,
        player,
        BatchCause::AbilityActivation {
            stack_id: stack.id,
            player,
            source,
            decision_id: txn.state.rules.revision,
            ability,
        },
        mana.into_iter().collect(),
        life,
        PaymentBinding {
            selected: subjects.to_vec(),
            counter: binding.counter.clone(),
        },
    )))
}
fn complete_stack_payment(
    txn: &mut RulesTxn,
    cast: &Casting,
    payment: &BoundPayment,
    order: &[u8],
) -> Result<AnnouncementPayment, String> {
    let stack = txn.top()?.clone();
    let riders = txn.cast_spending_riders(&stack, cast)?;
    let chosen = payment
        .terms
        .iter()
        .find_map(|term| term.term.chosen_object().map(|cost| (term, cost)));
    // Capture the same layered facts used to bind the cohort, before
    // a source tap can affect them. Departures retain positional facts.
    let tap_facts = match chosen {
        Some((term, cost))
            if cost.action == ChosenCostAction::Tap && cost.minimum_power.is_none() =>
        {
            term.selected
                .iter()
                .map(|&id| txn.object_before(id))
                .collect::<Result<Vec<_>, _>>()?
        }
        _ => vec![],
    };
    let attacks = match chosen {
        Some((term, _)) => txn.chosen_cost_attacks(&term.selected),
        None => vec![],
    };
    // CR 601.2h, 602.2b, 701.21a, 702.51a. Retain the battlefield
    // incarnation only for costs that can use it. Improvise also taps
    // permanents, but never names them as convoking creatures.
    let convokers = match cast.tap_payment.as_deref() {
        Some(taps) if !taps.is_empty() && txn.stack_definition(&stack)?.convoke => taps
            .iter()
            .map(|&(object, _)| object)
            .collect::<BTreeSet<_>>(),
        _ => BTreeSet::new(),
    };
    let sacrifices = payment.terms.iter().any(|bound| match &bound.term {
        CostTerm::Object {
            cost: ObjectCost::Source { action },
        } => *action == ChosenCostAction::Sacrifice,
        CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        } => cost.action == ChosenCostAction::Sacrifice,
        _ => false,
    });
    let before = (!convokers.is_empty() || sacrifices).then(|| txn.pre_event());
    let occurrences = payment.settle(txn, order)?;
    if let Some(before) = before {
        let mut receipt = StackPaymentReceipt::default();
        for paid in &occurrences {
            let (object, rows) = match paid.proposed {
                ProposedEvent::Tap { object }
                    if paid.actual.tapped == Some(true) && convokers.contains(&object) =>
                {
                    (object, &mut receipt.convoked_by)
                }
                ProposedEvent::Sacrifice { object, .. }
                    if matches!(paid.actual.action, Some(ZoneAction::Sacrifice { .. })) =>
                {
                    (object, &mut receipt.sacrificed)
                }
                _ => continue,
            };
            // CR 400.7, 708.2a. Use public names before the move so even a
            // token can be named later. Never read a hidden printing.
            let names = before.object_names(before.current(object)?)?;
            rows.push(PaidPermanent {
                object,
                handles: before.issued_object_handles(object),
                name: (!names.is_empty()).then(|| names.join(" // ")),
            });
        }
        if !receipt.convoked_by.is_empty() || !receipt.sacrificed.is_empty() {
            txn.rules_mut()
                .stack
                .last_mut()
                .ok_or("missing paid invocation")?
                .paid_costs = Some(Box::new(receipt));
        }
    }
    if let Some(removal) = &stack.counter_removal
        && removal.count > Quantity::zero()
    {
        let cost = txn
            .stack_cost_terms(&stack)
            .and_then(ActivationCost::chosen_counter_removal)
            .ok_or("missing checked counter removal")?;
        let (_, fact) = paid_counter_removal(
            stack.source_id()?,
            stack.controller,
            cost,
            &removal.count,
            &occurrences,
        )?;
        txn.rules_mut()
            .stack
            .last_mut()
            .and_then(|entry| entry.counter_removal.as_mut())
            .ok_or("missing counter removal announcement")?
            .paid = Some(fact.clone());
    }
    if let Some((chosen, _)) = chosen {
        let mut receipts = vec![];
        if payment.terms.iter().any(|t| t.term == CostTerm::TapSource) {
            let source = stack.source_id()?;
            receipts.extend(
                occurrences
                    .iter()
                    .filter(
                        |o| matches!(o.proposed, ProposedEvent::Tap { object } if object == source),
                    )
                    .cloned(),
            );
        }
        for subject in &chosen.selected {
            receipts.extend(
                occurrences
                    .iter()
                    .filter(|o| match o.proposed {
                        ProposedEvent::Tap { object }
                        | ProposedEvent::Sacrifice { object, .. }
                        | ProposedEvent::DiscardCard { object, .. }
                        | ProposedEvent::Move { object, .. } => object == *subject,
                        ProposedEvent::RevealFound { ref objects, .. } => objects == &[*subject],
                        _ => false,
                    })
                    .cloned(),
            );
        }
        txn.record_chosen_payment(receipts, tap_facts, &attacks)?;
    }
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing paid invocation")?
        .paid = Some(stack.total_cost.clone());
    let bound = chosen_cost::payment_reads(txn, txn.top()?)?;
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing paid invocation")?
        .bound = bound;
    match stack.kind {
        StackKind::Activated { ability, .. } => {
            txn.record_ability_activated(stack.id, stack.source_id()?, stack.controller, ability)?;
        }
        StackKind::Spell => txn.finish_paid_cast(&stack, cast, riders)?,
        _ => return Err("stack payment completion invariant".into()),
    }
    Ok(AnnouncementPayment::Completed(AnnouncementCompleted {
        stack_id: stack.id,
        controller: stack.controller,
    }))
}
/// CR 118.3, 601.2h: a positive payment records the before-fact from the
/// same actual removal that settled its bound source and amount.
pub(super) fn paid_counter_removal<'a>(
    source: ObjectId,
    controller: PlayerId,
    cost: &RemoveCounterCost,
    count: &Quantity,
    occurrences: &'a [OccurrenceResult],
) -> Result<(&'a OccurrenceId, &'a ObjectBefore), String> {
    let holder = CounterHolder::Object {
        object: source,
        controller,
    };
    for occurrence in occurrences {
        let ProposedEvent::PayCounterCost {
            object,
            cost: CounterCost::Remove { counters },
        } = &occurrence.proposed
        else {
            continue;
        };
        if *object != source || counters.counter != cost.kind || &counters.amount != count {
            continue;
        }
        let fact = occurrence
            .before
            .objects
            .iter()
            .find(|fact| fact.object == source)
            .ok_or("missing paid counter source facts")?;
        let [change] = occurrence.counter_changes.as_slice() else {
            return Err("missing exact paid counter change".into());
        };
        let mut expected = fact.counter_balance(Some(&cost.kind));
        let previous = expected.clone();
        expected.subtract(count);
        if change.holder != holder
            || change.counter != cost.kind
            || change.previous != previous
            || change.current != expected
        {
            return Err("paid counter removal differs from the bound count".into());
        }
        return Ok((&occurrence.id, fact));
    }
    Err("missing paid counter removal occurrence".into())
}

#[cfg(any(test, feature = "testkit"))]
fn pay_announcement_costs(
    txn: &mut RulesTxn,
    cast: &Casting,
    binding: &PaymentBinding,
) -> Result<AnnouncementPayment, String> {
    let Some(payment) = txn.stack_payment(cast, binding)? else {
        return Ok(AnnouncementPayment::Unpayable);
    };
    let orders = payment.orders(txn);
    let [order] = orders.as_slice() else {
        return Err("payment requires one legal cost order".into());
    };
    txn.complete_stack_payment(cast, &payment, order)
}
fn start_stack_payment(
    txn: &mut RulesTxn,
    cast: Casting,
    binding: &PaymentBinding,
) -> Result<(), String> {
    let result = if let Some(payment) = txn.stack_payment(&cast, binding)? {
        let orders = payment.orders(txn);
        match orders.as_slice() {
            [] => AnnouncementPayment::Unpayable,
            [order] => txn.complete_stack_payment(&cast, &payment, order)?,
            _ => {
                txn.rules_mut().frame = Frame::Payment {
                    cast,
                    order: Some(PaymentOrder {
                        binding: binding.clone(),
                        order: None,
                    }),
                };
                return Ok(());
            }
        }
    } else {
        AnnouncementPayment::Unpayable
    };
    txn.finish_announcement_payment(cast, result)
}
fn stack_payment(
    txn: &RulesTxn,
    cast: &Casting,
    binding: &PaymentBinding,
) -> Result<Option<BoundPayment>, String> {
    if cast.origin.is_spell() {
        if binding.counter.is_some() {
            return Err("unexpected counter kind in spell payment".into());
        }
        txn.stack_spell_payment(cast, &binding.selected)
    } else {
        txn.stack_activation_payment(cast, binding)
    }
}
fn payment_order_decision(
    txn: &RulesTxn,
    cast: &Casting,
    order: &PaymentOrder,
) -> Result<Option<Decision<Rules>>, String> {
    if order.order.is_some() {
        return Ok(None);
    }
    let payment = txn
        .stack_payment(cast, &order.binding)?
        .ok_or("unpayable ordered payment")?;
    Ok(Some(payment.decision(txn, payment.orders(txn))))
}
fn validate_payment_order(
    txn: &RulesTxn,
    cast: &Casting,
    selection: &PaymentOrder,
) -> Result<(), String> {
    let payment = txn
        .stack_payment(cast, &selection.binding)?
        .ok_or("unpayable snapshot payment order")?;
    validate_order_representative(&payment.orders(txn), selection.order.as_deref())
}
fn revalidate_payment_order_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::Payment {
        cast,
        order: Some(selection),
    } = &txn.state.rules.frame
    else {
        return Ok(());
    };
    let orders = txn
        .stack_payment(cast, &selection.binding)
        .ok()
        .flatten()
        .map_or_else(Vec::new, |payment| payment.orders(txn));
    let cast = cast.clone();
    if orders.is_empty() {
        let undo = cast.undo_mana;
        return txn.reverse_cast(cast, "departure made costs unpayable", undo);
    }
    let mut selection = selection.clone();
    if refresh_order(&orders, &mut selection.order) {
        let rules = txn.rules_mut();
        rules.pending = None;
        rules.frame = Frame::Payment {
            cast,
            order: Some(selection),
        };
    }
    Ok(())
}
fn payment_order_step(
    txn: &mut RulesTxn,
    cast: Casting,
    mut selection: PaymentOrder,
) -> Result<(), String> {
    let payment = txn
        .stack_payment(&cast, &selection.binding)?
        .ok_or("unpayable ordered payment")?;
    if let Some(order) = &selection.order {
        let completed = txn.complete_stack_payment(&cast, &payment, order)?;
        return txn.finish_announcement_payment(cast, completed);
    }
    let input = txn.rules_mut().pending.take().ok_or("missing cost order")?;
    let Candidate::CostTerm { order } = input.one()? else {
        return Err("expected cost order".into());
    };
    validate_order_representative(&payment.orders(txn), Some(order))?;
    selection.order = Some(order.clone());
    txn.rules_mut().frame = Frame::Payment {
        cast,
        order: Some(selection),
    };
    Ok(())
}

pub(super) fn validate_order_representative(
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
pub(super) fn refresh_order(orders: &[Vec<u8>], selected: &mut Option<Vec<u8>>) -> bool {
    if validate_order_representative(orders, selected.as_deref()).is_ok() {
        return false;
    }
    *selected = match orders {
        [only] => Some(only.clone()),
        _ => None,
    };
    true
}
