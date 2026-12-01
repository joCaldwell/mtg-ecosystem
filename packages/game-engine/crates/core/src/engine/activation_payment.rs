//! CR 601.2h, 602.2b, 605.3: check and settle complete activation payments.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use chosen_cost::valid_selection_prefix;
use history_query::{HistoryId, HistoryLedger};
use payments::{AnnouncementCompleted, AnnouncementPayment};

impl RulesTxn {
    pub(super) fn activation_order_label(&self, order: &[u8]) -> Option<String> {
        let terms = match &self.state.rules.frame {
            Frame::ManaAbility { activation } => &activation.ability.costs,
            Frame::Payment { .. } => self.stack_cost_terms(self.top().ok()?)?,
            _ => return None,
        };
        let action_label = |action, source| match (action, source) {
            (ChosenCostAction::Discard, true) => "Discard this card",
            (ChosenCostAction::Discard, false) => "Discard the chosen cards",
            (ChosenCostAction::ExileFromGraveyard, true) => "Exile this card",
            (ChosenCostAction::ExileFromGraveyard, false) => "Exile the chosen cards",
            (ChosenCostAction::Sacrifice, true) => "Sacrifice this permanent",
            (ChosenCostAction::Sacrifice, false) => "Sacrifice the chosen permanents",
            (ChosenCostAction::Tap, _) => "Tap the chosen permanents",
        };
        let mut labels = terms
            .0
            .iter()
            .filter_map(|term| {
                Some(match term {
                    CostTerm::Mana { .. } => return None,
                    CostTerm::TapSource => "Tap this permanent".into(),
                    CostTerm::PayLife { amount } => format!("Pay {amount} life"),
                    CostTerm::RemoveSourceCounters { .. } => {
                        "Remove counters from this permanent".into()
                    }
                    CostTerm::Loyalty { .. } => "Pay loyalty".into(),
                    CostTerm::Object {
                        cost: ObjectCost::Source { action },
                    } => action_label(*action, true).into(),
                    CostTerm::Object {
                        cost: ObjectCost::Chosen(cost),
                    } => action_label(cost.action, false).into(),
                })
            })
            .collect::<Vec<String>>();
        if matches!(self.state.rules.frame, Frame::Payment { .. }) {
            let life = payments::phyrexian_life(&self.top().ok()?.hybrid_colors);
            if life > Quantity::zero() {
                labels.push(format!("Pay {life} life"));
            }
        }
        Some(
            order
                .iter()
                .map(|&i| labels.get(i as usize).map(String::as_str))
                .collect::<Option<Vec<_>>>()?
                .join(", then "),
        )
    }

    pub(super) fn check_activation_source_terms(
        &self,
        player: PlayerId,
        source: ObjectId,
        terms: &ActivationCost,
    ) -> Result<(), String> {
        for term in &terms.0 {
            self.check_cost_term(player, source, term)?;
        }
        Ok(())
    }

