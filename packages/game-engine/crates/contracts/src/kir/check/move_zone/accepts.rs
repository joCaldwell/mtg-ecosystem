//! Whether named cards may go to a place (CR 400.3, 400.7).

use super::super::{KirError, Tiers, Walk, unaudited, union_shape};
use super::origin::{At, CROSS_ZONE, Named, Origin, Whose};
use crate::kir::{
    Change, Context, Destination, EntryFace, EventAct, EventObjectRole, LibraryOrder, LibraryPlace,
    Past, PlayerExpr, Pred, Ref, SetExpr, ZoneExpr,
};

/// The place of a [`Destination`], without how the cards arrive there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Exile,
    /// CR 610.3: until the source leaves.
    ExileUntil,
    /// CR 607.2a, 406.3: linked and face down, or linked by a spell.
    FaceDownExile,
    Hand,
    Graveyard,
    Command,
    Top,
    Bottom,
    Nth,
    BottomRandom,
    Shuffled,
    Battlefield,
}

const LIBRARY: &[Place] = &[
    Place::Top,
    Place::Bottom,
    Place::Nth,
    Place::BottomRandom,
    Place::Shuffled,
];
const EXILES: &[Place] = &[Place::Exile, Place::ExileUntil];

/// What is named, where it is, and the places it can't go yet.
type Closed = (&'static [Named], &'static [At], &'static [&'static [Place]]);

/// The pairs no rule forbids that nothing executes yet. A pair leaves this
/// list in the change that gives the engine the same origin.
const CLOSED: &[Closed] = {
    use At::{
        Battlefield, BattlefieldOrGraveyard, Command, Exile, Graveyard, Hand, Hidden, Public,
        Stack, StackObject, Unproven,
    };
    use Named::*;
    use Place as P;
    &[
        (
            &[Spell],
            &[Stack],
            &[&[P::ExileUntil, P::Graveyard, P::Battlefield, P::BottomRandom]],
        ),
        (
            &[Source],
            &[Battlefield],
            &[&[P::ExileUntil, P::Graveyard, P::BottomRandom]],
        ),
        (
            &[Source],
            &[Graveyard],
            &[&[P::ExileUntil, P::Graveyard, P::BottomRandom]],
        ),
        (
            &[Source],
            &[Hand],
            &[EXILES, &[P::Graveyard, P::BottomRandom]],
        ),
        (
            &[Source],
            &[Exile],
            &[
                EXILES,
                &[
                    P::Bottom,
                    P::Nth,
                    P::BottomRandom,
                    P::Shuffled,
                    P::Battlefield,
                ],
            ],
        ),
        (
            &[Source],
            &[Stack],
            &[
                EXILES,
                &[
                    P::Graveyard,
                    P::Bottom,
                    P::Nth,
                    P::BottomRandom,
                    P::Shuffled,
                ],
            ],
        ),
        (&[Source], &[Stack], &[&[P::Battlefield]]),
        (
            &[Host],
            &[Battlefield],
            &[&[P::ExileUntil, P::Graveyard, P::BottomRandom]],
        ),
        (
            &[AuraCard],
            &[Graveyard],
            &[EXILES, LIBRARY, &[P::Graveyard]],
        ),
        (&[Became], &[Public], &[&[P::ExileUntil, P::BottomRandom]]),
        (
            &[Event],
            &[Battlefield],
            &[&[P::ExileUntil, P::Graveyard, P::BottomRandom]],
        ),
        (
            &[Target],
            &[Stack],
            &[
                EXILES,
                &[P::Nth, P::BottomRandom, P::Shuffled, P::Graveyard],
            ],
        ),
        (
            &[Target],
            &[StackObject],
            &[EXILES, LIBRARY, &[P::Hand, P::Graveyard]],
        ),
        (
            &[Target],
            &[Battlefield],
            &[&[P::Graveyard, P::BottomRandom]],
        ),
        (
            &[Target],
            &[Graveyard],
            &[&[P::ExileUntil, P::Graveyard, P::Nth, P::BottomRandom]],
        ),
        (
            &[Target, Targets],
            &[BattlefieldOrGraveyard],
            &[&[P::ExileUntil, P::Graveyard, P::Nth, P::BottomRandom]],
        ),
        (&[Targets], &[Battlefield], &[&[P::Graveyard]]),
        (&[Targets], &[Graveyard], &[&[P::Graveyard]]),
        (
            &[Taken, Earlier],
            &[Battlefield, Public],
            &[&[P::ExileUntil]],
        ),
        (
            &[Taken],
            &[Unproven],
            &[&[P::ExileUntil, P::Graveyard], LIBRARY],
        ),
        (&[Earlier], &[Battlefield], &[&[P::BottomRandom]]),
        (
            &[Member],
            &[Public],
            &[EXILES, LIBRARY, &[P::Hand, P::Graveyard]],
        ),
        (&[Pick], &[Public], &[&[P::ExileUntil, P::Graveyard]]),
        (&[Pick], &[Exile], &[EXILES]),
        (
            &[Pick],
            &[Unproven],
            &[&[P::ExileUntil, P::Graveyard], LIBRARY],
        ),
        (
            &[Pick],
            &[Hand],
            &[&[P::ExileUntil, P::Hand, P::Graveyard, P::BottomRandom]],
        ),
        (
            &[Pick],
            &[Command],
            &[EXILES, LIBRARY, &[P::Graveyard, P::Battlefield]],
        ),
        (
            &[Filter],
            &[Command],
            &[EXILES, LIBRARY, &[P::Hand, P::Graveyard, P::Battlefield]],
        ),
        (&[Shown], &[Hidden, Hand], &[&[P::ExileUntil]]),
        (&[Filter], &[Battlefield], &[&[P::ExileUntil, P::Graveyard]]),
        (&[Filter], &[Graveyard], &[&[P::ExileUntil, P::Graveyard]]),
        (
            &[Filter],
            &[Hand],
            &[&[P::ExileUntil, P::Hand, P::Graveyard]],
        ),
        (&[Filter], &[Hand], &[&[P::Battlefield]]),
        (
            &[Filter],
            &[Hidden, Exile, Stack, Unproven],
            &[
                LIBRARY,
                &[P::ExileUntil, P::Hand, P::Graveyard, P::Battlefield],
            ],
        ),
        (&[Filter], &[Exile, Stack, Unproven], &[&[P::Exile]]),
    ]
};

