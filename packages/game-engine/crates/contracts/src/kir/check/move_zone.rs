//! Zone changes (CR 400.3, 400.7). The move signature checks the subject set and destination.
//! Public graveyard sets can go to exile. Return to hand from a set admits
//! the mover's graveyard only; battlefield entry also admits every graveyard
//! at once. Another single graveyard's entry remains on the single-target
//! path with its reviewed target constraints.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! `origin` says where the named cards are and what is known of them;
//! `accepts` says whether they may go to a place.

mod accepts;
mod origin;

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
                    Destination::Library {
                        at: LibraryPlace::Shuffled { .. },
                        ..
                    }
                    | Destination::Exile {
                        face_down: false, ..
                    }
                    | Destination::OwnerHand,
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
                walk.move_destination(to, false)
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
                walk.move_destination(to, walk.hand_pick(what))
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
            Verb::Move { what, to } => walk.admits(what, to),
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
            what: SetExpr::One { object: Ref::Target { slot, .. } },
            to: Destination::OwnerHand,
        } if walk.target(*slot)?.route() == Some(TargetRoute::StackOrBattlefield))
        {
            return unaudited("cross-zone target in nested control");
        }
        // CR 608.2n: the resolving spell leaves the stack only as its final
        // instruction, whole or under one "if".
        if walk.env.context == Context::Spell
            && !walk.departs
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
        // CR 708.2a: only a move proves which cards enter face down.
        if let Destination::Battlefield { face, .. } = to
            && face.face_down().is_some_and(|entry| !entry.mana_turn_up)
        {
            return unaudited("face-down entry");
        }
        self.move_destination(to, false)
    }

    /// Where a search puts its cards.
    pub(super) fn search_destination(&mut self, search: &SearchSpec) -> Result<(), KirError> {
        if let Destination::Battlefield {
            face,
            attached,
            changes,
            ..
        } = &search.to
            && (*face == EntryFace::Transformed || attached.is_some() || !changes.is_empty())
        {
            return unaudited("search entry modifiers");
        }
        self.destination(&search.to)
    }

    /// CR 701.40a: whether `what` is a card a player chose from their hand,
    /// which may enter face down. Several would arrive in an order read from
    /// their hidden faces (CR 708.5), so only one may.
    fn hand_pick(&self, what: &SetExpr) -> bool {
        matches!(what, SetExpr::Pool { pool: Ref::BoundVar { id } }
            if self.single_vars.contains(id) && self.card_pool(*id).is_some_and(|pool| pool.hand))
    }

    fn move_destination(&mut self, to: &Destination, hand: bool) -> Result<(), KirError> {
        match to {
            Destination::Battlefield {
                controller,
                tapped,
                counters,
                attacking,
                face,
                attached,
                changes,
            } => {
                // CR 701.40a: only an audited member, or a card chosen from a
                // hand, is manifested.
                if let Some(entry) = face.face_down() {
                    if *tapped || !counters.is_empty() || attacking.is_some() || !changes.is_empty()
                    {
                        return unaudited("face-down entry modifiers");
                    }
                    if !entry.mana_turn_up {
                        entry.check()?;
                    } else if entry.listing.is_some() || !hand && self.manifested.is_empty() {
                        return unaudited("face-down entry");
                    }
                }
                self.player(controller)?;
                self.attack_entry(attacking.as_ref())?;
                counters
                    .iter()
                    .try_for_each(|entry| self.amount(&entry.amount))?;
                attached.iter().try_for_each(|host| self.set(host))?;
                if changes.is_empty() {
                    return Ok(());
                }
                self.entry_changes(changes)
            }
            Destination::Exile {
                counters,
                face_down,
            } => {
                // CR 406.3: `admits` takes the one set that goes there.
                if *face_down && !self.scan && self.looked.is_empty() {
                    return unaudited("face-down exile");
                }
                counters
                    .iter()
                    .try_for_each(|entry| self.amount(&entry.amount))
            }
            Destination::Library { at, order } => {
                // CR 401.4: only cards put together on the bottom are ever
                // printed in a random order.
                match order {
                    LibraryOrder::Random if *at != LibraryPlace::Bottom => {
                        return unaudited("library order");
                    }
                    LibraryOrder::By { .. } if matches!(at, LibraryPlace::Shuffled { .. }) => {
                        return unaudited("library order");
                    }
                    LibraryOrder::By { player } => self.control_player(player, true)?,
                    LibraryOrder::Owner | LibraryOrder::Random => {}
                }
                match at {
                    // CR 401.7: the first card from the top is the top.
                    LibraryPlace::Nth { depth: 0 | 1 } => unaudited("library depth"),
                    LibraryPlace::Shuffled { whose } => self.player(whose),
                    _ => Ok(()),
                }
            }
            Destination::ExileUntilSourceLeaves
            | Destination::ExileLinkedToSource { .. }
            | Destination::OwnerHand
            | Destination::OneTappedRestOwnerHand
            | Destination::OwnerGraveyard
            | Destination::Command => Ok(()),
        }
    }

    /// CR 110.2a, 608.2f: every member of `set` enters in one event, each
    /// under its owner's control. The set is the cards a trigger took, matching
    /// cards of the graveyards, an earlier step's exiled cards, the cards linked
    /// to the source (CR 607.2a), or cards the players chose.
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
                } => self.reads(&ZoneExpr::Graveyards, filter)?,
                SetExpr::Past {
                    reached: Some(ZoneExpr::Exile),
                    ..
                }
                | SetExpr::LinkedExile { .. } => {}
                // CR 608.2d: what each player picked from their own cards.
                SetExpr::Pool {
                    pool: Ref::BoundVar { id },
                } if self.card_pool(*id).is_some() => {}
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
        SetExpr::Matching { .. } if to.shuffles().is_some() => {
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
                Destination::Library { at, .. } => match at {
                    LibraryPlace::Top => Capability::OwnerLibraryTopMoveV1,
                    LibraryPlace::Bottom | LibraryPlace::Nth { .. } => {
                        Capability::OwnerLibraryBottomMoveV1
                    }
                    LibraryPlace::Shuffled { .. } => Capability::OwnerLibraryShuffleMoveV1,
                },
                Destination::Battlefield { .. } => Capability::GraveyardRecursionV1,
                _ => Capability::PermanentRemovalV1,
            });
        }
        SetExpr::Union { parts } => {
            for part in parts {
                capabilities(part, to, out);
            }
        }
        SetExpr::Targets { .. } if to.shuffles().is_some() => {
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

impl FaceDownEntry {
    /// CR 708.2a: a permanent that is neither manifested nor cloaked.
    pub(super) fn check(&self) -> Result<(), KirError> {
        if self.ward || self.mana_turn_up {
            return unaudited("face-down entry");
        }
        self.listing.iter().try_for_each(|listing| listing.check())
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
