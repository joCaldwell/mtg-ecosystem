//! What happened: one record of one thing that happened in a game, whatever
//! it was (CR 603.2). What it is comes from its act's row
//! ([`EventAct::row`]); a new act needs no new shape here.
//!
//! - `make`: the deeds of each committed occurrence and announcement.
//! - `matching`: whether an event description sees a deed.
//! - `check`: whether a restored deed can have happened.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use chosen_cost::contribution::TapWitness;
use history_query::HistoryId;
use mtg_contracts::kir::{
    ActRow, EventAct, EventObjectRole, EventPattern, EventPlayerRole, Turned as Turn,
};
use triggers::{ActivationOccurrence, CastOccurrence};

mod check;
mod make;
mod matching;

pub(in crate::engine) use make::{Bundle, Deeds, Watched, act_bit, watched_acts};
pub(in crate::engine) use matching::{Reader, repeats_placement};

/// One thing that happened, with the facts its descriptions and the text it
/// triggers can read, frozen as it happened (CR 603.10).
#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Deed {
    /// None for what no description names: a state trigger's condition
    /// (CR 603.8), or what a "when you do" reads (CR 603.12).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub act: Option<EventAct>,
    /// The player who did it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub who: Option<PlayerId>,
    /// The thing it happened to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub what: Option<Thing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other: Option<Thing>,
    /// The other player: the damaged, targeted or defending one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whom: Option<PlayerId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved: Option<Box<Moved>>,
    /// CR 603.2, 608.2h: "that much".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub much: Option<Quantity>,
    /// The committed member it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member: Option<EventId>,
    /// CR 107.3a, 107.3f: the X announced or chosen for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<Quantity>,
    #[serde(skip_serializing_if = "Proof::is_none")]
    pub proof: Proof,
}

/// A thing an event happened to.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thing {
    /// As its act's row says it is seen.
    Seen(Box<ObjectBefore>),
    /// One whose appearance nothing can ask.
    Named { object: ObjectId, zone: Zone },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moved {
    pub change: MoveOutcome,
    /// CR 731.3: the one object of a merged permanent this names as it is
    /// put into its zone; none for the permanent, which left once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<ObjectId>,
}

/// What the plain fields of a [`Deed`] don't say of it.
#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Proof {
    #[default]
    None,
    /// CR 603.2c: the matching members of one group, in order.
    Together(Vec<Deed>),
    Cast(Box<CastOccurrence>),
    /// CR 707.10: the copy's place on the stack.
    Copy(StackId),
    Activation(ActivationOccurrence),
    Target {
        is_spell: bool,
        /// The targeting spell, when the text asks something of it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spell: Option<Box<ObjectBefore>>,
    },
    /// CR 106.12a; the producer is the thing it happened to.
    Mana(Box<ManaProductionFacts>),
    /// CR 702.122b: what the tap paid for, from the other thing.
    Payment(TapWitness),
    /// CR 122.6-7. `ordinal` tells apart counters that each count.
    Counters {
        change: Box<CounterChange>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ordinal: Option<u32>,
    },
    Attack {
        defender: AttackDestination,
        /// CR 506.5: the only creature declared as an attacker.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        alone: bool,
        /// CR 506.6: the only one declared as attacking this player.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        alone_there: bool,
        /// CR 702.149a: another creature of greater power was declared too.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        outpowered: bool,
    },
    Declaration {
        attackers: Vec<DeclaredAttacker>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        per_defender: bool,
        /// CR 509.1h: those left unblocked by the attacked player's blocks.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unblocked: bool,
    },
    /// CR 509.3e: the creatures on the other side, when the text asks
    /// something of them.
    Opposed(Vec<ObjectBefore>),
    Hit {
        kind: DamageKind,
        transaction: DamageTransactionId,
        hit: Box<ActualDamage>,
    },
    /// CR 120.3: the damage a permanent was dealt.
    Damaged(DamageKind),
    /// CR 615.13: tells apart several effects and players of one occurrence.
    Prevented(u32),
    Discard {
        /// CR 702.29a, 702.29f: to pay its own cycling cost.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cycled: bool,
        /// CR 701.9a: who controls the spell or ability whose instruction,
        /// or cost to escape it, the discard was.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause: Option<PlayerId>,
    },
    /// CR 701.17c: the milled cards in a public zone, until one is matched.
    Milled(Vec<Thing>),
    /// CR 701.54a: the permanent the action chose.
    Chose(ObjectId),
    During(Box<ActionDone>),
    Mark(Mark),
    Turned(Turn),
    Step {
        turn: Box<TurnState>,
        owner: PlayerId,
    },
    /// CR 607.2a: the place of the static ability that applied.
    Link(u32),
    /// CR 118.12, 603.12: a resolving instruction's price was paid, or the
    /// action a "when you do" reads was performed, with the players of the
    /// creator's event, whom the text may still name.
    Resolved {
        paid: bool,
        /// What that event was, by which those players are told.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<EventAct>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        named: BTreeMap<EventPlayerRole, PlayerId>,
    },
}

