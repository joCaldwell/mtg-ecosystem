//! Supplemental search permissions at an empty precombat priority window.
//! The projection has no authoritative object IDs or unpublished card facts.
use super::*;
use crate::engine::history_query::{
    CompletedSpell, CompletionCosts, HistoryAppearance, HistoryCastFacts, HistoryFact, HistoryId,
    HistoryLedger, HistoryRecord,
};
use mtg_contracts::kir::HistoryCombatRole;
use mtg_contracts::mana_spend::RestrictedMana;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampledWorldProjection {
    pub(super) battlefield: BTreeMap<String, BattlefieldHistory>,
    pub(super) players: [PlayerHistory; 4],
    pub(super) history: Vec<ProjectedHistoryRow>,
    pub(super) timestamp_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) monarch: Option<PlayerId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProjectedHistoryRow {
    turn: u64,
    player: PlayerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    combat: Option<u64>,
    fact: ProjectedHistoryFact,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectedAppearance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    object: Option<String>,
    zone: Zone,
    controller: PlayerId,
    characteristics: Characteristics,
}

/// CR 107.3m, 601.2b, 707.10: the public choices of the completing spell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectedCompletion {
    x: Quantity,
    costs: CompletionCosts,
}

impl ProjectedAppearance {
    fn install(
        &self,
        objects: &BTreeMap<String, ObjectId>,
    ) -> Result<Box<HistoryAppearance>, SearchRejection> {
        Ok(Box::new(HistoryAppearance {
            object: self
                .object
                .as_ref()
                .map(|handle| {
                    objects
                        .get(handle)
                        .copied()
                        .ok_or_else(|| invariant("history object missing from map"))
                })
                .transpose()?,
            zone: self.zone,
            controller: self.controller,
            transforms: 0,
            face_down: false,
            characteristics: self.characteristics.clone(),
        }))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fact", rename_all = "snake_case", deny_unknown_fields)]
enum ProjectedHistoryFact {
    Cast {
        spell: Box<ProjectedAppearance>,
        from: Zone,
        step: TurnStep,
        active: PlayerId,
        mana_value: Quantity,
        spent: BTreeMap<Color, Quantity>,
        paid_costs: Vec<String>,
    },
    Life {
        gain: bool,
        amount: Quantity,
    },
    Drew {},
    Discarded {
        cycled: bool,
    },
    CreatedToken {},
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
}

impl SampledWorldProjection {
    pub(super) fn install_history(
        &self,
        game: &mut RulesTxn,
        objects: &BTreeMap<String, ObjectId>,
    ) -> Result<(), SearchRejection> {
        let mut ledger = HistoryLedger::default();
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
                ProjectedHistoryFact::Discarded { cycled } => {
                    HistoryFact::Discarded { cycled: *cycled }
                }
                ProjectedHistoryFact::CreatedToken {} => HistoryFact::CreatedToken {},
                ProjectedHistoryFact::Activated { from } => HistoryFact::Activated { from: *from },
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
                        }
                    }),
                    exiling_instruction: None,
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
        rules.history = ledger;
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BattlefieldHistory {
    pub(super) attached_to: Option<ObjectHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) attached_player: Option<PlayerId>,
    pub(super) attachment_timestamp: Option<u64>,
    pub(super) battlefield_entry_timestamp: Option<u64>,
    pub(super) battlefield_entry_turn: Option<u64>,
    pub(super) keyword_timestamp: Option<u64>,
    pub(super) keyword_rank: u8,
    pub(super) control_upkeeps: Option<u64>,
    pub(super) plus_one_counters: Quantity,
    pub(super) loyalty_counters: Quantity,
    pub(super) loyalty_used_turn: Option<u64>,
    pub(super) counters: Vec<CounterStack>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlayerHistory {
    pub(super) mana: BTreeMap<Color, Quantity>,
    pub(super) restricted_mana: Vec<RestrictedMana>,
    pub(super) upkeeps: u64,
}

fn history_rejection(path: impl Into<String>) -> SearchRejection {
    SearchRejection::UnsupportedHistory(path.into())
}

impl RulesTxn {
    #[inline]
    pub(super) fn project_sampled_world(
        &self,
        observation: &Observation,
    ) -> Result<SampledWorldProjection, SearchRejection> {
        project_sampled_world(self, observation)
    }
}

fn project_sampled_world(
    txn: &RulesTxn,
    observation: &Observation,
) -> Result<SampledWorldProjection, SearchRejection> {
    let rules = &txn.state.rules;
    let view = &observation.view;
    if rules.history.combat.is_some() {
        return Err(history_rejection("history.combat"));
    }
    for (populated, path) in [
        (
            rules
                .play_permission_uses
                .iter()
                .any(|uses| !uses.is_empty()),
            "play_permission_uses",
        ),
        (!rules.activation_uses.is_empty(), "activation_uses"),
        (!rules.trigger_uses.is_empty(), "trigger_uses"),
        (!rules.mana_ability_uses.is_empty(), "mana_ability_uses"),
        (!rules.resolution_triggers.is_empty(), "resolution_triggers"),
    ] {
        if populated {
            return Err(history_rejection(path));
        }
    }

    let mut battlefield = BTreeMap::new();
    let mut times = BTreeSet::new();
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
    for (i, row) in view.objects.iter().enumerate() {
        if row.face_down
            || row.exiled_by.is_some()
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
            || object.adventure_player.is_some()
            || object.id.face != CardFace::Front
            || object.exile_on_leave
            || object.entry_haste
            || object.deathtouch_damage
        {
            return Err(history_rejection(format!(
                "observation.view.objects[{i}].state"
            )));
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
        times.extend(
            [
                object.keyword_timestamp,
                object.battlefield_entry_timestamp,
                object.attachment_timestamp,
            ]
            .into_iter()
            .flatten(),
        );
        times.extend(object.counters.iter().map(|stack| stack.timestamp));
        battlefield.insert(
            row.handle.0.clone(),
            BattlefieldHistory {
                attached_to: row.attached_to.clone(),
                attached_player: row.attached_player,
                attachment_timestamp: object.attachment_timestamp,
                battlefield_entry_timestamp: object.battlefield_entry_timestamp,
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
    for object in battlefield.values_mut() {
        let rank = |time: u64| ranks[&time];
        object.keyword_timestamp = object.keyword_timestamp.map(rank);
        object.battlefield_entry_timestamp = object.battlefield_entry_timestamp.map(rank);
        object.attachment_timestamp = object.attachment_timestamp.map(rank);
        for stack in &mut object.counters {
            stack.timestamp = rank(stack.timestamp);
        }
    }
    let players = view
        .players
        .iter()
        .map(|row| PlayerHistory {
            mana: row.mana.clone(),
            // CR 106.4a-b and 106.6: the permitted pool includes the
            // same bound restriction that future payments must apply.
            restricted_mana: row.restricted_mana.clone(),
            upkeeps: rules.players[usize::from(row.player.0)].upkeeps,
        })
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| invariant("projection seat count"))?;
    let known_objects: BTreeMap<_, _> = view
        .objects
        .iter()
        .map(|row| {
            let handle = &row.handle.0;
            (visible[handle].id, handle)
        })
        .collect();
    let mut combats = BTreeMap::new();
    let mut history = Vec::new();
    for (i, row) in rules.history.records.iter().enumerate() {
        let project = |fact: &HistoryAppearance, kind: &str| {
            let handle = fact.object.and_then(|id| known_objects.get(&id));
            // CR 400.2, 708.5: preserve only facts exposed in the
            // appearance's own zone. A departed incarnation never
            // links a historical public card to a hidden assignment.
            let public_zone = matches!(
                fact.zone,
                Zone::Battlefield | Zone::Stack | Zone::Graveyard { .. } | Zone::Command { .. }
            );
            if fact.face_down || fact.transforms != 0 || !(public_zone || handle.is_some()) {
                return Err(history_rejection(format!(
                    "history.records[{i}].{kind}.appearance (turn {})",
                    row.turn
                )));
            }
            Ok(Box::new(ProjectedAppearance {
                object: handle.map(|handle| (*handle).clone()),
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
            HistoryFact::Discarded { cycled } => {
                ProjectedHistoryFact::Discarded { cycled: *cycled }
            }
            HistoryFact::CreatedToken {} => ProjectedHistoryFact::CreatedToken {},
            // Sampled worlds restore no live trigger from these receipts, and
            // a condition reading a counter placement or a sacrifice never
            // earns Search (`HistoryEvent::sampled`).
            HistoryFact::CountersPlaced { .. }
            | HistoryFact::Sacrificed { .. }
            | HistoryFact::TargetUpdate { .. } => continue,
            HistoryFact::Activated { from } => ProjectedHistoryFact::Activated { from: *from },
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
        players,
        history,
        timestamp_count: ranks.len() as u64,
        monarch: view
            .players
            .iter()
            .find(|player| player.monarch)
            .map(|player| player.player),
    })
}

#[cfg(all(test, feature = "testkit"))]
mod tests {
    use super::*;
    use crate::testkit::{Board, FixtureCatalog};

    #[test]
    fn public_entry_ranks_preserve_order_and_simultaneity_without_clock_gaps() {
        let mut game = Game::new(
            Board::new(FixtureCatalog::Match.get().clone(), "projection-timestamps")
                .step(TurnStep::PrecombatMain)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Plains", 1, 1, false)
                .empty_libraries()
                .prepare(),
        );
        let projection = |game: &Game| {
            let QueryResult::Complete(QueryValue::Observation(observation)) =
                game.observe(PlayerId(0), Budget::unlimited())
            else {
                panic!("projection observation");
            };
            game.project_sampled_world(&observation).unwrap()
        };
        let snapshot = projection(&game);
        assert_eq!(snapshot.timestamp_count, 1);
        assert!(
            snapshot
                .battlefield
                .values()
                .all(|row| row.keyword_timestamp == Some(1))
        );
        let shift = |game: &mut Game, gaps: usize| {
            for card in [CardId(1), CardId(0)] {
                for _ in 0..gaps {
                    game.allocate_timestamp(None).unwrap();
                }
                let time = game.allocate_timestamp(None).unwrap();
                let object = game.rules_mut().objects.get_mut(&card).unwrap();
                object.battlefield_entry_timestamp = Some(time);
                object.battlefield_entry_turn = Some(1);
                object.keyword_timestamp = Some(time);
            }
        };
        shift(&mut game, 0);
        let first = projection(&game);
        let handle = |card| {
            game.handle_for(PlayerId(0), game.object_id(CardId(card)).unwrap())
                .unwrap()
                .0
        };
        assert_eq!(
            first.battlefield[&handle(1)].battlefield_entry_timestamp,
            Some(1)
        );
        assert_eq!(
            first.battlefield[&handle(0)].battlefield_entry_timestamp,
            Some(2)
        );
        shift(&mut game, 6);
        assert_eq!(projection(&game), first);
    }

    /// CR 603.4: a sampled world keeps no counter placement; a condition
    /// reading one never earns Search.
    #[test]
    fn counter_placements_stay_out_of_the_sampled_history() {
        use crate::engine::actuals::{
            CounterChange, CounterHolder, CounterPlacementRoute, EventId,
        };
        let mut game = Game::new(
            Board::new(FixtureCatalog::Match.get().clone(), "projection-counters")
                .step(TurnStep::PrecombatMain)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .empty_libraries()
                .prepare(),
        );
        let history = |game: &Game| {
            let QueryResult::Complete(QueryValue::Observation(observation)) =
                game.observe(PlayerId(0), Budget::unlimited())
            else {
                panic!("projection observation");
            };
            game.project_sampled_world(&observation).unwrap().history
        };
        let before = history(&game);
        let bears = game.object_id(CardId(0)).unwrap();
        game.rules_mut().history.push(HistoryRecord {
            id: HistoryId::Actual(EventId {
                occurrence: OccurrenceId {
                    batch: 1,
                    path: vec![],
                },
                member: 0,
            }),
            turn: 1,
            combat: None,
            player: PlayerId(0),
            fact: HistoryFact::CountersPlaced {
                change: Box::new(CounterChange {
                    holder: CounterHolder::Permanent {
                        object: bears,
                        controller: PlayerId(0),
                    },
                    counter: mtg_contracts::kir::CounterKind::PlusOnePlusOne,
                    previous: 0.into(),
                    current: 1.into(),
                    placed_by: vec![PlayerId(0)],
                    timestamp: None,
                    with_entry: None,
                }),
                holder: None,
                route: CounterPlacementRoute::Instruction,
            },
        });
        assert_eq!(history(&game), before);
        let placed = mtg_contracts::kir::HistoryEvent::CountersPlaced {
            holder: mtg_contracts::kir::Pred::default(),
        };
        assert!(!placed.sampled());
    }
}
