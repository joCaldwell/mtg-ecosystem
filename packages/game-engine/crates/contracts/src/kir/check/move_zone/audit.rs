//! Zone-move audit across subject sets and destinations (`Walk::audit_move`).

use super::super::{KirError, RefKind, Tiers, Walk, unaudited, union_shape};
use crate::kir::{
    Atom, Context, Destination, EntryFace, EventObjectRole, EventPattern, FaceDownEntry, Past,
    PlayerExpr, Pred, Ref, SetExpr, ZoneExpr,
};
use crate::{FunctioningZone, TargetDomain};

impl Walk<'_, '_> {
    pub(super) fn audit_move(&self, what: &SetExpr, to: &Destination) -> Result<Tiers, KirError> {
        // CR 607.2a: a triggered or activated ability's face-up linked exile
        // moves the same cards as its plain exile; the link only records them.
        if let Some(plain) = self.linked_as_plain(to) {
            // A link the source itself carries into exile has no reader.
            if what.parts().contains(&SetExpr::source()) {
                return unaudited("source exile linked to itself");
            }
            return self.audit_move(what, &plain);
        }
        // CR 406.3: only cards the controller alone looked at in a library
        // are exiled face down, so exactly that player may look at them.
        if let Destination::Exile {
            face_down: true,
            counters,
        } = to
        {
            return match what {
                SetExpr::Revealed { var, .. }
                    if counters.is_empty() && self.looked.contains(var) =>
                {
                    Ok(Tiers::EXECUTES)
                }
                _ => unaudited("face-down exile"),
            };
        }
        if let Destination::Battlefield { attacking, .. } = to {
            self.audit_attack_entry(attacking.as_ref())?;
        }
        // CR 701.40a: a member with no listing must belong to the
        // manifesting player's audited prefix.
        if let Destination::Battlefield {
            face: EntryFace::FaceDown(FaceDownEntry { listing: None, .. }),
            controller,
            ..
        } = to
        {
            return match what {
                SetExpr::One {
                    object: Ref::BoundVar { id },
                } if self
                    .manifested
                    .iter()
                    .any(|(member, player)| member == id && player == controller) =>
                {
                    Ok(Tiers::EXECUTES)
                }
                _ => unaudited("face-down entry"),
            };
        }
        // CR 122.6, 614.1c, 400.7e: counters ride a printed target's entry
        // or a dies trigger's returned card; the arms below admit each shape.
        // CR 702.62a: a spell exiles itself with counters on it.
        let counters = to.entry_counters();
        if !counters.is_empty() {
            let spell_self = matches!(to, Destination::Exile { .. })
                && self.env.context == Context::Spell
                && matches!(
                    what,
                    SetExpr::One {
                        object: Ref::Source
                    }
                );
            // CR 607.2a: so does one card chosen among public cards.
            let chosen = matches!(what, SetExpr::Pool { pool: Ref::BoundVar { id } }
                if self.graveyard_pools.contains(id))
                && matches!(to, Destination::Battlefield { .. });
            if !spell_self
                && !chosen
                && !matches!(
                    what,
                    SetExpr::Targets { .. }
                        | SetExpr::One {
                            object: Ref::Target { .. }
                                | Ref::EventObject {
                                    role: EventObjectRole::ZoneChangeSuccessor,
                                },
                        }
                )
            {
                return unaudited("entry counters on this move");
            }
            for entry in counters {
                // CR 122.1, 306.5b: loyalty comes from the printed value.
                if !entry.counter.admitted() {
                    return unaudited("entry counter kind");
                }
                Self::fixed_at_least(&entry.amount, 1, "entry counter amount")?;
            }
        }
        match (what, to) {
            // CR 400.3, 701.24c-d: a single shuffle may gather objects
            // from several zones. Each part identifies its own library.
            (SetExpr::Union { parts }, Destination::OwnerLibraryShuffled) => {
                union_shape(parts)?;
                parts.iter().try_fold(Tiers::ALL, |tiers, part| {
                    if self.env.context == Context::Spell && *part == SetExpr::source() {
                        return unaudited("resolving spell leaves separately");
                    }
                    Ok(tiers.meet(self.audit_move(part, to)?))
                })
            }
            // CR 400.3, 608.2c, 700.1: "return A and B to their owners'
            // hands", "exile A and B": each battlefield part this audit
            // admits alone, moved in one event.
            (SetExpr::Union { parts }, Destination::Exile { .. } | Destination::OwnerHand) => self
                .union_audit(parts, |part| {
                    if let SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    } = part
                        && filter
                            .0
                            .iter()
                            .any(|a| matches!(a, Atom::SharesValue { .. }))
                    {
                        let rest = self.comparison_terms(filter, false)?;
                        self.audited_relative_filter(&self.without_source_exclusion(&rest)?)?;
                        return Ok(Tiers::EXECUTES);
                    }
                    self.audit_move(part, to)
                }),
            // CR 113.6m, 400.7, 110.2a: an ability functioning from its
            // card's graveyard moves that card, as the same object, to its
            // owner's hand or onto the battlefield under its controller;
            // one functioning from its hand puts it onto the battlefield
            // (CR 702.49a).
            (
                SetExpr::One {
                    object: Ref::Source,
                },
                Destination::OwnerHand,
            ) if self.env.source_zone == FunctioningZone::Graveyard => Ok(Tiers::EXECUTES),
            (
                SetExpr::One {
                    object: Ref::Source,
                },
                Destination::Battlefield {
                    controller,
                    counters,
                    ..
                },
            ) if matches!(
                self.env.source_zone,
                FunctioningZone::Graveyard | FunctioningZone::Hand
            ) && controller.is_you()
                && counters.is_empty() =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 400.7, 702.35a: an ability functioning in exile puts its
            // card, the same object, into its owner's graveyard.
            (
                SetExpr::One {
                    object: Ref::Source,
                },
                Destination::OwnerGraveyard,
            ) if self.env.source_zone == FunctioningZone::Exile
                && self.env.context == Context::Triggered =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 400.7, 608.2h: the source's current battlefield incarnation
            // to its owner's hand or library top; a new object is unaffected.
            (
                SetExpr::One {
                    object: Ref::Source,
                },
                Destination::OwnerHand | Destination::OwnerLibraryTop,
            ) if self.env.context != Context::Spell => Ok(Tiers::EXECUTES),
            // CR 301.5f, 303.4m, 400.7: the source's host as it is now; a
            // host that left is a new object and stays where it went.
            (
                SetExpr::One {
                    object: Ref::AttachedTo,
                },
                Destination::OwnerHand | Destination::OwnerLibraryTop | Destination::Exile { .. },
            ) => Ok(Tiers::EXECUTES),
            // CR 400.7f, 603.6e, 704.5m: the card an Aura became in its
            // owner's graveyard to that owner's hand, or onto the battlefield
            // under its controller, who must own it (the resolver checks).
            (
                SetExpr::One {
                    object: Ref::SourceSuccessor,
                },
                Destination::OwnerHand,
            ) => Ok(Tiers::EXECUTES),
            (
                SetExpr::One {
                    object: Ref::SourceSuccessor,
                },
                Destination::Battlefield {
                    controller,
                    counters,
                    ..
                },
            ) if counters.is_empty()
                && if self.env.context == Context::Activated {
                    // CR 702.167a: "under its owner's control".
                    *controller
                        == PlayerExpr::OwnerOf {
                            object: Ref::Source,
                        }
                } else {
                    controller.is_you()
                } =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 608.2n, 701.24c: the resolving spell exiles itself or
            // shuffles itself into its owner's library as it leaves the stack.
            (
                SetExpr::One {
                    object: Ref::Source,
                },
                Destination::OwnerLibraryShuffled | Destination::Exile { .. },
            ) if self.env.context == Context::Spell => Ok(Tiers::EXECUTES),
            // CR 113.7a, 400.7, 400.7e, 603.6c: a source while it is still
            // that permanent, or the card a permanent became when it died,
            // in its expected zone.
            (
                SetExpr::One {
                    object: Ref::Source,
                },
                Destination::OwnerLibraryShuffled | Destination::Exile { .. },
            ) if self.env.source_zone == FunctioningZone::Battlefield
                && self.env.context != Context::Spell =>
            {
                Ok(Tiers::EXECUTES)
            }
            (
                SetExpr::One {
                    object:
                        Ref::EventObject {
                            role: EventObjectRole::ZoneChangeSuccessor,
                        },
                },
                Destination::OwnerLibraryShuffled,
            ) if self.env.context == Context::Triggered
                && self.env.event.is_some_and(|event| {
                    event
                        .alternatives()
                        .all(|event| matches!(event, EventPattern::Dies { .. }))
                }) =>
            {
                Ok(Tiers::EXECUTES)
            }
            (SetExpr::Targets { slots }, Destination::OwnerLibraryShuffled)
                if slots.iter().all(|slot| {
                    matches!(
                        self.domain(*slot),
                        Ok(TargetDomain::OwnGraveyardCard | TargetDomain::OwnGraveyardCreatureCard)
                    )
                }) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 401.1, 404.1, 701.24c: the named player shuffles their
            // entire graveyard into their library, even if no card moves.
            (
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyard { of },
                    filter,
                },
                Destination::OwnerLibraryShuffled,
            ) if filter.is_empty()
                && (*of == PlayerExpr::you(self.env.context)
                    || self.player_target(of)? == Some(&TargetDomain::AnyPlayer)) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 402.1, 406.3: one player's whole hand is exiled face up.
            (
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { of },
                    filter,
                },
                Destination::Exile {
                    counters,
                    face_down: false,
                },
            ) if filter.is_empty() && counters.is_empty() && Self::evaluated_singleton(of) => {
                self.audit_evaluated_player(of)?;
                Ok(Tiers::EXECUTES)
            }
            // CR 402.1, 404.1, 701.24d: your whole hand, or each player's
            // whole graveyard, even if no card moves.
            (
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { of },
                    filter,
                },
                Destination::OwnerLibraryShuffled,
            ) if filter.is_empty() && *of == PlayerExpr::you(self.env.context) => {
                Ok(Tiers::EXECUTES)
            }
            (
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyards,
                    filter,
                },
                Destination::OwnerLibraryShuffled,
            ) if filter.is_empty() => Ok(Tiers::EXECUTES),
            // CR 400.3, 400.7, 608.2b: one announced object to the
            // destination its domain was reviewed for.
            (
                SetExpr::One {
                    object: Ref::Target { slot },
                },
                to,
            ) => self.audit_target_move(*slot, to),
            // CR 608.2f, 603.2c: the group's legal members move as one
            // event, from the battlefield or from graveyards.
            (SetExpr::Targets { slots }, Destination::Exile { .. } | Destination::OwnerHand) => {
                let graveyard = |slot: &u32| {
                    matches!(
                        self.domain(*slot),
                        Ok(TargetDomain::OwnGraveyardCard
                            | TargetDomain::OwnGraveyardCreatureCard
                            | TargetDomain::GraveyardCard { .. })
                    )
                };
                if !slots.iter().all(graveyard) {
                    self.battlefield_target_set(slots)?;
                }
                Ok(Tiers::EXECUTES)
            }
            // CR 610.3, 608.2f: the group's battlefield targets are exiled as
            // one event, each until the source leaves as one target would be.
            (SetExpr::Targets { slots }, Destination::ExileUntilSourceLeaves) => {
                self.battlefield_target_set(slots)?;
                slots.iter().try_fold(Tiers::EXECUTES, |tiers, slot| {
                    Ok(tiers.meet(self.audit_target_move(*slot, to)?))
                })
            }
            // CR 400.3, 603.7c: move the objects the trigger took that are
            // still where they were.
            (what, Destination::Exile { .. } | Destination::OwnerHand) if self.takes(what) => {
                Ok(Tiers::EXECUTES)
            }
            // CR 110.2a, 400.7e, 603.7c: the card a death left, onto the
            // battlefield under the trigger's controller.
            (
                what,
                Destination::Battlefield {
                    face: EntryFace::Front | EntryFace::Transformed,
                    controller,
                    tapped: false,
                    counters,
                    attacking: None,
                },
            ) if self.takes(what) && controller.is_you() && counters.is_empty() => {
                Ok(Tiers::EXECUTES)
            }
            // CR 400.3, 400.7: return the live battlefield object of the
            // event to its owner's hand.
            (
                SetExpr::One {
                    object: Ref::EventObject { role },
                },
                Destination::OwnerHand,
            ) if self
                .env
                .event
                .is_some_and(|event| event.supplies_battlefield_object(*role)) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 110.2a, 603.7c: an owner return's member enters under the
            // owner of that same object; `owner_return` audited its set.
            (
                SetExpr::One { object },
                Destination::Battlefield {
                    controller: PlayerExpr::OwnerOf { object: owner_of },
                    ..
                },
            ) if object == owner_of
                && matches!(object, Ref::BoundVar { id } if self.returned_member == Some(*id)) =>
            {
                Ok(Tiers::EXECUTES)
            }
            (SetExpr::Targets { slots }, Destination::Battlefield { controller, .. })
                if *controller == PlayerExpr::you(self.env.context)
                    && slots.iter().all(|slot| {
                        matches!(
                            self.domain(*slot),
                            Ok(TargetDomain::OwnGraveyardCreatureCard)
                        )
                    }) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 120.1, 400.7, 701.11a: exile the event's damaged
            // permanent if its original incarnation remains.
            (
                SetExpr::One {
                    object:
                        Ref::EventObject {
                            role: EventObjectRole::Damaged,
                        },
                },
                Destination::Exile { .. },
            ) if self.env.context == Context::Triggered => Ok(Tiers::EXECUTES),
            (
                SetExpr::One {
                    object:
                        Ref::EventObject {
                            role: EventObjectRole::ZoneChangeSuccessor,
                        },
                },
                Destination::Exile { .. } | Destination::OwnerHand | Destination::OwnerGraveyard,
            ) => Ok(Tiers::EXECUTES),
            // CR 400.7e, 401.4, 731.3c: the card the permanent became, or
            // each card of a merged one, which their one owner orders.
            (
                SetExpr::One {
                    object:
                        Ref::EventObject {
                            role: EventObjectRole::ZoneChangeSuccessor,
                        },
                },
                Destination::OwnerLibraryTop
                | Destination::OwnerLibraryBottom
                | Destination::OwnerLibraryNth { .. },
            ) => Ok(Tiers::EXECUTES),
            // CR 400.7e, 603.6c, 110.2a: a dies or exile-leave trigger
            // returns the card the permanent became from its graveyard or
            // exile, under the trigger's controller or that card's owner. An
            // Enters event's successor is already on the battlefield.
            (
                SetExpr::One {
                    object:
                        object @ Ref::EventObject {
                            role: EventObjectRole::ZoneChangeSuccessor,
                        },
                },
                Destination::Battlefield { controller, .. }
                | Destination::BattlefieldWithEffects { controller, .. },
            ) if self.env.event.is_some_and(|event| {
                event.alternatives().all(|event| {
                    matches!(
                        event,
                        EventPattern::Dies { .. } | EventPattern::LeavesBattlefield { .. }
                    )
                }) && event.supplies_object(EventObjectRole::ZoneChangeSuccessor)
            }) && (*controller == PlayerExpr::you(self.env.context)
                || *controller == PlayerExpr::OwnerOf { object: *object }) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 400.7h: finding the cast spell does not retire its stack
            // entry. Only the announced spell target path handles that move.
            (
                SetExpr::Revealed { .. },
                Destination::Exile { .. } | Destination::OwnerHand | Destination::OwnerGraveyard,
            ) => Ok(Tiers::EXECUTES),
            // CR 400.7j, 608.2c: what an earlier step acted on or moved to a
            // public zone, still there, moves in one event.
            (
                what,
                Destination::Exile { .. } | Destination::OwnerHand | Destination::OwnerGraveyard,
            ) if self.earlier_permanents(what) || self.earlier_cards(what) => Ok(Tiers::EXECUTES),
            // CR 400.3, 401.1, 701.24c: one such object to its owner's
            // library.
            (
                what @ SetExpr::Past {
                    of: Past::Kept { id },
                    ..
                },
                Destination::OwnerLibraryTop
                | Destination::OwnerLibraryBottom
                | Destination::OwnerLibraryNth { .. }
                | Destination::OwnerLibraryShuffled,
            ) if self.kept_one(*id)
                && (self.earlier_permanents(what) || self.earlier_cards(what)) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 401.4, 400.7: a move into a library never mixes cards
            // already in that library with cards from another zone, which
            // the runtime refuses as "library placement mixed with a zone
            // change". A library destination admits only one object, the
            // cards of one inspection (all in the one zone it inspected; a
            // card that left it is a new object, no longer among them), or
            // the cards an earlier step exiled.
            //
            // CR 401.4, 701.20a: revealed library cards go beneath their
            // owner's library in a random order.
            // CR 401.4, 702.85a: so do the cards an earlier step exiled.
            (SetExpr::Revealed { .. }, Destination::OwnerLibraryBottomRandom) => {
                Ok(Tiers::EXECUTES)
            }
            (what, Destination::OwnerLibraryBottomRandom) if self.earlier_cards(what) => {
                Ok(Tiers::EXECUTES)
            }
            // CR 607.2a, 406.3: an ability exiles cards an enclosing
            // inspection shows face down, linked to its source.
            (SetExpr::Revealed { .. }, Destination::ExileLinkedToSource { face_down: true })
                if matches!(self.env.context, Context::Triggered | Context::Activated) =>
            {
                Ok(Tiers::EXECUTES)
            }
            (what, Destination::Battlefield { controller, .. })
                if (matches!(what, SetExpr::Revealed { .. }) || self.earlier_cards(what))
                    && (controller.is_you()
                        || matches!(
                            controller,
                            PlayerExpr::OwnerOf {
                                object: Ref::Target { .. } | Ref::Source | Ref::EventObject { .. }
                            }
                        )) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 404.1, 400.3: a matching card set in a denoted public
            // graveyard goes to exile or the cards' owners' hands.
            (
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyard { of },
                    filter,
                },
                Destination::Exile { .. },
            ) if of.is_you()
                || self.player_target(of)?.is_some()
                || self.supplies_event_player(of)
                || self.target_relation_player(of)? =>
            {
                Self::graveyard_card_filter(filter).map(|()| Tiers::EXECUTES)
            }
            (
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyard { of },
                    filter,
                },
                Destination::OwnerHand,
            ) if of.is_you() => Self::graveyard_card_filter(filter).map(|()| Tiers::EXECUTES),
            // CR 110.2a, 608.2f: your graveyard's matching cards, or every
            // graveyard's, enter under your control in one event.
            (
                SetExpr::Matching {
                    zone: zone @ (ZoneExpr::Graveyard { .. } | ZoneExpr::Graveyards),
                    filter,
                },
                Destination::Battlefield { controller, .. },
            ) if *controller == PlayerExpr::you(self.env.context)
                && !matches!(zone, ZoneExpr::Graveyard { of } if !of.is_you()) =>
            {
                Self::graveyard_card_filter(filter).map(|()| Tiers::EXECUTES)
            }
            // CR 400.3, 400.7: exile or return every matching permanent.
            (
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
                Destination::Exile { .. } | Destination::OwnerHand,
            ) => self
                .resolving_board_filter(&self.without_attachment_host(filter), true, &self.bound)
                .map(|()| Tiers::EXECUTES),
            // CR 400.3, 608.2f: all matching cards return together.
            (
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyards,
                    filter,
                },
                Destination::OwnerHand,
            ) => Self::graveyard_card_filter(filter).map(|()| Tiers::EXECUTES),
            // CR 406.2, 608.2f: every graveyard card, or every one an
            // opponent owns, goes to exile in one event.
            (
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyards,
                    filter,
                },
                Destination::Exile { .. },
            ) => {
                let rest = filter.0.iter().filter(|atom| {
                    !matches!(atom, Atom::OwnedBy { player } if player.is_opponents_of_you())
                });
                Self::graveyard_card_filter(&Pred(rest.cloned().collect()))
                    .map(|()| Tiers::EXECUTES)
            }
            // CR 400.3, 400.7, 608.2c-d: the objects an enclosing object
            // choice named (its domain was audited as a current public
            // set) to exile or their owners' hands; a chosen object that
            // has since changed zones is a new object and stays put.
            (
                SetExpr::Pool {
                    pool: Ref::BoundVar { id },
                },
                Destination::Exile { .. } | Destination::OwnerHand,
            ) if self
                .bound
                .iter()
                .any(|(var, kind)| var == id && *kind == RefKind::Pool) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 110.2a, 400.7: cards an enclosing choice took from the
            // controller's graveyard enter under the controller's control.
            (
                SetExpr::Pool {
                    pool: Ref::BoundVar { id },
                },
                Destination::Battlefield { controller, .. },
            ) if self.graveyard_pools.contains(id)
                && *controller == PlayerExpr::you(self.env.context) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 401.4: the owner orders cards put on top or bottom of their
            // library. Only the controller's own inspected library cards are
            // admitted, so the controller is the owner and the decider.
            (
                SetExpr::Revealed { var, .. },
                Destination::OwnerLibraryTop | Destination::OwnerLibraryBottom,
            ) => {
                if self.own_library.contains(var) {
                    Ok(Tiers::EXECUTES)
                } else {
                    unaudited("foreign ordered library")
                }
            }
            _ => unaudited("verb"),
        }
    }
}
