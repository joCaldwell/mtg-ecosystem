//! Supplemental search permissions at an empty precombat priority window.
//! The projection has no authoritative object IDs or unpublished card facts.
use super::*;
use crate::engine::history_query::{
    CompletedSpell, CompletionCosts, HistoryAppearance, HistoryCastFacts, HistoryFact, HistoryId,
    HistoryLedger, HistoryRecord,
};
use mtg_contracts::kir::HistoryCombatRole;

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampledWorldProjection {
    pub(super) battlefield: BTreeMap<String, BattlefieldHistory>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) public_grants: BTreeMap<String, PublicGrant>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) emblems: Vec<PublicEmblem>,
    pub(super) players: Seats<PlayerHistory>,
    pub(super) history: Vec<ProjectedHistoryRow>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) last_turns: BTreeMap<PlayerId, u64>,
    pub(super) timestamp_count: u64,
}

#[cfg(feature = "testkit")]
pub type ProjectionTimestamps = (u64, BTreeMap<String, (Option<u64>, Option<u64>)>);

#[cfg(feature = "testkit")]
impl SampledWorldProjection {
    pub(crate) fn projection_timestamps(&self) -> ProjectionTimestamps {
        (
            self.timestamp_count,
            self.battlefield
                .iter()
                .map(|(h, r)| {
                    (
                        h.clone(),
                        (r.battlefield_entry_timestamp, r.keyword_timestamp),
                    )
                })
                .collect(),
        )
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PublicEmblem {
    pub(super) owner: PlayerId,
    pub(super) timestamp: u64,
    pub(super) source: PublicEmblemSource,
}

/// `emblems::EmblemSource` without the physical card.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum PublicEmblemSource {
    Granted {
        oracle_id: String,
        face: CardFace,
        step: u32,
    },
    Ring,
    Dungeon(mtg_contracts::dungeons::DungeonName),
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProjectedHistoryRow {
    turn: u64,
    player: PlayerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    combat: Option<u64>,
    fact: ProjectedHistoryFact,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectedAppearance {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    names: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keywords: Vec<mtg_contracts::KeywordAbility>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    object: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copy: Option<CopiedValues<ObjectHandle>>,
    /// CR 111.1, 731.2d: whether it was a token, which is public.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    token: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    commander: bool,
    zone: Zone,
    controller: PlayerId,
    characteristics: Characteristics,
}

// CR 400.2: the stack is empty at admitted roots. No hidden zone, even
// the viewer's own hand, can supply a successor.
pub(super) fn public_destination(zone: Zone) -> bool {
    matches!(
        zone,
        Zone::Graveyard { .. } | Zone::Command { .. } | Zone::Exile
    )
}

/// CR 107.3m, 601.2b, 707.10: the public choices of the completing spell.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectedCompletion {
    x: Quantity,
    costs: CompletionCosts,
}

/// All visible assignments are complete before either objects or history
/// are installed. Remap both through that same assignment.
pub(super) fn install_copy(
    copy: Option<&CopiedValues<ObjectHandle>>,
    objects: &BTreeMap<String, ObjectId>,
) -> Result<Option<CopiedValues>, SearchRejection> {
    copy.map(|values| {
        values.try_map_cards(|handle| {
            objects
                .get(&handle.0)
                .map(|id| id.card)
                .ok_or_else(|| invariant("copy origin missing from map"))
        })
    })
    .transpose()
}

impl ProjectedAppearance {
    fn install(
        &self,
        objects: &BTreeMap<String, ObjectId>,
    ) -> Result<Box<HistoryAppearance>, SearchRejection> {
        let assigned = |handle: &str| {
            objects
                .get(handle)
                .copied()
                .ok_or_else(|| invariant("history object missing from map"))
        };
        let object = (self.object.as_deref()).map(assigned).transpose()?;
        Ok(Box::new(HistoryAppearance {
            names: self.names.clone(),
            keywords: self.keywords.clone(),
            object,
            zone: self.zone,
            controller: self.controller,
            transforms: 0,
            face_down: None,
            copy: install_copy(self.copy.as_ref(), objects)?,
            merged: Vec::new(),
            token: self.token,
            commander: self.commander,
            characteristics: self.characteristics.clone(),
        }))
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fact", rename_all = "snake_case", deny_unknown_fields)]
enum ProjectedHistoryFact {
    Cast {
        spell: Box<ProjectedAppearance>,
        from: Zone,
        step: TurnStep,
        active: PlayerId,
        mana_value: Quantity,
        spent: ManaUnits,
        paid_costs: Vec<ChosenOption>,
    },
    Life {
        gain: bool,
        amount: Quantity,
    },
    Drew {},
    Discarded {
        cycled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<String>,
    },
    CreatedToken {},
    Sacrificed {
        appearance: Box<ProjectedAppearance>,
    },
    Did {
        action: mtg_contracts::kir::EventAct,
    },
    Activated {
        from: Zone,
    },
    Moved {
        from: Option<Zone>,
        to: Option<Zone>,
        appearance: Box<ProjectedAppearance>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        completion: Option<ProjectedCompletion>,
    },
    EnteredGraveyard {
        from: Zone,
        card: Box<ProjectedAppearance>,
    },
    LeftGraveyard {
        card: Box<ProjectedAppearance>,
    },
    Declared {
        role: HistoryCombatRole,
        participant: Box<ProjectedAppearance>,
        defender: Option<PlayerId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counterparts: Vec<ProjectedAppearance>,
    },
    Damaged {
        source: Box<ProjectedAppearance>,
        combat: bool,
        amount: Quantity,
    },
    ObjectDamaged {
        object: Box<ProjectedAppearance>,
        source: Box<ProjectedAppearance>,
        combat: bool,
        amount: Quantity,
        #[serde(default, skip_serializing_if = "Quantity::is_zero")]
        excess: Quantity,
    },
}

impl SampledWorldProjection {
    pub(super) fn install_history(
        &self,
        game: &mut RulesTxn,
        objects: &BTreeMap<String, ObjectId>,
    ) -> Result<(), SearchRejection> {
        let mut ledger = HistoryLedger {
            last_turns: self.last_turns.clone(),
            ..HistoryLedger::default()
        };
        let mut next_stack_id = game.state.rules.next_stack_id;
        let mut next_batch_id = self
            .history
            .iter()
            .filter_map(|row| row.combat)
            .max()
            .map_or(0, |combat| combat + 1);
        for row in &self.history {
            let fact = match &row.fact {
                ProjectedHistoryFact::Cast {
                    spell,
                    from,
                    step,
                    active,
                    mana_value,
                    spent,
                    paid_costs,
                } => HistoryFact::Cast {
                    cast: Box::new(HistoryCastFacts {
                        spell: spell.install(objects)?,
                        from: *from,
                        step: *step,
                        active: *active,
                        mana_value: mana_value.clone(),
                        spent: spent.clone(),
                        paid_costs: paid_costs.clone(),
                        announcement_sha256: None,
                        // Empty stack admission excludes pending spend triggers.
                        spend_triggers: vec![],
                    }),
                },
                ProjectedHistoryFact::Life { gain, amount } => HistoryFact::Life {
                    gain: *gain,
                    amount: amount.clone(),
                },
                ProjectedHistoryFact::Drew {} => HistoryFact::Drew {},
                ProjectedHistoryFact::Did { action } => HistoryFact::Did {
                    action: *action,
                    completion: None,
                },
                ProjectedHistoryFact::Discarded { cycled, card } => HistoryFact::Discarded {
                    cycled: *cycled,
                    card: (card.as_ref())
                        .map(|handle| {
                            (objects.get(handle).copied())
                                .ok_or_else(|| invariant("discarded card missing from map"))
                        })
                        .transpose()?,
                },
                ProjectedHistoryFact::Sacrificed { appearance } => HistoryFact::Sacrificed {
                    appearance: appearance.install(objects)?,
                },
                ProjectedHistoryFact::CreatedToken {} => HistoryFact::CreatedToken {},
                ProjectedHistoryFact::Activated { from } => HistoryFact::Activated {
                    from: *from,
                    payment: None,
                },
                ProjectedHistoryFact::Moved {
                    from,
                    to,
                    appearance,
                    completion,
                } => HistoryFact::Moved {
                    from: *from,
                    to: *to,
                    appearance: appearance.install(objects)?,
                    // Capture has no pending invocation and the departed
                    // spell incarnation has no sampled live identity.
                    completed_cast: None,
                    // The sample assigns this public receipt its own stack ID.
                    completing_spell: completion.as_ref().map(|receipt| {
                        let stack_id = StackId(next_stack_id);
                        next_stack_id += 1;
                        CompletedSpell {
                            stack_id,
                            x: receipt.x.clone(),
                            costs: receipt.costs.clone(),
                            // Only an entry trigger reads the creatures that
                            // convoked its spell, and none is pending in a
                            // capture (`capture` refuses a stack or trigger).
                            convoked_by: vec![],
                        }
                    }),
                    exiling_instruction: None,
                    state_based: false,
                },
                ProjectedHistoryFact::EnteredGraveyard { from, card } => {
                    HistoryFact::EnteredGraveyard {
                        from: *from,
                        card: card.install(objects)?,
                    }
                }
                ProjectedHistoryFact::LeftGraveyard { card } => HistoryFact::LeftGraveyard {
                    card: card.install(objects)?,
                },
                ProjectedHistoryFact::Declared {
                    role,
                    participant,
                    defender,
                    counterparts,
                } => {
                    let mut counterparts = counterparts
                        .iter()
                        .map(|appearance| appearance.install(objects).map(|facts| *facts))
                        .collect::<Result<Vec<_>, _>>()?;
                    // Sample IDs may have a different order than the live IDs.
                    counterparts.sort_by_key(|appearance| appearance.object);
                    HistoryFact::Declared {
                        role: *role,
                        participant: participant.install(objects)?,
                        defender: *defender,
                        counterparts,
                    }
                }
                ProjectedHistoryFact::ObjectDamaged {
                    object,
                    source,
                    combat,
                    amount,
                    excess,
                } => HistoryFact::ObjectDamaged {
                    object: object.install(objects)?,
                    source: source.install(objects)?,
                    combat: *combat,
                    amount: amount.clone(),
                    excess: excess.clone(),
                },
                ProjectedHistoryFact::Damaged {
                    source,
                    combat,
                    amount,
                } => HistoryFact::Damaged {
                    source: source.install(objects)?,
                    combat: *combat,
                    amount: amount.clone(),
                },
            };
            // A sample uses its own occurrence IDs. Only relative order and
            // combat membership cross the capture boundary.
            let id = match &fact {
                // CR 701.21a: the public sacrifice shares its preceding
                // battlefield departure's occurrence.
                HistoryFact::Sacrificed { appearance } => ledger.records.last()
                    .filter(|record| matches!(&record.fact, HistoryFact::Moved { appearance: left, .. } if left == appearance))
                    .ok_or_else(|| invariant("sacrifice without departure"))?.id.clone(),
                HistoryFact::Cast { .. } | HistoryFact::Activated { .. } => {
                    let stack = StackId(next_stack_id);
                    next_stack_id += 1;
                    if matches!(fact, HistoryFact::Cast { .. }) {
                        HistoryId::Cast(stack)
                    } else {
                        HistoryId::Activation(stack)
                    }
                }
                _ => {
                    let event = EventId {
                        occurrence: OccurrenceId {
                            batch: next_batch_id,
                            path: vec![],
                        },
                        member: 0,
                    };
                    next_batch_id += 1;
                    if matches!(fact, HistoryFact::Declared { .. }) {
                        HistoryId::Declaration(event)
                    } else {
                        HistoryId::Actual(event)
                    }
                }
            };
            ledger.push(HistoryRecord {
                id,
                turn: row.turn,
                combat: row.combat,
                player: row.player,
                fact,
            });
        }
        let rules = game.rules_mut();
        rules.next_batch_id = next_batch_id;
        rules.next_stack_id = next_stack_id;
        rules.history = ledger.into();
        Ok(())
    }
}

/// CR 613.7a,d,m: only public relative time and the owner's rank at arrival.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PublicGrant {
    pub(super) zone: Zone,
    pub(super) timestamp: u64,
    pub(super) rank: u8,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BattlefieldHistory {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) copy: Option<CopiedValues<ObjectHandle>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) choices: Vec<KeptChoice>,
    pub(super) attached_to: Option<ObjectHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) attached_player: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) bestowed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) reconfigured: bool,
    pub(super) attachment_timestamp: Option<u64>,
    pub(super) battlefield_entry_timestamp: Option<u64>,
    #[serde(default, skip_serializing_if = "Marks::is_empty")]
    pub(super) marks: Marks,
    pub(super) suspected_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) completion_costs: Option<Box<CompletionCosts>>,
    pub(super) battlefield_entry_turn: Option<u64>,
    pub(super) keyword_timestamp: Option<u64>,
    pub(super) keyword_rank: u8,
    pub(super) control_upkeeps: Option<u64>,
    pub(super) plus_one_counters: Quantity,
    pub(super) loyalty_counters: Quantity,
    pub(super) loyalty_used_turn: Option<u64>,
    pub(super) counters: Vec<CounterStack>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlayerHistory {
    /// CR 106.4a-b, 106.6: public, with the rules future payments apply.
    pub(super) mana: ManaUnits,
    pub(super) steps: StepCounts,
}

