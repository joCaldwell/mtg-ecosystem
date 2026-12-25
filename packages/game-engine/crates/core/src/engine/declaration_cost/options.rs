//! CR 508.1g: the optional costs of the chosen attackers. They are offered
//! once, after the declaration taps, and paid with the rest of the total
//! cost just before the creatures attack (508.1j-k).
use super::*;
use mtg_contracts::kir::KeywordAction;

/// A chosen attacker its controller may exert, and its static ability that
/// offers it.
#[mtg_de::via_value]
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
        authority: events::BatchAuthority<'_>,
    ) -> Result<EventFacts, String> {
        apply_paid_action(self, completion, authority)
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

fn controlled(txn: &RulesTxn, player: PlayerId, offer: &AttackOffer) -> bool {
    txn.current(offer.object)
        .is_ok_and(|o| o.present_on_battlefield() && o.controller == player)
}

impl Declaration {
    pub(in crate::engine) fn offers_options(&self) -> bool {
        !self.offers.is_empty()
    }

    /// CR 508.1g: the offers still open; `None` when every creature that made
    /// one left with its owner (CR 800.4a).
    pub(in crate::engine) fn options(
        &self,
        txn: &RulesTxn,
        player: PlayerId,
    ) -> Option<Decision<Rules>> {
        let offered: Vec<_> = (self.offers.iter())
            .filter(|offer| controlled(txn, player, offer))
            .map(|offer| Candidate::Object {
                object: offer.object,
            })
            .collect();
        let most = offered.len() as u32;
        (most > 0).then(|| txn.pick(player, Reason::OptionalAttackCosts, offered, 0, most))
    }

    pub(in crate::engine) fn choose(&mut self, picked: &[ObjectId]) {
        let exerted = self.offers.iter().copied();
        self.exerted = exerted.filter(|o| picked.contains(&o.object)).collect();
    }

    /// CR 508.1j, 601.2h: the exerted creatures, unless one of them left or
    /// changed controller during the mana window: a cost can't be partly paid.
    pub(in crate::engine) fn exertable(&self, txn: &RulesTxn, player: PlayerId) -> bool {
        let mut exerted = self.exerted.iter();
        exerted.all(|offer| controlled(txn, player, offer))
    }

    /// CR 508.1j: exert each creature chosen for it, as the declaration
    /// commits.
    pub(super) fn exert_events(&self, txn: &RulesTxn) -> Result<Vec<ProposedEvent>, String> {
        let exerted = self.exerted.iter().map(|offer| {
            Ok(ProposedEvent::CompleteAction {
                completion: Box::new(CompletedAction::Paid {
                    object: txn.object_before(offer.object)?,
                    action: KeywordAction::Exert,
                    ability: Some(offer.ability),
                }),
            })
        });
        exerted.collect()
    }

    /// Snapshot invariant: declared attackers make the offers, and only offered
    /// creatures are exerted, once the player has chosen. The offers stay as
    /// locked: a departure or a mana ability may change what the attackers have.
    pub(super) fn valid_options(&self, choosing: bool) -> bool {
        let LockedDeclaration::Attack { attacks, .. } = &self.chosen else {
            return self.offers.is_empty() && self.exerted.is_empty();
        };
        let mut declared = attacks.iter();
        let mut offered = self.offers.iter();
        (!choosing || self.exerted.is_empty() && !self.offers.is_empty())
            && self.exerted.iter().all(|e| offered.any(|o| o == e))
            && (self.offers.iter()).all(|o| declared.any(|(a, ..)| *a == o.object))
    }
}

/// CR 701.43a-b: exerting a permanent again changes nothing more, but it is
/// exerted all the same.
fn apply_paid_action(
    txn: &mut RulesTxn,
    completion: &CompletedAction,
    authority: events::BatchAuthority<'_>,
) -> Result<EventFacts, String> {
    let CompletedAction::Paid {
        object: paid,
        action: action @ (KeywordAction::Exert | KeywordAction::Behold),
        ability,
    } = completion
    else {
        return Err("unknown action paid as a cost".into());
    };
    let (object, player) = (paid.object, paid.controller);
    match ability {
        Some(ability) => {
            let (payer, declaration) = settling(txn)?;
            let mut offers = declaration.exerted.iter();
            if payer != player
                || !offers.any(|offer| offer.object == object && offer.ability == *ability)
            {
                return Err("exert outside its declaration".into());
            }
        }
        None if matches!(authority, events::BatchAuthority::BoundPayment(_)) => {}
        None => return Err("a paid action outside a payment".into()),
    }
    if paid.zone != Zone::Battlefield || txn.object_before(object)? != *paid {
        return Err("unbound paid action".into());
    }
    if *action == KeywordAction::Exert {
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
    }
    Ok(EventFacts {
        player: Some(player),
        keyword_action: Some(*action),
        completion: Some(Box::new(completion.clone())),
        ..Default::default()
    })
}
