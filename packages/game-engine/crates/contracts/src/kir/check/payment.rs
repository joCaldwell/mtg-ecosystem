//! Optional deciders and object payments (CR 608.2d, 118.12a, 702.21a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl Walk<'_, '_> {
    /// CR 608.2d, 118.12: the one named player who decides an optional
    /// action or a payment, checked by [`Self::control_player`] or the
    /// targeting event audit in [`Self::counter_payment`].
    /// CR 608.2b: a target player decides only as the program's one
    /// required target, so an illegal one leaves nothing to resolve; core
    /// records a departed decider as unable (CR 800.4a).
    pub(super) fn decider(&self, player: &PlayerExpr, payment: bool) -> Result<(), KirError> {
        match player {
            PlayerExpr::Is {
                who: Ref::Target { .. },
            } if !matches!(self.env.targets, [only] if !only.announcement.optional) => {
                unaudited("target decider beside other targets")
            }
            PlayerExpr::Is { .. } => Ok(()),
            // CR 702.21a: the targeting spell or ability has one controller.
            // The read scan has no event environment and grants no admission.
            PlayerExpr::ControllerOf {
                object: Ref::EventStackObject,
            } if payment && (self.scan || self.targeting_event()) => Ok(()),
            _ => unaudited("optional choice on behalf of another player"),
        }
    }

    pub(super) fn object_payment(
        &self,
        payer: &PlayerExpr,
        cost: &ObjectCost,
    ) -> Result<(), KirError> {
        let ObjectCost::Chosen(
            cost @ ChosenObjectCost {
                action,
                filter,
                minimum_power: None,
                another,
                ..
            },
        ) = cost
        else {
            return unaudited("unsupported resolution object payment");
        };
        // CR 118.12a: the payer pays with one object the
        // activation cost names. "Another" excludes the
        // source of a permanent action only.
        let permanents = action.takes_permanents();
        if cost.fixed_count() != Some(1)
            || !cost_characteristic_predicate(filter, permanents)
            || *another && !permanents
            || *action == ChosenCostAction::EXILE_FROM_BATTLEFIELD
        {
            return unaudited("unsupported resolution object payment");
        }
        // CR 400.2: a hand payment offers the payer's own
        // hand, privately, to them.
        self.decider(payer, true)
    }
}
