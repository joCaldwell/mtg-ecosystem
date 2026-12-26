//! Event bindings: what an invocation keeps of its event's objects, players
//! and amount.
use crate::engine::deeds::{Deed, Proof};
use crate::engine::{ObjectBefore, ObjectId, PlayerId, Quantity, RulesTxn, Zone, publish};
use crate::query::{PlayerView, player_in};
use mtg_contracts::kir::{self, EventAmountRole, EventObjectRole, EventPattern};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The occurrence's roles as the ability triggered.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventBinding {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) players: BTreeMap<kir::EventPlayerRole, PlayerId>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) objects: BTreeMap<EventObjectRole, EventObjectBinding>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) amounts: BTreeMap<EventAmountRole, Quantity>,
    /// CR 508.3d, 603.2c: the attackers a declaration counted, in its order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) attackers: Vec<ObjectId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EventObjectBinding {
    pub(super) facts: Box<ObjectBefore>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) last_known: Option<Box<ObjectBefore>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) handles: Vec<publish::StoredObjectHandle>,
    /// CR 731.3c: the other new objects, in the same zone, that a merged
    /// permanent became.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) others: Vec<ObjectId>,
}

impl EventObjectBinding {
    pub(super) fn objects(&self) -> impl Iterator<Item = ObjectId> + '_ {
        [self.facts.object]
            .into_iter()
            .chain(self.others.iter().copied())
    }

    /// CR 731.3c: what acts on one card must act on each, so a reader of one
    /// refuses instead of taking the first.
    pub(super) fn single(&self) -> Result<(), String> {
        if self.others.is_empty() {
            Ok(())
        } else {
            Err("one card read from a merged permanent's several".into())
        }
    }

    pub(super) fn of(facts: ObjectBefore, others: Vec<ObjectId>) -> Self {
        Self {
            facts: Box::new(facts),
            last_known: None,
            handles: vec![],
            others,
        }
    }

    /// CR 608.2h: a battlefield or stack appearance (the cast spell) keeps
    /// its last-known facts once it leaves that zone.
    pub(super) fn departs(&self, facts: &ObjectBefore) -> bool {
        self.facts.object == facts.object
            && matches!(self.facts.zone, Zone::Battlefield | Zone::Stack)
            && facts.zone == self.facts.zone
    }
}

impl EventBinding {
    /// The event a replacement or prevention effect changed (CR 614.6), as
    /// its body reads it.
    pub(in crate::engine) fn replaced(
        player: Option<(kir::EventPlayerRole, PlayerId)>,
        objects: impl IntoIterator<Item = (EventObjectRole, ObjectBefore)>,
        amount: Option<Quantity>,
    ) -> Self {
        Self {
            players: player.into_iter().collect(),
            objects: (objects.into_iter())
                .map(|(role, facts)| (role, EventObjectBinding::of(facts, vec![])))
                .collect(),
            amounts: amount
                .into_iter()
                .map(|amount| (EventAmountRole::Occurrence, amount))
                .collect(),
            attackers: vec![],
        }
    }

    pub(super) fn row(&self, role: EventObjectRole) -> Option<&EventObjectBinding> {
        self.objects.get(&role)
    }

    /// CR 508.3d: the attackers its text counts.
    pub(in crate::engine) fn attackers(&self) -> &[ObjectId] {
        &self.attackers
    }

    /// The object a replaced move made of the permanent that left.
    pub(in crate::engine) fn bind_successor(&mut self, facts: ObjectBefore, others: Vec<ObjectId>) {
        if (self.objects).contains_key(&EventObjectRole::Subject) {
            let row = EventObjectBinding::of(facts, others);
            self.objects
                .insert(EventObjectRole::ZoneChangeSuccessor, row);
        }
    }

    pub(in crate::engine) fn reads_replaced(&self, facts: &ObjectBefore) -> bool {
        self.objects.values().any(|row| row.departs(facts))
    }

    pub(in crate::engine) fn refresh_replaced(&mut self, facts: &ObjectBefore) {
        for row in self.objects.values_mut().filter(|row| row.departs(facts)) {
            row.last_known = Some(Box::new(facts.clone()));
        }
    }