fn closed(from: &Origin<'_>, place: Place) -> bool {
    use Place as P;
    // Whose cards: the sets of one player's zone that nothing moves yet.
    let owner = match (from.named, from.at, place) {
        (Named::Filter, At::Graveyard, P::Hand | P::Battlefield) => match from.whose {
            Whose::You | Whose::Everyone => false,
            Whose::AnyTarget | Whose::Player | Whose::Unsaid => true,
        },
        (Named::Filter, At::Graveyard | At::Hand | At::Hidden, P::Exile | P::Shuffled) => {
            from.whose == Whose::Unsaid
        }
        _ => false,
    };
    // CR 701.24c: nothing names every owner of several earlier cards.
    let owners =
        matches!(from.named, Named::Taken | Named::Earlier) && !from.one && place == P::Shuffled;
    owner
        || owners
        || CLOSED.iter().any(|(named, at, places)| {
            named.contains(&from.named)
                && at.contains(&from.at)
                && places.iter().any(|places| places.contains(&place))
        })
}

impl Walk<'_, '_> {
    /// CR 607.2a, 610.3: an exile until the source leaves moves the same cards as its
    /// plain exile; the link only records them.
    pub(in super::super) fn links(&self, to: &Destination) -> bool {
        matches!(to, Destination::ExileUntilSourceLeaves)
            && matches!(self.env.context, Context::Triggered | Context::Activated)
    }

    fn place(&self, to: &Destination) -> Place {
        match to {
            to if self.links(to) => Place::Exile,
            Destination::Exile {
                face_down: true, ..
            } => Place::FaceDownExile,
            Destination::Exile { .. } => Place::Exile,
            Destination::ExileUntilSourceLeaves => Place::ExileUntil,

            Destination::OwnerHand => Place::Hand,
            Destination::OwnerGraveyard => Place::Graveyard,
            Destination::Command => Place::Command,
            Destination::Library { at, order } => match at {
                LibraryPlace::Bottom if *order == LibraryOrder::Random => Place::BottomRandom,
                LibraryPlace::Top => Place::Top,
                LibraryPlace::Bottom => Place::Bottom,
                LibraryPlace::Nth { .. } => Place::Nth,
                LibraryPlace::Shuffled { .. } => Place::Shuffled,
            },
            Destination::Battlefield { .. } => Place::Battlefield,
        }
    }

