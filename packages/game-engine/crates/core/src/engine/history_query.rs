//! Semantic history from committed occurrences, independent of the trace.
//! CR 400.7d, 500.7, 506.1, 601.2i, 603.4, 608.2h, 903.8.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{
    HistoryAggregate, HistoryCast, HistoryCombatRole, HistoryEvent, HistoryField, HistoryPhase,
    HistoryPlayer, HistoryQuery, HistoryWindow, HistoryZone, Pred, Ref,
};

/// Cast and activation IDs are allocated at announcement. Only completed
/// announcements enter the ledger. Actual members use the settlement IDs.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryId {
    Actual(EventId),
    Declaration(EventId),
    Cast(StackId),
    Activation(StackId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryRecord {
    pub id: HistoryId,
    pub turn: u64,
    pub combat: Option<u64>,
    pub player: PlayerId,
    pub fact: HistoryFact,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fact", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryFact {
    Cast {
        cast: Box<HistoryCastFacts>,
    },
    Activated {
        from: Zone,
    },
    Moved {
        from: Option<Zone>,
        to: Option<Zone>,
        appearance: Box<ObjectBefore>,
    },
    Declared {
        role: HistoryCombatRole,
        participant: Box<ObjectBefore>,
        defender: Option<PlayerId>,
    },
    Damaged {
        source: Box<ObjectBefore>,
        combat: bool,
        amount: Quantity,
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryCastFacts {
    pub spell: Box<ObjectBefore>,
    pub from: Zone,
    pub step: TurnStep,
    pub active: PlayerId,
    pub mana_value: Quantity,
    pub spent: BTreeMap<Color, Quantity>,
    pub paid_costs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spend_triggers: Vec<SpendTriggerUnits>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpendTriggerUnits {
    pub end: u32,
    pub source: ObjectId,
    pub ability: u32,
}

impl HistoryCastFacts {
    pub(super) fn spend_trigger(&self, unit: u32) -> Option<&SpendTriggerUnits> {
        self.spend_triggers.iter().find(|entry| unit < entry.end)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryLedger {
    pub records: Shared<Vec<HistoryRecord>>,
    /// Unique batch identity of the current beginning-of-combat event.
    pub combat: Option<u64>,
}

impl HistoryLedger {
    pub(super) fn rotate(&mut self, turn: u64) {
        self.records
            .retain(|record| record.turn >= turn.saturating_sub(1));
        self.combat = None;
    }

    pub(super) fn cast(&self, id: StackId) -> Option<&HistoryCastFacts> {
        self.records
            .iter()
            .rev()
            .find_map(|record| match &record.fact {
                HistoryFact::Cast { cast } if record.id == HistoryId::Cast(id) => {
                    Some(cast.as_ref())
                }
                _ => None,
            })
    }

    pub(super) fn charge(&self) -> usize {
        self.records.iter().fold(0usize, |total, record| {
            total.saturating_add(stored_history::payload_charge(record))
        })
    }
}

pub(super) struct HistoryContext<'a> {
    pub controller: PlayerId,
    pub source: Option<ObjectId>,
    pub candidate_controller: Option<PlayerId>,
    pub event_player: Option<PlayerId>,
    pub event: Option<&'a HistoryId>,
    pub cast: Option<StackId>,
    pub staged_cast: Option<&'a StackInstance>,
}

impl HistoryContext<'_> {
    pub(super) fn for_controller(controller: PlayerId) -> Self {
        Self {
            controller,
            source: None,
            candidate_controller: None,
            event_player: None,
            event: None,
            cast: None,
            staged_cast: None,
        }
    }

    fn player_matches(&self, selection: HistoryPlayer, player: PlayerId) -> bool {
        match selection {
            HistoryPlayer::Any => true,
            HistoryPlayer::Controller => player == self.controller,
            HistoryPlayer::Opponents => player != self.controller,
            HistoryPlayer::EventPlayer => Some(player) == self.event_player,
            HistoryPlayer::CandidateController => Some(player) == self.candidate_controller,
        }
    }
}

impl RulesTxn {
    pub(super) fn validate_history(&self) -> Result<(), String> {
        let rules = &self.state.rules;
        let history = &rules.history;
        let turn = rules.turn.number;
        let valid_player = |id: PlayerId| usize::from(id.0) < rules.players.len();
        let positive = |amount: &Quantity| !amount.is_negative() && *amount != Quantity::zero();
        let invalid = || "snapshot history occurrence invariant".to_owned();
        if history
            .combat
            .is_some_and(|id| id >= rules.next_batch_id || rules.turn.step.phase() != Phase::Combat)
        {
            return Err(invalid());
        }
        let mut previous_turn = turn.saturating_sub(1);
        let mut seen = BTreeSet::new();
        for record in history.records.iter() {
            if record.turn < previous_turn || record.turn > turn || !valid_player(record.player) {
                return Err(invalid());
            }
            previous_turn = record.turn;
            if record.combat.is_some_and(|id| id >= rules.next_batch_id) {
                return Err(invalid());
            }
            let valid = match (&record.id, &record.fact) {
                (HistoryId::Cast(id), HistoryFact::Cast { cast }) => {
                    self.validate_fact_identity(&cast.spell)?;
                    id.0 < rules.next_stack_id
                        && cast.spell.zone == Zone::Stack
                        && cast.spell.controller == record.player
                        && valid_player(cast.active)
                        && !cast.mana_value.is_negative()
                        && cast.spent.values().all(|value| !value.is_negative())
                        && {
                            let mut start = 0;
                            cast.spend_triggers.iter().all(|units| {
                                let valid = units.end > start
                                    && self
                                        .face_definition(units.source.card, units.source.face)
                                        .ok()
                                        .and_then(|face| face.triggered.get(units.ability as usize))
                                        .is_some_and(|trigger| {
                                            matches!(
                                                trigger.condition.pattern(),
                                                mtg_contracts::kir::EventPattern::ManaSpent { .. }
                                            )
                                        });
                                start = units.end;
                                valid
                            })
                        }
                        && seen.insert((&record.id, 0))
                }
                (HistoryId::Activation(id), HistoryFact::Activated { .. }) => {
                    id.0 < rules.next_stack_id && seen.insert((&record.id, 0))
                }
                (
                    HistoryId::Declaration(id),
                    HistoryFact::Declared {
                        role,
                        participant,
                        defender,
                    },
                ) => {
                    self.validate_fact_identity(participant)?;
                    record
                        .combat
                        .is_some_and(|batch| batch <= id.occurrence.batch)
                        && id.occurrence.batch < rules.next_batch_id
                        && participant.zone == Zone::Battlefield
                        && participant.controller == record.player
                        && *role != HistoryCombatRole::Either
                        && defender.is_none_or(|player| {
                            *role == HistoryCombatRole::Attacker && valid_player(player)
                        })
                        && seen.insert((&record.id, 0))
                }
                (HistoryId::Actual(id), fact) if id.occurrence.batch < rules.next_batch_id => {
                    let kind = match fact {
                        HistoryFact::Moved {
                            from,
                            to,
                            appearance,
                        } if (from == &Some(Zone::Battlefield))
                            != (to == &Some(Zone::Battlefield))
                            && appearance.zone == Zone::Battlefield
                            && appearance.controller == record.player =>
                        {
                            self.validate_fact_identity(appearance)?;
                            0
                        }
                        HistoryFact::Damaged { source, amount, .. } if positive(amount) => {
                            self.validate_fact_identity(source)?;
                            1
                        }
                        HistoryFact::Life { amount, .. } if positive(amount) => 2,
                        HistoryFact::Drew {} => 3,
                        HistoryFact::Discarded { .. } => 4,
                        HistoryFact::CreatedToken {} => 5,
                        _ => return Err(invalid()),
                    };
                    seen.insert((&record.id, kind))
                }
                _ => false,
            };
            if !valid {
                return Err(invalid());
            }
        }
        Ok(())
    }

    pub(super) fn history_record(
        &self,
        id: HistoryId,
        player: PlayerId,
        fact: HistoryFact,
    ) -> HistoryRecord {
        HistoryRecord {
            id,
            turn: self.state.rules.turn.number,
            combat: self.state.rules.history.combat,
            player,
            fact,
        }
    }

    pub(super) fn record_cast_history(
        &mut self,
        entry: &StackInstance,
        unrestricted: &BTreeMap<Color, Quantity>,
        spent_units: &[RestrictedMana],
    ) -> Result<(), String> {
        let mut spent = unrestricted.clone();
        let mut spend_triggers = Vec::new();
        let mut end = 0u32;
        for entry in spent_units {
            spent.entry(entry.color).or_default().add(&entry.amount);
            if let Some((ability, origin)) = entry.restriction.spend_trigger() {
                end = end
                    .checked_add(entry.amount.to_u32().ok_or("mana-spent unit count limit")?)
                    .ok_or("mana-spent unit count limit")?;
                spend_triggers.push(SpendTriggerUnits {
                    end,
                    source: ObjectId {
                        card: CardId(origin.card),
                        incarnation: origin.incarnation,
                        face: origin.face,
                    },
                    ability,
                });
            }
        }
        let mut cast = self.history_cast_facts(entry, spent, true)?;
        cast.spend_triggers = spend_triggers;
        let record = self.history_record(
            HistoryId::Cast(entry.id),
            entry.controller,
            HistoryFact::Cast {
                cast: Box::new(cast),
            },
        );
        self.rules_mut().history.records.push(record);
        Ok(())
    }

    fn history_cast_facts(
        &self,
        entry: &StackInstance,
        spent: BTreeMap<Color, Quantity>,
        completed: bool,
    ) -> Result<HistoryCastFacts, String> {
        Ok(HistoryCastFacts {
            spell: Box::new(self.object_before(entry.source_id()?)?),
            from: entry.cast_from,
            step: self.state.rules.turn.step,
            active: self.state.rules.turn_owner,
            mana_value: if completed {
                self.stack_mana_value(entry)?
            } else {
                Quantity::zero()
            },
            spent,
            paid_costs: if completed {
                entry.selected_additional_costs.clone().unwrap_or_default()
            } else {
                vec![]
            },
            spend_triggers: vec![],
        })
    }

    pub(super) fn read_history(
        &self,
        query: &HistoryQuery,
        context: HistoryContext<'_>,
    ) -> Result<Quantity, String> {
        let rules = &self.state.rules;
        if query.window == HistoryWindow::Game {
            if !query.command_zone_casts() {
                return Err("history game aggregate has no retained summary".into());
            }
            // CR 903.8: the game summary and the tax use the same keyed facts.
            return Ok(rules.commanders.casts_from_command(context.controller));
        }

        let staged;
        let (records, turn, combat) = match query.window {
            HistoryWindow::CastInProgress => {
                let entry = context
                    .staged_cast
                    .ok_or("history requires an announced cast")?;
                let cast = self.history_cast_facts(entry, BTreeMap::new(), false)?;
                staged = self.history_record(
                    HistoryId::Cast(entry.id),
                    entry.controller,
                    HistoryFact::Cast {
                        cast: Box::new(cast),
                    },
                );
                (std::slice::from_ref(&staged), staged.turn, None)
            }
            HistoryWindow::EventPrefix => {
                let anchor = context.event.ok_or("history requires an event position")?;
                let at = rules
                    .history
                    .records
                    .iter()
                    .rposition(|row| &row.id == anchor)
                    .ok_or("history event position was not retained")?;
                (
                    &rules.history.records[..=at],
                    rules.history.records[at].turn,
                    None,
                )
            }
            HistoryWindow::PreviousTurn => (
                &rules.history.records[..],
                rules.turn.number.saturating_sub(1),
                None,
            ),
            HistoryWindow::Combat => {
                let Some(combat) = rules.history.combat else {
                    return Ok(Quantity::zero());
                };
                (&rules.history.records[..], rules.turn.number, Some(combat))
            }
            HistoryWindow::Turn | HistoryWindow::CommittedCast => {
                (&rules.history.records[..], rules.turn.number, None)
            }
            HistoryWindow::Game => unreachable!("game summary handled above"),
        };

        let mut total = Quantity::zero();
        let mut by_player = [0u64; 4];
        let mut defenders = BTreeSet::new();
        for record in records {
            if query.window == HistoryWindow::CommittedCast {
                if !matches!(record.id, HistoryId::Cast(id) if Some(id) == context.cast) {
                    continue;
                }
            } else if record.turn != turn || combat.is_some_and(|id| record.combat != Some(id)) {
                continue;
            }
            if !context.player_matches(query.player, record.player)
                || !self.history_matches(&query.event, record, &context)
            {
                continue;
            }
            match &query.aggregate {
                HistoryAggregate::Exists {} => return Ok(1.into()),
                HistoryAggregate::Count {} => total.add(&1.into()),
                HistoryAggregate::Sum { field } => total.add(&record.field(*field)?),
                HistoryAggregate::MaxCountPerPlayer {} => {
                    let count = by_player
                        .get_mut(record.player.0 as usize)
                        .ok_or("invalid history seat")?;
                    *count = count.checked_add(1).ok_or("history count overflow")?;
                }
                HistoryAggregate::DistinctDefenders {} => {
                    if let HistoryFact::Declared {
                        defender: Some(player),
                        ..
                    } = record.fact
                        && self.is_live(player)
                    {
                        defenders.insert(player);
                    }
                }
            }
        }
        Ok(match query.aggregate {
            HistoryAggregate::DistinctDefenders {} => Quantity::from_u64(defenders.len() as u64),
            HistoryAggregate::MaxCountPerPlayer {} => {
                Quantity::from_u64(by_player.into_iter().max().unwrap_or(0))
            }
            _ => total,
        })
    }

    fn history_matches(
        &self,
        event: &HistoryEvent,
        record: &HistoryRecord,
        context: &HistoryContext<'_>,
    ) -> bool {
        let actor = record.player;
        let appearance_holds = |filter: &Pred, appearance: &ObjectBefore| {
            // CR 701.27: transforming changes the face, not the incarnation.
            let same_incarnation = |id: ObjectId| ObjectId {
                face: CardFace::Front,
                ..id
            };
            let frozen = self.frozen_event_fact(appearance);
            triggers::holds(
                filter,
                Some(&frozen),
                context.controller,
                same_incarnation(appearance.object),
                &|r| {
                    (r == &Ref::Source)
                        .then_some(context.source.map(same_incarnation))
                        .flatten()
                },
            )
        };
        match (event, &record.fact) {
            (HistoryEvent::Cast { filter }, HistoryFact::Cast { cast }) => {
                let HistoryCast {
                    from,
                    spell,
                    phase,
                    own_turn,
                    paid_cost,
                    exclude_invocation,
                } = filter;
                from.is_none_or(|zone| zone_matches(zone, Some(cast.from), actor))
                    && phase.is_none_or(|phase| phase_matches(phase, cast.step.phase()))
                    && (!own_turn || cast.active == actor)
                    && paid_cost
                        .as_ref()
                        .is_none_or(|identity| cast.paid_costs.contains(identity))
                    && (!exclude_invocation
                        || !matches!(record.id, HistoryId::Cast(id) if Some(id) == context.cast))
                    && appearance_holds(spell, &cast.spell)
            }
            (HistoryEvent::Activate { from }, HistoryFact::Activated { from: actual }) => {
                zone_matches(*from, Some(*actual), actor)
            }
            (
                HistoryEvent::Move { from, to, object },
                HistoryFact::Moved {
                    from: prior,
                    to: current,
                    appearance,
                },
            ) => {
                zone_matches(*from, *prior, actor)
                    && zone_matches(*to, *current, actor)
                    && appearance_holds(object, appearance)
            }
            (
                HistoryEvent::CombatDeclaration {
                    role,
                    participant,
                    defender,
                },
                HistoryFact::Declared {
                    role: actual_role,
                    participant: appearance,
                    defender: attacked,
                },
            ) => {
                (*role == HistoryCombatRole::Either || role == actual_role)
                    && defender.is_none_or(|selector| {
                        attacked.is_some_and(|player| context.player_matches(selector, player))
                    })
                    && appearance_holds(participant, appearance)
            }
            (
                HistoryEvent::Damage { source, combat },
                HistoryFact::Damaged {
                    source: facts,
                    combat: actual_combat,
                    ..
                },
            ) => (!combat || *actual_combat) && appearance_holds(source, facts),
            (HistoryEvent::Life { gain }, HistoryFact::Life { gain: actual, .. }) => gain == actual,
            (HistoryEvent::Draw {}, HistoryFact::Drew {})
            | (HistoryEvent::CreateToken {}, HistoryFact::CreatedToken {}) => true,
            (HistoryEvent::Discard { cycled }, HistoryFact::Discarded { cycled: actual }) => {
                !cycled || *actual
            }
            _ => false,
        }
    }
}

impl HistoryRecord {
    fn field(&self, field: HistoryField) -> Result<Quantity, String> {
        match (field, &self.fact) {
            (
                HistoryField::Amount {},
                HistoryFact::Life { amount, .. } | HistoryFact::Damaged { amount, .. },
            ) => Ok(amount.clone()),
            (HistoryField::ManaValue {}, HistoryFact::Cast { cast }) => Ok(cast.mana_value.clone()),
            (HistoryField::ManaSpent { color }, HistoryFact::Cast { cast }) => {
                Ok(cast.spent.get(&color).cloned().unwrap_or_default())
            }
            _ => Err("history occurrence has no selected numeric field".into()),
        }
    }
}

fn zone_matches(zone: HistoryZone, actual: Option<Zone>, actor: PlayerId) -> bool {
    match (zone, actual) {
        (HistoryZone::Any, _)
        | (HistoryZone::Battlefield, Some(Zone::Battlefield))
        | (HistoryZone::Hand, Some(Zone::Hand { .. }))
        | (HistoryZone::Graveyard, Some(Zone::Graveyard { .. }))
        | (HistoryZone::Exile, Some(Zone::Exile))
        | (HistoryZone::Command, Some(Zone::Command { .. })) => true,
        (HistoryZone::OwnHand, Some(Zone::Hand { owner })) => owner == actor,
        _ => false,
    }
}

fn phase_matches(phase: HistoryPhase, actual: Phase) -> bool {
    matches!(
        (phase, actual),
        (HistoryPhase::Beginning, Phase::Beginning)
            | (
                HistoryPhase::PrecombatMain | HistoryPhase::Main,
                Phase::PrecombatMain
            )
            | (
                HistoryPhase::PostcombatMain | HistoryPhase::Main,
                Phase::PostcombatMain
            )
            | (HistoryPhase::Combat, Phase::Combat)
            | (HistoryPhase::Ending, Phase::Ending)
    )
}
