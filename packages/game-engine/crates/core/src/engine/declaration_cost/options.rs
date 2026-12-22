//! CR 508.1g: the optional costs of the chosen attackers. They are offered
//! once, after the declaration taps, and paid with the rest of the total
//! cost just before the creatures attack (508.1j-k).
use super::*;
use mtg_contracts::kir::KeywordAction;

/// A chosen attacker its controller may exert, and its static ability that
/// offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AttackOffer {
    pub(super) object: ObjectId,
    pub(super) ability: u32,
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn apply_paid_action(
        &mut self,
        completion: &CompletedAction,
    ) -> Result<EventFacts, String> {
        apply_paid_action(self, completion)
    }
}

/// CR 508.1f-g: what the attackers offer once `taps` are tapped.
pub(super) fn offers(
    txn: &RulesTxn,
    attacks: &[ChosenAttack],
    taps: &[ObjectId],
) -> Result<Vec<AttackOffer>, String> {
    let found = read_tapped(txn, Asked::Options, taps, |state, live| {
        let mut offers = vec![];
        for &(object, ..) in attacks {
            let own = state.combat_rules_on(live, object, None)?;
            if !own.is_empty() {
                offers.push(AttackOffer {
                    object,
                    ability: offering_ability(state, object)?,
                });
            }
        }
        Ok(offers)
    })?;
    Ok(found.unwrap_or_default())
}

/// The creature's own static ability that offers the cost.
fn offering_ability(txn: &RulesTxn, object: ObjectId) -> Result<u32, String> {
    let offers = Asked::Options.wanted();
    let definition = txn.copiable_definition(object)?;
    let index = definition
        .static_abilities
        .iter()
        .position(|a| matches!(&a.effect, StaticEffect::Rule { rule, .. } if offers(rule)));
    let index = index.ok_or("optional attack cost without its ability")?;
    u32::try_from(index).map_err(|_| "static ability index limit".into())
}

/// The offers still open: a player who leaves takes their creatures along
/// (CR 800.4a), even while the attacking player chooses.
fn open<'a>(
    txn: &'a RulesTxn,
    payment: &'a DeclarationPayment,
) -> impl Iterator<Item = &'a AttackOffer> {
    let offers = payment.offers.iter();
    offers.filter(|offer| controlled(txn, payment, offer))
}

/// Whether the question is moot: every creature that offered a cost left.
pub(super) fn moot(txn: &RulesTxn, payment: &DeclarationPayment) -> bool {
    payment.stage == DeclarationPaymentStage::Options && open(txn, payment).next().is_none()
}

fn controlled(txn: &RulesTxn, payment: &DeclarationPayment, offer: &AttackOffer) -> bool {
    txn.current(offer.object)
        .is_ok_and(|o| o.present_on_battlefield() && o.controller == payment.player)
}

pub(super) fn request(txn: &RulesTxn, payment: &DeclarationPayment) -> Decision<Rules> {
    let offered: Vec<_> = open(txn, payment)
        .map(|offer| Candidate::Object {
            object: offer.object,
        })
        .collect();
    let most = offered.len() as u32;
    txn.pick(
        payment.player,
        Reason::OptionalAttackCosts,
        offered,
        0,
        most,
    )
}

/// CR 508.1j, 601.2h: the exerted creatures, unless one of them left or
/// changed controller during the mana window: a cost can't be partly paid.
pub(super) fn exertable(txn: &RulesTxn, payment: &DeclarationPayment) -> bool {
    let mut exerted = payment.exerted.iter();
    exerted.all(|offer| controlled(txn, payment, offer))
}

/// CR 508.1j: exert each creature chosen for it, as the declaration commits.
pub(super) fn exert_events(
    txn: &RulesTxn,
    payment: &DeclarationPayment,
) -> Result<Vec<EventGroup>, String> {
    payment
        .exerted
        .iter()
        .map(|offer| {
            Ok(EventGroup::Occurrence {
                proposed: ProposedEvent::CompleteAction {
                    completion: Box::new(CompletedAction::Paid {
                        object: txn.object_before(offer.object)?,
                        action: KeywordAction::Exert,
                        ability: Some(offer.ability),
                    }),
                },
            })
        })
        .collect()
}

/// CR 701.43a-b: exerting a permanent again changes nothing more, but it is
/// exerted all the same.
fn apply_paid_action(
    txn: &mut RulesTxn,
    completion: &CompletedAction,
) -> Result<EventFacts, String> {
    let CompletedAction::Paid {
        object: exerted,
        action: KeywordAction::Exert,
        ability: Some(ability),
    } = completion
    else {
        return Err("unknown action paid as a cost".into());
    };
    let object = exerted.object;
    let player = match &txn.state.rules.frame {
        Frame::DeclarationPayment { payment }
            if payment.stage == DeclarationPaymentStage::Spend
                && payment
                    .exerted
                    .iter()
                    .any(|offer| offer.object == object && offer.ability == *ability) =>
        {
            payment.player
        }
        _ => return Err("exert outside its declaration".into()),
    };
    if exerted.controller != player || txn.object_before(object)? != *exerted {
        return Err("unbound exerted creature".into());
    }
    let players = &mut txn
        .rules_mut()
        .objects
        .get_mut(&object.card)
        .ok_or("missing exerted creature")?
        .designations
        .exerted;
    if let Err(at) = players.binary_search(&player) {
        players.insert(at, player);
    }
    Ok(EventFacts {
        player: Some(player),
        keyword_action: Some(KeywordAction::Exert),
        completion: Some(Box::new(completion.clone())),
        ..Default::default()
    })
}

/// Snapshot invariant: declared attackers make the offers, and only offered
/// creatures are exerted, once the player has chosen. The offers stay as
/// locked: a departure or a mana ability may change what the attackers have.
pub(super) fn valid(payment: &DeclarationPayment) -> bool {
    let LockedDeclaration::Attack { attacks, .. } = &payment.declaration else {
        return payment.offers.is_empty() && payment.exerted.is_empty();
    };
    let choosing = payment.stage == DeclarationPaymentStage::Options;
    let mut declared = attacks.iter();
    let mut offered = payment.offers.iter();
    (!choosing || payment.exerted.is_empty() && !payment.offers.is_empty())
        && payment.exerted.iter().all(|e| offered.any(|o| o == e))
        && payment
            .offers
            .iter()
            .all(|o| declared.any(|(attacker, ..)| *attacker == o.object))
}
