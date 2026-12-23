//! Announced-target zone-move audit (`audit_target_move`, `audit_target_move_arm`, and player/link helpers).

use super::super::{KirError, Tiers, Walk, unaudited};
use crate::kir::{Context, Destination, EventPattern, PlayerExpr, Pred, Ref};
use crate::{PermanentFilter, TargetDomain};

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
                object: Ref::Target { slot },
            } => self.target_records_controller(*slot),
            PlayerExpr::OwnerOf {
                object: Ref::Target { slot },
            } => !matches!(
                self.domain(*slot)?,
                TargetDomain::Stack { .. } | TargetDomain::StackOrBattlefield
            ),
            _ => false,
        })
    }

    /// CR 400.3, 110.2a: the destinations reviewed for each announced
    /// object domain. A card from a graveyard enters under its mover's
    /// control.
    pub(super) fn audit_target_move(&self, slot: u32, to: &Destination) -> Result<Tiers, KirError> {
        let domain = self.domain(slot)?;
        if *domain == TargetDomain::StackOrBattlefield {
            let target = &self.env.targets[slot as usize];
            if *to != Destination::OwnerHand
                || self.env.targets.len() != 1
                || target.announcement.optional
                || !target.announcement.distinct_from.is_empty()
                || target.filter.is_none()
            {
                return unaudited("cross-zone move requires one required owner-hand target");
            }
            return Ok(self
                .audit_target_move_arm(slot, &TargetDomain::stack_spells(), to)?
                .meet(self.audit_target_move_arm(
                    slot,
                    &TargetDomain::BattlefieldPermanent,
                    to,
                )?));
        }
        self.audit_target_move_arm(slot, domain, to)
    }

    fn audit_target_move_arm(
        &self,
        slot: u32,
        domain: &TargetDomain,
        to: &Destination,
    ) -> Result<Tiers, KirError> {
        let you = PlayerExpr::you(self.env.context);
        let graveyard = matches!(
            domain,
            TargetDomain::OwnGraveyardCard
                | TargetDomain::OwnGraveyardCreatureCard
                | TargetDomain::GraveyardCard { .. }
        );
        match (to, domain) {
            (
                Destination::OwnerHand,
                TargetDomain::Stack {
                    classes,
                    predicate: None,
                    target_count: None,
                },
            ) if classes.as_slice() == [crate::StackTargetClass::Spell]
                && matches!(self.env.context, Context::Spell | Context::Triggered) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 610.3a-b: an until-leaves exile stays trigger-only.
            (
                Destination::ExileUntilSourceLeaves,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent,
            ) if self.env.context == Context::Triggered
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
                && self.env.targets[slot as usize].graveyard_creature() =>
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
            (
                Destination::Exile { .. },
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent,
            ) => Ok(Tiers::EXECUTES),
            // The reviewed higher-tier shapes keep their tier labels.
            (Destination::OwnerHand | Destination::OwnerLibraryTop, _)
                if matches!(
                    domain,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::ControlledBattlefieldPermanent
                ) && self.env.targets[slot as usize]
                    .filter
                    .as_ref()
                    .is_some_and(PermanentFilter::requires_creature) =>
            {
                Ok(Tiers::SEARCH_HOSTING)
            }
            (
                Destination::OwnerHand,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent,
            ) => Ok(Tiers::EXECUTES),
            (
                Destination::OwnerLibraryTop
                | Destination::OwnerLibraryBottom
                | Destination::OwnerLibraryNth { .. },
                TargetDomain::BattlefieldPermanent,
            ) => Ok(Tiers::EXECUTES),
            (
                Destination::OwnerLibraryShuffled,
                TargetDomain::BattlefieldPermanent
                | TargetDomain::OwnGraveyardCard
                | TargetDomain::OwnGraveyardCreatureCard,
            ) if self.env.targets.len() == 1 && !self.env.targets[0].announcement.optional => {
                Ok(Tiers::EXECUTES)
            }
            _ => unaudited("move target destination"),
        }
    }
}