    fn check_cost_term(
        &self,
        player: PlayerId,
        source: ObjectId,
        term: &CostTerm,
    ) -> Result<(), String> {
        match term {
            CostTerm::TapSource if !self.source_tap_payable(player, source)? => {
                Err(ILLEGAL_ORDER.into())
            }
            CostTerm::PayLife { amount }
                if !self.state.rules.players[player.0 as usize].can_pay_life(amount) =>
            {
                Err(ILLEGAL_ORDER.into())
            }
            CostTerm::RemoveSourceCounters { cost } => {
                let object = self.current(source).map_err(|_| ILLEGAL_ORDER)?;
                if !object.present_on_battlefield()
                    || object.controller != player
                    || object.counter_count(&cost.kind) < cost.amount
                {
                    return Err(ILLEGAL_ORDER.into());
                }
                Ok(())
            }
            CostTerm::Loyalty { change } => self
                .loyalty_after_cost(player, source, change)
                .map(|_| ())
                .map_err(|_| ILLEGAL_ORDER.into()),
            CostTerm::Object {
                cost: ObjectCost::Source { action },
            } => {
                let allowed = match action {
                    ChosenCostAction::Discard => {
                        self.hand_activation_source_payable(player, source)
                    }
                    ChosenCostAction::ExileFromGraveyard => {
                        self.graveyard_activation_source_payable(player, source)
                    }
                    ChosenCostAction::Sacrifice => self
                        .current(source)
                        .is_ok_and(|o| o.present_on_battlefield() && o.controller == player),
                    ChosenCostAction::Tap => false,
                };
                if !allowed {
                    return Err(ILLEGAL_ORDER.into());
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

/// CR 601.2h: the exact selected subjects stay private. A choice stores one
/// complete order so a replacement request can replay the entire payment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivationOrder {
    selected: Vec<ObjectId>,
    order: Option<Vec<u8>>,
}

const ILLEGAL_ORDER: &str = "activation term cannot be paid in this order";

pub(super) fn object_cost_event(
    player: PlayerId,
    object: ObjectId,
    action: ChosenCostAction,
) -> ProposedEvent {
    match action {
        ChosenCostAction::Discard => ProposedEvent::DiscardCard { object, player },
        ChosenCostAction::ExileFromGraveyard => ProposedEvent::Move {
            object,
            destination: Zone::Exile,
        },
        ChosenCostAction::Sacrifice => ProposedEvent::Sacrifice { object, player },
        ChosenCostAction::Tap => ProposedEvent::Tap { object },
    }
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
}

impl BoundCostTerm {
    pub(super) fn pays_counters(&self) -> bool {
        matches!(
            self.term,
            CostTerm::RemoveSourceCounters { .. } | CostTerm::Loyalty { .. }
        )
    }

    fn group(&self) -> EventGroup {
        let player = self.player;
        let source = self.source;
        let proposed = match &self.term {
            CostTerm::TapSource => ProposedEvent::Tap { object: source },
            CostTerm::Object {
                cost: ObjectCost::Source { action },
            } => object_cost_event(player, source, *action),
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } => {
                return EventGroup::Simultaneous {
                    occurrences: self
                        .selected
                        .iter()
                        .map(|&o| object_cost_event(player, o, cost.action))
                        .collect(),
                };
            }
            CostTerm::PayLife { amount } => life_cost_event(player, amount.clone()),
            CostTerm::RemoveSourceCounters { cost } => ProposedEvent::PayCounterCost {
                object: source,
                cost: CounterCost::Remove {
                    counters: CounterAmount {
                        counter: cost.kind.clone(),
                        amount: cost.amount.clone(),
                    },
                },
            },
            CostTerm::Loyalty { change } => ProposedEvent::PayCounterCost {
                object: source,
                cost: CounterCost::Loyalty {
                    change: change.clone(),
                },
            },
            CostTerm::Mana { .. } => unreachable!("mana has a fixed position in payment"),
        };
        EventGroup::Occurrence { proposed }
    }

    pub(super) fn check(&self, txn: &RulesTxn, group: &EventGroup) -> Result<(), String> {
        if let CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        } = &self.term
        {
            let eligible = txn.eligible_cost_objects(self.player, self.source, cost, false)?;
            let payable = if let Some(minimum) = cost.minimum_power {
                txn.crew_choices(&eligible, &self.selected, minimum)?.1
            } else {
                u32::try_from(self.selected.len()) == Ok(cost.count)
                    && valid_selection_prefix(&self.selected, &eligible)
            };
            if !payable {
                return Err(ILLEGAL_ORDER.into());
            }
        } else {
            txn.check_cost_term(self.player, self.source, &self.term)?;
        }
        if self.group() != *group {
            return Err("activation term settlement evidence mismatch".into());
        }
        Ok(())
    }
}

/// The rest of the batch is a permutation of the nonmana terms. This value
/// is derived from the invocation, the locked mana allocation and the exact
/// chosen subjects each time it is used.
pub(super) struct ActivationPayment {
    player: PlayerId,
    cause: BatchCause,
    mana: Option<ProposedEvent>,
    terms: Vec<BoundCostTerm>,
}

impl ActivationPayment {
    pub(super) fn new(
        terms: &ActivationCost,
        source: ObjectId,
        player: PlayerId,
        cause: BatchCause,
        mana: Option<ProposedEvent>,
        additional_life: Quantity,
        selected: &[ObjectId],
    ) -> Self {
        // CR 400.7, 601.2h: a chosen subject is bound before ordering.
        // Every admitted term acts on that incarnation. An action seeking
        // a predecessor's newly created or moved object must reject in KIR.
        let mut terms = terms
            .0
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
            mana,
            terms: terms
                .into_iter()
                .map(|term| BoundCostTerm {
                    player,
                    source,
                    selected: if matches!(
                        term,
                        CostTerm::Object {
                            cost: ObjectCost::Chosen(_)
                        }
                    ) {
                        selected.to_vec()
                    } else {
                        vec![]
                    },
                    term,
                })
                .collect(),
        }
    }

    pub(super) fn settle(
        &self,
        txn: &mut RulesTxn,
        order: &[u8],
    ) -> Result<Vec<OccurrenceResult>, String> {
        let mut children = vec![];
        let mut proof = vec![];
        if let Some(proposed) = &self.mana {
            children.push(EventGroup::Occurrence {
                proposed: proposed.clone(),
            });
            proof.push(None);
        }
        for &index in order {
            let term = &self.terms[index as usize];
            children.push(term.group());
            proof.push(Some(term.clone()));
        }
        if children.is_empty() {
            return Ok(vec![]);
        }
        Ok(txn
            .commit_activation_payment_batch(self.cause.clone(), children, &proof)?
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
        // The contract admits one term per slot. A symbolic life payment
        // adds at most one slot and cannot co-occur with a printed life term.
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
                        .any(|prior: &OrderOutcome| prior.equivalent(&outcome))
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
    fn equivalent(&self, other: &Self) -> bool {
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
    fn stack_activation_payment(
        &self,
        cast: &Casting,
        selected: &[ObjectId],
    ) -> Result<Option<ActivationPayment>, String> {
        let stack = self.top()?;
        let StackKind::Activated { ability, .. } = stack.kind else {
            return Err("activation payment requires a stack ability".into());
        };
        let terms = self
            .stack_cost_terms(stack)
            .ok_or("missing activation terms")?;
        let player = stack.controller;
        let source = stack.source_id()?;
        if stack.id != cast.stack_id || stack.paid.is_some() || cast.origin.is_spell() {
            return Err("activation payment binding invariant".into());
        }
        self.validate_cost_lock(stack)?;
        let cost = self.mana_due(stack, cast)?;
        let life = payments::phyrexian_life(&stack.hybrid_colors);
        if !self.state.rules.players[player.0 as usize].can_pay_life(&life)
            || !self.can_pay_announced(stack, &cost)?
            || self
                .check_activation_source_terms(player, source, terms)
                .is_err()
        {
            return Ok(None);
        }
        self.check_sacrifice_payment(stack, cast)?;
        let subjects = match terms.chosen() {
            Some(chosen) if chosen.action == ChosenCostAction::Sacrifice && selected.is_empty() => {
                &cast.sacrifices
            }
            Some(_) if cast.sacrifices.is_empty() => selected,
            None if selected.is_empty() => selected,
            _ => return Err("activation payment subject invariant".into()),
        };
        if let Some(chosen) = terms.chosen() {
            // Reserve the source for its symbol even if the written tap
            // would otherwise accept it before the symbol is attempted.
            if chosen.action == ChosenCostAction::Tap
                && terms.taps_source()
                && subjects.contains(&source)
            {
                return Err("activation's source cannot pay two tap costs".into());
            }
            self.chosen_cost_events(player, source, chosen, subjects)?;
        }
        let spending = cast
            .spending
            .clone()
            .ok_or("missing explicit activation mana allocation")?;
        let restricted = cast.spending_restricted.clone();
        self.validate_announced_allocation(stack, &cost, &spending, &restricted)?;
        let mana = (cost != zero_mana_cost()).then_some(ProposedEvent::PayManaSelected {
            player,
            cost,
            spending,
            restricted,
        });
        Ok(Some(ActivationPayment::new(
            terms,
            source,
            player,
            BatchCause::AbilityActivation {
                stack_id: stack.id,
                player,
                source,
                decision_id: self.state.rules.revision,
                ability,
            },
            mana,
            life,
            subjects,
        )))
    }

    fn complete_activation_payment(
        &mut self,
        payment: &ActivationPayment,
        order: &[u8],
    ) -> Result<AnnouncementPayment, String> {
        let stack = self.top()?.clone();
        let occurrences = payment.settle(self, order)?;
        if let Some(chosen) = payment.terms.iter().find(|term| {
            matches!(
                term.term,
                CostTerm::Object {
                    cost: ObjectCost::Chosen(_)
                }
            )
        }) {
            let CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } = &chosen.term
            else {
                unreachable!()
            };
            if cost.action == ChosenCostAction::Sacrifice {
                let entry = self
                    .rules_mut()
                    .stack
                    .last_mut()
                    .ok_or("missing sacrifice invocation")?;
                if let [object] = chosen.selected.as_slice() {
                    let fact = occurrences.iter()
                        .filter(|o| matches!(o.proposed, ProposedEvent::Sacrifice { object: id, .. } if id == *object))
                        .find_map(|o| o.before.objects.iter().find(|fact| fact.object == *object))
                        .ok_or("missing sacrifice departure facts")?;
                    entry.sacrificed = Some(fact.clone());
                } else {
                    entry.sacrificed_set = chosen.selected.clone();
                }
            } else {
                let mut receipts = vec![];
                if payment.terms.iter().any(|t| t.term == CostTerm::TapSource) {
                    let source = stack.source_id()?;
                    receipts.extend(occurrences.iter().filter(|o| {
                        matches!(o.proposed, ProposedEvent::Tap { object } if object == source)
                    }).cloned());
                }
                for subject in &chosen.selected {
                    receipts.extend(
                        occurrences
                            .iter()
                            .filter(|o| match o.proposed {
                                ProposedEvent::Tap { object }
                                | ProposedEvent::DiscardCard { object, .. }
                                | ProposedEvent::Move { object, .. } => object == *subject,
                                _ => false,
                            })
                            .cloned(),
                    );
                }
                self.record_chosen_payment(receipts)?;
            }
        }
        self.rules_mut()
            .stack
            .last_mut()
            .ok_or("missing paid invocation")?
            .paid = Some(stack.total_cost.clone());
        let StackKind::Activated { ability, .. } = stack.kind else {
            return Err("activation payment completion invariant".into());
        };
        self.record_ability_activated(stack.id, stack.source_id()?, stack.controller, ability)?;
        Ok(AnnouncementPayment::Completed(AnnouncementCompleted {
            stack_id: stack.id,
            controller: stack.controller,
        }))
    }

    pub(super) fn pay_fixed_activation(
        &mut self,
        cast: &Casting,
        selected: &[ObjectId],
    ) -> Result<AnnouncementPayment, String> {
        let Some(payment) = self.stack_activation_payment(cast, selected)? else {
            return Ok(AnnouncementPayment::Unpayable);
        };
        let orders = payment.orders(self);
        let [order] = orders.as_slice() else {
            return Err("activation requires a cost order choice".into());
        };
        self.complete_activation_payment(&payment, order)
    }

    pub(super) fn start_activation_payment(
        &mut self,
        cast: Casting,
        selected: &[ObjectId],
    ) -> Result<(), String> {
        let Some(payment) = self.stack_activation_payment(&cast, selected)? else {
            let undo = cast.undo_mana;
            self.reverse_cast(cast, "activation costs no longer payable", undo)?;
            return Ok(self.stabilize()?);
        };
        let orders = payment.orders(self);
        match orders.as_slice() {
            [] => {
                let undo = cast.undo_mana;
                self.reverse_cast(cast, "no legal activation payment order", undo)?;
                return Ok(self.stabilize()?);
            }
            [order] => self.complete_activation_payment(&payment, order)?,
            _ => {
                self.rules_mut().frame = Frame::Payment {
                    cast,
                    activation: Some(ActivationOrder {
                        selected: selected.to_vec(),
                        order: None,
                    }),
                };
                return Ok(());
            }
        };
        self.rules_mut().priority = payment.player;
        self.rules_mut().frame = Frame::Priority;
        Ok(self.stabilize()?)
    }

    pub(super) fn activation_order_decision(
        &self,
        cast: &Casting,
        order: &ActivationOrder,
    ) -> Result<Option<Decision<Rules>>, String> {
        if order.order.is_some() {
            return Ok(None);
        }
        let payment = self
            .stack_activation_payment(cast, &order.selected)?
            .ok_or("unpayable ordered activation")?;
        Ok(Some(payment.decision(self, payment.orders(self))))
    }

    pub(super) fn validate_activation_order(
        &self,
        cast: &Casting,
        selection: &ActivationOrder,
    ) -> Result<(), String> {
        let payment = self
            .stack_activation_payment(cast, &selection.selected)?
            .ok_or("unpayable snapshot activation order")?;
        validate_order_representative(&payment.orders(self), selection.order.as_deref())
    }

    /// CR 800.4a: a departure can remove a bound subject or a continuous
    /// effect that made two payment orders distinct.
    pub(super) fn revalidate_activation_order_departure(&mut self) -> Result<(), String> {
        let Frame::Payment {
            cast,
            activation: Some(selection),
        } = &self.state.rules.frame
        else {
            return Ok(());
        };
        let orders = self
            .stack_activation_payment(cast, &selection.selected)
            .ok()
            .flatten()
            .map_or_else(Vec::new, |payment| payment.orders(self));
        let cast = cast.clone();
        if orders.is_empty() {
            let undo = cast.undo_mana;
            return self.reverse_cast(cast, "departure made activation costs unpayable", undo);
        }
        let mut selection = selection.clone();
        if refresh_order(&orders, &mut selection.order) {
            let rules = self.rules_mut();
            rules.pending = None;
            rules.frame = Frame::Payment {
                cast,
                activation: Some(selection),
            };
        }
        Ok(())
    }

    pub(super) fn activation_order_step(
        &mut self,
        cast: Casting,
        mut selection: ActivationOrder,
    ) -> Result<(), String> {
        let payment = self
            .stack_activation_payment(&cast, &selection.selected)?
            .ok_or("unpayable ordered activation")?;
        if let Some(order) = &selection.order {
            self.complete_activation_payment(&payment, order)?;
            self.rules_mut().priority = payment.player;
            self.rules_mut().frame = Frame::Priority;
            return Ok(self.stabilize()?);
        }
        let input = self
            .rules_mut()
            .pending
            .take()
            .ok_or("missing activation cost order")?;
        let Candidate::CostTerm { order } = input.one()? else {
            return Err("expected activation cost order".into());
        };
        validate_order_representative(&payment.orders(self), Some(order))?;
        selection.order = Some(order.clone());
        self.rules_mut().frame = Frame::Payment {
            cast,
            activation: Some(selection),
        };
        Ok(())
    }
}

pub(super) fn validate_order_representative(
    orders: &[Vec<u8>],
    selected: Option<&[u8]>,
) -> Result<(), String> {
    if !selected.map_or(orders.len() > 1, |order| {
        orders.iter().any(|offered| offered == order)
    }) {
        return Err("activation cost order was not offered".into());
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
