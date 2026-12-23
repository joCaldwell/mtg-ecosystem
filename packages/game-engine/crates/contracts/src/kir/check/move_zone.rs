//! Zone changes (CR 400.3, 400.7). The move signature checks the subject set and destination.
//! Public graveyard sets can go to exile. Return to hand from a set admits
//! the mover's graveyard only; battlefield entry also admits every graveyard
//! at once. Another single graveyard's entry remains on the single-target
//! path with its reviewed target constraints.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct MoveZone;

impl VerbDesc for MoveZone {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::ReturnFromLinkedExile => Ok(()),
            // CR 608.2n, 701.24c: this is the resolving spell itself, rather
            // than a reference to one of the ordinary object domains.
            Verb::Move {
                what: SetExpr::One {
                    object: Ref::Source,
                },
                to:
                    Destination::OwnerLibraryShuffled
                    | Destination::Exile {
                        face_down: false, ..
                    },
            } if !walk.scan && walk.env.context == Context::Spell => Ok(()),
            Verb::Move {
                what:
                    SetExpr::One {
                        object:
                            object @ Ref::EventObject {
                                role: EventObjectRole::ZoneChangeSuccessor,
                            },
                    },
                to,
            } => {
                if walk.scan {
                    walk.reference(object)?;
                } else if walk.env.context != Context::Triggered
                    || !walk.env.event.is_some_and(|event| {
                        event.supplies_object(EventObjectRole::ZoneChangeSuccessor)
                    })
                {
                    return scope("move has no zone-change event successor");
                }
                walk.move_destination(to, true, false)
            }
            Verb::Move {
                what:
                    SetExpr::One {
                        object: object @ Ref::Target { .. },
                    },
                to: Destination::OwnerHand,
            } => walk
                .expect(
                    object,
                    &[
                        RefKind::Object,
                        RefKind::StackObject,
                        RefKind::StackOrBattlefield,
                        RefKind::Entity,
                    ],
                    "owner-hand move target",
                )
                .map(drop),
            Verb::Move { what, to } => {
                walk.set(what)?;
                walk.destination(to)
            }
            _ => foreign(verb),
        }
    }

    fn audit(
        &self,
        walk: &Walk<'_, '_>,
        verb: &Verb,
        _evaluated: Option<(&'static VerbSignature, Evaluated<'_>)>,
    ) -> Result<Tiers, KirError> {
        match verb {
            Verb::Move { what, to } => walk.audit_move(what, to),
            Verb::ReturnFromLinkedExile
                if walk.env.context == Context::Triggered
                    && walk.env.event.is_some_and(|event| {
                        matches!(event,
                    EventPattern::LeavesBattlefield { object, without_dying: false, to }
                        if *object == Pred::source() && to.is_none())
                    }) =>
            {
                Ok(Tiers::EXECUTES)
            }
            Verb::ReturnFromLinkedExile => unaudited("linked exile return event"),
            _ => foreign(verb),
        }
    }

    fn nested_entry(&self, walk: &Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        if matches!(verb, Verb::Move {
            what: SetExpr::One { object: Ref::Target { slot } },
            to: Destination::OwnerHand,
        } if walk.domain(*slot)? == &TargetDomain::StackOrBattlefield)
        {
            return unaudited("cross-zone target in nested control");
        }
        // CR 608.2n: the resolving spell leaves the stack only as its final
        // top-level instruction.
        if walk.env.context == Context::Spell
            && matches!(
                verb,
                Verb::Move {
                    what: SetExpr::One {
                        object: Ref::Source
                    },
                    ..
                }
            )
        {
            return unaudited("resolving spell movement needs a top-level instruction");
        }
        Ok(())
    }

    fn nested(&self, _walk: &Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::Move {
                to: Destination::OwnerLibraryShuffled,
                ..
            } => unaudited("library shuffle movement needs a top-level instruction"),
            Verb::Move {
                to: Destination::BattlefieldWithEffects { .. },
                ..
            } => unaudited("entry effects require a direct instruction"),
            _ => nested_default(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::ReturnFromLinkedExile => {
                out.insert(Capability::LinkedZoneReturnV1);
            }
            Verb::Move { what, to } => capabilities(what, to, out),
            _ => foreign(verb),
        }
    }
}

impl Walk<'_, '_> {
    pub(super) fn destination(&mut self, to: &Destination) -> Result<(), KirError> {
        self.move_destination(to, false, false)
    }