fn history_rejection(path: impl Into<String>) -> SearchRejection {
    SearchRejection::UnsupportedHistory(path.into())
}

// CR 400.2, 400.7, 402.3, 707.3: a frozen key has no incarnation.
// Look back to the first public use of the printed values, including
// upstream copies and ability gains. A second battlefield handle makes
// that identity ambiguous, even if only one candidate remains now.
#[derive(Default)]
pub struct CopyOrigins(BTreeMap<String, OriginHistory>);

#[derive(Default)]
struct OriginHistory {
    first_use: Option<usize>,
    permanent: Option<(usize, publish::StoredObjectHandle)>,
    ambiguous: bool,
}

impl CopyOrigins {
    pub(super) fn observe(&mut self, view: usize, row: &stored_history::StoredObject) {
        if row.zone != Zone::Battlefield {
            return;
        }
        let origin = self.0.entry(row.oracle_id.clone()).or_default();
        match &origin.permanent {
            None => origin.permanent = Some((view, row.handle.clone())),
            Some((_, handle)) if *handle != row.handle => origin.ambiguous = true,
            _ => {}
        }
        for printed in row
            .copied_oracle_id
            .iter()
            .chain(row.gained_abilities.iter().map(|a| &a.oracle_id))
        {
            self.0
                .entry(printed.clone())
                .or_default()
                .first_use
                .get_or_insert(view);
        }
    }

