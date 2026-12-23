//! Announced-target zone-move audit (`audit_target_move`, `audit_target_move_arm`, and player/link helpers).

use super::super::{KirError, Tiers, Walk, unaudited};
use crate::kir::{Context, Destination, EventPattern, PlayerExpr, Pred, Ref};
use crate::kir::{Place, StackPlace, TargetKind, ZoneExpr};
use crate::{TargetRoute, TargetSpec};

impl Walk<'_, '_> {
    /// CR 607.2a: the plain exile a triggered or activated ability's
    /// face-up linked exile is admitted as. `None` for any other move.
    pub(in super::super) fn linked_as_plain(&self, to: &Destination) -> Option<Destination> {
        (*to == Destination::ExileLinkedToSource { face_down: false }
            && matches!(self.env.context, Context::Triggered | Context::Activated))
        .then(Destination::exile)
    }

    /// CR 108.3, 608.2h: the owner of a target off the stack, or the
    /// controller of a target whose frame records it, names one player.
    pub(super) fn target_relation_player(&self, of: &PlayerExpr) -> Result<bool, KirError> {
        Ok(match of {
            PlayerExpr::ControllerOf {
                object: Ref::Target { slot, .. },
            } => self.target_records_controller(*slot),
            PlayerExpr::OwnerOf {
                object: Ref::Target { slot, .. },
            } => !matches!(
                self.target(*slot)?.route(),
                Some(TargetRoute::Stack | TargetRoute::StackOrBattlefield)
            ),
            _ => false,
        })
    }

    /// CR 400.3, 110.2a: the destinations reviewed for each announced
    /// object domain. A card from a graveyard enters under its mover's
    /// control.
    pub(super) fn audit_target_move(&self, slot: u32, to: &Destination) -> Result<Tiers, KirError> {
        let target = self.target(slot)?;
        // CR 400.3: a spell and a permanent go to one zone only by this move.
        if target.route() == Some(TargetRoute::StackOrBattlefield)
            && (*to != Destination::OwnerHand
                || self.env.targets.len() != 1
                || !target.number.is_one()
                || !target.distinct_from.is_empty())
        {
            return unaudited("cross-zone move requires one required owner-hand target");
        }
        let mut tiers = Tiers::ALL;
        for kind in &target.things {
            tiers = tiers.meet(self.audit_target_move_arm(target, kind, to)?);
        }
        Ok(tiers)
    }

    fn audit_target_move_arm(
        &self,
        target: &TargetSpec,
        kind: &TargetKind,
        to: &Destination,
    ) -> Result<Tiers, KirError> {
        let you = PlayerExpr::you(self.env.context);
        let graveyard = matches!(kind.place, Place::Cards { .. });
        match (to, &kind.place) {
            (
                Destination::OwnerHand,
                Place::Stack {
                    holds: StackPlace::SPELLS,
                },
            ) if kind.is.is_empty()
                && matches!(self.env.context, Context::Spell | Context::Triggered) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 610.3a-b: an until-leaves exile stays trigger-only.
            (Destination::ExileUntilSourceLeaves, Place::Battlefield)
                if self.env.context == Context::Triggered
                    && self.env.event.is_some_and(|e| {
                        // CR 610.3b, 715.2b: a counter threshold on the source
                        // also identifies the battlefield incarnation to watch.
                        *e == EventPattern::self_enters()
                            || matches!(e, EventPattern::CounterThreshold { object, .. }
                                if *object == Pred::source())
                    }) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 401.4: a graveyard card can go to either end of its
            // owner's library.
            (
                Destination::OwnerHand
                | Destination::OwnerLibraryTop
                | Destination::OwnerLibraryBottom
                | Destination::Exile { .. },
                _,
            ) if graveyard => Ok(Tiers::EXECUTES),
            // CR 611.2e: one card, put onto the battlefield under your
            // control. The printed creature restriction is checked at both
            // target boundaries. The changes apply only to its successor.
            (
                Destination::BattlefieldWithEffects {
                    controller,
                    changes,
                    ..
                },
                _,
            ) if !changes.is_empty()
                && *controller == you
                && graveyard
                && kind.is.only_creatures() =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 110.2a, 400.3, 404.1: a card from any graveyard enters
            // under the control of the player the effect names; no rule
            // reads its card type, so the printed target filter alone
            // narrows it (audited with the announcement).
            (Destination::Battlefield { controller, .. }, _) if graveyard && *controller == you => {
                Ok(Tiers::EXECUTES)
            }
            (Destination::Exile { .. }, Place::Battlefield) => Ok(Tiers::EXECUTES),
            // The reviewed higher-tier shapes keep their tier labels.
            (Destination::OwnerHand | Destination::OwnerLibraryTop, _)
                if kind.place == Place::Battlefield && kind.is.only_creatures() =>
            {
                Ok(Tiers::SEARCH_HOSTING)
            }
            (Destination::OwnerHand, Place::Battlefield) => Ok(Tiers::EXECUTES),
            (
                Destination::OwnerLibraryTop
                | Destination::OwnerLibraryBottom
                | Destination::OwnerLibraryNth { .. },
                Place::Battlefield,
            ) => Ok(Tiers::EXECUTES),
            (Destination::OwnerLibraryShuffled, Place::Battlefield)
                if self.env.targets.len() == 1 && target.number.is_one() =>
            {
                Ok(Tiers::EXECUTES)
            }
            (
                Destination::OwnerLibraryShuffled,
                Place::Cards {
                    zone: ZoneExpr::Graveyard { of },
                },
            ) if of.is_you() && self.env.targets.len() == 1 && target.number.is_one() => {
                Ok(Tiers::EXECUTES)
            }
            _ => unaudited("move target destination"),
        }
    }
}
