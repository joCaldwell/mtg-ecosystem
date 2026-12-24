//! CR 601.2h, 602.2b, 605.3: check and settle spell and activation payments.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Child modules:
//! - `price`: what a price comes to for one payer, and whether they can pay it.
//! - `paying`: one player asked for a cost that has no announcement of its own.
//! - `order`: binding nonmana cost terms into a payment batch and pruning equivalent payment orders.
//! - `stack`: assembling, stepping, ordering, and completing stack activation and spell payments.
use super::*;
use activation_life::{ActivationLife, LifeQuote};
use mtg_contracts::kir::CounterKind;
use seat_sample::SeatSampleProgress;
use std::borrow::Cow;

mod order;
pub(super) mod paying;
mod price;
mod stack;

pub(super) use paying::PayFor;
pub(super) use price::LockedCost;
pub use paying::{PayStage, Paying};
pub(super) use order::{BoundCostTerm, BoundPayment, refresh_order, validate_order_representative};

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
    pub(super) fn check_activation_source_terms<A: LifeQuote>(
        &self,
        player: PlayerId,
        source: ObjectId,
        terms: &ActivationCost<A>,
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
    fn check_cost_term<A: LifeQuote>(
        &self,
        player: PlayerId,
        source: ObjectId,
        term: &CostTerm<ManaCost, A>,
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

/// CR 601.2h: describe the same nonmana slots that produced the order choices.
pub(super) fn payment_terms(txn: &RulesTxn) -> Option<Vec<BoundCostTerm>> {
    let payment = match &txn.state.rules.frame {
        Frame::ManaAbility { activation } => activation.order_payment(txn).ok()?,
        Frame::Payment {
            cast,
            order: Some(selection),
        } => txn.stack_payment(cast, &selection.binding).ok()??,
        _ => return None,
    };
    Some(payment.terms)
}

/// The terms of an unpaid activation but its life: mana abilities can still
/// gain that, and the payment itself checks it (CR 601.2g-h).
pub(super) fn check_terms_beside_life<A: LifeQuote>(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    terms: &ActivationCost<A>,
) -> Result<(), String> {
    (terms.0.iter())
        .filter(|term| !matches!(term, CostTerm::PayLife { .. }))
        .try_for_each(|term| txn.check_cost_term(player, source, term))
}
fn check_activation_source_terms<A: LifeQuote>(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    terms: &ActivationCost<A>,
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

fn check_cost_term<A: LifeQuote>(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    term: &CostTerm<ManaCost, A>,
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
        // CR 601.2h, 903.4f: a computed amount pays what it reads now.
        CostTerm::PayLife { amount } => match amount.quote(txn, player)? {
            ActivationLife::Pay(life) if txn.can_pay_life(player, &life)? => Ok(()),
            _ => Err(ILLEGAL_ORDER.into()),
        },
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
                // CR 118.3: exiling it doesn't need control of it.
                ChosenCostAction::EXILE_FROM_BATTLEFIELD => txn.is_battlefield_object(source),
                ChosenCostAction::Sacrifice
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

/// CR 601.2h: bind the payer's choice before enumerating payment orders.
/// Even a forced kind is bound when the printed cost leaves it open.
#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PaymentBinding {
    /// One group for each term that pays with chosen objects.
    pub(super) selected: Vec<Vec<ObjectId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) counter: Option<CounterKind>,
}

impl PaymentBinding {
    /// Its one group of chosen objects.
    pub(super) fn objects(selected: Vec<ObjectId>) -> Self {
        Self {
            selected: vec![selected],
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
    /// The draw under way for a random cost, once the order is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) draw: Option<SeatSampleProgress>,
}

impl PaymentOrder {
    /// The open stream its draw reads.
    pub(super) fn random_stream(&self) -> Option<u64> {
        self.draw.as_ref().map(|draw| draw.stream)
    }
}

const ILLEGAL_ORDER: &str = "cost term cannot be paid in this order";

pub(in crate::engine) fn object_cost_event(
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
