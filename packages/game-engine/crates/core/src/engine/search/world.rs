use super::projection::{BattlefieldHistory, PublicEmblemSource};
use super::*;
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HypotheticalCard {
    pub symbol: String,
    pub oracle_id: String,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatHypothesis {
    pub hidden_hand: Vec<HypotheticalCard>,
    pub ordered_library: Vec<HypotheticalCard>,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldProposal {
    pub proposal_version: u32,
    pub context_id: String,
    pub sampler_version: String,
    pub world_index: u64,
    pub seats: Seats<SeatHypothesis>,
    pub future_seed: [u8; 32],
}
impl WorldProposal {
    pub(super) fn validate_shape(&self) -> Result<(), String> {
        if self.context_id.len() != 64 || self.sampler_version.len() > 64 {
            return Err("proposal identity length bound".into());
        }
        for seat in &self.seats {
            if seat
                .hidden_hand
                .len()
                .saturating_add(seat.ordered_library.len())
                > 100
            {
                return Err("hypothetical seat exceeds hundred-card bound".into());
            }
            for card in seat.hidden_hand.iter().chain(&seat.ordered_library) {
                if card.symbol.is_empty() || card.symbol.len() > 128 || card.oracle_id.len() != 36 {
                    return Err("hypothetical identity length bound".into());
                }
            }
        }
        Ok(())
    }
    pub fn assignment_digest(&self) -> Result<String, String> {
        self.validate_shape()?;
        let seats = self
            .seats
            .iter()
            .map(|seat| {
                let mut hand = seat
                    .hidden_hand
                    .iter()
                    .map(|c| c.oracle_id.as_str())
                    .collect::<Vec<_>>();
                hand.sort_unstable();
                (
                    hand,
                    seat.ordered_library
                        .iter()
                        .map(|c| c.oracle_id.as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>();
        digest(&(&self.context_id, seats))
    }
}
pub enum SampleBuildOutcome {
    Complete {
        game: SampledGame,
        root_map: RootHandleMap,
    },
    Incomplete {
        work: SampleBuildWork,
        required_minimum: u64,
    },
    Rejected(SearchRejection),
}
struct Assignment {
    owner: PlayerId,
    oracle_id: String,
    zone: Zone,
    visible: Option<VisibleObject>,
    symbol: Option<String>,
}
pub struct SampleBuildWork {
    capture: SearchCapture,
    proposal: Box<WorldProposal>,
    game: Box<RulesTxn>,
    rows: Vec<Assignment>,
    cursor: usize,
    unused: BTreeMap<(PlayerId, String), BTreeSet<CardId>>,
    symbols: BTreeSet<String>,
    assigned: Vec<ObjectId>,
    mapping: BTreeMap<String, ObjectId>,
    origin_id: String,
}
impl SampledGame {
    pub fn build(
        catalog: Catalog,
        capture: &SearchCapture,
        proposal: WorldProposal,
        budget: Budget,
    ) -> SampleBuildOutcome {
        match SampleBuildWork::new(catalog, capture, proposal) {
            Ok(work) => work.resume(budget),
            Err(e) => SampleBuildOutcome::Rejected(e),
        }
    }
}
impl SampleBuildWork {
    pub(super) fn new(
        catalog: Catalog,
        capture: &SearchCapture,
        proposal: WorldProposal,
    ) -> Result<Self, SearchRejection> {
        // Defensive input validation precedes every clone, sort and digest.
        // The fixed P5 table bounds admission/construction initialization by
        // a hundred cards a player; per-assignment interpreter construction remains resumable.
        proposal.validate_shape().map_err(invalid)?;
        let data = capture.data();
        let profile = &data.profile;
        if proposal.proposal_version != crate::formats::PROPOSAL_VERSION
            || proposal.context_id != capture.context_id()
            || proposal.sampler_version != SEARCH_SAMPLER
            || proposal.seats.len() != profile.decks.len()
        {
            return Err(invalid(
                "proposal version, capture identity, sampler or number of players",
            ));
        }
        if match_profile(&profile.match_profile).is_none_or(|p| {
            p.require_feature(&catalog, Feature::Search).is_err()
                || p.catalog_sha256 != profile.catalog_digest
        }) || profile.reconstruction_schema != SEARCH_RECONSTRUCTION
            || profile.information_policy != SEARCH_INFORMATION
            || profile.engine_build_id != build_id()
            || profile.rules_digest != RULES_SHA256
            || profile.commander_policy_digest
                != policy_digest(
                    &profile.match_profile,
                    mtg_contracts::format::FormatId::of_fixed_profiles(),
                )
                .map_err(invariant)?
            || profile.catalog_digest != digest(&catalog).map_err(invariant)?
        {
            return Err(invalid("catalog or public profile identity"));
        }
        let config = MatchConfig {
            profile: profile.match_profile.clone(),
            format: mtg_contracts::format::FormatId::of_fixed_profiles(),
            decks: profile.decks.clone(),
            starting_player: profile.starting_player,
            seed: proposal.future_seed,
        };
        let prepared = Prepared::admit_pod(catalog, config).map_err(|e| invalid(e.to_string()))?;
        Self::from_admitted(prepared, capture, proposal)
    }
    pub(super) fn from_admitted(
        prepared: Prepared,
        capture: &SearchCapture,
        proposal: WorldProposal,
    ) -> Result<Self, SearchRejection> {
        let data = capture.data();
        let mut game = RulesTxn::with_trace(prepared, TraceMode::Off);
        let origin_id = digest(&(capture.context_id(), &proposal)).map_err(invariant)?;
        let view = &data.context.observation.view;
        let projection = &data.projection;
        game.sampled_history_origin = Some(view.turn.number);
        // Root admission proves empty in-flight state. The capture carries the
        // battlefield and turn facts that remain live after that boundary.
        game.rules_mut().room = capture.room;
        game.rules_mut().objects.clear();
        game.rules_mut().libraries.clear();
        game.rules_mut().graveyards.iter_mut().for_each(Vec::clear);
        game.rules_mut().day_night = view.turn.day_night;
        game.rules_mut().timestamps =
            TimestampAllocator::after_projection(projection.timestamp_count);
        game.rules_mut().active = view.active;
        game.rules_mut().turn_owner = view.turn_owner;
        // The capture had a plain order and only printed phases to come.
        game.rules_mut().turn_order = TurnOrder {
            next_id: u64::from(view.turn.extra),
            ..TurnOrder::from_seat(view.turn_owner)
        };
        game.rules_mut().turn = Shared::new(TurnState {
            lands_played: view.turn.lands_played,
            schedule: PhaseSchedule {
                begun: view.turn.schedule.begun.clone(),
                ..PhaseSchedule::printed_at(view.turn.step)
            },
            extra: view.turn.extra.then_some(ExtraTurnId(0)),
            // A root is before its turn's only combat, so that is still to come.
            skipped: (view.turn.without.iter().copied())
                .filter(|what| *what != mtg_contracts::kir::TurnPart::Combat)
                .collect(),
            ..TurnState::new(view.turn.number, view.turn.round, view.turn.step)
        });
        game.rules_mut().priority = view.viewer;
        game.rules_mut().frame = Frame::Priority;
        game.rules_mut().match_state = Some(MatchState {
            library_shuffles: proposal.seats.map_ref(|_| 0),
            random: MatchRandom::new(proposal.future_seed, proposal.seats.seating()),
            setup: None,
        });
        for knowledge in &mut game.state.knowledge.visibility {
            *knowledge = visibility::Knowledge::default().into();
            // A permission namespace is public metadata, never a hash of the
            // hidden proposal/capture. Otherwise every policy view would carry
            // a hidden-world fingerprint. Executor/state brands isolate worlds.
            knowledge.namespace = Some("hypothesis-v1".into());
        }
        game.state.knowledge.visibility[view.viewer.0 as usize].own_knowledge =
            Shared::new(data.own_knowledge.clone());
        for row in &view.players {
            let history = &projection.players[usize::from(row.player.0)];
            game.rules_mut()
                .match_state
                .as_mut()
                .expect("sample match")
                .library_shuffles[usize::from(row.player.0)] = row.library_shuffles;
            let p = game
                .rules_mut()
                .players
                .get_mut(row.player.0 as usize)
                .ok_or_else(|| invariant("public player"))?;
            p.life = row.life.clone();
            p.temptations = row.temptations.clone();
            p.dungeon = row.dungeon;
            p.completed = row.completed.clone();
            p.counters = row.counters.clone();
            p.steps = history.steps;
            p.mana = history.mana.clone();
            p.status = row.status;
            // A fresh search root has no in-flight invocation or triggers
            // that could retain a reference to an already departed player.
            p.last_known = (row.status == PlayerStatus::Left).then(|| PlayerLastKnown {
                lost: row.lost,
                lost_to_oracle_id: row.lost_to_oracle_id.clone(),
                ..PlayerLastKnown::without_cards(p)
            });
        }
        for row in &view.commanders {
            let owner = row.history.owner;
            let card = CardId(u32::from(owner.0) * 100);
            let expected = game
                .state
                .rules
                .cards
                .get(&card)
                .ok_or_else(|| invariant("public commander owner"))?;
            if expected.oracle_id != row.oracle_id {
                return Err(invariant("public commander identity"));
            }
            game.rules_mut()
                .commanders
                .records
                .insert(card, row.history.clone());
        }
        let mut unused = BTreeMap::<_, BTreeSet<_>>::new();
        for (id, card) in game.state.rules.cards.iter() {
            unused
                .entry((card.owner, card.oracle_id.clone()))
                .or_default()
                .insert(*id);
        }
        let mut rows = vec![];
        for object in &view.objects {
            rows.push(Assignment {
                owner: object.owner,
                oracle_id: object.oracle_id.clone(),
                zone: object.zone,
                visible: Some(object.clone()),
                symbol: None,
            });
        }
        for (index, seat) in proposal.seats.iter().enumerate() {
            let owner = PlayerId(index as u8);
            let public = view
                .players
                .iter()
                .find(|p| p.player == owner)
                .ok_or_else(|| invariant("seat public counts"))?;
            let expected_hand = if owner == view.viewer {
                0
            } else {
                public.hand_count as usize
            };
            if seat.hidden_hand.len() != expected_hand
                || seat.ordered_library.len() != public.library_count as usize
                || (public.status == PlayerStatus::Left
                    && (!seat.hidden_hand.is_empty() || !seat.ordered_library.is_empty()))
            {
                return Err(invalid("complete hidden hand/library counts required"));
            }
            // Hand order is not a world distinction or physical identity input.
            let mut hand = seat.hidden_hand.iter().collect::<Vec<_>>();
            hand.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id).then(a.symbol.cmp(&b.symbol)));
            for card in hand {
                rows.push(Assignment {
                    owner,
                    oracle_id: card.oracle_id.clone(),
                    zone: Zone::Hand { owner },
                    visible: None,
                    symbol: Some(card.symbol.clone()),
                });
            }
            for card in &seat.ordered_library {
                rows.push(Assignment {
                    owner,
                    oracle_id: card.oracle_id.clone(),
                    zone: Zone::Library { owner },
                    visible: None,
                    symbol: Some(card.symbol.clone()),
                });
            }
        }
        let own_library = &proposal.seats[view.viewer.0 as usize].ordered_library;
        if own_library.len() < data.known_bottom.len()
            || own_library[own_library.len() - data.known_bottom.len()..]
                .iter()
                .zip(&data.known_bottom)
                .any(|(a, b)| a.oracle_id != b.oracle_id)
        {
            return Err(invalid("known bottom suffix/order"));
        }
        for known in &data.known_library_tops {
            if proposal.seats[known.library_owner.0 as usize]
                .ordered_library
                .get(known.position as usize - 1)
                .is_none_or(|card| card.oracle_id != known.oracle_id)
            {
                return Err(invalid("remembered library position"));
            }
        }
        for known in &data.known_hands {
            if !proposal.seats[known.player.0 as usize]
                .hidden_hand
                .iter()
                .any(|c| c.oracle_id == known.oracle_id)
            {
                return Err(invalid("remembered opponent hand identity missing"));
            }
        }
        Ok(Self {
            capture: capture.clone(),
            proposal: Box::new(proposal),
            game: Box::new(game),
            assigned: Vec::with_capacity(rows.len()),
            rows,
            cursor: 0,
            unused,
            symbols: BTreeSet::new(),
            mapping: BTreeMap::new(),
            origin_id,
        })
    }
    pub fn resume(mut self, mut budget: Budget) -> SampleBuildOutcome {
        while budget.consume() {
            match self.unit() {
                Ok(Some(map)) => {
                    return SampleBuildOutcome::Complete {
                        game: SampledGame::from_origin(
                            Game::from_initial(*self.game),
                            self.capture,
                            *self.proposal,
                            self.origin_id,
                        ),
                        root_map: map,
                    };
                }
                Ok(None) => {}
                Err(e) => return SampleBuildOutcome::Rejected(e),
            }
        }
        SampleBuildOutcome::Incomplete {
            work: self,
            required_minimum: 1,
        }
    }
    fn unit(&mut self) -> Result<Option<RootHandleMap>, SearchRejection> {
        if let Some(row) = self.rows.get(self.assigned.len()) {
            if let Some(symbol) = &row.symbol
                && (symbol.is_empty() || symbol.len() > 128 || !self.symbols.insert(symbol.clone()))
            {
                return Err(invalid("duplicate/empty/oversized local occurrence symbol"));
            }
            let copies = self
                .unused
                .get_mut(&(row.owner, row.oracle_id.clone()))
                .ok_or_else(|| invalid("card outside original owner deck"))?;
            let id = copies
                .pop_first()
                .ok_or_else(|| invalid("definition count exceeds original deck"))?;
            let object = ObjectId {
                face: Default::default(),
                card: id,
                // CR 400.7: reserve zero for an immediate battlefield
                // predecessor. Only a verified public departure uses it.
                incarnation: u32::from(super::projection::public_destination(row.zone)),
            };
            if let Some(v) = &row.visible {
                self.mapping.insert(v.handle.0.clone(), object);
            }
            self.assigned.push(object);
            return Ok(None);
        }
        if let Some(row) = self.rows.get(self.cursor) {
            let object = self.assigned[self.cursor];
            let (controller, tapped, ready, marked) = match &row.visible {
                Some(v) => (
                    v.controller,
                    v.tapped,
                    v.attack_ready,
                    v.marked_damage.clone(),
                ),
                None => (row.owner, false, false, Quantity::zero()),
            };
            let history = if row.zone == Zone::Battlefield {
                let v = row
                    .visible
                    .as_ref()
                    .ok_or_else(|| invariant("battlefield permission"))?;
                self.capture
                    .data()
                    .projection
                    .battlefield
                    .get(&v.handle.0)
                    .ok_or_else(|| invariant("battlefield projection"))?
                    .clone()
            } else {
                BattlefieldHistory::default()
            };
            let attached_to = history
                .attached_to
                .map(|target| {
                    self.mapping
                        .get(&target.0)
                        .copied()
                        .map(AttachmentHost::Object)
                        .ok_or_else(|| invariant("sampled attachment target"))
                })
                .transpose()?
                .or(history
                    .attached_player
                    .map(|player| AttachmentHost::Player { player }));
            self.game.rules_mut().objects.insert(
                object.card,
                Object {
                    choices: history.choices,
                    exiled_face_down: None,
                    phased_out: None,
                    attached_to,
                    attachment_timestamp: history.attachment_timestamp,
                    battlefield_entry_timestamp: history.battlefield_entry_timestamp,
                    completion_costs: history.completion_costs.clone(),
                    battlefield_entry_turn: history.battlefield_entry_turn,
                    control_upkeeps: history.control_upkeeps,
                    keyword_timestamp: history.keyword_timestamp,
                    keyword_rank: history.keyword_rank,
                    plus_one_counters: history.plus_one_counters,
                    loyalty_counters: history.loyalty_counters,
                    loyalty_used_turn: history.loyalty_used_turn,
                    counters: history.counters,
                    marks: history.marks,
                    suspected_at: history.suspected_at,
                    transforms: 0,
                    exile_permission: None,
                    face_down: None,
                    copy: super::projection::install_copy(history.copy.as_ref(), &self.mapping)?,
                    copy_ends: None,
                    merged: Vec::new(),
                    bestowed: history.bestowed,
                    reconfigured: history.reconfigured,
                    dealt_damage: false,
                    deathtouch_damage: false,
                    entered_with: BTreeSet::new(),
                    id: object,
                    zone: row.zone,
                    controller,
                    default_controller: row.owner,
                    tapped,
                    attack_ready: ready,
                    marked_damage: marked,
                },
            );
            if matches!(row.zone, Zone::Library { .. }) {
                self.game
                    .rules_mut()
                    .libraries
                    .entry(row.owner)
                    .or_default()
                    .push(object.card);
            }
            self.cursor += 1;
            return Ok(None);
        }
        for player in &self.capture.data().context.observation.view.players {
            if player.status == PlayerStatus::Live
                && self
                    .unused
                    .iter()
                    .any(|((p, _), ids)| *p == player.player && !ids.is_empty())
            {
                return Err(invalid("proposal omits live owner's physical cards"));
            }
            self.game
                .rules_mut()
                .libraries
                .entry(player.player)
                .or_default();
            let pile = player
                .graveyard
                .iter()
                .map(|handle| {
                    self.mapping
                        .get(&handle.0)
                        .copied()
                        .ok_or_else(|| invalid("graveyard handle missing from sample"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            self.game.rules_mut().graveyards[usize::from(player.player.0)] = pile;
        }
        // Only public graveyard handles can carry a grant. State validation
        // checks exact coverage, rank and time against the sampled definitions.
        let projection = &self.capture.data().projection;
        for (handle, grant) in &projection.public_grants {
            let id = self
                .mapping
                .get(handle)
                .ok_or_else(|| invariant("public grant handle"))?;
            if !ability_layers::public_grantor(
                self.game.physical_definition(id.card).map_err(invariant)?,
                grant.zone,
            ) {
                return Err(invariant("public grant source"));
            }
            let object = self
                .game
                .rules_mut()
                .objects
                .get_mut(&id.card)
                .filter(|o| o.id == *id && o.zone == grant.zone && o.exiled_face_down.is_none())
                .ok_or_else(|| invariant("public grant incarnation"))?;
            object.keyword_timestamp = Some(grant.timestamp);
            object.keyword_rank = grant.rank;
        }
        // CR 114.3-4: only the public definition is required. Select a key
        // from the hypothetical inventory without consulting zone assignments.
        for grant in &projection.emblems {
            let source = match &grant.source {
                PublicEmblemSource::Granted {
                    oracle_id,
                    face,
                    step,
                } => {
                    let mut cards = self.game.state.rules.cards.iter();
                    let (&card, _) = cards
                        .find(|(_, row)| row.oracle_id == *oracle_id)
                        .ok_or_else(|| invariant("unavailable emblem definition"))?;
                    emblems::EmblemSource::Granted {
                        face: copiable_identity::ValuesKey::printed(card, *face),
                        step: *step,
                    }
                }
                PublicEmblemSource::Dungeon(name) => emblems::EmblemSource::Dungeon(*name),
                PublicEmblemSource::Ring => emblems::EmblemSource::Ring,
            };
            self.game.rules_mut().emblems.push(emblems::Emblem {
                owner: grant.owner,
                timestamp: grant.timestamp,
                source,
            });
        }
        let published = self
            .game
            .state
            .rules
            .emblems
            .iter()
            .filter(|e| !matches!(e.source, emblems::EmblemSource::Dungeon(_)))
            .map(|grant| emblems::visible(&self.game, grant))
            .collect::<Result<Vec<_>, _>>()
            .map_err(invariant)?;
        if published != self.capture.data().context.observation.view.emblems {
            return Err(invariant("emblem projection differs from public grants"));
        }
        projection.install_history(&mut self.game, &self.mapping)?;
        // The proposal matched these positions; the viewer keeps them. Its
        // own rows were public: a card it put on top unseen comes with a
        // shuffle, and `known_suffix` rejects that history.
        let viewer = self.capture.data().context.observation.view.viewer;
        for known in &self.capture.data().known_library_tops {
            let rules = &self.game.state.rules;
            let id = rules
                .libraries
                .get(&known.library_owner)
                .and_then(|cards| cards.get(known.position as usize - 1))
                .and_then(|card| rules.objects.get(card))
                .map(|o| o.id)
                .ok_or_else(|| invariant("remembered library position"))?;
            let seats = &mut self.game.state.knowledge.visibility;
            if known.library_owner == viewer {
                for seat in seats.iter_mut() {
                    seat.public_tucked_cards.insert(id);
                }
            } else {
                seats[viewer.0 as usize].looked_library.insert(id);
            }
        }
        for row in &self.capture.data().context.observation.view.objects {
            for used in row.limited_abilities.iter().filter(|a| a.used) {
                let object = *(self.mapping.get(&row.handle.0))
                    .ok_or_else(|| invariant("object with a used ability"))?;
                let grant = match used.ability {
                    mtg_view::LimitedAbilityId::Granted { index } => {
                        let offered = row
                            .granted_abilities
                            .get(index as usize)
                            .ok_or_else(|| invariant("unlisted grant"))?;
                        Some(offered.id.clone().try_map_handles(
                            |handle| {
                                self.mapping
                                    .get(&handle.0)
                                    .copied()
                                    .ok_or_else(|| invariant("missing grantor"))
                            },
                            |_| Err(invariant("sample root effect grant")),
                        )?)
                    }
                    _ => None,
                };
                stack_costs::install_use(&mut self.game, object, used.ability, grant)
                    .map_err(invariant)?;
            }
        }
        self.game.refresh_visibility().map_err(invariant)?;
        self.game.validate_state().map_err(invariant)?;
        let pairs = self
            .mapping
            .iter()
            .map(|(h, id)| {
                Ok((
                    ObjectHandle(h.clone()),
                    self.game.handle_for(viewer, *id).map_err(invariant)?,
                ))
            })
            .collect::<Result<Vec<_>, SearchRejection>>()?;
        let map = RootHandleMap::new(&self.game, &self.capture, pairs)?;
        Ok(Some(map))
    }
}

pub struct RootHandleMap {
    objects: Vec<(ObjectHandle, ObjectHandle)>,
    captured: Box<Observation>,
    sampled: Box<Observation>,
    indices: Vec<u32>,
}
impl RootHandleMap {
    fn new(
        game: &RulesTxn,
        capture: &SearchCapture,
        objects: Vec<(ObjectHandle, ObjectHandle)>,
    ) -> Result<Self, SearchRejection> {
        let viewer = capture.data().context.observation.view.viewer;
        let sampled = match game.observe(viewer, Budget::unlimited()) {
            QueryResult::Complete(QueryValue::Observation(o)) => o,
            _ => return Err(invariant("sample root observation")),
        };
        let mut map = Self {
            indices: vec![],
            objects,
            captured: Box::new(capture.data().context.observation.clone()),
            sampled: Box::new(sampled),
        };
        let mut renamed = map.sampled.clone();
        let rename = |handle: &ObjectHandle| {
            map.objects
                .iter()
                .find(|(_, h)| h == handle)
                .map(|(h, _)| h.clone())
                .ok_or_else(|| invariant("root handle bijection"))
        };
        for object in &mut renamed.view.objects {
            object.handle = rename(&object.handle)?;
            object.attached_to = object.attached_to.as_ref().map(rename).transpose()?;
            for attachment in &mut object.attachments {
                *attachment = rename(attachment)?;
            }
            // The same rules timestamp can have a different handle order
            // in the sampled namespace. Compare in the captured namespace.
            let mut grants = std::mem::take(&mut object.granted_abilities)
                .into_iter()
                .enumerate()
                .map(|(index, mut offered)| {
                    let grant = (offered.id.clone()).try_map_handles(
                        |handle| game.resolve_handle(viewer, &handle).map_err(invariant),
                        // A captured root has no resolved effect (`capture`).
                        |_| Err(invariant("sample root effect grant")),
                    )?;
                    offered.id =
                        (offered.id.clone()).try_map_handles(|handle| rename(&handle), Ok)?;
                    Ok((grant, offered, index))
                })
                .collect::<Result<Vec<_>, SearchRejection>>()?;
            ability_layers::order_grant_offers(game, &mut grants, |(grant, offered, _)| {
                Some((*grant, offered.id.grantor().cloned()))
            });
            for row in &mut object.limited_abilities {
                if let mtg_view::LimitedAbilityId::Granted { index } = &mut row.ability {
                    *index = grants
                        .iter()
                        .position(|(_, _, old)| *old == *index as usize)
                        .ok_or_else(|| invariant("missing limited grant"))?
                        as u32;
                }
            }
            object
                .limited_abilities
                .sort_by_key(|row| match row.ability {
                    mtg_view::LimitedAbilityId::Granted { index } => Some(index),
                    _ => None,
                });
            object.granted_abilities = grants.into_iter().map(|(_, offered, _)| offered).collect();
        }
        for player in &mut renamed.view.players {
            for handle in player.graveyard.iter_mut().chain(&mut player.exile) {
                *handle = rename(handle)?;
            }
        }
        // CR 404.2, 406.3: exile is ordered for display by the viewer's
        // handles. The graveyard has its own rules order.
        RulesTxn::order_view_objects(&mut renamed.view);
        let captured = map
            .captured
            .decision
            .as_ref()
            .ok_or_else(|| invariant("missing root decision"))?;
        let sampled = renamed
            .decision
            .as_mut()
            .ok_or_else(|| invariant("missing sample decision"))?;
        if !matches!(
            (&captured.reason, &sampled.reason),
            (Reason::Priority, Reason::Priority)
        ) || captured.player != sampled.player
            || captured.shape != sampled.shape
            || captured.candidates.len() != sampled.candidates.len()
        {
            return Err(invariant("sample root priority decision differs"));
        }
        for candidate in &captured.candidates {
            let Candidate::Action { action } = candidate else {
                return Err(invariant("non-action in priority window"));
            };
            let object = |handle: &ObjectHandle| map.object(handle).map_err(invariant);
            let named = |under: &Option<mtg_view::Under<ObjectHandle>>| {
                let mapped = under.as_ref().map(|under| under.try_map(object));
                mapped.transpose()
            };
            let action = match action {
                Action::Pass => Action::Pass,
                Action::Cast { card } => Action::Cast {
                    card: object(card)?,
                },
                Action::PlayLand { object: id, under } => Action::PlayLand {
                    object: object(id)?,
                    under: named(under)?,
                },
                Action::CastBackFace { card } => Action::CastBackFace {
                    card: object(card)?,
                },
                Action::CastFused { card } => Action::CastFused {
                    card: object(card)?,
                },
                Action::CastGranted { card, face, under } => Action::CastGranted {
                    card: object(card)?,
                    face: *face,
                    under: named(under)?,
                },
                Action::CastFaceDown { card, under } => Action::CastFaceDown {
                    card: object(card)?,
                    under: named(under)?,
                },
                Action::TurnFaceUp { object: id, route } => Action::TurnFaceUp {
                    object: object(id)?,
                    route: *route,
                },
                Action::ExileFromHand { card } => Action::ExileFromHand {
                    card: object(card)?,
                },
                Action::UnlockDoor { permanent, half } => Action::UnlockDoor {
                    permanent: object(permanent)?,
                    half: *half,
                },
                Action::PlayLandBackFace { object: id, under } => Action::PlayLandBackFace {
                    object: object(id)?,
                    under: named(under)?,
                },
                Action::ActivateMana { object: id } => Action::ActivateMana {
                    object: object(id)?,
                },
                Action::ActivateAbility {
                    object: id,
                    ability,
                } => Action::ActivateAbility {
                    object: object(id)?,
                    ability: ability.clone().try_map_handles(
                        |grantor| map.object(&grantor).map_err(invariant),
                        |_| Err(invariant("sample root effect grant")),
                    )?,
                },
            };
            let index = sampled
                .index(&Candidate::Action { action })
                .ok_or_else(|| invariant("sample omits captured action"))?;
            if map.indices.contains(&index) {
                return Err(invariant("sample action map is not one-to-one"));
            }
            map.indices.push(index);
        }
        sampled.id = captured.id.clone();
        sampled.candidates.clone_from(&captured.candidates);
        // The hint names sampled candidate positions; restate them in the
        // captured order the candidates were just restored to.
        if let Some(ManaHint::ShortCasts { candidates, .. }) = &mut sampled.mana_hint {
            for c in candidates.iter_mut() {
                *c = map
                    .indices
                    .iter()
                    .position(|i| i == c)
                    .ok_or_else(|| invariant("sample hint names an unmapped action"))?
                    as u32;
            }
            candidates.sort_unstable();
        }
        if let Some(context) = &mut renamed.decision_context {
            context.candidates = map
                .indices
                .iter()
                .map(|i| {
                    let mut label = context
                        .candidates
                        .get(*i as usize)
                        .cloned()
                        .ok_or_else(|| invariant("missing sampled label"))?;
                    if let Some(handle) = label.source.as_mut().and_then(|s| s.object.as_mut()) {
                        *handle = map
                            .objects
                            .iter()
                            .find(|(_, h)| h == handle)
                            .map(|(h, _)| h.clone())
                            .ok_or_else(|| invariant("sample label handle"))?;
                    }
                    Ok(label)
                })
                .collect::<Result<_, SearchRejection>>()?;
        }
        let normalize_attachments = |observation: &mut Observation| {
            for object in &mut observation.view.objects {
                object.attachments.sort();
            }
        };
        let mut expected = map.captured.clone();
        normalize_attachments(&mut renamed);
        normalize_attachments(&mut expected);
        if renamed != expected || map.objects.len() != map.captured.view.objects.len() {
            return Err(invariant(
                "sample root projection differs from permitted capture",
            ));
        }
        Ok(map)
    }
    pub fn object(&self, handle: &ObjectHandle) -> Result<ObjectHandle, String> {
        self.objects
            .iter()
            .find(|(h, _)| h == handle)
            .map(|(_, h)| h.clone())
            .ok_or_else(|| "not a captured current object permission".into())
    }
    pub fn token(&self, token: &DecisionToken) -> Result<DecisionToken, String> {
        match (&self.captured.decision, &self.sampled.decision) {
            (Some(a), Some(b)) if &a.id == token => Ok(b.id.clone()),
            _ => Err("not the captured root decision token".into()),
        }
    }
    pub fn captured_decision(&self) -> Result<&Decision<Viewer>, String> {
        self.captured
            .decision
            .as_ref()
            .ok_or_else(|| "missing root decision".into())
    }
    pub fn answer(&self, answer: &Answer) -> Result<Answer, String> {
        let decision = self
            .captured
            .decision
            .as_ref()
            .ok_or("missing root decision")?;
        decision.shape.check(answer)?;
        let Answer::Pick { picks } = answer else {
            return Err("expected priority pick".into());
        };
        let mapped = picks
            .iter()
            .map(|slot| {
                slot.iter()
                    .map(|i| {
                        self.indices
                            .get(*i as usize)
                            .copied()
                            .ok_or("invalid root index")
                    })
                    .collect()
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Answer::Pick { picks: mapped })
    }
    pub fn mapped_observation(&self, observation: &Observation) -> Result<Observation, String> {
        if observation != self.sampled.as_ref() {
            return Err("observation is not this world's unchanged root".into());
        }
        Ok((*self.captured).clone())
    }
}