    /// CR 701.40a: a card a player chooses from their hand may enter face
    /// down. Several would arrive in an order read from their hidden faces
    /// (CR 708.5), so only one may.
    pub(super) fn search_destination(&mut self, search: &SearchSpec) -> Result<(), KirError> {
        if matches!(
            search.to,
            Destination::Battlefield {
                face: EntryFace::Transformed,
                ..
            }
        ) {
            return unaudited("transformed search entry");
        }
        let one = search.maximum.as_fixed().and_then(Quantity::to_u32) == Some(1);
        self.move_destination(&search.to, false, one && search.from == SelectionZone::Hand)
    }

    fn move_destination(
        &mut self,
        to: &Destination,
        successor: bool,
        hand: bool,
    ) -> Result<(), KirError> {
        match to {
            Destination::Battlefield {
                controller,
                tapped,
                counters,
                attacking,
                face,
            } => {
                // CR 708.2a: only a successor move supplies a listing.
                // Manifest's audited member, or a card chosen from a hand,
                // uses the default (CR 701.40a).
                if let Some(entry) = face.face_down() {
                    if *tapped || !counters.is_empty() || attacking.is_some() {
                        return unaudited("face-down entry modifiers");
                    }
                    match entry.listing.as_deref() {
                        Some(listing) if successor && !entry.ward => listing.check()?,
                        None if hand || !self.manifested.is_empty() => {}
                        _ => return unaudited("face-down entry"),
                    }
                }
                self.player(controller)?;
                self.attack_entry(attacking.as_ref())?;
                counters
                    .iter()
                    .try_for_each(|entry| self.amount(&entry.amount))
            }
            Destination::Exile {
                counters,
                face_down,
            } => {
                // CR 406.3: `audit_move` admits the one set that goes there.
                if *face_down && !self.scan && self.looked.is_empty() {
                    return unaudited("face-down exile");
                }
                counters
                    .iter()
                    .try_for_each(|entry| self.amount(&entry.amount))
            }
            // CR 401.7: the first card from the top is the top.
            Destination::OwnerLibraryNth { depth: 0 | 1 } => unaudited("library depth"),
            Destination::ExileUntilSourceLeaves
            | Destination::ExileLinkedToSource { .. }
            | Destination::OwnerLibraryNth { .. }
            | Destination::OwnerHand
            | Destination::OwnerLibraryTop
            | Destination::OwnerLibraryBottom
            | Destination::OwnerLibraryBottomRandom
            | Destination::OwnerLibraryShuffled
            | Destination::OneTappedRestOwnerHand
            | Destination::OwnerGraveyard => Ok(()),
            Destination::BattlefieldWithEffects {
                controller,
                counters,
                changes,
            } => {
                self.player(controller)?;
                counters
                    .iter()
                    .try_for_each(|entry| self.amount(&entry.amount))?;
                self.entry_changes(changes)
            }
        }
    }

