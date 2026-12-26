//! CR 601.2h, 602.2b, 605.3: check and settle spell and activation payments.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Child modules:
//! - `price`: what a price comes to for one payer, and whether they can pay it.
//! - `paying`: one player asked for a cost that has no announcement of its own.
//! - `purpose`: what such a payment is for, and what follows it.
//! - `order`: binding nonmana cost terms into a payment batch and pruning equivalent payment orders.
//! - `stack`: assembling, stepping, ordering, and completing stack activation and spell payments.
use super::*;
use activation_life::{ActivationLife, LifeNumber, LifeQuote};
use mtg_contracts::kir::{CounterKind, EventAct, Ref};
use seat_sample::SeatSampleProgress;
use std::borrow::Cow;

mod order;
pub(super) mod paying;
pub(super) mod price;
mod purpose;
mod stack;

pub(super) use order::{BoundCostTerm, BoundPayment, refresh_order, validate_order_representative};
pub use paying::{PayStage, Paying};
pub(crate) use purpose::PayFor;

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
        grantor: Option<ObjectId>,
        terms: &Terms<A>,
    ) -> Result<(), String> {
        check_activation_source_terms(self, player, source, grantor, terms)
    }

    #[inline]
    pub(super) fn counter_removal_balance(
        &self,
        source: ObjectId,
        kind: &CounterKind,
    ) -> Result<Quantity, String> {
        counter_removal_balance(self, source, kind)
    }

    #[inline]
    fn check_cost_term<A: LifeQuote>(
        &self,
        player: PlayerId,
        source: ObjectId,
        grantor: Option<ObjectId>,
        term: &CostTerm<A>,
    ) -> Result<(), String> {
        check_cost_term(self, player, source, grantor, term)
    }
}

