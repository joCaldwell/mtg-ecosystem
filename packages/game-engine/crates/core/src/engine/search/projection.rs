//! Supplemental search permissions at an empty precombat priority window.
//! The projection has no authoritative object IDs or unpublished card facts.
use super::*;
use crate::engine::triggers::TurnCastHistory;
use mtg_contracts::mana_spend::RestrictedMana;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampledWorldProjection {
    pub(super) battlefield: BTreeMap<String, BattlefieldHistory>,
    pub(super) players: [PlayerHistory; 4],
    pub(super) cast_history: [TurnCastHistory; 4],
    pub(super) timestamp_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) monarch: Option<PlayerId>,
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
        for (i, history) in rules.cast_history.iter().enumerate() {
            // The filtered ledger retains the entire stack object, including
            // face-down spell facts and internal incarnation IDs. Read no rows.
            if !history.spells.is_empty() {
                return Err(history_rejection(format!("cast_history[{i}].spells")));
            }
            if !history.combat_damage_sources.is_empty() {
                return Err(history_rejection(format!(
                    "cast_history[{i}].combat_damage_sources"
                )));
            }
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
        Ok(SampledWorldProjection {
            battlefield,
            players,
            // Spells and combat sources were rejected above. The remaining
            // ledger records public actions and totals, never drawn card IDs.
            cast_history: rules.cast_history.clone(),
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