impl Proof {
    fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

/// The choice made at CR 508.1b for one committed attacker. CR 508.5
/// identifies the defending player even when the attack names a planeswalker.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AttackDestination {
    Player {
        player: PlayerId,
        /// CR 702.105a: a tie for most life qualifies.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        most_life: bool,
        /// CR 603.10: read the defending player's marks at the attack event.
        #[serde(default, skip_serializing_if = "crate::engine::Marks::is_empty")]
        marks: crate::engine::Marks,
    },
    Planeswalker {
        object: ObjectId,
        controller: PlayerId,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::engine) enum AttackDefenderKey {
    Player(PlayerId),
    Planeswalker(ObjectId),
}

impl AttackDestination {
    /// CR 508.1b: whom a creature declared at this destination attacked.
    pub(in crate::engine) fn attacked(&self) -> crate::query::Attacked {
        match *self {
            Self::Player { player, .. } => crate::query::Attacked::Player(player),
            Self::Planeswalker { controller, .. } => {
                crate::query::Attacked::Planeswalker(controller)
            }
        }
    }

    fn key(&self) -> AttackDefenderKey {
        match *self {
            Self::Player { player, .. } => AttackDefenderKey::Player(player),
            Self::Planeswalker { object, .. } => AttackDefenderKey::Planeswalker(object),
        }
    }