fn can_pay_counters(
    txn: &RulesTxn,
    player: PlayerId,
    counter: mtg_contracts::kir::PlayerCounterKind,
    amount: &Quantity,
) -> bool {
    counter == mtg_contracts::kir::PlayerCounterKind::Energy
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

/// CR 113.10a: the permanent that gives the source this ability, for a cost
/// that names it.
pub(super) fn grantor_of(ability: &ability_layers::ActivatedKey) -> Option<ObjectId> {
    match ability.granted()? {
        ability_layers::GrantKey::Static { grantor, .. } => Some(*grantor),
        _ => None,
    }
}

/// The terms of an unpaid activation but its life: mana abilities can still
/// gain that, and the payment itself checks it (CR 601.2g-h).
pub(super) fn check_terms_beside_life<A: LifeQuote>(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    grantor: Option<ObjectId>,
    terms: &Terms<A>,
) -> Result<(), String> {
    (terms.0.iter())
        .filter(|term| !matches!(term, CostTerm::Life(_)))
        .try_for_each(|term| txn.check_cost_term(player, source, grantor, term))
}
fn check_activation_source_terms<A: LifeQuote>(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    grantor: Option<ObjectId>,
    terms: &Terms<A>,
) -> Result<(), String> {
    for term in &terms.0 {
        txn.check_cost_term(player, source, grantor, term)?;
    }
    Ok(())
}

fn counter_removal_balance(
    txn: &RulesTxn,
    source: ObjectId,
    kind: &CounterKind,
) -> Result<Quantity, String> {
    // CR 118.3: removing counters doesn't need control of the permanent.
    let object = txn.current(source).map_err(|_| ILLEGAL_ORDER)?;
    if !object.present_on_battlefield() {
        return Err(ILLEGAL_ORDER.into());
    }
    Ok(object.counter_count(kind))
}

pub(super) fn counter_removal_offer(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    (kind, n): (&CounterKind, &CostN),
) -> Result<Decision<Rules>, String> {
    let min = n.least();
    let max = txn.counter_removal_balance(source, kind)?;
    if max < min {
        return Err("counter removal has no payable count".into());
    }
    Ok(txn.decision(
        player,
        Reason::CounterRemovalCost {
            source,
            counter: kind.clone(),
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
    source: ObjectId,
    terms: &'a Terms<Quantity>,
    count: Option<&Quantity>,
) -> Result<Cow<'a, Terms<Quantity>>, String> {
    match (terms.picked_removal(), count) {
        (None, None) => Ok(Cow::Borrowed(terms)),
        (Some((kind, n)), Some(count))
            if *count >= n.least() && txn.counter_removal_balance(source, kind)? >= *count =>
        {
            let mut bound = terms.clone();
            bound.retain_mut(|term| match term {
                CostTerm::Counters {
                    put: false,
                    on: On::The(_),
                    n,
                    ..
                } => {
                    *n = CostN::Is(count.clone());
                    !count.is_zero()
                }
                _ => true,
            });
            Ok(Cow::Owned(bound))
        }
        _ => Err(ILLEGAL_ORDER.into()),
    }
}

fn check_cost_term<A: LifeQuote>(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    grantor: Option<ObjectId>,
    term: &CostTerm<A>,
) -> Result<(), String> {
    match term {
        CostTerm::Tap if !txn.source_tap_payable(player, source)? => Err(ILLEGAL_ORDER.into()),
        CostTerm::Player { kind, n } if !txn.can_pay_counters(player, *kind, &n.least()) => {
            Err(ILLEGAL_ORDER.into())
        }
        // CR 601.2h, 903.4f: a computed amount pays what it reads now.
        CostTerm::Life(n) => match n.quote(txn, player)? {
            ActivationLife::Pay(life) if txn.can_pay_life(player, &life)? => Ok(()),
            _ => Err(ILLEGAL_ORDER.into()),
        },
        CostTerm::Counters {
            put: false,
            on: On::The(_),
            kind,
            n,
        } => {
            let kind = kind.named().ok_or(ILLEGAL_ORDER)?;
            if txn.counter_removal_balance(source, kind)? < n.least() {
                return Err(ILLEGAL_ORDER.into());
            }
            Ok(())
        }
        CostTerm::Counters { on: On::The(_), .. } => (txn.current(source))
            .is_ok_and(|row| row.present_on_battlefield() && row.controller == player)
            .then_some(())
            .ok_or_else(|| ILLEGAL_ORDER.into()),
        CostTerm::Counters { .. } => {
            chosen_cost::counters::payable(txn, (player, Some(source)), term)?
                .then_some(())
                .ok_or_else(|| ILLEGAL_ORDER.into())
        }
        // A new controller, or that of a copy, chose nothing.
        &CostTerm::RevealChoice { link } => (txn.current(source))
            .is_ok_and(|object| {
                object.controller == player && txn.kept(object).revealable(link, player)
            })
            .then_some(())
            .ok_or_else(|| ILLEGAL_ORDER.into()),
        // CR 606.6, 107.3a: before the announcement X may still be 0.
        CostTerm::Loyalty { .. } => txn
            .loyalty_after_cost(player, source, &term.loyalty().unwrap_or_default())
            .map(|_| ())
            .map_err(|_| ILLEGAL_ORDER.into()),
        CostTerm::The { act, what } => {
            let source = match what {
                Ref::Grantor => grantor.ok_or(ILLEGAL_ORDER)?,
                _ => source,
            };
            let allowed = match act {
                // CR 602.2a, 702.49a: a hand card discards or reveals itself.
                Act::Discard | Act::Reveal => txn.hand_activation_source_payable(player, source),
                // CR 118.3: exiling a permanent doesn't need control of it.
                Act::Exile => {
                    txn.graveyard_activation_source_payable(player, source)
                        || txn.is_battlefield_object(source)
                }
                Act::Sacrifice | Act::Return | Act::Exert => txn
                    .current(source)
                    .is_ok_and(|o| o.present_on_battlefield() && o.controller == player),
                Act::Untap => txn.source_symbol_payable(player, source, true)?,
                Act::Unattach => attachments::attached(txn, source),
                // CR 602.2b: {T} is `CostTerm::Tap`, with its own rules.
                Act::Tap => txn.current(source).is_ok_and(|o| {
                    o.present_on_battlefield() && o.controller == player && !o.tapped
                }),
                Act::Behold => false,
            };
            if !allowed {
                return Err(ILLEGAL_ORDER.into());
            }
            Ok(())
        }
        CostTerm::Top { n, .. }
            if !(n.fixed()).is_some_and(|n| has_cards_on_top(txn, player, n)) =>
        {
            Err(ILLEGAL_ORDER.into())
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
    /// The counters a term takes off chosen permanents, each kind chosen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) taken: Vec<chosen_cost::counters::Taken>,
}

impl PaymentBinding {
    /// Its one group of chosen objects.
    pub(super) fn objects(selected: Vec<ObjectId>) -> Self {
        Self {
            selected: vec![selected],
            taken: vec![],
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
    action: Act,
    source: Option<ObjectId>,
) -> Result<ProposedEvent, String> {
    Ok(match action {
        Act::Discard => ProposedEvent::DiscardCard { object, player },
        Act::Exile => ProposedEvent::Move {
            object,
            destination: Zone::Exile,
        },
        // CR 400.3: a returned permanent goes to its owner's hand.
        Act::Return => ProposedEvent::Move {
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
        Act::Sacrifice => ProposedEvent::Sacrifice { object, player },
        Act::Tap => ProposedEvent::Tap { object },
        Act::Untap => ProposedEvent::Untap { object },
        Act::Unattach => ProposedEvent::Attach {
            object,
            target: None,
        },
        Act::Exert => paid_action(txn, object, EventAct::Exerts)?,
        Act::Behold if txn.is_battlefield_object(object) => {
            paid_action(txn, object, EventAct::Beholds)?
        }
        // CR 701.20a: shown to every player.
        Act::Reveal | Act::Behold => ProposedEvent::RevealFromHand {
            player,
            objects: vec![object],
            source,
        },
    })
}

fn paid_action(
    txn: &RulesTxn,
    object: ObjectId,
    action: EventAct,
) -> Result<ProposedEvent, String> {
    Ok(ProposedEvent::CompleteAction {
        completion: Box::new(CompletedAction::Paid {
            object: txn.object_before(object)?,
            action,
            ability: None,
        }),
    })
}

/// CR 701.17b: a player can't pay by milling more cards than they have.
pub(super) fn has_cards_on_top(txn: &RulesTxn, player: PlayerId, n: &Quantity) -> bool {
    let library = txn.state.rules.libraries.get(&player);
    Quantity::from(library.map_or(0, |cards| cards.len() as i64)) >= *n
}

pub(super) fn life_cost_event(player: PlayerId, amount: Quantity) -> ProposedEvent {
    ProposedEvent::LoseLife { player, amount }
}

/// CR 118.3, 601.2h: a positive payment records the before-fact from the
/// same actual removal that settled its bound source and amount.
pub(super) fn paid_counter_removal<'a>(
    source: ObjectId,
    controller: PlayerId,
    kind: &CounterKind,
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
        if *object != source
            || !matches!(counters.as_slice(), [one] if one.counter == *kind && one.amount == *count)
        {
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
        let mut expected = fact.counter_balance(Some(kind));
        let previous = expected.clone();
        expected.subtract(count);
        if change.holder != holder
            || change.counter != *kind
            || change.previous != previous
            || change.current != expected
        {
            return Err("paid counter removal differs from the bound count".into());
        }
        return Ok((&occurrence.id, fact));
    }
    Err("missing paid counter removal occurrence".into())
}