    /// CR 609.7a: each named incarnation, including the exact attackers
    /// counted by the trigger and any merged permanent's other successors.
    pub(in crate::engine) fn named_sources<'a>(
        &'a self,
        deed: &'a Deed,
    ) -> impl Iterator<Item = (ObjectId, Option<&'a ObjectBefore>)> {
        self.objects
            .values()
            .flat_map(|row| {
                let facts = row.last_known.as_deref().unwrap_or(&row.facts);
                row.objects()
                    .map(move |id| (id, (id == facts.object).then_some(facts)))
            })
            .chain(self.attackers.iter().map(|&id| (id, None)))
            .chain(deed.grouped_sources())
    }

    pub(in crate::engine) fn all_facts(&self) -> impl Iterator<Item = &ObjectBefore> {
        (self.objects.values())
            .flat_map(|row| [Some(&row.facts), row.last_known.as_ref()])
            .flatten()
            .map(|facts| &**facts)
    }

    /// What an invocation keeps of `deed`, whose observers read `game`.
    pub(in crate::engine) fn of(
        deed: &Deed,
        game: &RulesTxn,
        after: &RulesTxn,
        departed: &[ObjectBefore],
    ) -> Result<Self, String> {
        let mut binding = Self::default();
        for role in EventObjectRole::ALL {
            let Some(named) = deed.object(role) else {
                continue;
            };
            let facts = match named.facts {
                Some(facts) => facts.clone(),
                // CR 603.6a: an object's new appearance exists only after
                // the event, even in a pass that looks back for the card.
                None if role == EventObjectRole::ZoneChangeSuccessor => {
                    after.object_before(named.id)?
                }
                // CR 608.2h: an object the event already moved (a paid
                // sacrifice) is read as it last existed.
                None => match departed.iter().find(|fact| fact.object == named.id) {
                    Some(facts) => facts.clone(),
                    None => game.object_before(named.id)?,
                },
            };
            // CR 406.3a: a face-down exiled card is a hidden object, never a successor.
            if role == EventObjectRole::ZoneChangeSuccessor && facts.exiled_face_down.is_some() {
                continue;
            }
            let row = EventObjectBinding::of(facts, deed.others(role));
            binding.objects.insert(role, row);
        }
        binding.players = deed.players();
        binding.amounts = amounts(deed);
        Ok(binding)
    }

    pub(in crate::engine) fn players(&self) -> &BTreeMap<kir::EventPlayerRole, PlayerId> {
        &self.players
    }

    pub(in crate::engine) fn role_player(&self, role: kir::EventPlayerRole) -> Option<PlayerId> {
        self.players.get(&role).copied()
    }

    pub(in crate::engine) fn role_amount(&self, role: EventAmountRole) -> Option<&Quantity> {
        self.amounts.get(&role)
    }

    fn valid_amounts(
        &self,
        deed: &Deed,
        pattern: Option<&EventPattern>,
        controller: PlayerView,
    ) -> bool {
        // CR 603.2c: the attackers that matched are some of those declared.
        // Accepted-input replay re-derives which.
        if let (Proof::Declaration { attackers, .. }, Some(pattern)) = (&deed.proof, pattern) {
            let mut declared = attackers.iter().map(|row| row.attacker.object);
            let counted = !self.attackers.is_empty()
                && self
                    .attackers
                    .iter()
                    .all(|id| declared.any(|row| row == *id));
            return counted
                && match self.role_amount(EventAmountRole::Occurrence) {
                    Some(count) => count.to_usize() == Some(self.attackers.len()),
                    None => !pattern.supplies_amount(EventAmountRole::Occurrence),
                };
        }
        if !self.attackers.is_empty() {
            return false;
        }
        let (Some(change), Some(pattern)) = (deed.shared_placement(), pattern) else {
            return self.amounts == amounts(deed);
        };
        let Some(actual) = self.role_amount(EventAmountRole::Occurrence) else {
            return false;
        };
        let total = change.delta();
        // The history identifies the positive placers and the whole delta.
        // Each represented placer contributed at least one counter. Exact
        // shares are re-derived from the applications in accepted-input replay.
        pattern.happenings().any(|one| {
            let Some((counter, _)) = one.counters() else {
                return false;
            };
            if counter.named().is_some_and(|kind| *kind != change.counter) {
                return false;
            }
            let named = |player: &PlayerId| {
                (one.who.as_ref()).is_none_or(|who| player_in(who, Some(*player), controller))
            };
            let matched = change.placed_by.iter().filter(|p| named(p)).count();
            let unmatched = change.placed_by.len() - matched;
            if unmatched == 0 {
                return *actual == total;
            }
            let mut maximum = total.clone();
            maximum.subtract(&Quantity::from(unmatched as i64));
            matched > 0 && *actual >= Quantity::from(matched as i64) && *actual <= maximum
        })
    }

    /// CR 608.2h: `object` as this role last knew it.
    pub(in crate::engine) fn last_facts(
        &self,
        role: EventObjectRole,
        object: ObjectId,
    ) -> Option<&ObjectBefore> {
        let row = (self.row(role)).filter(|row| row.facts.object == object)?;
        Some(row.last_known.as_ref().unwrap_or(&row.facts))
    }

    /// CR 603.10a: the pre-event observer's battlefield appearance, kept
    /// by the pending or stacked trigger even after the successor moves.
    /// CR 701.54a: likewise the permanent an action chose, as chosen.
    pub(in crate::engine) fn departure_facts(
        &self,
        deed: &Deed,
        role: EventObjectRole,
    ) -> Option<&ObjectBefore> {
        let facts = self.row(role)?.facts.as_ref();
        (deed.keeps(role) && facts.zone == Zone::Battlefield && facts.phased_out.is_none())
            .then_some(facts)
    }

    /// CR 608.2h: information refers to the object in its expected zone,
    /// then to its last-known facts when that incarnation has left.
    pub(in crate::engine) fn measured_object(
        &self,
        txn: &RulesTxn,
        role: EventObjectRole,
    ) -> Result<Option<ObjectBefore>, String> {
        if let Some(row) = self.row(role) {
            row.single()?;
        }
        Ok(self.measured_objects(txn, role).next())
    }

    /// CR 731.3c: every such object, a merged permanent's cards included. Of
    /// those only the first keeps facts once it has left.
    pub(in crate::engine) fn measured_objects<'a>(
        &'a self,
        txn: &'a RulesTxn,
        role: EventObjectRole,
    ) -> impl Iterator<Item = ObjectBefore> + 'a {
        let row = self.row(role);
        row.into_iter().flat_map(move |row| {
            row.objects().filter_map(move |object| {
                txn.current_source_facts(object)
                    .ok()
                    .filter(|facts| facts.zone == row.facts.zone)
                    .or_else(|| self.last_facts(role, object).cloned())
            })
        })
    }

    /// CR 108.3, 731.3c: the owner of an event object, one for all of a
    /// merged permanent's cards.
    pub(in crate::engine) fn owner(&self, role: EventObjectRole) -> Option<PlayerId> {
        self.row(role).map(|row| row.facts.owner)
    }

    /// CR 603.7c: a delayed permanent action keeps the occurrence's
    /// incarnation even when it has already left the battlefield. A
    /// death's successor card is captured only in the graveyard the
    /// trigger saw it go to (CR 400.7e).
    pub(in crate::engine) fn captured_object_at_match(
        &self,
        role: EventObjectRole,
    ) -> Result<Option<ObjectId>, String> {
        if let Some(row) = self.row(role) {
            row.single()?;
        }
        Ok(self.captured_objects_at_match(role).first().copied())
    }

    /// CR 603.2: the one object the event named in `role`.
    pub(in crate::engine) fn named_object(&self, role: EventObjectRole) -> Option<ObjectId> {
        Some(self.row(role)?.facts.object)
    }

    /// CR 731.3c: every such object, a merged permanent's cards included.
    pub(in crate::engine) fn captured_objects_at_match(
        &self,
        role: EventObjectRole,
    ) -> Vec<ObjectId> {
        let Some(row) = self.row(role) else {
            return vec![];
        };
        let facts = &row.facts;
        if facts.zone == Zone::Battlefield
            || role == EventObjectRole::ZoneChangeSuccessor
                && matches!(facts.zone, Zone::Graveyard { .. })
        {
            row.objects().collect()
        } else {
            vec![]
        }
    }

    /// Who controlled the event's object then.
    pub(in crate::engine) fn controller_then(&self, role: EventObjectRole) -> Option<PlayerId> {
        self.row(role).map(|row| row.facts.controller)
    }

    /// CR 400.7: acting on an event object requires the same incarnation
    /// in its expected zone, even when the card has since returned.
    pub(in crate::engine) fn live_object(
        &self,
        txn: &RulesTxn,
        role: EventObjectRole,
    ) -> Result<Option<ObjectId>, String> {
        let live = self.live_objects(txn, role);
        if !live.is_empty() {
            self.row(role).map_or(Ok(()), EventObjectBinding::single)?;
        }
        Ok(live.first().copied())
    }

    /// CR 731.3c: every such object, a merged permanent's cards included.
    pub(in crate::engine) fn live_objects(
        &self,
        txn: &RulesTxn,
        role: EventObjectRole,
    ) -> Vec<ObjectId> {
        let row = self.row(role);
        row.into_iter()
            .flat_map(|row| row.objects().map(|object| (object, row.facts.zone)))
            .filter_map(|(object, zone)| {
                let current = txn.current(object).ok()?;
                (current.zone == zone && current.phased_out.is_none()).then_some(current.id)
            })
            .collect()
    }

    pub(in crate::engine) fn handles(
        &self,
        object: ObjectId,
    ) -> Option<&[publish::StoredObjectHandle]> {
        self.objects
            .values()
            .find(|row| row.facts.object == object && !row.handles.is_empty())
            .map(|row| row.handles.as_slice())
    }

    /// CR 603.10: every seat's handle for each public object the trigger's
    /// modifiers name ([`event_object_handle_roles`]).
    pub(super) fn capture_handles(
        &mut self,
        txn: &mut RulesTxn,
        roles: BTreeSet<EventObjectRole>,
    ) -> Result<(), String> {
        for role in roles {
            let row = (self.objects.get_mut(&role))
                .filter(|row| row.facts.zone == Zone::Battlefield)
                .ok_or("missing public event object binding")?;
            row.handles = txn.capture_trigger_source_handles(row.facts.object)?;
        }
        Ok(())
    }

    pub(super) fn handle_roles(&self) -> BTreeSet<EventObjectRole> {
        self.objects
            .iter()
            .filter_map(|(role, row)| (!row.handles.is_empty()).then_some(*role))
            .collect()
    }

    pub(in crate::engine) fn reads_departure(&self, deed: &Deed, facts: &ObjectBefore) -> bool {
        (self.objects.iter()).any(|(role, row)| Self::tracks_departure(deed, *role, row, facts))
    }

    fn tracks_departure(
        deed: &Deed,
        role: EventObjectRole,
        row: &EventObjectBinding,
        facts: &ObjectBefore,
    ) -> bool {
        row.departs(facts)
            && (!deed.looks_back() || role == EventObjectRole::ZoneChangeSuccessor)
    }

    pub(in crate::engine) fn refresh(&mut self, deed: &Deed, facts: &ObjectBefore) {
        for (role, row) in &mut self.objects {
            if Self::tracks_departure(deed, *role, row, facts) {
                row.last_known = Some(Box::new(facts.clone()));
            }
        }
    }

    pub(super) fn validate(
        &self,
        game: &RulesTxn,
        deed: &Deed,
        pattern: Option<&EventPattern>,
        controller: PlayerView,
    ) -> Result<(), String> {
        if self.players != deed.players()
            || !self.valid_amounts(deed, pattern, controller)
            || self
                .players
                .values()
                .any(|player| !game.seating().has(*player))
        {
            return Err("invalid triggered event binding".into());
        }
        for role in EventObjectRole::ALL {
            let (row, named) = match (self.objects.get(&role), deed.object(role)) {
                (None, None) => continue,
                (Some(row), Some(named)) => (row, named),
                _ => return Err("invalid triggered event object roles".into()),
            };
            let facts = &row.facts;
            game.validate_fact_identity(facts)?;
            if facts.object != named.id
                || facts.zone != named.zone
                || row.others != deed.others(role)
                || named
                    .facts
                    .is_some_and(|expected| expected != facts.as_ref())
                || game
                    .state
                    .rules
                    .cards
                    .get(&facts.object.card)
                    .is_none_or(|card| card.owner != facts.owner)
                || !game.seating().has(facts.controller)
                || !game.seating().has(facts.default_controller)
            {
                return Err("invalid triggered event object facts".into());
            }
            if let Some(last) = &row.last_known {
                if !Self::tracks_departure(deed, role, row, last)
                    || last.owner != facts.owner
                    || last.default_controller != facts.default_controller
                {
                    return Err("invalid event object last-known facts".into());
                }
                game.validate_fact_identity(last)?;
            }
            if !row.handles.is_empty()
                && (!game.handles_fit(&row.handles, 1)
                    || facts.zone != Zone::Battlefield
                    || row
                        .handles
                        .iter()
                        .zip(&game.state.knowledge.visibility)
                        .any(|(handle, visibility)| {
                            visibility
                                .handles
                                .entries
                                .get(handle)
                                .is_some_and(|object| *object != facts.object)
                        }))
            {
                return Err("invalid event object handles".into());
            }
        }
        Ok(())
    }
}

/// CR 603.2, 608.2h: the number the event carried ("that much"). How many
/// attackers were declared counts only those the text means.
fn amounts(deed: &Deed) -> BTreeMap<EventAmountRole, Quantity> {
    (deed.much.iter())
        .map(|much| (EventAmountRole::Occurrence, much.clone()))
        .collect()
}