    /// CR 110.2a, 608.2f: every member of `set` enters in one event, each
    /// under its owner's control. The set is the cards a trigger took, matching
    /// cards of the graveyards, an earlier step's exiled cards, or the cards
    /// linked to the source (CR 607.2a).
    pub(super) fn owner_return(
        &mut self,
        var: u32,
        set: &SetExpr,
        body: &Node,
    ) -> Result<(), KirError> {
        self.set(set)?;
        if !self.scan {
            match set {
                set if self.takes(set) => {}
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyards,
                    filter,
                } => Self::graveyard_card_filter(filter)?,
                SetExpr::Past {
                    reached: Some(ZoneExpr::Exile),
                    ..
                }
                | SetExpr::LinkedExile { .. } => {}
                _ => return unaudited("owner return set"),
            }
        }
        self.bind(var, RefKind::Object)?;
        let outer = self.returned_member.replace(var);
        let result = self.nested(body, false);
        self.returned_member = outer;
        self.bound.pop();
        result
    }

    fn audit_move(&self, what: &SetExpr, to: &Destination) -> Result<Tiers, KirError> {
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
            ) if controller.is_you() && counters.is_empty() => Ok(Tiers::EXECUTES),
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

    /// CR 607.2a: the plain exile a triggered or activated ability's
    /// face-up linked exile is admitted as. `None` for any other move.
    pub(super) fn linked_as_plain(&self, to: &Destination) -> Option<Destination> {
        (*to == Destination::ExileLinkedToSource { face_down: false }
            && matches!(self.env.context, Context::Triggered | Context::Activated))
        .then(Destination::exile)
    }

    /// CR 108.3, 608.2h: the owner of a target off the stack, or the
    /// controller of a target whose frame records it, names one player.
    fn target_relation_player(&self, of: &PlayerExpr) -> Result<bool, KirError> {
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
    fn audit_target_move(&self, slot: u32, to: &Destination) -> Result<Tiers, KirError> {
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

/// Exiling one announced player's graveyard has its own capability, as has
/// shuffling a hand or graveyards (CR 404.1, 701.24c). Board-wide movement
/// shares the reviewed wipe surface. A single object's capability follows its
/// destination.
fn capabilities(what: &SetExpr, to: &Destination, out: &mut BTreeSet<Capability>) {
    for entry in to.entry_counters() {
        super::counters::capabilities(&entry.counter, &entry.amount, out);
    }
    match what {
        SetExpr::Matching { .. } if *to == Destination::OwnerLibraryShuffled => {
            out.insert(Capability::OwnerLibraryShuffleMoveV1);
        }
        SetExpr::Matching {
            zone: ZoneExpr::Graveyard { .. },
            ..
        } => {
            out.insert(Capability::EntryGraveyardExileV1);
        }
        SetExpr::Matching { .. } => {
            out.insert(Capability::BoardWipesV1);
        }
        // CR 607.2a: a linked ability moves the cards its pair exiled.
        SetExpr::LinkedExile { .. } => {
            out.insert(Capability::LinkedZoneReturnV1);
        }
        SetExpr::One { .. } => {
            out.insert(match to {
                Destination::ExileUntilSourceLeaves | Destination::ExileLinkedToSource { .. } => {
                    Capability::LinkedZoneReturnV1
                }
                Destination::OwnerHand => Capability::OwnerHandMoveV1,
                Destination::OwnerLibraryTop => Capability::OwnerLibraryTopMoveV1,
                Destination::OwnerLibraryBottom | Destination::OwnerLibraryNth { .. } => {
                    Capability::OwnerLibraryBottomMoveV1
                }
                Destination::OwnerLibraryShuffled => Capability::OwnerLibraryShuffleMoveV1,
                Destination::Battlefield { .. } | Destination::BattlefieldWithEffects { .. } => {
                    Capability::GraveyardRecursionV1
                }
                _ => Capability::PermanentRemovalV1,
            });
        }
        SetExpr::Union { parts } => {
            for part in parts {
                capabilities(part, to, out);
            }
        }
        SetExpr::Targets { .. } if *to == Destination::OwnerLibraryShuffled => {
            out.insert(Capability::OwnerLibraryShuffleMoveV1);
        }
        SetExpr::Targets { .. }
            if matches!(
                to,
                Destination::ExileLinkedToSource { .. } | Destination::ExileUntilSourceLeaves
            ) =>
        {
            out.insert(Capability::LinkedZoneReturnV1);
        }
        SetExpr::Pool { .. }
        | SetExpr::Targets { .. }
        | SetExpr::Past { .. }
        | SetExpr::EventMembers { .. }
        | SetExpr::DamageSources { .. }
        | SetExpr::TappedFor { .. }
        | SetExpr::Revealed { .. } => {}
    }
}

impl FaceDownListing {
    // CR 205.2, 205.3, 208.3: permanent types, their subtypes, and
    // both stats exactly when the effect makes a creature.
    fn check(&self) -> Result<(), KirError> {
        let creature = self.types.contains(&CardKind::Creature);
        if self.types.is_empty()
            || self.types.iter().any(|kind| {
                !matches!(
                    kind,
                    CardKind::Land
                        | CardKind::Artifact
                        | CardKind::Creature
                        | CardKind::Enchantment
                )
            })
            || self.types.iter().collect::<BTreeSet<_>>().len() != self.types.len()
            || self.subtypes.iter().collect::<BTreeSet<_>>().len() != self.subtypes.len()
            || self.subtypes.iter().any(|s| {
                subtype_card_type(s).is_none_or(|kind| !self.types.contains(&kind))
                    || s == "Aura"
                    || crate::unsupported_rules_subtype(s)
            })
            || self.power.is_some() != creature
            || self.toughness.is_some() != creature
        {
            return unaudited("face-down characteristics");
        }
        Ok(())
    }
}