    /// Whether `what` may be moved `to` a place, and the tiers that do it.
    pub(super) fn admits(&self, what: &SetExpr, to: &Destination) -> Result<Tiers, KirError> {
        if let Some(shown) = what.shown_cards()
            && self
                .inspected_zone(shown.var)
                .is_some_and(|zone| zone.outside)
        {
            return if *to == Destination::OwnerHand && self.single_vars.contains(&shown.var) {
                Ok(Tiers::ALL)
            } else {
                unaudited("outside card destination")
            };
        }
        // A link the source itself carries into exile has no reader.
        if self.links(to) && what.parts().contains(&SetExpr::source()) {
            return unaudited("source exile linked to itself");
        }
        if let Some(whose) = to.shuffles() {
            self.names(whose)?;
        }
        let SetExpr::Union { parts } = what else {
            let from = self.origin(what)?;
            self.shuffles_for(what, &from, to)?;
            return self.accepts(to, &from);
        };
        self.arrives(to, None)?;
        match self.place(to) {
            // CR 400.3, 701.24c-d: a single shuffle may gather objects
            // from several zones. Each part identifies its own library.
            Place::Shuffled => {
                union_shape(parts)?;
                parts.iter().try_fold(Tiers::ALL, |tiers, part| {
                    let from = self.origin(part)?;
                    if from.named == Named::Spell {
                        return unaudited("resolving spell leaves separately");
                    }
                    self.shuffles_for(part, &from, to)?;
                    Ok(tiers.meet(self.accepts(to, &from)?))
                })
            }
            // CR 400.3, 608.2c, 700.1: "return A and B to their owners'
            // hands", "exile all creatures and graveyards": each part
            // admitted alone, moved in one event.
            Place::Exile | Place::Hand => Self::union_audit(parts, |part| {
                let from = self.origin(part)?;
                if !matches!(from.at, At::Battlefield | At::Graveyard | At::Hand) {
                    return unaudited("union part of a move");
                }
                self.accepts(to, &from)
            }),
            _ => unaudited("verb"),
        }
    }