    pub(in crate::engine) fn defending_player(&self) -> PlayerId {
        match *self {
            Self::Player { player, .. } => player,
            Self::Planeswalker { controller, .. } => controller,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredAttacker {
    pub attacker: ObjectBefore,
    pub defender: AttackDestination,
}

/// CR 603.2c: the one committed thing a deed is, whatever it is called.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::engine) enum DeedKey {
    Member(EventId),
    CounterUnit {
        member: EventId,
        ordinal: u32,
    },
    Part {
        member: EventId,
        object: ObjectId,
    },
    /// CR 509.3b, 509.3d: both views of a declaration name the same pair.
    Pair {
        blocker: ObjectId,
        attacker: ObjectId,
    },
}

impl Thing {
    pub fn id(&self) -> ObjectId {
        match self {
            Self::Seen(facts) => facts.object,
            Self::Named { object, .. } => *object,
        }
    }

    pub fn zone(&self) -> Zone {
        match self {
            Self::Seen(facts) => facts.zone,
            Self::Named { zone, .. } => *zone,
        }
    }

    pub fn facts(&self) -> Option<&ObjectBefore> {
        match self {
            Self::Seen(facts) => Some(facts),
            Self::Named { .. } => None,
        }
    }
}

impl From<ObjectBefore> for Thing {
    fn from(facts: ObjectBefore) -> Self {
        Self::Seen(Box::new(facts))
    }
}

impl Moved {
    /// CR 400.7, 731.3: the one object this move put into a zone; none for a
    /// merged permanent, each of whose objects is a part of its own.
    fn arrival(&self) -> Option<ComponentMove> {
        let mut arrivals = self.change.arrivals();
        match self.part {
            Some(part) => arrivals.find(|moved| moved.successor == part),
            None => (arrivals.next()).filter(|_| self.change.components.is_empty()),
        }
    }

    /// Every act this move is, one occurrence whatever it is called.
    fn acts(&self) -> impl Iterator<Item = EventAct> {
        let Moved { change, part } = self;
        let (from, to) = (change.from, change.destination);
        let reached = self.arrival().map(|arrival| arrival.destination);
        let whole = part.is_none();
        let left = whole && from == Zone::Battlefield && to != Zone::Battlefield;
        let dies = left && matches!(to, Zone::Graveyard { .. });
        [
            (
                EventAct::LeavesGraveyard,
                whole && matches!(from, Zone::Graveyard { .. }),
            ),
            (
                EventAct::PutIntoGraveyard,
                matches!(reached, Some(Zone::Graveyard { .. })),
            ),
            (EventAct::PutIntoExile, reached == Some(Zone::Exile)),
            (
                EventAct::Enters,
                whole && from != Zone::Battlefield && to == Zone::Battlefield,
            ),
            (EventAct::Dies, dies),
            (EventAct::Leaves, left),
            (EventAct::LeavesWithoutDying, left && !dies),
        ]
        .into_iter()
        .filter_map(|(act, is)| is.then_some(act))
    }
}

impl Deed {
    pub(in crate::engine) fn of(act: EventAct) -> Self {
        Self {
            act: Some(act),
            ..Self::default()
        }
    }

    pub fn is(&self, act: EventAct) -> bool {
        self.act == Some(act)
    }

    fn row(&self) -> Option<ActRow> {
        self.act.map(EventAct::row)
    }

    pub(in crate::engine) fn enters(&self) -> bool {
        self.is(EventAct::Enters) || self.is(EventAct::IsCreated)
    }

    /// CR 603.10a: its facts are from just before it, so no later departure
    /// changes them.
    pub(in crate::engine) fn looks_back(&self) -> bool {
        self.act.is_some_and(EventAct::looks_back)
    }

    pub fn members(&self) -> &[Self] {
        match &self.proof {
            Proof::Together(members) => members,
            _ => &[],
        }
    }

    /// Itself, or each member of its group.
    pub(in crate::engine) fn each(&self) -> &[Self] {
        match &self.proof {
            Proof::Together(members) => members,
            _ => std::slice::from_ref(self),
        }
    }

    pub(in crate::engine) fn change(&self) -> Option<&MoveOutcome> {
        self.moved.as_deref().map(|moved| &moved.change)
    }

    /// The object the thing it happened to is, or was.
    pub fn subject(&self) -> Option<ObjectId> {
        self.what.as_ref().map(Thing::id)
    }

    pub fn facts(&self) -> Option<&ObjectBefore> {
        self.what.as_ref()?.facts()
    }

    pub fn cast(&self) -> Option<&CastOccurrence> {
        match &self.proof {
            Proof::Cast(cast) => Some(cast),
            _ => None,
        }
    }

    /// CR 601.2i, 707.10: the spell it put on the stack, cast or copied.
    pub(in crate::engine) fn spell(&self) -> Option<&ObjectBefore> {
        matches!(self.proof, Proof::Cast(_) | Proof::Copy(_))
            .then(|| self.facts())
            .flatten()
    }

    pub(in crate::engine) fn attackers(&self) -> &[DeclaredAttacker] {
        match &self.proof {
            Proof::Declaration { attackers, .. } => attackers,
            _ => &[],
        }
    }

    pub(in crate::engine) fn hit(&self) -> Option<(DamageKind, &ActualDamage)> {
        match &self.proof {
            Proof::Hit { kind, hit, .. } => Some((*kind, hit)),
            _ => None,
        }
    }

    /// CR 603.12: whether a resolving instruction's price was paid (`true`)
    /// or its action performed.
    pub(in crate::engine) fn resolved(&self) -> Option<bool> {
        match self.proof {
            Proof::Resolved { paid, .. } => Some(paid),
            _ => None,
        }
    }

    /// CR 603.2, 608.2h: a placement by several players whose shares the
    /// description can tell apart.
    pub(in crate::engine) fn shared_placement(&self) -> Option<&CounterChange> {
        match &self.proof {
            Proof::Counters {
                change,
                ordinal: None,
            } if change.placed_by.len() > 1 => Some(change),
            _ => None,
        }
    }

    /// CR 508.3b: the one destination of a declaration's part.
    pub(in crate::engine) fn defender_key(&self) -> Option<AttackDefenderKey> {
        match &self.proof {
            Proof::Declaration {
                attackers,
                per_defender: true,
                ..
            } => Some(attackers.first()?.defender.key()),
            _ => None,
        }
    }

    pub(in crate::engine) fn key(&self) -> Option<DeedKey> {
        match (&self.proof, &self.member) {
            (
                Proof::Counters {
                    ordinal: Some(ordinal),
                    ..
                },
                Some(member),
            ) => Some(DeedKey::CounterUnit {
                member: member.clone(),
                ordinal: *ordinal,
            }),
            // CR 122.6: what it enters with is part of its entry.
            (Proof::Counters { change, .. }, Some(member)) => Some(DeedKey::Member(
                change.with_entry.as_ref().unwrap_or(member).clone(),
            )),
            (_, Some(member)) => Some(match self.moved.as_deref().and_then(|moved| moved.part) {
                Some(object) => DeedKey::Part {
                    member: member.clone(),
                    object,
                },
                None => DeedKey::Member(member.clone()),
            }),
            (_, None) => {
                let (one, other) = (self.subject()?, self.other.as_ref()?.id());
                match self.act? {
                    EventAct::BlocksCreature => Some(DeedKey::Pair {
                        blocker: one,
                        attacker: other,
                    }),
                    EventAct::BecomesBlockedByCreature => Some(DeedKey::Pair {
                        blocker: other,
                        attacker: one,
                    }),
                    _ => None,
                }
            }
        }
    }

    /// What tells its objects and players apart, unless its members differ.
    pub(in crate::engine) fn told(&self) -> Option<EventAct> {
        match &self.proof {
            Proof::Resolved { of, .. } => *of,
            Proof::Together(members) => self
                .act
                .filter(|act| members.iter().all(|member| member.is(*act))),
            _ => self.act,
        }
    }

    /// Where the turn's history keeps it.
    pub(in crate::engine) fn history_id(&self) -> Option<HistoryId> {
        use EventAct as Act;
        let member = match &self.proof {
            Proof::Cast(cast) => return Some(HistoryId::Cast(cast.stack_id)),
            Proof::Together(members) => members.first()?.member.as_ref(),
            _ => {
                let act = self.act?;
                let kept = act.is_action()
                    || matches!(
                        act,
                        Act::Draws
                            | Act::GainsLife
                            | Act::LosesLife
                            | Act::Discards
                            | Act::CountersPut
                            | Act::CountersRemoved
                    );
                self.member.as_ref().filter(|_| kept)
            }
        };
        member.cloned().map(HistoryId::Actual)
    }

    /// CR 603.2, 608.2h: the object it names in `role`.
    pub(in crate::engine) fn object(&self, role: EventObjectRole) -> Option<Named<'_>> {
        use EventAct as Act;
        match role {
            EventObjectRole::Subject => (self.what.as_ref())
                .filter(|_| self.row().is_none_or(|row| row.names_what))
                .map(Named::of),
            EventObjectRole::Other => self.other.as_ref().map(Named::of),
            // CR 701.54a: where it was chosen.
            EventObjectRole::Chosen => match self.proof {
                Proof::Chose(id) => Some(Named {
                    id,
                    zone: Zone::Battlefield,
                    facts: None,
                }),
                _ => None,
            },
            EventObjectRole::ZoneChangeSuccessor => {
                let what = self.what.as_ref();
                let change = self.change()?;
                match self.act? {
                    Act::Enters | Act::PutIntoGraveyard => what.map(Named::of),
                    // CR 400.7e: discarded into any public zone.
                    Act::Discards => what
                        .filter(|card| matches!(card.zone(), Zone::Graveyard { .. } | Zone::Exile))
                        .map(Named::of),
                    // CR 603.6c: a leave's card in public exile; the binding
                    // never resolves to a face-down card.
                    act if act == Act::Dies
                        || act == Act::Leaves && change.destination == Zone::Exile =>
                    {
                        change.landed().next().map(|id| Named {
                            id,
                            zone: change.destination,
                            facts: None,
                        })
                    }
                    _ => None,
                }
            }
        }
    }

    /// CR 731.3c: what else a merged permanent became in the zone that names
    /// its `ZoneChangeSuccessor`.
    pub(in crate::engine) fn others(&self, role: EventObjectRole) -> Vec<ObjectId> {
        match self.change() {
            Some(change) if role == EventObjectRole::ZoneChangeSuccessor && self.looks_back() => {
                change.landed().skip(1).collect()
            }
            _ => vec![],
        }
    }

    /// CR 603.2: the player it names in `role`. In a creature's attack the
    /// declaring and the defending player are independent (CR 508.1a-b, 508.5).
    pub(in crate::engine) fn player(&self, role: EventPlayerRole) -> Option<PlayerId> {
        use EventAct as Act;
        if let Proof::Resolved { named, .. } = &self.proof {
            return named.get(&role).copied();
        }
        let act = self.act?;
        let row = act.row();
        match role {
            // A permanent's mark has a giver, whom only the event tests.
            EventPlayerRole::Actor => self
                .who
                .filter(|_| row.names_who && !(act == Act::GainsMark && self.what.is_some())),
            EventPlayerRole::Other => self.whom,
            EventPlayerRole::ActivePlayer => self.who.filter(|_| act == Act::StepBegins),
            EventPlayerRole::ControllerOfEventObject => {
                self.controlled()?.facts().map(|facts| facts.controller)
            }
        }
    }

    /// The thing whose controller it names.
    fn controlled(&self) -> Option<&Thing> {
        use EventAct as Act;
        match self.act? {
            _ if !self.members().is_empty() => None,
            Act::Activates | Act::BlocksCreature | Act::BecomesBlockedByCreature => {
                self.other.as_ref()
            }
            act => self.what.as_ref().filter(|_| act.row().names_what),
        }
    }

    pub(in crate::engine) fn controlled_object(&self) -> Option<ObjectId> {
        self.controlled().map(Thing::id)
    }

    /// CR 603.10a, 701.54a: whether a condition reads its object in `role` as
    /// the appearance it froze; other objects are measured at each check.
    pub(in crate::engine) fn keeps(&self, role: EventObjectRole) -> bool {
        match role {
            EventObjectRole::Chosen => true,
            EventObjectRole::Subject => matches!(
                self.act,
                Some(EventAct::Dies | EventAct::Leaves | EventAct::LeavesWithoutDying)
            ),
            _ => false,
        }
    }

    pub(in crate::engine) fn players(&self) -> BTreeMap<EventPlayerRole, PlayerId> {
        (EventPlayerRole::ALL.into_iter())
            .filter_map(|role| Some((role, self.player(role)?)))
            .collect()
    }

    /// Whose event it is, for "your second each turn".
    pub(in crate::engine) fn event_player(
        &self,
        participant: mtg_contracts::kir::HistoryPlayer,
    ) -> Option<PlayerId> {
        if let mtg_contracts::kir::HistoryPlayer::EventPlayer { role } = participant {
            return self.player(role);
        }
        use EventAct as Act;
        match self.act? {
            // CR 508.5: the defending player for this attack occurrence.
            Act::Attacks | Act::AttacksUnblocked | Act::BecomesBlocked | Act::DamagePrevented => {
                self.whom
            }
            Act::GainsMark if self.what.is_some() => None,
            _ => self.who,
        }
    }

    /// CR 603.2c, 609.7a: each matched member of a group names the objects of
    /// its own event, including a move's public successors.
    pub(in crate::engine) fn grouped_sources(
        &self,
    ) -> impl Iterator<Item = (ObjectId, Option<&ObjectBefore>)> {
        self.members().iter().flat_map(|member| {
            let named = (EventObjectRole::ALL.into_iter())
                .filter_map(|role| member.object(role))
                .map(|row| (row.id, row.facts));
            let others = member.others(EventObjectRole::ZoneChangeSuccessor);
            named.chain(others.into_iter().map(|id| (id, None)))
        })
    }

    /// CR 400.7, 702.26b: act on the exact matched incarnations that
    /// still exist on the battlefield. The hit receipts stay distinct
    /// when several of them name one object.
    pub(in crate::engine) fn live_members(
        &self,
        binding: &triggers::EventBinding,
        txn: &RulesTxn,
        role: EventObjectRole,
    ) -> Result<Vec<ObjectId>, String> {
        // CR 508.1m, 611.2c: leaving combat alone does not take an
        // attacker out of the declaration the trigger observed.
        if role == EventObjectRole::Subject && self.is(EventAct::DeclaresAttack) {
            return Ok((binding.attackers().iter().copied())
                .filter(|id| txn.is_battlefield_object(*id))
                .collect());
        }
        if self.members().is_empty() {
            return Err("this event has no members".into());
        }
        let mut objects = Vec::new();
        for member in self.members() {
            let named = member.object(role).ok_or("missing event member")?;
            // CR 731.3c: a merged permanent's cards all moved.
            for id in std::iter::once(named.id).chain(member.others(role)) {
                let there = (txn.current(id))
                    .is_ok_and(|object| object.zone == named.zone && object.phased_out.is_none());
                if there && !objects.contains(&id) {
                    objects.push(id);
                }
            }
        }
        Ok(objects)
    }

    pub(in crate::engine) fn frozen_charge(&self) -> usize {
        self.cast()
            .and_then(|cast| cast.announcement.as_ref()?.declaration.bound.as_ref())
            .map_or(0, stored_history::payload_charge)
    }

    /// Visits every committed occurrence id it was recorded with.
    pub(in crate::engine) fn visit_occurrences(&mut self, visit: &impl Fn(&mut OccurrenceId)) {
        if let Some(member) = &mut self.member {
            visit(&mut member.occurrence);
        }
        match &mut self.proof {
            Proof::Together(members) => {
                for member in members {
                    member.visit_occurrences(visit);
                }
            }
            Proof::Counters { change, .. } => {
                if let Some(entry) = &mut change.with_entry {
                    visit(&mut entry.occurrence);
                }
            }
            Proof::Mana(production) => {
                if let Some(tap) = production.activation.as_mut().and_then(|a| a.tap.as_mut()) {
                    visit(&mut tap.occurrence);
                }
            }
            _ => {}
        }
    }
}

/// An object an event names, as it was in the zone the event names it in.
#[derive(Clone, Copy)]
pub(in crate::engine) struct Named<'a> {
    pub(in crate::engine) id: ObjectId,
    pub(in crate::engine) zone: Zone,
    pub(in crate::engine) facts: Option<&'a ObjectBefore>,
}

impl<'a> Named<'a> {
    fn of(thing: &'a Thing) -> Self {
        Self {
            id: thing.id(),
            zone: thing.zone(),
            facts: thing.facts(),
        }
    }
}
