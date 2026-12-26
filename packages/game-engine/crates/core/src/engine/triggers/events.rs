//! Trigger event witnesses and the role/fact projections derived from them.
use super::{
    ActivationOccurrence, BlockPair, CastOccurrence, CopyOccurrence, EventObjectEvidence,
    WitnessMember, cast_zone_holds,
};
use crate::engine::history_query::{self, HistoryId};
use crate::engine::{
    ActionDone, Actual, ActualDamage, ComponentMove, CounterChange, DamageKind, DamageRecipient,
    DamageTransactionId, EventId, Facet, FacetKind, ManaProductionFacts, Mark, MoveOutcome,
    ObjectBefore, ObjectId, PlayerId, Quantity, RulesTxn, TurnState, Zone, ZoneAction, chosen_cost,
    stored_history,
};
use crate::query;
use mtg_contracts::kir::{self, EventAmountRole, EventObjectRole, EventPattern};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Actual trigger-event evidence, independent of whether the event has an object.
/// Source/controller facts are frozen separately at collection (CR 603.3a).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum TriggerEventWitness {
    /// CR 603.2c: the qualifying members of one committed group, in actual order.
    Grouped {
        player: Option<PlayerId>,
        members: Vec<GroupMember>,
    },
    /// CR 122.6–7: settled balances and the holder's appearance after the change.
    CounterChanged {
        member: EventId,
        change: Box<CounterChange>,
        holder: Box<ObjectBefore>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ordinal: Option<u32>,
    },
    /// CR 603.6a, 603.10: an entry whose pattern read the entering
    /// permanent's characteristics, with the facts it was matched on.
    Entered {
        movement: Option<MoveOutcome>,
        entrant: Box<ObjectBefore>,
    },
    /// Immutable damage-time facts, independent of departure-refreshed source
    /// LKI. The transaction identifies the original frozen damage group.
    DamageDealt {
        kind: DamageKind,
        transaction: DamageTransactionId,
        damage: Box<ActualDamage>,
        /// CR 109.2/603.10: creature filters inspect the exact permanent at
        /// the damage event, separately from assigned damage-source LKI.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_source: Option<Box<ObjectBefore>>,
        /// CR 603.10: the damaged permanent before state-based actions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_recipient: Option<Box<ObjectBefore>>,
    },
    /// CR 106.12a: one positive production from a permanent's own tap cost.
    ManaProduced {
        member: EventId,
        recipient: PlayerId,
        production: Box<ManaProductionFacts>,
    },
    CreatureAttacked {
        attacker: Box<ObjectBefore>,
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
    AttackDeclared {
        player: PlayerId,
        attackers: Vec<DeclaredAttacker>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        per_defender: bool,
        /// CR 509.1h: those left unblocked by the attacked player's blocks.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unblocked: bool,
    },
    AttackerUnblocked {
        attacker: Box<ObjectBefore>,
        defender: AttackDestination,
        controller_at_match: PlayerId,
    },
    BecameTarget {
        target: Box<ObjectBefore>,
        target_controller_live: bool,
        actor: PlayerId,
        is_spell: bool,
        /// The targeting spell, when the text asks something of it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spell: Option<Box<ObjectBefore>>,
        controller_at_match: PlayerId,
    },
    PlayerBecameTarget {
        player: PlayerId,
        actor: PlayerId,
        is_spell: bool,
        controller_at_match: PlayerId,
    },
    CardDrawn {
        player: PlayerId,
        controller_at_match: PlayerId,
        /// The draw's count this turn, recorded for a turn-ordinal observer.
        member: EventId,
    },
    /// CR 119.2-3, 119.9: one source's positive life gain for one player, or
    /// one loss.
    LifeChanged {
        player: PlayerId,
        gain: bool,
        amount: Quantity,
        controller_at_match: PlayerId,
        member: EventId,
    },
    /// CR 701.9a: a completed discard from hand to graveyard.
    Discarded {
        player: PlayerId,
        movement: MoveOutcome,
        controller_at_match: PlayerId,
        /// CR 702.29a, 702.29f: discarded to pay its own cycling or
        /// typecycling cost.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cycled: bool,
        /// CR 107.3a: the X announced for that cost.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<Quantity>,
        /// CR 701.9a: who controls the spell or ability whose instruction,
        /// or cost to escape it, the discard was.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause: Option<PlayerId>,
        /// CR 603.10: the discarded card where it was put, retained only
        /// when the pattern read its characteristics.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<Box<ObjectBefore>>,
        /// The cycle's count this turn, recorded for a turn-ordinal observer.
        member: EventId,
    },
    /// CR 701.17a, 701.17c: one player's mill action and its moves. `card`
    /// is the first milled card the pattern matched where it was put,
    /// retained only when the pattern read its characteristics.
    Milled {
        player: PlayerId,
        movements: Vec<MoveOutcome>,
        controller_at_match: PlayerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<Box<ObjectBefore>>,
        member: EventId,
    },
    /// CR 603.11, 607.2a: `object`'s own static ability `ability` applied
    /// to it, matched only by that object's linked trigger.
    StaticApplied {
        object: ObjectId,
        ability: u32,
        controller_at_match: PlayerId,
        member: EventId,
    },
    /// CR 701.3a, d: both permanents, just after the attachment or, with
    /// `detached`, just before it ended.
    AttachmentChanged {
        attachment: Box<ObjectBefore>,
        host: Box<ObjectBefore>,
        detached: bool,
    },
    /// CR 603.8: a state trigger has no event; its condition held for its
    /// source when the game checked.
    State,
    /// CR 705.2: only a called flip supplies this witness.
    CoinFlip {
        player: PlayerId,
        won: bool,
        controller_at_match: PlayerId,
    },
    /// CR 701.25c-d: one player's completed keyword action.
    KeywordAction {
        player: PlayerId,
        action: mtg_contracts::kir::KeywordAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        participant: Option<Box<ObjectBefore>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chosen: Option<ObjectId>,
        /// CR 701.22a: how many cards a scry looked at.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        looked: Option<u32>,
        controller_at_match: PlayerId,
        member: EventId,
    },
    /// CR 116.2a, 305.4: a land played to the battlefield; `movement` is
    /// its entry move in the same batch.
    LandPlayed {
        player: PlayerId,
        movement: MoveOutcome,
        controller_at_match: PlayerId,
        /// CR 603.6a: the permanent the land became, retained only when
        /// the pattern read its characteristics.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        land: Option<Box<ObjectBefore>>,
        member: EventId,
    },
    /// CR 509.3a: a declared blocker, as it was before the declaration.
    Blocked {
        blocker: Box<ObjectBefore>,
        /// CR 509.3e: what it blocks, when the text asks something of it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attackers: Vec<ObjectBefore>,
        controller_at_match: PlayerId,
    },
    /// CR 509.3c: an attacker that became blocked, as it was before.
    BecameBlocked {
        attacker: Box<ObjectBefore>,
        /// CR 509.3e: what blocks it, when the text asks something of it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        blockers: Vec<ObjectBefore>,
        controller_at_match: PlayerId,
        /// CR 506.2, 702.130a: the player it was attacking.
        defender: PlayerId,
    },
    /// CR 509.3b, 509.3f: one declared blocking pair, both as they were
    /// before the declaration, observed from the blocker's side.
    BlockedCreature {
        blocker: Box<ObjectBefore>,
        attacker: Box<ObjectBefore>,
        controller_at_match: PlayerId,
    },
    /// CR 509.3d, 509.3f: the same pair observed from the attacker's side.
    BlockedByCreature {
        attacker: Box<ObjectBefore>,
        blocker: Box<ObjectBefore>,
        controller_at_match: PlayerId,
    },
    /// CR 120.3, 603.2c: a permanent dealt positive damage by one
    /// simultaneous damage event, as it was when the damage was dealt.
    PermanentDamaged {
        kind: DamageKind,
        recipient: Box<ObjectBefore>,
        controller_at_match: PlayerId,
        /// CR 120.3, 603.2c: the total damage this event dealt to it.
        amount: Quantity,
    },
    /// CR 615.13: what one prevention effect prevented of the damage one
    /// event would have dealt to `player`. `ordinal` tells apart several
    /// effects and players of one occurrence.
    DamagePrevented {
        player: PlayerId,
        amount: Quantity,
        ordinal: u32,
        controller_at_match: PlayerId,
    },
    /// CR 701.21a, 603.10a: a sacrificed permanent, with its battlefield
    /// facts immediately before the move.
    Sacrificed {
        player: PlayerId,
        object: Box<ObjectBefore>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        during: Option<Box<ActionDone>>,
        controller_at_match: PlayerId,
    },
    SpellCast {
        cast: Box<CastOccurrence>,
    },
    /// CR 603.2c, 707.10: one spell copy put onto the stack by `copier`.
    SpellCopied {
        copy: Box<CopyOccurrence>,
    },
    /// CR 602.2, 603.2c: one activation of a non-mana ability by `player`.
    AbilityActivated {
        activation: Box<ActivationOccurrence>,
    },
    ZoneChange {
        member: EventId,
        change: MoveOutcome,
        /// CR 603.10a, 400.7e: the moved card as a [`kir::EventPattern::Moves`]
        /// read its characteristics, retained only when it did.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<Box<ObjectBefore>>,
        /// CR 731.3: the one object of a merged permanent this names as it is
        /// put into its zone; none for the permanent, which left once.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part: Option<ObjectId>,
    },
    TokenEntered {
        object: ObjectId,
    },
    /// CR 701.26a-b: a permanent's tap status changed in one direction; its
    /// facts are read as it is after the change.
    Tapped {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payment: Option<Box<chosen_cost::contribution::TapWitness>>,
        object: Box<ObjectBefore>,
        untapped: bool,
    },
    /// CR 701.37, 702.37e, 708.8: a permanent changed status; its facts are
    /// read as it is after the change.
    BecameStatus {
        status: mtg_contracts::kir::ObjectStatus,
        object: Box<ObjectBefore>,
        /// CR 107.3a: the X announced for turning it face up.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<Quantity>,
    },
    /// CR 701.37b, 709.5h, 717.2a, 726.1: a permanent, as it is after the
    /// change, or a player gained a mark that `by` gave.
    MarkGained {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        object: Option<Box<ObjectBefore>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<PlayerId>,
        mark: Mark,
        by: PlayerId,
    },
    PermanentLeftGame {
        object: ObjectId,
        owner: PlayerId,
    },
    /// CR 118.12, 603.12: a resolving instruction's price was paid.
    ResolutionPaid {
        player: PlayerId,
        /// The first permanent it sacrificed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gone: Option<ObjectId>,
        /// CR 107.3f: the X the payer chose.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<Quantity>,
        /// The players of the creator's event, whom the text may still name.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        named: BTreeMap<kir::EventPlayerRole, PlayerId>,
    },
    /// CR 603.12: the action a "When you do" reads was performed. A move
    /// (`Verb::Move`) carries its one movement; a keyword action is that
    /// action wherever a replacement sent it (CR 614.6), so it carries none.
    ResolutionPerformed {
        movement: Option<MoveOutcome>,
        /// The players of the creator's event, whom the text may still name.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        named: BTreeMap<kir::EventPlayerRole, PlayerId>,
    },
    /// CR 732.1a: it became `to`, and was the other one before.
    DayNightChanged {
        to: kir::DayNight,
    },
    StepBegan {
        turn: TurnState,
        owner: PlayerId,
        active: Option<PlayerId>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupMember {
    pub id: EventId,
    pub witness: TriggerEventWitness,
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

impl AttackDestination {
    /// CR 508.1b: whom a creature declared at this destination attacked.
    pub(in crate::engine) fn attacked(&self) -> query::Attacked {
        match *self {
            Self::Player { player, .. } => query::Attacked::Player(player),
            Self::Planeswalker { controller, .. } => query::Attacked::Planeswalker(controller),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum AttackDefenderKey {
    Player(PlayerId),
    Planeswalker(ObjectId),
}

impl AttackDestination {
    pub(super) fn key(&self) -> AttackDefenderKey {
        match *self {
            Self::Player { player, .. } => AttackDefenderKey::Player(player),
            Self::Planeswalker { object, .. } => AttackDefenderKey::Planeswalker(object),
        }
    }

    pub(super) fn defending_player(&self) -> PlayerId {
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

impl TriggerEventWitness {
    pub(super) fn shared_counter_change(&self) -> Option<&CounterChange> {
        match self {
            Self::CounterChanged {
                change,
                ordinal: None,
                ..
            } if change.placed_by.len() > 1 => Some(change),
            _ => None,
        }
    }

    pub(super) fn attack_defender_key(&self) -> Option<AttackDefenderKey> {
        match self {
            Self::AttackDeclared {
                attackers,
                per_defender: true,
                ..
            } => attackers.first().map(|row| row.defender.key()),
            _ => None,
        }
    }

    pub(in crate::engine) fn history_id(&self) -> Option<HistoryId> {
        match self {
            Self::SpellCast { cast } => Some(HistoryId::Cast(cast.stack_id)),
            Self::CardDrawn { member, .. }
            | Self::LifeChanged { member, .. }
            | Self::Discarded { member, .. }
            | Self::KeywordAction { member, .. }
            | Self::CounterChanged { member, .. } => Some(HistoryId::Actual(member.clone())),
            Self::Grouped { members, .. } => {
                (members.first()).map(|first| HistoryId::Actual(first.id.clone()))
            }
            _ => None,
        }
    }

    pub(super) fn committed_member(
        &self,
        find_actual: impl FnOnce() -> Option<EventId>,
    ) -> Option<WitnessMember> {
        match self {
            Self::CounterChanged {
                member,
                ordinal: Some(ordinal),
                ..
            } => Some(WitnessMember::CounterUnit {
                member: member.clone(),
                ordinal: *ordinal,
            }),
            Self::CounterChanged { member, change, .. } => Some(WitnessMember::Actual(
                change.with_entry.as_ref().unwrap_or(member).clone(),
            )),
            Self::ZoneChange {
                member,
                part: Some(object),
                ..
            } => Some(WitnessMember::Part {
                member: member.clone(),
                object: *object,
            }),
            Self::ZoneChange { member, .. }
            | Self::ManaProduced { member, .. }
            | Self::Discarded { member, .. }
            | Self::Milled { member, .. }
            | Self::LifeChanged { member, .. }
            | Self::KeywordAction { member, .. }
            | Self::LandPlayed { member, .. } => Some(WitnessMember::Actual(member.clone())),
            Self::Entered { .. }
            | Self::TokenEntered { .. }
            | Self::Sacrificed { .. }
            | Self::DamageDealt { .. } => find_actual().map(WitnessMember::Actual),
            _ => self.block_pair().map(WitnessMember::BlockPair),
        }
    }

    pub(super) fn actual_member(&self, members: &[Actual]) -> Option<EventId> {
        let member = match self {
            Self::Sacrificed { object, .. } => members.iter().find(|member| {
                matches!(
                    member.facet(FacetKind::ZoneAction),
                    Some(Facet::ZoneAction(ZoneAction::Sacrifice { .. }))
                ) && member
                    .departure()
                    .is_some_and(|(prior, _)| prior.object == object.object)
            }),
            Self::TokenEntered { object } => members
                .iter()
                .find(|member| member.entrant() == Some(*object)),
            Self::DamageDealt { damage, .. } => members
                .iter()
                .find(|member| matches!(member.facet(FacetKind::Damage), Some(Facet::Damage { hit, .. }) if hit.id == damage.id)),
            _ => None,
        }?;
        Some(member.id.clone())
    }

    /// CR 509.3b, 509.3d: both views of a declaration name the same pair.
    pub(super) fn block_pair(&self) -> Option<BlockPair> {
        match self {
            Self::BlockedCreature {
                blocker, attacker, ..
            }
            | Self::BlockedByCreature {
                blocker, attacker, ..
            } => Some(BlockPair {
                blocker: blocker.object,
                attacker: attacker.object,
            }),
            _ => None,
        }
    }

    pub fn subject(&self) -> Option<ObjectId> {
        match self {
            Self::CounterChanged { holder, .. } => Some(holder.object),
            Self::ManaProduced { production, .. } => Some(production.source),
            Self::Entered { entrant, .. } => Some(entrant.object),
            Self::BecameTarget { target, .. } => Some(target.object),
            Self::AttachmentChanged { attachment, .. } => Some(attachment.object),
            Self::ZoneChange {
                part: Some(object), ..
            } => Some(*object),
            Self::ZoneChange { change: m, .. } => Some(if m.destination == Zone::Battlefield {
                m.successor
            } else {
                m.previous
            }),
            Self::Tapped { object, .. } | Self::BecameStatus { object, .. } => Some(object.object),
            Self::TokenEntered { object }
            | Self::StaticApplied { object, .. }
            | Self::PermanentLeftGame { object, .. } => Some(*object),
            Self::CreatureAttacked { attacker, .. } | Self::AttackerUnblocked { attacker, .. } => {
                Some(attacker.object)
            }
            Self::DamageDealt { damage, .. } => Some(damage.source.object),
            Self::Sacrificed { object, .. } => Some(object.object),
            Self::Blocked { blocker: o, .. }
            | Self::BecameBlocked { attacker: o, .. }
            | Self::BlockedCreature { attacker: o, .. }
            | Self::BlockedByCreature { blocker: o, .. }
            | Self::PermanentDamaged { recipient: o, .. } => Some(o.object),
            Self::Discarded { movement, .. } => Some(movement.previous),
            Self::KeywordAction { participant, .. } => participant.as_ref().map(|p| p.object),
            Self::MarkGained { object, .. } => object.as_ref().map(|o| o.object),
            Self::LandPlayed { movement, .. } => Some(movement.successor),
            Self::LifeChanged { .. }
            | Self::PlayerBecameTarget { .. }
            | Self::DamagePrevented { .. }
            | Self::Milled { .. }
            | Self::CoinFlip { .. }
            | Self::Grouped { .. }
            | Self::AttackDeclared { .. }
            | Self::StepBegan { .. }
            | Self::DayNightChanged { .. }
            | Self::SpellCast { .. }
            | Self::SpellCopied { .. }
            | Self::AbilityActivated { .. }
            | Self::CardDrawn { .. }
            | Self::ResolutionPaid { .. }
            | Self::ResolutionPerformed { .. }
            | Self::State => None,
        }
    }
    pub(super) fn binding_evidence<'a>(
        &'a self,
        role: EventObjectRole,
        group_source: Option<&'a ObjectBefore>,
    ) -> Option<EventObjectEvidence<'a>> {
        if role == EventObjectRole::DealtDamage
            && let Some(facts) = group_source
        {
            return Some(facts.into());
        }
        self.named_evidence(role)
    }

    /// CR 603.2c, 608.2h: the group's single dealer has one appearance.
    /// The same projection authenticates the binding when it is restored.
    pub(super) fn grouped_damage_source(
        &self,
        pattern: Option<&EventPattern>,
    ) -> Result<Option<&ObjectBefore>, String> {
        let role = EventObjectRole::DealtDamage;
        let Self::Grouped { members, .. } = self else {
            return Ok(None);
        };
        if !pattern.is_some_and(|event| event.supplies_object(role)) {
            return Ok(None);
        }
        let mut sources = members
            .iter()
            .map(|member| member.witness.object_evidence(role).and_then(|e| e.facts));
        let source = sources
            .next()
            .flatten()
            .ok_or("missing grouped damage source")?;
        if !sources.all(|member| member == Some(source)) {
            return Err("inconsistent grouped damage source facts".into());
        }
        Ok(Some(source))
    }

    /// CR 731.3c: what else a merged permanent became in the zone that names
    /// its `ZoneChangeSuccessor`.
    pub(super) fn other_successors(&self, role: EventObjectRole) -> Vec<ObjectId> {
        match self {
            Self::ZoneChange {
                change, part: None, ..
            } if role == EventObjectRole::ZoneChangeSuccessor => change.landed().skip(1).collect(),
            _ => vec![],
        }
    }

    pub(super) fn object_evidence(&self, role: EventObjectRole) -> Option<EventObjectEvidence<'_>> {
        self.named_evidence(self.own_role(role))
    }

    /// The object this event itself calls `role`.
    fn named_evidence(&self, role: EventObjectRole) -> Option<EventObjectEvidence<'_>> {
        use EventObjectRole as Role;
        let appearance = |id, zone| EventObjectEvidence {
            id,
            zone,
            facts: None,
        };
        let facts: &ObjectBefore = match (self, role) {
            (Self::Entered { entrant, .. }, Role::Entered) => entrant,
            (Self::TokenEntered { object }, Role::Entered) => {
                return Some(appearance(*object, Zone::Battlefield));
            }
            (Self::ZoneChange { change, .. }, Role::Entered) if self.enters() => {
                return Some(appearance(change.successor, Zone::Battlefield));
            }
            (Self::ZoneChange { change, .. }, Role::Died) if self.dies() => {
                return Some(appearance(change.previous, Zone::Battlefield));
            }
            (Self::ZoneChange { change, .. }, Role::LeftBattlefield) if self.leaves() => {
                return Some(appearance(change.previous, Zone::Battlefield));
            }
            (Self::PermanentLeftGame { object, .. }, Role::LeftBattlefield) => {
                return Some(appearance(*object, Zone::Battlefield));
            }
            (Self::ZoneChange { change, .. }, Role::ZoneChangeSuccessor)
                if self.enters()
                    || self.dies()
                    // CR 400.7e, 603.6c: a leave's card in public exile;
                    // the binding never resolves to a face-down card.
                    || self.leaves() && change.destination == Zone::Exile =>
            {
                return change
                    .landed()
                    .next()
                    .map(|card| appearance(card, change.destination));
            }
            // CR 400.7e: a card put into a graveyard, or discarded into any
            // public zone, is the object it became there.
            (Self::ZoneChange { .. }, Role::ZoneChangeSuccessor) => {
                return self
                    .arrival()
                    .filter(|moved| matches!(moved.destination, Zone::Graveyard { .. }))
                    .map(|moved| appearance(moved.successor, moved.destination));
            }
            (Self::Discarded { movement, .. }, Role::ZoneChangeSuccessor) => {
                return matches!(movement.destination, Zone::Graveyard { .. } | Zone::Exile)
                    .then(|| appearance(movement.successor, movement.destination));
            }
            (
                Self::Entered {
                    entrant,
                    movement: Some(_),
                },
                Role::ZoneChangeSuccessor,
            ) => entrant,
            // CR 701.54a: the permanent the action chose, where it was chosen.
            (
                Self::KeywordAction {
                    chosen: Some(object),
                    ..
                },
                Role::Chosen,
            ) => return Some(appearance(*object, Zone::Battlefield)),
            (Self::SpellCast { cast }, Role::CastSpell) => &cast.spell,
            (Self::SpellCopied { copy }, Role::CastSpell) => &copy.spell,
            (
                Self::Tapped {
                    payment: Some(payment),
                    ..
                },
                Role::AbilitySource,
            ) => &payment.source,
            (Self::ManaProduced { production, .. }, Role::ManaProducer) => {
                production.producer.as_deref()?
            }
            (Self::Sacrificed { object, .. }, Role::Sacrificed) => object,
            (
                Self::BecameStatus {
                    status: kir::ObjectStatus::FaceUp,
                    object,
                    ..
                },
                Role::TurnedFaceUp,
            )
            | (
                Self::BecameStatus {
                    status: kir::ObjectStatus::Transformed,
                    object,
                    ..
                },
                Role::Transformed,
            ) => object,
            (Self::BecameStatus { status, object, .. }, Role::Subject)
                if !matches!(
                    status,
                    kir::ObjectStatus::FaceUp | kir::ObjectStatus::Transformed
                ) =>
            {
                object
            }
            (
                Self::Tapped { object, .. }
                | Self::BecameTarget { target: object, .. }
                | Self::AttachmentChanged {
                    attachment: object,
                    detached: false,
                    ..
                }
                | Self::Blocked {
                    blocker: object, ..
                }
                | Self::CounterChanged { holder: object, .. }
                | Self::KeywordAction {
                    participant: Some(object),
                    ..
                }
                | Self::MarkGained {
                    object: Some(object),
                    ..
                },
                Role::Subject,
            ) => object,
            // CR 603.12, 608.2h: the permanent a reflexive payment sacrificed.
            (
                Self::ResolutionPaid {
                    gone: Some(object), ..
                },
                Role::Sacrificed,
            ) => return Some(appearance(*object, Zone::Battlefield)),
            (
                Self::CreatureAttacked { attacker, .. }
                | Self::AttackerUnblocked { attacker, .. }
                | Self::BecameBlocked { attacker, .. },
                Role::Attacked,
            ) => attacker,
            (Self::BlockedCreature { attacker, .. }, Role::CombatCounterpart) => attacker,
            (Self::BlockedCreature { blocker, .. }, Role::Subject) => blocker,
            (Self::BlockedByCreature { attacker, .. }, Role::Subject) => attacker,
            (Self::AbilityActivated { activation }, Role::AbilitySource) => &activation.source,
            (Self::AttachmentChanged { host, .. }, Role::Host) => host,
            (Self::BlockedByCreature { blocker, .. }, Role::CombatCounterpart) => blocker,
            (
                Self::DamageDealt {
                    damage,
                    match_source,
                    ..
                },
                Role::DealtDamage,
            ) => match_source.as_deref().unwrap_or(&damage.source),
            (
                Self::DamageDealt {
                    match_recipient: Some(recipient),
                    ..
                },
                Role::Damaged,
            )
            | (Self::PermanentDamaged { recipient, .. }, Role::Damaged) => recipient,
            _ => return None,
        };
        Some(facts.into())
    }

    /// The name this event keeps the object `role` means under.
    pub(super) fn own_role(&self, role: EventObjectRole) -> EventObjectRole {
        if role != EventObjectRole::Subject || self.named_evidence(role).is_some() {
            return role;
        }
        (super::binding::OWN_ROLES.into_iter())
            .find(|own| self.named_evidence(*own).is_some())
            .unwrap_or(role)
    }

    /// CR 603.2c, 609.7a: each matched member of the trigger names the
    /// objects of its own event, including a move's public successors.
    pub(in crate::engine) fn grouped_sources(
        &self,
    ) -> impl Iterator<Item = (ObjectId, Option<&ObjectBefore>)> {
        let members = match self {
            Self::Grouped { members, .. } => members.as_slice(),
            _ => &[],
        };
        members.iter().flat_map(|member| {
            let event = &member.witness;
            let card = match event {
                Self::ZoneChange { card, .. } | Self::Discarded { card, .. } => card.as_deref(),
                _ => None,
            };
            let matched = EventObjectRole::ALL
                .into_iter()
                .filter_map(move |role| event.named_evidence(role))
                .map(move |row| {
                    (
                        row.id,
                        row.facts
                            .or_else(|| card.filter(|facts| facts.object == row.id)),
                    )
                });
            let others = event.other_successors(EventObjectRole::ZoneChangeSuccessor);
            matched.chain(others.into_iter().map(|id| (id, None)))
        })
    }

    /// CR 400.7, 702.26b: act on the exact matched incarnations that
    /// still exist on the battlefield. The hit receipts stay distinct
    /// when several of them name one object.
    pub(in crate::engine) fn live_event_members(
        &self,
        binding: &super::EventBinding,
        txn: &RulesTxn,
        role: EventObjectRole,
    ) -> Result<Vec<ObjectId>, String> {
        // CR 508.1m, 611.2c: leaving combat alone does not take an
        // attacker out of the declaration the trigger observed.
        if role == EventObjectRole::Attacked && matches!(self, Self::AttackDeclared { .. }) {
            return Ok((binding.attackers.iter().copied())
                .filter(|id| txn.is_battlefield_object(*id))
                .collect());
        }
        let Self::Grouped { members, .. } = self else {
            return Err("missing grouped event witness".into());
        };
        let mut seen = BTreeSet::new();
        let mut objects = Vec::new();
        for member in members {
            let evidence = (member.witness.object_evidence(role)).ok_or("missing event member")?;
            // CR 731.3c: a merged permanent's cards all moved.
            let others = member.witness.other_successors(role);
            for id in std::iter::once(evidence.id).chain(others) {
                let there = txn.current(id).is_ok_and(|object| {
                    object.zone == evidence.zone && object.phased_out.is_none()
                });
                if there && seen.insert(id) {
                    objects.push(id);
                }
            }
        }
        Ok(objects)
    }

    pub(super) fn bound_facts(&self) -> Option<&ObjectBefore> {
        match self {
            Self::KeywordAction { participant, .. } => participant.as_deref(),
            Self::MarkGained { object, .. } => object.as_deref(),
            Self::CounterChanged { holder, .. } => Some(holder),
            Self::ManaProduced { .. } => self.object_evidence(EventObjectRole::ManaProducer)?.facts,
            Self::Entered { entrant, .. } => Some(entrant),
            Self::CreatureAttacked { attacker, .. }
            | Self::AttackerUnblocked { attacker, .. }
            | Self::BecameBlocked { attacker, .. }
            | Self::BlockedCreature { attacker, .. } => Some(attacker),
            Self::Blocked { blocker, .. } | Self::BlockedByCreature { blocker, .. } => {
                Some(blocker)
            }
            Self::BecameTarget { target, .. } => Some(target),
            Self::AttachmentChanged { attachment, .. } => Some(attachment),
            Self::PermanentDamaged { recipient, .. } => Some(recipient),
            Self::Sacrificed { object, .. }
            | Self::Tapped { object, .. }
            | Self::BecameStatus { object, .. } => Some(object),
            Self::SpellCast { cast } => Some(&cast.spell),
            Self::SpellCopied { copy } => Some(&copy.spell),
            Self::DamageDealt {
                damage,
                match_source,
                ..
            } => Some(match_source.as_deref().unwrap_or(&damage.source)),
            _ => None,
        }
    }

    pub(super) fn player_bindings(
        &self,
        frozen_controller: Option<PlayerId>,
    ) -> BTreeMap<kir::EventPlayerRole, PlayerId> {
        kir::EventPlayerRole::ALL
            .into_iter()
            .filter_map(|role| {
                self.player_for_role(role, frozen_controller)
                    .map(|player| (role, player))
            })
            .collect()
    }

    /// CR 603.2: bind distinct roles from the committed witness. In a
    /// creature attack the declaring player and defending player are
    /// independent facts (CR 508.1a–b, 508.5).
    pub(super) fn player_for_role(
        &self,
        role: kir::EventPlayerRole,
        frozen_controller: Option<PlayerId>,
    ) -> Option<PlayerId> {
        use kir::EventPlayerRole as Role;
        match (self, role) {
            (
                Self::ResolutionPaid { named, .. } | Self::ResolutionPerformed { named, .. },
                role,
            ) => named.get(&role).copied(),
            (_, Role::ControllerOfEventObject) => frozen_controller,
            (Self::StepBegan { active, .. }, Role::ActivePlayer) => *active,
            (Self::SpellCast { cast }, Role::Caster) => Some(cast.caster),
            (Self::SpellCopied { copy }, Role::Caster) => Some(copy.copier),
            (Self::AbilityActivated { activation }, Role::ActivatingPlayer) => {
                Some(activation.player)
            }
            (Self::LandPlayed { player, .. }, Role::Caster) => Some(*player),
            (Self::CardDrawn { player, .. }, Role::DrawingPlayer)
            | (Self::DamagePrevented { player, .. }, Role::DamagedPlayer) => Some(*player),
            (
                Self::BecameTarget { actor, .. } | Self::PlayerBecameTarget { actor, .. },
                Role::TargetingPlayer,
            ) => Some(*actor),
            (
                Self::Discarded { player, .. }
                | Self::Milled { player, .. }
                | Self::Sacrificed { player, .. }
                | Self::CoinFlip { player, .. }
                | Self::LifeChanged { player, .. }
                | Self::KeywordAction { player, .. },
                Role::ActingPlayer,
            ) => Some(*player),
            (Self::MarkGained { player, .. }, Role::ActingPlayer) => *player,
            // CR 700.14: who expended the mana.
            (Self::SpellCast { cast }, Role::ActingPlayer) => Some(cast.caster),
            (Self::CreatureAttacked { attacker, .. }, Role::AttackingPlayer) => {
                Some(attacker.controller)
            }
            // CR 508.3e: a planeswalker attack never names its controller here.
            (Self::AttackDeclared { .. }, Role::DefendingPlayer) => {
                match self.attack_defender_key()? {
                    AttackDefenderKey::Player(player) => Some(player),
                    AttackDefenderKey::Planeswalker(_) => None,
                }
            }
            (
                Self::CreatureAttacked { defender, .. } | Self::AttackerUnblocked { defender, .. },
                Role::DefendingPlayer,
            ) => Some(defender.defending_player()),
            (Self::BecameBlocked { defender, .. }, Role::DefendingPlayer) => Some(*defender),
            (Self::AttackDeclared { player, .. }, Role::AttackingPlayer) => Some(*player),
            (Self::ManaProduced { production, .. }, Role::ActivatingPlayer) => production
                .activation
                .as_ref()
                .map(|evidence| evidence.activator),
            (Self::Grouped { player, .. }, Role::DamagedPlayer) => *player,
            (Self::DamageDealt { damage, .. }, Role::DamagedPlayer) => match damage.recipient {
                DamageRecipient::Player { player } => Some(player),
                DamageRecipient::Permanent { .. } => None,
            },
            _ => None,
        }
    }

    /// CR 603.2, 608.2h: the number the event carried ("that much").
    pub(super) fn amount_bindings(&self) -> BTreeMap<EventAmountRole, Quantity> {
        self.occurrence_amount()
            .map(|amount| (EventAmountRole::Occurrence, amount))
            .into_iter()
            .collect()
    }

    pub(super) fn occurrence_amount(&self) -> Option<Quantity> {
        match self {
            Self::DamageDealt { damage, .. } => Some(damage.amount.clone()),
            Self::KeywordAction { looked, .. } => looked.map(|n| Quantity::from_u64(n.into())),
            Self::CounterChanged {
                ordinal: Some(_), ..
            } => Some(1.into()),
            Self::CounterChanged { change, .. } => {
                let (more, less) = if change.current > change.previous {
                    (&change.current, &change.previous)
                } else {
                    (&change.previous, &change.current)
                };
                let mut count = more.clone();
                count.subtract(less);
                Some(count)
            }
            Self::PermanentDamaged { amount, .. }
            | Self::DamagePrevented { amount, .. }
            | Self::LifeChanged { amount, .. } => Some(amount.clone()),
            // CR 120.9: sum the positive damage the occurrence grouped.
            // CR 603.2c: any other group is counted.
            Self::Grouped { members, .. } => {
                let mut total = Quantity::zero();
                for member in members {
                    match &member.witness {
                        Self::DamageDealt { damage, .. } => total.add(&damage.amount),
                        _ => total.add(&1.into()),
                    }
                }
                Some(total)
            }
            _ => None,
        }
    }

    pub(in crate::engine) fn event_player(&self) -> Option<PlayerId> {
        match self {
            Self::StepBegan { active, .. } => *active,
            Self::MarkGained { player, .. } => *player,
            Self::CardDrawn { player, .. }
            | Self::LifeChanged { player, .. }
            | Self::DamagePrevented { player, .. }
            | Self::Discarded { player, .. }
            | Self::CoinFlip { player, .. }
            | Self::KeywordAction { player, .. }
            | Self::LandPlayed { player, .. }
            | Self::Sacrificed { player, .. } => Some(*player),
            // CR 508.5: the defending player for this attack occurrence.
            Self::CreatureAttacked { defender, .. } | Self::AttackerUnblocked { defender, .. } => {
                Some(defender.defending_player())
            }
            Self::BecameBlocked { defender, .. } => Some(*defender),
            Self::AttackDeclared { player, .. } => Some(*player),
            Self::SpellCast { cast } => Some(cast.caster),
            Self::SpellCopied { copy } => Some(copy.copier),
            Self::AbilityActivated { activation } => Some(activation.player),
            _ => None,
        }
    }
    /// CR 731.3: a merged permanent's departure, once for each new object.
    pub(in crate::engine) fn parts(&self) -> Vec<Self> {
        let Self::ZoneChange { change, .. } = self else {
            return vec![];
        };
        let parts = change.components.iter().map(|moved| {
            let mut witness = self.clone();
            if let Self::ZoneChange { part, .. } = &mut witness {
                *part = Some(moved.successor);
            }
            witness
        });
        parts.collect()
    }
    /// CR 603.10a: leaves-the-battlefield events look back in time.
    pub(super) fn looks_back(&self) -> bool {
        self.leaves()
            || matches!(
                self,
                Self::Sacrificed { .. } | Self::AttachmentChanged { detached: true, .. }
            )
    }
    /// CR 603.6c: a zone change or a phased-in permanent leaving the game.
    pub(super) fn leaves(&self) -> bool {
        matches!(self, Self::PermanentLeftGame { .. })
            || matches!(self, Self::ZoneChange { change: m, part: None, .. } if m.from == Zone::Battlefield && m.destination != Zone::Battlefield)
    }
    /// CR 603.6c: a leave whose card was put into `to` (none: any zone).
    /// A permanent leaving the game names no zone.
    pub(super) fn leaves_to(&self, to: Option<kir::HistoryZone>, you: PlayerId) -> bool {
        self.leaves()
            && to.is_none_or(|to| {
                matches!(self, Self::ZoneChange { change: m, .. }
                    if history_query::zone_matches(to, Some(m.destination), you))
            })
    }
    /// CR 603.10a: a card moved out of a graveyard.
    pub(in crate::engine) fn leaves_graveyard(&self) -> bool {
        matches!(self, Self::ZoneChange { change: m, .. } if matches!(m.from, Zone::Graveyard { .. }))
    }
    /// CR 603.6c, 603.10a: a move into or out of a graveyard.
    pub(in crate::engine) fn involves_graveyard(&self) -> bool {
        self.leaves_graveyard()
            || self
                .arrival()
                .is_some_and(|arrival| matches!(arrival.destination, Zone::Graveyard { .. }))
    }
    /// CR 406.1: a card put into exile, from whatever zone.
    pub(in crate::engine) fn reaches_exile(&self) -> bool {
        self.arrival()
            .is_some_and(|arrival| arrival.destination == Zone::Exile)
    }
    /// CR 400.7, 731.3: the one object this move put into a zone; none for a
    /// merged permanent, each of whose objects has its own witness.
    pub(in crate::engine) fn arrival(&self) -> Option<ComponentMove> {
        let Self::ZoneChange { change, part, .. } = self else {
            return None;
        };
        match part {
            Some(part) => change.arrivals().find(|moved| moved.successor == *part),
            None => change
                .arrivals()
                .next()
                .filter(|_| change.components.is_empty()),
        }
    }
    pub(in crate::engine) fn dies(&self) -> bool {
        matches!(self, Self::ZoneChange { change: m, part: None, .. } if m.from == Zone::Battlefield && matches!(m.destination, Zone::Graveyard { .. }))
    }
    pub(super) fn enters(&self) -> bool {
        matches!(self, Self::TokenEntered { .. } | Self::Entered { .. })
            || matches!(self, Self::ZoneChange { change: m, .. } if m.destination == Zone::Battlefield && m.from != Zone::Battlefield)
    }

    /// CR 603.6a, 400.7: read the move's origin even for a face-down entry
    /// from exile. A permanent cast from a graveyard enters from the stack.
    /// CR 111.1, 111.13: a created token enters without a zone move; a
    /// resolving permanent-spell copy moves from the stack, uncreated.
    pub(super) fn entry_from_holds(
        &self,
        from: Option<kir::HistoryZone>,
        created: bool,
        you: PlayerId,
    ) -> bool {
        if created
            && !matches!(
                self,
                Self::TokenEntered { .. } | Self::Entered { movement: None, .. }
            )
        {
            return false;
        }
        let Some(zone) = from else { return true };
        let origin = match self {
            Self::ZoneChange { change, .. } => Some(change.from),
            Self::Entered { movement, .. } => movement.as_ref().map(|m| m.from),
            _ => None,
        };
        origin.is_some_and(|origin| cast_zone_holds(Some(zone), None, origin, you))
    }
}

impl TriggerEventWitness {
    pub(in crate::engine) fn comparison_player(
        &self,
        role: kir::EventPlayerRole,
    ) -> Option<PlayerId> {
        self.player_for_role(role, self.bound_facts().map(|facts| facts.controller))
    }
}

impl TriggerEventWitness {
    pub(super) fn frozen_bound_charge(&self) -> usize {
        match self {
            Self::SpellCast { cast } => cast
                .announcement
                .as_ref()
                .and_then(|a| a.declaration.bound.as_ref())
                .map_or(0, stored_history::payload_charge),
            _ => 0,
        }
    }
}