    /// CR 400.3, 701.24c-d: the players who shuffle include the owner of every
    /// card `what` can name. Otherwise a card would keep a known position.
    fn shuffles_for(
        &self,
        what: &SetExpr,
        from: &Origin<'_>,
        to: &Destination,
    ) -> Result<(), KirError> {
        let Some(whose) = to.shuffles() else {
            return Ok(());
        };
        let members = match whose {
            PlayerExpr::Union { members } => members.as_slice(),
            whose => std::slice::from_ref(whose),
        };
        let names = |test: &dyn Fn(&PlayerExpr) -> bool| {
            members.contains(&PlayerExpr::EachPlayer) || members.iter().any(test)
        };
        let owns = |object: &Ref| {
            names(&|player| matches!(player, PlayerExpr::OwnerOf { object: of } if of == object))
        };
        let covered = match what {
            SetExpr::One { object } => {
                owns(object)
                    || (from.owner.as_ref()).is_some_and(|owner| names(&|player| player == owner))
            }
            SetExpr::Targets { slots } => {
                (from.owner.as_ref()).is_some_and(|owner| names(&|player| player == owner))
                    || slots.iter().all(|slot| owns(&Ref::target(*slot)))
            }
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of } | ZoneExpr::Hand { of },
                ..
            } => names(&|player| player == of),
            SetExpr::Pool { .. }
            | SetExpr::Without { .. }
            | SetExpr::Past {
                of: Past::Shown { .. },
                ..
            } => (from.owner.as_ref()).is_some_and(|owner| names(&|player| player == owner)),
            _ => names(&|_| false),
        };
        if covered {
            Ok(())
        } else {
            unaudited("shuffled library owner")
        }
    }

    fn accepts(&self, to: &Destination, from: &Origin<'_>) -> Result<Tiers, KirError> {
        self.arrives(to, Some(from))?;
        let refused = match from.named {
            Named::Target if from.at == At::StackOrBattlefield => CROSS_ZONE,
            Named::Target => "move target destination",
            _ => "verb",
        };
        let place = self.place(to);
        if matches!(from.named, Named::Target | Named::Targets)
            && match from.at {
                At::Exile => !matches!(
                    to,
                    Destination::OwnerHand
                        | Destination::OwnerGraveyard
                        | Destination::Battlefield { .. }
                ),
                At::BattlefieldOrExile => !matches!(to, Destination::OwnerHand),
                _ => false,
            }
        {
            return unaudited("unsupported targeted exile move");
        }
        // CR 406.3, 701.40a: `arrives` proved who may see these.
        if matches!(
            to,
            Destination::Exile {
                face_down: true,
                ..
            }
        ) || matches!(to, Destination::Battlefield { face, .. } if manifests(face))
        {
            return Ok(Tiers::EXECUTES);
        }
        self.lawful(to, place, from, refused)?;
        if closed(from, place) {
            return unaudited(refused);
        }
        if let Some(refusal) = &from.refusal {
            return Err(refusal.clone());
        }
        // The reviewed higher-tier shapes keep their tier labels.
        let searched = from.named == Named::Target
            && from.at == At::Battlefield
            && from.creature
            && matches!(place, Place::Hand | Place::Top);
        Ok(if searched {
            Tiers::SEARCH_HOSTING
        } else {
            Tiers::EXECUTES
        })
    }

    /// How the cards arrive: face down, attacking, or with counters. `None`
    /// is a union, whose parts are read after it.
    fn arrives(&self, to: &Destination, from: Option<&Origin<'_>>) -> Result<(), KirError> {
        // CR 406.3: cards the controller alone looked at in a library are
        // exiled face down, so exactly that player may look at them; nobody
        // may look at cards exiled that way from a hand.
        if let Destination::Exile {
            face_down: true,
            counters,
        } = to
        {
            return match from {
                Some(from)
                    if counters.is_empty()
                        && (from.looked
                            || from.at == At::Hand
                                && matches!(from.named, Named::Filter | Named::Pick)) =>
                {
                    Ok(())
                }
                _ => unaudited("face-down exile"),
            };
        }
        if let Destination::Battlefield {
            attacking,
            attached,
            changes,
            face,
            ..
        } = to
        {
            self.audit_attack_entry(attacking.as_ref())?;
            if let Some(host) = attached {
                self.named_host(host)?;
                if !face.is_front() {
                    return unaudited("attached entry face");
                }
            }
            // CR 708.5: the order several unseen cards arrive in would tell
            // something of them.
            if face.face_down().is_some_and(|entry| !entry.mana_turn_up)
                && !from
                    .is_some_and(|from| !matches!(from.at, At::Hand | At::Hidden | At::Unproven))
            {
                return unaudited("face-down entry of unseen cards");
            }
            // CR 611.2e, 205.3d: color, keywords and added creature types
            // apply on entry. Types apply only with a matching card type.
            if changes.iter().any(|change| {
                !matches!(
                    change,
                    Change::Colors { .. }
                        | Change::AddKeywords { .. }
                        | Change::Subtypes {
                            op: crate::kir::ChangeOp::Add,
                            ..
                        }
                )
            }) && !from.is_some_and(|from| from.creature || from.named == Named::Became)
            {
                return unaudited("entry characteristics on this move");
            }
        }
        // CR 701.40a: a manifested card must belong to the manifesting
        // player's audited prefix.
        if let Destination::Battlefield {
            face, controller, ..
        } = to
            && manifests(face)
        {
            // CR 701.40a: so may one card its player chose from their hand.
            if from.is_some_and(|from| {
                from.named == Named::Pick
                    && from.at == At::Hand
                    && from.one
                    && from.taker.as_ref() == Some(controller)
            }) {
                return Ok(());
            }
            return match from.and_then(|from| from.object) {
                Some(Ref::BoundVar { id })
                    if (self.manifested.iter())
                        .any(|(member, player)| member == id && player == controller) =>
                {
                    Ok(())
                }
                _ => unaudited("face-down entry"),
            };
        }
        // CR 122.6, 614.1c: counters ride any entry. CR 702.62a: a spell
        // exiles itself with counters on it, as a printed target is exiled.
        let counters = to.entry_counters();
        if counters.is_empty() {
            return Ok(());
        }
        let exiled = matches!(to, Destination::Exile { .. });
        let entered = matches!(to, Destination::Battlefield { .. });
        let only = to.counted_entrants();
        if counters.iter().any(|entry| entry.only.as_ref() != only)
            || only.is_some_and(|only| !entered || !only.characteristics_only())
        {
            return unaudited("entry counters for some entrants");
        }
        if !from.is_some_and(|from| match from.named {
            Named::Target | Named::Targets | Named::Became => true,
            Named::Spell => exiled,
            _ => entered && from.at != At::Unproven,
        }) {
            return unaudited("entry counters on this move");
        }
        for entry in counters {
            // CR 122.1, 306.5b: loyalty comes from the printed value.
            if !entry.counter.valid() {
                return unaudited("entry counter kind");
            }
            Self::fixed_at_least(&entry.amount, 1, "entry counter amount")?;
        }
        Ok(())
    }

    /// CR 301.5e, 303.4i: the host an entry names is one permanent, possibly
    /// gone when the cards enter.
    pub(in crate::kir::check) fn named_host(&self, host: &SetExpr) -> Result<(), KirError> {
        let host = self.origin(host)?;
        let one = host.one && (host.at == At::Battlefield || named_alive(host.named));
        match host.refusal {
            Some(refusal) => Err(refusal),
            None if one => Ok(()),
            None => unaudited("entry host"),
        }
    }

    /// What the rules allow of the pair, whether or not anything executes it.
    fn lawful(
        &self,
        to: &Destination,
        place: Place,
        from: &Origin<'_>,
        refused: &str,
    ) -> Result<(), KirError> {
        let triggered = self.env.context == Context::Triggered;
        let lawful = match place {
            // CR 120.1, 400.7: of an event's objects, those on the battlefield.
            Place::Exile => match from.named {
                Named::Event => {
                    triggered
                        && matches!(from.object, Some(Ref::EventObject { role })
                        if self.damaged(*role)
                            || self.env.event.is_some_and(|event| {
                                event.supplies_battlefield_object(*role)
                            }))
                }
                Named::Filter if matches!(from.at, At::Hand | At::Hidden) => from.whole,
                Named::Other | Named::Manifested => false,
                Named::Target => !matches!(from.at, At::StackOrBattlefield | At::Unproven),
                _ => true,
            },
            // CR 610.3a-b, 715.2b: only the source's own arrival, or a
            // counter threshold on it, identifies the object to watch.
            Place::ExileUntil => {
                if from.named == Named::Targets && from.at != At::Battlefield {
                    return unaudited("simultaneous battlefield target domain");
                }
                if from.named == Named::Targets && !self.watches_source() {
                    return unaudited("move target destination");
                }
                self.watches_source() && from.at == At::Battlefield
            }
            // CR 607.2a, 406.3: an ability exiles cards of a hand or that an
            // enclosing inspection shows face down, linked to its source.
            Place::FaceDownExile => {
                (from.named == Named::Shown || from.at == At::Hand)
                    && matches!(self.env.context, Context::Triggered | Context::Activated)
            }
            Place::Hand => match from.named {
                Named::Target if from.at == At::StackOrBattlefield => {
                    if self.env.context == Context::Activated {
                        return unaudited("move target destination");
                    }
                    true
                }
                Named::Target if from.at == At::Stack => self.env.context != Context::Activated,
                // CR 400.3, 400.7: the live battlefield object of the event.
                Named::Event => {
                    matches!(from.object, Some(Ref::EventObject { role })
                    if self.env.event.is_some_and(|event| {
                        event.supplies_battlefield_object(*role)
                    }))
                }
                Named::Targets => true,
                _ => from.at != At::Unproven || named_alive(from.named),
            },
            // CR 400.7, 702.35a: an ability functioning in exile puts its
            // card, the same object, into its owner's graveyard.
            Place::Graveyard => {
                (from.at != At::Unproven || named_alive(from.named))
                    && from.at != At::StackOrBattlefield
                    && (from.named != Named::Source || triggered)
            }
            // CR 903.9: "each commander they control".
            Place::Command => from.named == Named::Filter && from.at == At::Battlefield,
            Place::Top | Place::Bottom | Place::Nth if from.named == Named::Shown => {
                // CR 401.4, 701.20e: whoever orders the cards sees them. A
                // hand's owner knows it; another player's private look at a
                // library is ordered by that player.
                let seen = match (&from.viewer, to.orderer()) {
                    (None, _) => true,
                    (Some(viewer), Some(orderer)) => viewer == orderer,
                    (Some(viewer), None) => {
                        from.at == At::Hand || from.owner.as_ref() == Some(viewer)
                    }
                };
                if !seen {
                    return unaudited("foreign ordered library");
                }
                true
            }
            Place::Top | Place::Bottom | Place::Nth
                if to.orderer().is_some()
                    && !matches!(from.named, Named::Target | Named::Targets) =>
            {
                false
            }
            // CR 401.1, 404.1, 701.24c: a set of a hand is all of it, even
            // if no card moves. A death's card is where it went.
            Place::Shuffled => match from.named {
                Named::Filter => from.whole || from.at != At::Hand,
                Named::Became => triggered && self.event_is(|event| event.act == EventAct::Dies),
                _ => from.at != At::StackOrBattlefield && from.at != At::Unproven,
            },
            // CR 401.7: a spell or permanent goes to its owner's library.
            Place::Top | Place::Bottom if from.at == At::StackOrBattlefield => {
                from.named == Named::Target && self.env.context != Context::Activated
            }
            Place::Top | Place::Bottom | Place::Nth | Place::BottomRandom => {
                from.at != At::StackOrBattlefield && from.at != At::Unproven
            }
            Place::Battlefield => {
                self.enters_under(to, from)
                    && (from.named != Named::Filter || from.at != At::Battlefield)
            }
        };
        if lawful { Ok(()) } else { unaudited(refused) }
    }

    /// CR 110.2a: whether the entrants arrive under a controller their
    /// words name, from somewhere they can enter from.
    fn enters_under(&self, to: &Destination, from: &Origin<'_>) -> bool {
        let controller = match to {
            Destination::Battlefield { controller, .. } => controller,
            _ => return false,
        };
        let you = controller.is_you();
        let owner =
            matches!(controller, PlayerExpr::OwnerOf { object } if Some(object) == from.object);
        match from.named {
            // CR 400.7e, 603.6c: a dies or exile-leave trigger returns the
            // card the permanent became. An Enters event's is already there.
            Named::Became => {
                (you || owner)
                    && (self.env.event).is_some_and(|event| {
                        event.supplies_object(EventObjectRole::ZoneChangeSuccessor)
                    })
                    && self.event_is(|event| {
                        matches!(
                            event.act,
                            EventAct::Dies | EventAct::Leaves | EventAct::LeavesWithoutDying
                        ) && event.together.is_none()
                    })
            }
            // CR 110.2a, 603.7c: under the owner of that same object;
            // `owner_return` audited its set.
            Named::Member => owner,
            Named::Target => you && matches!(from.at, At::Graveyard | At::Exile),
            // CR 110.2a, 400.7e, 603.7c: the card a death left.
            Named::Taken
                if you
                    && matches!(to, Destination::Battlefield {
                        face: EntryFace::Front | EntryFace::Transformed,
                        tapped: false,
                        counters,
                        attacking: None,
                        ..
                    } if counters.is_empty()) =>
            {
                true
            }
            Named::Shown | Named::Taken | Named::Earlier => {
                matches!(from.at, At::Hidden | At::Hand | At::Public)
                    && (you
                        || from.viewer.as_ref() == Some(controller)
                        || from.named == Named::Shown && from.owner.as_ref() == Some(controller)
                        || matches!(
                            controller,
                            PlayerExpr::OwnerOf {
                                object: Ref::Target { .. } | Ref::Source | Ref::EventObject { .. }
                            }
                        ))
            }
            // CR 702.167a: craft returns its exiled source "under its owner's
            // control".
            Named::AuraCard if self.env.context == Context::Activated => matches!(
                controller,
                PlayerExpr::OwnerOf {
                    object: Ref::Source
                }
            ),
            Named::Source | Named::AuraCard | Named::Pick | Named::Filter | Named::Targets => {
                (you || from.taker.as_ref() == Some(controller))
                    && !matches!(from.at, At::Battlefield | At::Unproven)
            }
            Named::Spell => you,
            Named::Host | Named::Event | Named::Manifested | Named::Other => false,
        }
    }

    /// CR 610.3a-b: whether the trigger names the source as the object an
    /// "until this leaves" exile watches.
    fn watches_source(&self) -> bool {
        self.env.context == Context::Triggered
            && self.env.event.is_some_and(|event| {
                event.enters_itself()
                    || event.happening().is_some_and(|one| {
                        one.counters().is_some()
                            && one.reaches().is_some()
                            && *one.thing() == Pred::source()
                    })
            })
    }
}

/// Names the checker proved alive without saying in which zone.
fn named_alive(named: Named) -> bool {
    matches!(named, Named::Taken | Named::Pick)
}

/// CR 701.40a, 701.58a: a card nobody has to have seen enters face down.
fn manifests(face: &EntryFace) -> bool {
    face.face_down().is_some_and(|entry| entry.mana_turn_up)
}