    fn public_handle(&self, printed: &str) -> Option<ObjectHandle> {
        let origin = self.0.get(printed)?;
        let (since, handle) = origin.permanent.as_ref()?;
        (!origin.ambiguous && *since <= origin.first_use?).then(|| handle.into())
    }
}

impl RulesTxn {
    #[inline]
    pub fn project_sampled_world(
        &self,
        observation: &Observation,
        origins: &CopyOrigins,
    ) -> Result<SampledWorldProjection, SearchRejection> {
        project_sampled_world(self, observation, origins)
    }
}

fn project_sampled_world(
    txn: &RulesTxn,
    observation: &Observation,
    origins: &CopyOrigins,
) -> Result<SampledWorldProjection, SearchRejection> {
    let rules = &txn.state.rules;
    let view = &observation.view;
    if !view.links.is_empty() {
        return Err(history_rejection("observation.view.links"));
    }
    if rules.history.combat.is_some() {
        return Err(history_rejection("history.combat"));
    }
    // A sampled world gets the used-up abilities the rows list. A count this
    // turn isn't public, and no row says that a permanent without its
    // abilities has used one.
    let unlisted = |source, limit| {
        let uses = rules.activation_uses.iter();
        let uses = uses.filter(|used| used.source == source).count();
        limit != Some(Limit::Once {})
            || txn.handle_for(view.viewer, source).map_or(true, |handle| {
                let row = view.objects.iter().find(|row| row.handle == handle);
                let rows = row.iter().flat_map(|row| &row.limited_abilities);
                let mode = |a: &mtg_view::VisibleLimitedAbility| {
                    matches!(a.ability, mtg_view::LimitedAbilityId::Mode { .. })
                };
                rows.filter(|a| a.once && a.used && !mode(a)).count() < uses
            })
    };
    for (populated, path) in [
        (
            rules.cast_uses.iter().any(|uses| !uses.is_empty()),
            "cast_uses",
        ),
        (
            (rules.activation_uses.iter()).any(|k| unlisted(k.source, txn.activation_limit(k))),
            "activation_uses",
        ),
        (!rules.trigger_uses.is_empty(), "trigger_uses"),
        (!rules.action_uses.is_empty(), "action_uses"),
        (!rules.ability_uses.is_empty(), "ability_uses"),
        (!rules.resolution_triggers.is_empty(), "resolution_triggers"),
    ] {
        if populated {
            return Err(history_rejection(path));
        }
    }

    let mut battlefield = BTreeMap::new();
    let mut public_grants = BTreeMap::new();
    let mut times = BTreeSet::new();
    // CR 114.3: a grant discloses the definition, never its physical card
    // or a handle linking that card to a subsequently hidden appearance.
    let mut emblems = Vec::new();
    for grant in &rules.emblems {
        let source = match grant.source {
            emblems::EmblemSource::Granted { face, step } => PublicEmblemSource::Granted {
                oracle_id: (txn.key_oracle_id(face).map_err(invariant)?)
                    .ok_or_else(|| history_rejection("emblem.definition"))?,
                face: face.face(),
                step,
            },
            emblems::EmblemSource::Dungeon(name) => PublicEmblemSource::Dungeon(name),
            emblems::EmblemSource::Ring => PublicEmblemSource::Ring,
        };
        times.insert(grant.timestamp);
        emblems.push(PublicEmblem {
            owner: grant.owner,
            timestamp: grant.timestamp,
            source,
        });
    }
    // Use only objects granted by this observation (CR 400.2, 708.5).
    // Face-down and linked hidden objects have no search permission.
    let visible: BTreeMap<_, _> = rules
        .objects
        .values()
        .filter(|object| txn.visible_to(view.viewer, object))
        .map(|object| {
            Ok((
                txn.handle_for(view.viewer, object.id).map_err(invariant)?.0,
                object,
            ))
        })
        .collect::<Result<_, SearchRejection>>()?;
    let known_objects: BTreeMap<_, _> = view
        .objects
        .iter()
        .map(|row| {
            let object = visible
                .get(&row.handle.0)
                .ok_or_else(|| invariant("visible root object"))?;
            Ok((object.id, row))
        })
        .collect::<Result<_, SearchRejection>>()?;
    // Oracle identity can rule out ambiguity, never substitute another
    // card. The original handle must still name this exact public object.
    let project_copy = |values: &CopiedValues| {
        values.try_map_cards(|card| {
            rules
                .cards
                .get(card)
                .and_then(|printed| origins.public_handle(&printed.oracle_id))
                .filter(|handle| {
                    visible.get(&handle.0).is_some_and(|object| {
                        object.id.card == *card
                            && object.zone == Zone::Battlefield
                            && object.face_down.is_none()
                    })
                })
                .ok_or_else(|| history_rejection("copy origin lacks public continuity"))
        })
    };
    for (i, row) in view.objects.iter().enumerate() {
        if row.face_down
            || matches!(row.zone, Zone::Library { .. } | Zone::Stack)
            || matches!(row.zone, Zone::Hand { owner } if owner != view.viewer)
        {
            return Err(history_rejection(format!(
                "observation.view.objects[{i}].visibility"
            )));
        }
        let object = visible
            .get(&row.handle.0)
            .ok_or_else(|| invariant("visible root object"))?;
        if row.phased_out
            || row.token.is_some()
            || object.transforms != 0
            || object.exile_permission.is_some()
            || object.id.face != CardFace::Front
            || !object.entered_with.is_empty()
            || object.deathtouch_damage
            // CR 514.2: a temporary copy also needs its cleanup transition.
            || object.copy_ends.is_some()
            // CR 731.2: its other cards have no row of their own to sample.
            || !object.merged.is_empty()
        {
            return Err(history_rejection(format!(
                "observation.view.objects[{i}].state"
            )));
        }
        if ability_layers::public_zone(row.zone).is_some()
            && ability_layers::public_grantor(
                txn.physical_definition(object.id.card).map_err(invariant)?,
                row.zone,
            )
        {
            let timestamp = object
                .keyword_timestamp
                .ok_or_else(|| invariant("missing public grant time"))?;
            times.insert(timestamp);
            public_grants.insert(
                row.handle.0.clone(),
                PublicGrant {
                    zone: row.zone,
                    timestamp,
                    rank: object.keyword_rank,
                },
            );
        }
        if row.zone != Zone::Battlefield {
            continue;
        }
        if object
            .attached_to
            .and_then(AttachmentHost::object)
            .is_some()
            != row.attached_to.is_some()
            || object.attached_to.and_then(AttachmentHost::player) != row.attached_player
            || row.attached_to.as_ref().is_some_and(|target| {
                visible
                    .get(&target.0)
                    .is_none_or(|o| o.zone != Zone::Battlefield)
            })
        {
            return Err(history_rejection(format!(
                "observation.view.objects[{i}].attached_to"
            )));
        }
        // A sampled world would copy the real answer.
        if txn.kept(*object).has_hidden() {
            return Err(unsupported("a secret choice still hidden"));
        }
        times.extend(
            [
                object.keyword_timestamp,
                object.battlefield_entry_timestamp,
                object.attachment_timestamp,
                object.suspected_at,
            ]
            .into_iter()
            .flatten(),
        );
        times.extend(object.counters.iter().map(|stack| stack.timestamp));
        battlefield.insert(
            row.handle.0.clone(),
            BattlefieldHistory {
                copy: object.copy.as_ref().map(project_copy).transpose()?,
                choices: object.choices.clone(),
                attached_to: row.attached_to.clone(),
                attached_player: row.attached_player,
                bestowed: object.bestowed,
                reconfigured: object.reconfigured,
                attachment_timestamp: object.attachment_timestamp,
                battlefield_entry_timestamp: object.battlefield_entry_timestamp,
                marks: object.marks.clone(),
                suspected_at: object.suspected_at,
                completion_costs: object.completion_costs.clone(),
                battlefield_entry_turn: object.battlefield_entry_turn,
                keyword_timestamp: object.keyword_timestamp,
                keyword_rank: object.keyword_rank,
                control_upkeeps: object.control_upkeeps,
                plus_one_counters: row.plus_one_counters.clone(),
                loyalty_counters: row.loyalty_counters.clone(),
                loyalty_used_turn: row.loyalty_used_this_turn.then_some(view.turn.number),
                counters: object.counters.clone(),
            },
        );
    }
    // CR 613.7a,c,e,m: preserve relative order and the original APNAP
    // rank of simultaneous timestamps. Remove gaps caused by other ops.
    let ranks: BTreeMap<_, _> = times.into_iter().zip(1..).collect();
    for grant in &mut emblems {
        grant.timestamp = ranks[&grant.timestamp];
    }
    for grant in public_grants.values_mut() {
        grant.timestamp = ranks[&grant.timestamp];
    }
    for object in battlefield.values_mut() {
        let rank = |time: u64| ranks[&time];
        object.keyword_timestamp = object.keyword_timestamp.map(rank);
        object.battlefield_entry_timestamp = object.battlefield_entry_timestamp.map(rank);
        object.attachment_timestamp = object.attachment_timestamp.map(rank);
        object.suspected_at = object.suspected_at.map(rank);
        for stack in &mut object.counters {
            stack.timestamp = rank(stack.timestamp);
        }
    }
    let players = view
        .players
        .iter()
        .map(|row| PlayerHistory {
            mana: rules.players[usize::from(row.player.0)].mana.clone(),
            steps: rules.players[usize::from(row.player.0)].steps,
        })
        .collect();
    let players = Seats::from_vec(players).map_err(invariant)?;
    let mut combats = BTreeMap::new();
    let mut history = Vec::new();
    for (i, row) in rules.history.records.iter().enumerate() {
        let project = |fact: &HistoryAppearance, kind: &str| {
            let handle = fact
                .object
                .and_then(|id| known_objects.get(&id))
                .map(|row| &row.handle);
            // CR 400.2, 708.5: preserve only facts exposed in the
            // appearance's own zone. A departed incarnation never
            // links a historical public card to a hidden assignment.
            let public_zone = matches!(
                fact.zone,
                Zone::Battlefield | Zone::Stack | Zone::Graveyard { .. } | Zone::Command { .. }
            );
            if fact.face_down.is_some()
                || fact.transforms != 0
                || !(public_zone || handle.is_some())
            {
                return Err(history_rejection(format!(
                    "history.records[{i}].{kind}.appearance (turn {})",
                    row.turn
                )));
            }
            // CR 608.2h: a live link needs its own frozen copy values.
            // A detached appearance retains only its characteristics.
            let copy = if handle.is_some() {
                fact.copy.as_ref().map(project_copy).transpose()?
            } else {
                None
            };
            Ok(Box::new(ProjectedAppearance {
                names: fact.names.clone(),
                keywords: fact.keywords.clone(),
                object: handle.map(|handle| handle.0.clone()),
                copy,
                token: fact.token || txn.is_token_card(fact.components()),
                commander: fact.commander || txn.commander_of(fact.components()).is_some(),
                controller: fact.controller,
                zone: fact.zone,
                characteristics: fact.characteristics.clone(),
            }))
        };
        let fact = match &row.fact {
            HistoryFact::Cast { cast } => ProjectedHistoryFact::Cast {
                spell: project(&cast.spell, "cast")?,
                from: cast.from,
                step: cast.step,
                active: cast.active,
                mana_value: cast.mana_value.clone(),
                spent: cast.spent.clone(),
                paid_costs: cast.paid_costs.clone(),
            },
            HistoryFact::Life { gain, amount } => ProjectedHistoryFact::Life {
                gain: *gain,
                amount: amount.clone(),
            },
            HistoryFact::Drew {} => ProjectedHistoryFact::Drew {},
            HistoryFact::Did { action, .. } => ProjectedHistoryFact::Did { action: *action },
            HistoryFact::Discarded { cycled, card } => ProjectedHistoryFact::Discarded {
                cycled: *cycled,
                card: card
                    .and_then(|id| known_objects.get(&id))
                    .map(|row| row.handle.0.clone()),
            },
            HistoryFact::CreatedToken {} => ProjectedHistoryFact::CreatedToken {},
            HistoryFact::Sacrificed { appearance } => ProjectedHistoryFact::Sacrificed {
                appearance: project(appearance, "sacrifice")?,
            },
            // Sampled worlds restore no live trigger from these receipts, and
            // a condition reading a counter placement or target never
            // earns Search (`HistoryEvent::sampled`).
            HistoryFact::CountersChanged { .. }
            | HistoryFact::Targeted { .. }
            | HistoryFact::TargetUpdate { .. } => continue,
            HistoryFact::Activated { from, .. } => ProjectedHistoryFact::Activated { from: *from },
            HistoryFact::Moved {
                from,
                to,
                appearance,
                completing_spell,
                ..
            } => ProjectedHistoryFact::Moved {
                from: *from,
                to: *to,
                appearance: project(appearance, "move")?,
                completion: completing_spell.as_ref().map(|spell| ProjectedCompletion {
                    x: spell.x.clone(),
                    costs: spell.costs.clone(),
                }),
            },
            // CR 400.7: a card gone from there since keeps what it was, not
            // which card it is now.
            HistoryFact::EnteredGraveyard { from, card } => {
                ProjectedHistoryFact::EnteredGraveyard {
                    from: *from,
                    card: project(card, "graveyard")?,
                }
            }
            HistoryFact::LeftGraveyard { card } => ProjectedHistoryFact::LeftGraveyard {
                card: project(card, "graveyard")?,
            },
            HistoryFact::Declared {
                role,
                participant,
                defender,
                counterparts,
            } => ProjectedHistoryFact::Declared {
                role: *role,
                participant: project(participant, "declaration")?,
                defender: *defender,
                counterparts: counterparts
                    .iter()
                    .map(|appearance| {
                        project(appearance, "declaration.counterparts").map(|facts| *facts)
                    })
                    .collect::<Result<_, _>>()?,
            },
            HistoryFact::ObjectDamaged {
                object,
                source,
                combat,
                amount,
                excess,
            } => ProjectedHistoryFact::ObjectDamaged {
                object: project(object, "damage.object")?,
                source: project(source, "damage")?,
                combat: *combat,
                amount: amount.clone(),
                excess: excess.clone(),
            },
            HistoryFact::Damaged {
                source,
                combat,
                amount,
            } => ProjectedHistoryFact::Damaged {
                source: project(source, "damage")?,
                combat: *combat,
                amount: amount.clone(),
            },
        };
        let next_combat = combats.len() as u64;
        history.push(ProjectedHistoryRow {
            turn: row.turn,
            player: row.player,
            combat: row
                .combat
                .map(|batch| *combats.entry(batch).or_insert(next_combat)),
            fact,
        });
    }
    Ok(SampledWorldProjection {
        battlefield,
        public_grants,
        emblems,
        players,
        history,
        last_turns: rules.history.last_turns.clone(),
        timestamp_count: ranks.len() as u64,
    })
}
