//! Supplemental search permissions at an empty precombat priority window.
//! The projection has no authoritative object IDs or unpublished card facts.
use super::*;
use crate::engine::history_query::{HistoryFact, HistoryId, HistoryLedger, HistoryRecord};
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
    fact: ProjectedHistoryFact,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fact", rename_all = "snake_case", deny_unknown_fields)]
enum ProjectedHistoryFact {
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
    Entered {
        object: String,
        from: Option<Zone>,
        characteristics: Box<Characteristics>,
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
        for row in &self.history {
            let fact = match &row.fact {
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
                ProjectedHistoryFact::Entered {
                    object,
                    from,
                    characteristics,
                } => {
                    let id = objects
                        .get(object)
                        .ok_or_else(|| invariant("history entry missing from map"))?;
                    HistoryFact::Moved {
                        from: *from,
                        to: Some(Zone::Battlefield),
                        appearance: Box::new(history_query::HistoryAppearance {
                            object: *id,
                            zone: Zone::Battlefield,
                            controller: row.player,
                            transforms: 0,
                            face_down: false,
                            characteristics: characteristics.as_ref().clone(),
                        }),
                    }
                }
            };
            // Only the selected facts and their relative order survive the
            // empty-stack boundary. A new world uses its own occurrence IDs.
            let id = if matches!(fact, HistoryFact::Activated { .. }) {
                let id = HistoryId::Activation(StackId(next_stack_id));
                next_stack_id += 1;
                id
            } else {
                HistoryId::Actual(EventId {
                    occurrence: OccurrenceId {
                        batch: ledger.records.len() as u64,
                        path: vec![],
                    },
                    member: 0,
                })
            };
            ledger.push(HistoryRecord {
                id,
                turn: row.turn,
                combat: None,
                player: row.player,
                fact,
            });
        }
        let rules = game.rules_mut();
        rules.next_batch_id = ledger.records.len() as u64;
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
    pub(super) fn project_sampled_world(
        &self,
        observation: &Observation,
    ) -> Result<SampledWorldProjection, SearchRejection> {
        let rules = &self.state.rules;
        let view = &observation.view;
        if rules.history.combat.is_some()
            || rules
                .play_permission_uses
                .iter()
                .any(|uses| !uses.is_empty())
        {
            return Err(history_rejection("history"));
        }
        for (populated, path) in [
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
            .filter(|object| self.visible_to(view.viewer, object))
            .map(|object| {
                Ok((
                    self.handle_for(view.viewer, object.id)
                        .map_err(invariant)?
                        .0,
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
        let known_entries: BTreeMap<_, _> = visible
            .iter()
            .filter_map(|(handle, object)| {
                battlefield
                    .contains_key(handle)
                    .then_some((object.id, handle))
            })
            .collect();
        let history = rules
            .history
            .records
            .iter()
            .map(|row| {
                let reject = || history_rejection("history");
                // Capture starts outside combat. A later combat has its own
                // identity, so retained scalar facts only need turn and order.
                let fact = match &row.fact {
                    HistoryFact::Life { gain, amount } => ProjectedHistoryFact::Life {
                        gain: *gain,
                        amount: amount.clone(),
                    },
                    HistoryFact::Drew {} => ProjectedHistoryFact::Drew {},
                    HistoryFact::Discarded { cycled } => {
                        ProjectedHistoryFact::Discarded { cycled: *cycled }
                    }
                    HistoryFact::CreatedToken {} => ProjectedHistoryFact::CreatedToken {},
                    HistoryFact::Activated { from } => {
                        ProjectedHistoryFact::Activated { from: *from }
                    }
                    HistoryFact::Moved {
                        from,
                        to: Some(Zone::Battlefield),
                        appearance,
                    } if !appearance.face_down && appearance.transforms == 0 => {
                        let handle = known_entries.get(&appearance.object).ok_or_else(reject)?;
                        ProjectedHistoryFact::Entered {
                            object: (*handle).clone(),
                            from: *from,
                            characteristics: Box::new(appearance.characteristics.clone()),
                        }
                    }
                    _ => return Err(reject()),
                };
                Ok(ProjectedHistoryRow {
                    turn: row.turn,
                    player: row.player,
                    fact,
                })
            })
            .collect::<Result<_, SearchRejection>>()?;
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
}
