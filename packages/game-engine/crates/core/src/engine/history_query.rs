//! Semantic history from committed occurrences, independent of the trace.
//! CR 400.7d, 500.7, 506.1, 601.2i, 603.4, 608.2h, 903.8.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::publish::stored_history::StoredRow;
use actuals::CounterPlacementRoute;
use mtg_contracts::kir::{
    Atom, CandidateRoute, HistoryAggregate, HistoryCast, HistoryCombatRole, HistoryEvent,
    HistoryField, HistoryPhase, HistoryPlayer, HistoryQuery, HistoryWindow, HistoryZone, Pred, Ref,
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
    TargetUpdate(spell_copy::TargetUpdateId),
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

/// The characteristic and identity fields available to history predicates.
/// Event witnesses and reversible costs keep their own full before-state rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryAppearance {
    /// Absent for a public historical appearance with no live sampled incarnation.
    pub object: Option<ObjectId>,
    pub zone: Zone,
    pub controller: PlayerId,
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    pub transforms: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_down: Option<FaceDown>,
    /// CR 707.2: `ObjectBefore::copy`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<CopiedValues>,
    /// CR 731.2: `ObjectBefore::merged`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<ObjectId>,
    /// CR 111.1, 731.2d: a sampled world was told this was a token, which a
    /// live one reads from [`Self::components`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub token: bool,
    /// CR 903.3: the same for a commander.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub commander: bool,
    pub characteristics: Characteristics,
}

impl From<&ObjectBefore> for HistoryAppearance {
    fn from(facts: &ObjectBefore) -> Self {
        Self {
            object: Some(facts.object),
            zone: facts.zone,
            controller: facts.controller,
            transforms: facts.transforms,
            face_down: facts.face_down,
            copy: facts.copy.clone(),
            merged: facts.merged.clone(),
            token: false,
            commander: false,
            characteristics: facts.characteristics.clone(),
        }
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fact", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryFact {
    Cast {
        cast: Box<HistoryCastFacts>,
    },
    Activated {
        from: Zone,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payment: Option<Box<chosen_cost::contribution::TotalPowerPayment>>,
    },
    TargetUpdate {
        update: Box<spell_copy::TargetUpdate>,
    },
    Moved {
        from: Option<Zone>,
        to: Option<Zone>,
        appearance: Box<HistoryAppearance>,
        /// CR 400.7c, 608.3: the cast of the spell that became this permanent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        completed_cast: Option<StackId>,
        /// CR 608.3f, 707.10: the spell, cast or copied, whose resolution
        /// made this permanent; present exactly on a Stack-to-battlefield
        /// entry. Its X is the X an entry trigger reads (CR 107.3m).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        completing_spell: Option<CompletedSpell>,
        /// CR 400.7j, 603.7c: the committed exile a delayed return captures.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exiling_instruction: Option<ExilingInstruction>,
        /// CR 704.3, 704.5m: a state-based action made this move, so an
        /// Aura's host-departure trigger can find the card the Aura became.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        state_based: bool,
    },
    Declared {
        role: HistoryCombatRole,
        participant: Box<HistoryAppearance>,
        defender: Option<PlayerId>,
        /// CR 509.1g–h: attackers paired with this blocker at declaration.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counterparts: Vec<HistoryAppearance>,
    },
    Damaged {
        source: Box<HistoryAppearance>,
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
        /// CR 400.7: the object the card became in a graveyard.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<ObjectId>,
    },
    CreatedToken {},
    CountersPlaced {
        change: Box<CounterChange>,
        holder: Option<Box<ObjectBefore>>,
        route: CounterPlacementRoute,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<Box<ActionBinding>>,
    },
    /// CR 701.21a: the record's player sacrificed this permanent. It shares
    /// its actual with the departure's `Moved` row and its appearance.
    Sacrificed {
        appearance: Box<HistoryAppearance>,
    },
    /// CR 701.25c-d: the record's player completed this keyword action.
    KeywordAction {
        action: mtg_contracts::kir::KeywordAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        completion: Option<Box<CompletedAction>>,
    },
}

/// CR 107.3m, 400.7d, 608.3f, 707.10: the resolving spell that became a
/// permanent, its chosen X and its announced costs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompletedSpell {
    pub stack_id: StackId,
    pub x: Quantity,
    pub costs: CompletionCosts,
    /// CR 702.51c, 707.10: the creatures that convoked it, or the original
    /// of a copy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub convoked_by: Vec<ObjectId>,
}

/// CR 607.2i, 702.33e: the declaration owner and the choices made from it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompletionCosts {
    pub oracle_id: String,
    pub face: CardFace,
    pub selected: Vec<ChosenOption>,
}

/// How often the spell that became `object` paid one of `options`.
pub(super) fn payments(
    txn: &RulesTxn,
    object: &Object,
    options: &[CastOptionKey],
    matched_key: Option<copiable_identity::ValuesKey>,
) -> Result<Quantity, String> {
    Ok(times_paid(receipt(txn, object, matched_key)?, options))
}

/// CR 702.174a: the opponent chosen for the spell that is, or became, the
/// source of `entry`.
pub(super) fn chosen_opponent(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<PlayerId>, String> {
    let named = |rows: &[ChosenOption]| rows.iter().find_map(|row| row.option.opponent());
    if entry.kind.is_spell() {
        return Ok(named(entry.declaration.chosen()));
    }
    let source = txn.source_facts(entry)?.restored_object();
    Ok(named(receipt(txn, &source, None)?))
}

/// CR 400.7d, 607.2i, 707.2: read the actual incarnation's receipt
/// through its current (or last known) printed values, including spell copies.
fn receipt<'a>(
    txn: &RulesTxn,
    object: &'a Object,
    matched_key: Option<copiable_identity::ValuesKey>,
) -> Result<&'a [ChosenOption], String> {
    let Some(costs) = &object.completion_costs else {
        return Ok(&[]);
    };
    // A saved match must still prove what the trigger saw then, even
    // after the permanent changed its copiable values (CR 603.4).
    let key = if let Some(key) = matched_key {
        key
    } else {
        let values = txn.copiable_values(CopiableView::Fact {
            source: object.id,
            transforms: object.transforms,
            face_down: object.face_down,
            copy: txn.effective_copy(object),
            lock: (object.zone == Zone::Battlefield)
                .then(|| rooms::LockState::of(&object.designations)),
        })?;
        if values.card.is_none() {
            return Ok(&[]);
        }
        if object.merged.is_empty() {
            values.key()?
        } else {
            // CR 400.7d, 702.140e: a merged permanent's receipt is that of
            // the spell that became it, read by that component's abilities.
            let own = copiable_identity::ValuesKey::printed(object.id.card, object.face());
            if !values.has_values(own) {
                return Ok(&[]);
            }
            own
        }
    };
    if txn
        .state
        .rules
        .tokens
        .get(&key.card())
        .is_some_and(|token| !matches!(token.spec, tokens::TokenTemplate::SpellCopy { .. }))
    {
        return Ok(&[]);
    }
    let (owner, face) = completion_owner(
        txn,
        ObjectId {
            card: key.card(),
            face: key.face(),
            ..object.id
        },
        false,
    )?;
    if costs.oracle_id != owner.oracle_id || costs.face != face {
        return Ok(&[]);
    }
    Ok(&costs.selected)
}

/// CR 702.56a, 608.2h: how often the witnessed cast paid the cost, read from
/// its own record even after the spell left the stack.
pub(super) fn cast_payments(
    txn: &RulesTxn,
    cast: StackId,
    options: &[CastOptionKey],
) -> Result<Quantity, String> {
    let cast = txn.state.rules.history.cast(cast);
    let cast = cast.ok_or("missing witnessed cast")?;
    Ok(times_paid(&cast.paid_costs, options))
}

/// CR 601.2b, 702.33c-d: how often `paid` names any of `options`.
pub(super) fn times_paid(paid: &[ChosenOption], options: &[CastOptionKey]) -> Quantity {
    let asked = paid.iter().filter(|row| row.option.is_any(options));
    Quantity::from(asked.map(|row| i64::from(row.times)).sum::<i64>())
}

impl CompletedSpell {
    pub(super) fn from_entry(txn: &RulesTxn, entry: &StackInstance) -> Result<Self, String> {
        let source = entry.source_id()?;
        let facts = entry
            .source_facts
            .as_ref()
            .ok_or("missing spell source facts")?;
        let (definition, face) = completion_owner(txn, source, facts.face_down.is_some())?;
        Ok(Self {
            stack_id: entry.id,
            x: entry.declaration.x.clone().unwrap_or_default(),
            costs: CompletionCosts {
                oracle_id: definition.oracle_id.clone(),
                face,
                selected: paid_options(txn, entry),
            },
            convoked_by: (entry.declaration.convoked_by.iter())
                .map(|row| row.object)
                .collect(),
        })
    }
}

/// The catalog face behind a spell or its copied entrant. Each spell copy's
/// token definition has a new ID, but the immutable token provenance leads
/// to the declaration it copied (CR 607.2i, 707.10). Face-down values have
/// their own definition and reveal no printed identity (CR 708.2a).
pub(super) fn completion_owner(
    txn: &RulesTxn,
    mut source: ObjectId,
    mut face_down: bool,
) -> Result<(&Definition, CardFace), String> {
    while !face_down {
        let Some(token) = txn.state.rules.tokens.get(&source.card) else {
            // CAP-73 1b: reads the spell's values (`CopiableView::Spell`),
            // which a copy of a copied permanent spell keeps (CR 707.10).
            return Ok((txn.physical_definition(source.card)?, source.face));
        };
        let tokens::TokenTemplate::SpellCopy {
            original,
            original_face_down,
            ..
        } = token.spec
        else {
            return Err("completing spell has non-spell token provenance".into());
        };
        if original.card >= source.card {
            return Err("completing spell has unordered copy provenance".into());
        }
        source = ObjectId {
            face: if token.generated_definition()?.back_face.is_some() {
                source.face
            } else {
                original.face
            },
            ..original
        };
        face_down = original_face_down;
    }
    Ok((crate::query::face_down_definition(), CardFace::Front))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExilingInstruction {
    pub stack_id: StackId,
    pub cursor: u32,
    pub source_block: u32,
    pub source: ObjectId,
    /// CR 731.3c: every object the permanent became in exile.
    pub successors: Vec<ObjectId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryCastFacts {
    pub spell: Box<HistoryAppearance>,
    pub from: Zone,
    pub step: TurnStep,
    pub active: PlayerId,
    pub mana_value: Quantity,
    pub spent: BTreeMap<Color, Quantity>,
    /// Options of the cast face ([`paid_options`]).
    pub paid_costs: Vec<ChosenOption>,
    /// The canonical announcement owned by a pending or resolving cast trigger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub announcement_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spend_triggers: Vec<SpendTriggerUnits>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpendTriggerUnits {
    pub end: u32,
    pub source: ObjectId,
    /// CR 113.7a: the values whose ability triggered.
    pub key: copiable_identity::ValuesKey,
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
    pub records: Shared<Vec<StoredRow<HistoryRecord>>>,
    /// CR 504.1: the batch that began this draw step. Only a completed
    /// draw since this boundary can satisfy a first-draw exception.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_step: Option<u64>,
    /// Unique batch identity of the current beginning-of-combat event.
    pub combat: Option<u64>,
}

impl HistoryLedger {
    pub fn push(&mut self, record: HistoryRecord) {
        self.records.push(StoredRow::new(record));
    }

    pub(super) fn rotate(&mut self, turn: u64) {
        self.records
            .retain(|record| record.turn >= turn.saturating_sub(1));
        self.combat = None;
        self.draw_step = None;
    }

    pub(super) fn drew_in_step(&self, player: PlayerId) -> bool {
        self.draw_step.is_some_and(|start| {
            self.records.iter().rev().any(|row| {
                row.player == player
                    && matches!(row.fact, HistoryFact::Drew {})
                    && matches!(&row.id, HistoryId::Actual(id) if id.occurrence.batch >= start)
            })
        })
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

    pub(super) fn cast_mut(&mut self, id: StackId) -> Option<&mut HistoryCastFacts> {
        let row = self
            .records
            .iter_mut()
            .rev()
            .find(|row| row.id == HistoryId::Cast(id))?;
        match &mut row.fact {
            HistoryFact::Cast { cast } => Some(cast),
            _ => None,
        }
    }

    /// CR 603.10a: the object as it last existed on the battlefield,
    /// leaving in this exact event. History keeps this turn's and the
    /// previous turn's rows, so a pending or stacked trigger finds it.
    pub(super) fn departed_appearance(&self, member: &EventId) -> Option<&HistoryAppearance> {
        self.records.iter().rev().find_map(|row| match &row.fact {
            HistoryFact::Moved {
                from: Some(Zone::Battlefield),
                appearance,
                ..
            } if matches!(&row.id, HistoryId::Actual(id) if id == member) => Some(&**appearance),
            _ => None,
        })
    }

    /// CR 608.2h, 603.10a: `object` as it last existed on the battlefield,
    /// in this turn's or the previous turn's rows.
    pub(super) fn departed_object(&self, object: ObjectId) -> Option<&HistoryAppearance> {
        self.records.iter().rev().find_map(|row| match &row.fact {
            HistoryFact::Moved {
                from: Some(Zone::Battlefield),
                appearance,
                ..
            } if appearance.object == Some(object) => Some(&**appearance),
            _ => None,
        })
    }

    /// CR 400.7j: public confirmation of one exact successor, optionally
    /// tied to the occurrence retained by a resolving step.
    pub(super) fn confirms_entry(
        &self,
        turn: u64,
        producer: &mtg_contracts::kir::Verb,
        owner: PlayerId,
        successor: ObjectId,
        event: Option<&OccurrenceId>,
    ) -> bool {
        use mtg_contracts::kir::{Ref, SelectionZone, SetExpr, Verb, ZoneExpr};
        // CR 400.7, 608.2f: the zone each card came from, where the text
        // names it; any other set may span zones.
        let from = match producer {
            Verb::Search { search, .. } => Some(match search.from {
                SelectionZone::Library => Zone::Library { owner },
                SelectionZone::Hand => Zone::Hand { owner },
                SelectionZone::Graveyard => Zone::Graveyard { owner },
            }),
            Verb::Move { what, .. } => match what {
                SetExpr::Past {
                    reached: Some(ZoneExpr::Exile),
                    ..
                } => Some(Zone::Exile),
                SetExpr::One {
                    object: Ref::Target { .. },
                } => Some(Zone::Graveyard { owner }),
                SetExpr::Matching { zone, .. } => match zone {
                    ZoneExpr::Graveyard { .. } | ZoneExpr::Graveyards => {
                        Some(Zone::Graveyard { owner })
                    }
                    ZoneExpr::Hand { .. } => Some(Zone::Hand { owner }),
                    ZoneExpr::Exile => Some(Zone::Exile),
                    _ => return false,
                },
                _ => None,
            },
            _ => return false,
        };
        self.records.iter().rev().any(|row| {
            row.turn == turn
                && matches!(&row.id, HistoryId::Actual(id) if event.is_none_or(|e| *e == id.occurrence))
                && matches!(&row.fact, HistoryFact::Moved {
                    from: Some(zone), to: Some(Zone::Battlefield), appearance, ..
                } if from.map_or(*zone != Zone::Battlefield, |from| *zone == from)
                    && appearance.object == Some(successor))
        })
    }

    /// The committed cast identified by this exact battlefield entry.
    pub(super) fn completed_cast(&self, member: &EventId, change: &MoveOutcome) -> Option<StackId> {
        if change.from != Zone::Stack || change.destination != Zone::Battlefield {
            return None;
        }
        self.records.iter().rev().find_map(|row| {
            let HistoryFact::Moved {
                from: Some(Zone::Stack),
                to: Some(Zone::Battlefield),
                appearance,
                completed_cast: Some(stack_id),
                ..
            } = &row.fact
            else {
                return None;
            };
            (matches!(&row.id, HistoryId::Actual(id) if id == member)
                && appearance.object == Some(change.successor)
                && self.cast(*stack_id)?.spell.object == Some(change.previous))
            .then_some(*stack_id)
        })
    }

    /// CR 107.3m: the X an ability triggered by this exact battlefield
    /// entry reads. A spell's resolution supplies its own X, cast or copied
    /// (CR 608.3f, 707.10); any other entry supplies zero.
    pub(super) fn entry_x(
        &self,
        member: &EventId,
        change: &MoveOutcome,
    ) -> Result<Quantity, String> {
        Ok(self
            .entry_completion(member, change)?
            .map_or_else(Quantity::zero, |spell| spell.x.clone()))
    }

    /// CR 400.7d: a completion belongs to this exact entry occurrence and
    /// successor. An entry without a resolving spell has no completion.
    pub(super) fn entry_completion(
        &self,
        member: &EventId,
        change: &MoveOutcome,
    ) -> Result<Option<&CompletedSpell>, String> {
        self.records
            .iter()
            .rev()
            .find_map(|row| match &row.fact {
                HistoryFact::Moved {
                    from,
                    to: Some(Zone::Battlefield),
                    appearance,
                    completing_spell,
                    ..
                } if matches!(&row.id, HistoryId::Actual(id) if id == member)
                    && *from == Some(change.from)
                    && appearance.object == Some(change.successor) =>
                {
                    Some(completing_spell.as_ref())
                }
                _ => None,
            })
            .ok_or_else(|| "missing witnessed entry history".into())
    }

    pub(super) fn charge(&self) -> usize {
        self.records.iter().fold(0usize, |total, record| {
            total.saturating_add(record.bytes().map_or(usize::MAX, <[u8]>::len))
        })
    }
}

pub struct HistoryContext<'a> {
    pub controller: PlayerId,
    pub source: Option<ObjectId>,
    /// CR 601.2b: the spell being announced.
    pub spell: Option<&'a Characteristics>,
    pub candidate: Option<ObjectId>,
    pub candidate_controller: Option<PlayerId>,
    pub event_player: Option<PlayerId>,
    /// CR 608.2h: the member a player filter is testing.
    pub bound_player: Option<PlayerId>,
    pub event: Option<&'a HistoryId>,
    /// CR 608.2h: the spell of the trigger's event, as its witness froze it.
    pub event_spell: Option<ObjectId>,
    pub cast: Option<StackId>,
    pub staged_cast: Option<&'a StackInstance>,
    /// CR 400.7d, 614.12: the prospective entrant for a linked cast test.
    pub entrant: Option<&'a Object>,
}

impl HistoryContext<'_> {
    pub fn for_controller(controller: PlayerId) -> Self {
        Self {
            controller,
            source: None,
            spell: None,
            candidate: None,
            candidate_controller: None,
            event_player: None,
            bound_player: None,
            event: None,
            event_spell: None,
            cast: None,
            staged_cast: None,
            entrant: None,
        }
    }

    fn player_matches(&self, selection: HistoryPlayer, player: PlayerId) -> bool {
        match selection {
            HistoryPlayer::Any => true,
            HistoryPlayer::Controller => player == self.controller,
            // CR 800.4i: keep the departed seat's recorded history.
            HistoryPlayer::Opponents => player != self.controller,
            HistoryPlayer::EventPlayer => Some(player) == self.event_player,
            HistoryPlayer::CandidateController => Some(player) == self.candidate_controller,
            HistoryPlayer::BoundVar { .. } => Some(player) == self.bound_player,
        }
    }
}

impl RulesTxn {
    #[inline]
    fn validate_history_appearance(
        &self,
        fact: &HistoryAppearance,
        turn: u64,
    ) -> Result<(), String> {
        validate_history_appearance(self, fact, turn)
    }

    #[inline]
    pub(super) fn validate_history(&self) -> Result<(), String> {
        validate_history(self)
    }

    #[inline]
    pub(super) fn validate_stack_cast_history(&self, entry: &StackInstance) -> Result<(), String> {
        validate_stack_cast_history(self, entry)
    }

    #[inline]
    pub(super) fn history_record(
        &self,
        id: HistoryId,
        player: PlayerId,
        fact: HistoryFact,
    ) -> HistoryRecord {
        history_record(self, id, player, fact)
    }

    #[inline]
    pub(super) fn record_cast_history(
        &mut self,
        entry: &StackInstance,
        unrestricted: &BTreeMap<Color, Quantity>,
        spent_units: &[RestrictedMana],
    ) -> Result<(), String> {
        record_cast_history(self, entry, unrestricted, spent_units)
    }

    #[inline]
    fn history_cast_facts(
        &self,
        entry: &StackInstance,
        spent: BTreeMap<Color, Quantity>,
        completed: bool,
    ) -> Result<HistoryCastFacts, String> {
        history_cast_facts(self, entry, spent, completed)
    }

    /// CR 400.7, 603.6a, 702.26d: whether this incarnation entered the
    /// battlefield this turn and is there now. Phasing in is not entering,
    /// and leaves the entry turn alone. The one "entered this turn" reader.
    #[inline]
    pub(super) fn entered_this_turn(&self, object: ObjectId) -> Result<bool, String> {
        entered_this_turn(self, object)
    }

    /// CR 400.7: whether this graveyard card is the next incarnation of a
    /// permanent that went from the battlefield into a graveyard this turn.
    /// A row with no object identity never matches. The one "put into a
    /// graveyard from the battlefield this turn" reader.
    #[inline]
    pub(super) fn left_battlefield_this_turn(&self, object: ObjectId) -> Result<bool, String> {
        left_battlefield_this_turn(self, object)
    }

    /// CR 400.7f, 603.6e, 704.5m: the card an Aura source became in its
    /// owner's graveyard when its host left. The source's own move there
    /// must be in the trigger's batch, or the first move after it and
    /// state-based. `None` for any other route or a card gone since.
    #[inline]
    pub(super) fn source_successor(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<ObjectId>, String> {
        source_successor(self, entry)
    }

    #[inline]
    pub fn read_history(
        &self,
        query: &HistoryQuery,
        context: HistoryContext<'_>,
    ) -> Result<Quantity, String> {
        read_history(self, query, context)
    }

    #[inline]
    fn history_matches(
        &self,
        event: &HistoryEvent,
        record: &HistoryRecord,
        context: &HistoryContext<'_>,
    ) -> Result<bool, String> {
        history_matches(self, event, record, context)
    }
}

fn entered_this_turn(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    let current = txn.current(object)?;
    Ok(current.present_on_battlefield()
        && current.battlefield_entry_turn == Some(txn.state.rules.turn.number))
}

fn left_battlefield_this_turn(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    let current = txn.current(object)?;
    if !matches!(current.zone, Zone::Graveyard { .. }) {
        return Ok(false);
    }
    let turn = txn.state.rules.turn.number;
    Ok(txn.state.rules.history.records.iter().any(|row| {
        row.turn == turn
            && matches!(&row.fact, HistoryFact::Moved {
                from: Some(Zone::Battlefield),
                to: Some(Zone::Graveyard { .. }),
                appearance,
                ..
            } if appearance.components().iter().any(|prior| {
                prior.card == current.id.card
                    && prior.incarnation.checked_add(1) == Some(current.id.incarnation)
            }))
    }))
}

fn source_successor(txn: &RulesTxn, entry: &StackInstance) -> Result<Option<ObjectId>, String> {
    let source = entry.source_id()?;
    let StackKind::Triggered {
        event: TriggerOccurrenceId::Batch(trigger),
        ..
    } = &entry.kind
    else {
        return Err("source successor outside a batch trigger".into());
    };
    let owner = txn.state.rules.cards[&source.card].owner;
    let Some(successor) = txn.graveyard(owner).iter().copied().find(|id| {
        id.card == source.card && source.incarnation.checked_add(1) == Some(id.incarnation)
    }) else {
        return Ok(None);
    };
    // The source incarnation's one move off the battlefield.
    let departure =
        txn.state
            .rules
            .history
            .records
            .iter()
            .find_map(|row| match (&row.id, &row.fact) {
                (
                    HistoryId::Actual(event),
                    HistoryFact::Moved {
                        from: Some(Zone::Battlefield),
                        to: Some(Zone::Graveyard { .. }),
                        appearance,
                        state_based,
                        ..
                    },
                ) if appearance.object.is_some_and(|prior| {
                    prior.card == source.card && prior.incarnation == source.incarnation
                }) =>
                {
                    let several = !appearance.merged.is_empty();
                    Some((event.occurrence.batch, *state_based, several))
                }
                _ => None,
            });
    Ok(match departure {
        // CR 731.3c: a merged permanent has several.
        Some((_, _, true)) => return Err("one successor of a merged permanent".into()),
        Some((batch, ..)) if batch == trigger.batch => Some(successor),
        Some((batch, true, _)) if batch > trigger.batch => Some(successor),
        _ => None,
    })
}

fn validate_history_appearance(
    txn: &RulesTxn,
    fact: &HistoryAppearance,
    turn: u64,
) -> Result<(), String> {
    let sampled = txn
        .sampled_history_origin
        .is_some_and(|origin| turn <= origin);
    if fact.token && !sampled {
        return Err("snapshot history appearance states a live token".into());
    }
    let Some(object) = fact.object else {
        return if sampled && fact.face_down.is_none() && fact.transforms == 0 {
            Ok(())
        } else {
            Err("snapshot history appearance has no object identity".into())
        };
    };
    txn.validate_characteristic_identity(
        CopiableView::Fact {
            source: object,
            transforms: fact.transforms,
            face_down: fact.face_down,
            copy: fact.copy.as_ref(),
            // CR 709.5: any lock state a battlefield Room could have had.
            lock: None,
        },
        fact.zone,
        &fact.characteristics,
    )
}

/// CR 400.7d: the receipt stays with this incarnation past history rotation.
/// While its entry is retained it must be the exact same selection.
pub(super) fn validate_receipt(
    txn: &RulesTxn,
    id: ObjectId,
    zone: Zone,
    costs: Option<&CompletionCosts>,
) -> Result<(), String> {
    let invalid = "snapshot history completing spell movement invariant";
    if let Some(costs) = costs {
        let (owner, face) = completion_owner(txn, id, false)?;
        if zone != Zone::Battlefield
            || costs.selected.is_empty()
            || owner.oracle_id != costs.oracle_id
            || face != costs.face && !(costs.face.is_front() && day_night::may_enter_turned(owner))
        {
            return Err(invalid.into());
        }
        validate_selections(txn, costs)?;
    }
    // Current objects are checked against their entries in the single
    // history pass below. Only departed source facts need a lookup.
    if let Ok(live) = txn.current(id) {
        if live.completion_costs.as_deref() != costs {
            return Err(invalid.into());
        }
    } else if zone == Zone::Battlefield {
        for row in txn.state.rules.history.records.iter().rev() {
            if let HistoryFact::Moved {
                to: Some(Zone::Battlefield),
                appearance,
                completing_spell,
                ..
            } = &row.fact
                && appearance.object == Some(id)
                && completing_spell
                    .as_ref()
                    .map(|s| &s.costs)
                    .filter(|c| !c.selected.is_empty())
                    != costs
            {
                return Err(invalid.into());
            }
        }
    }
    Ok(())
}

fn validate_selections(txn: &RulesTxn, costs: &CompletionCosts) -> Result<(), String> {
    let invalid = || "snapshot history completing spell movement invariant".to_owned();
    let face_down = crate::query::face_down_definition();
    let root = if costs.oracle_id == face_down.oracle_id {
        face_down
    } else {
        txn.prepared
            .catalog
            .definition_by_oracle_id(&costs.oracle_id)
            .ok_or_else(invalid)?
    };
    let face = root.face(costs.face).ok_or_else(invalid)?;
    // CR 702.138b: a cast also records the option that opened its zone, once.
    let (opened, declared): (Vec<_>, Vec<_>) = (costs.selected.iter().cloned())
        .partition(|row| (row.option.resolve(face)).is_some_and(|option| !option.opens.is_empty()));
    let nameable = optional_costs::nameable_options(face, &declared);
    optional_costs::validate_cost_selections(&nameable, &declared).map_err(|_| invalid())?;
    optional_costs::validate_gifts(txn, face, &declared)?;
    if opened.len() > 1 || opened.iter().any(|row| row.times != 1) {
        return Err(invalid());
    }
    Ok(())
}

fn validate_completion(
    txn: &RulesTxn,
    spell: &CompletedSpell,
    appearance: &HistoryAppearance,
    cast: Option<(u64, &HistoryCastFacts)>,
    turn: u64,
) -> Result<(), String> {
    let invalid = || "snapshot history completing spell movement invariant".to_owned();
    let costs = &spell.costs;
    validate_selections(txn, costs)?;
    let mut convoked = BTreeSet::new();
    if !spell.convoked_by.iter().all(|&object| {
        convoked.insert(object) && resolution_triggers::valid_capture_incarnation(txn, object)
    }) {
        return Err(invalid());
    }
    let matches_owner = |definition: &Definition, face: CardFace| {
        definition.oracle_id == costs.oracle_id && face == costs.face
    };

    if let Some((cast_turn, cast)) = cast {
        let (previous, entrant) = cast
            .spell
            .object
            .zip(appearance.object)
            .ok_or_else(invalid)?;
        let (owner, face) = completion_owner(txn, previous, cast.spell.face_down.is_some())?;
        let mana_value = cast.spell.characteristics.stack_mana_value(Some(&spell.x));
        if cast_turn != turn
            || previous.card != entrant.card
            || previous.incarnation.checked_add(1) != Some(entrant.incarnation)
            || !matches_owner(owner, face)
            || cast.paid_costs != costs.selected
            || cast.mana_value != mana_value
        {
            return Err(invalid());
        }
    } else if let Some(entrant) = appearance.object
        && let Some(token) = txn.state.rules.tokens.get(&entrant.card)
    {
        // CR 707.10: a copy keeps the decision but has no cast record.
        // Check its entry and declaration structurally. Verified journal
        // replay proves which valid selection was actually copied.
        let tokens::TokenTemplate::SpellCopy {
            original,
            original_face_down,
            stack_id,
            ..
        } = token.spec
        else {
            return Err(invalid());
        };
        let (owner, face) = completion_owner(txn, original, original_face_down)?;
        if stack_id != spell.stack_id || entrant.incarnation != 1 || !matches_owner(owner, face) {
            return Err(invalid());
        }
    } else if txn
        .sampled_history_origin
        .is_none_or(|origin| turn > origin)
    {
        // A native entrant came from a retained cast or a spell copy.
        // Search's public rows have their own IDs for casts and completions.
        return Err(invalid());
    }
    Ok(())
}

fn validate_history(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let history = &rules.history;
    let turn = rules.turn.number;
    let valid_player = |id: PlayerId| usize::from(id.0) < rules.players.len();
    let positive = |amount: &Quantity| !amount.is_negative() && *amount != Quantity::zero();
    let invalid = || "snapshot history occurrence invariant".to_owned();
    if history
        .combat
        .is_some_and(|id| id >= rules.next_batch_id || rules.turn.step.phase() != Phase::Combat)
        || history
            .draw_step
            .is_some_and(|id| id >= rules.next_batch_id || rules.turn.step != TurnStep::Draw)
    {
        return Err(invalid());
    }
    let mut previous_turn = turn.saturating_sub(1);
    let mut seen = BTreeSet::new();
    let mut casts = BTreeMap::new();
    let mut counter_placements = BTreeMap::new();
    let mut completed = BTreeSet::new();
    let mut action_placements = BTreeMap::new();
    let mut carriers = BTreeSet::new();
    let mut departures = BTreeMap::new();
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
                txn.validate_history_appearance(&cast.spell, record.turn)?;
                if let Some(units) = cast.spend_triggers.last() {
                    let mut spent_total = Quantity::zero();
                    for value in cast.spent.values() {
                        spent_total.add(value);
                    }
                    if Quantity::from_u64(u64::from(units.end)) > spent_total {
                        return Err("snapshot mana trigger units exceed committed payment".into());
                    }
                }
                casts.insert(*id, (record.turn, cast.as_ref()));
                id.0 < rules.next_stack_id
                    && cast.spell.zone == Zone::Stack
                    && cast.spell.controller == record.player
                    && rules.original_seating.contains(&record.player)
                    && valid_player(cast.active)
                    && (cast.announcement_sha256.is_none() || txn.has_frozen_cast(*id))
                    && !cast.mana_value.is_negative()
                    && cast.spent.values().all(|value| !value.is_negative())
                    && {
                        let mut start = 0;
                        cast.spend_triggers.iter().all(|units| {
                            let valid = units.end > start
                                && txn
                                    .face_definition(units.key)
                                    .ok()
                                    .and_then(|face| face.triggered.get(units.ability as usize))
                                    .is_some_and(|trigger| {
                                        matches!(
                                            trigger.condition.event(),
                                            Some(
                                                mtg_contracts::kir::EventPattern::ManaSpent { .. }
                                            )
                                        )
                                    });
                            start = units.end;
                            valid
                        })
                    }
                    && seen.insert((&record.id, 0))
            }
            (HistoryId::TargetUpdate(id), HistoryFact::TargetUpdate { update }) => {
                seen.insert((&record.id, 0))
                    && spell_copy::valid_target_update(txn, *id, record.player, update)?
            }
            (HistoryId::Activation(id), HistoryFact::Activated { from, payment }) => {
                id.0 < rules.next_stack_id
                    && seen.insert((&record.id, 0))
                    && match payment {
                        Some(payment) => {
                            *from == Zone::Battlefield && payment.valid(txn, *id, record.player)?
                        }
                        None => true,
                    }
            }
            (
                HistoryId::Declaration(id),
                HistoryFact::Declared {
                    role,
                    participant,
                    defender,
                    counterparts,
                },
            ) => {
                txn.validate_history_appearance(participant, record.turn)?;
                for counterpart in counterparts {
                    txn.validate_history_appearance(counterpart, record.turn)?;
                    // CR 508.1a, 509.1a: each declared attacker and blocker is a creature.
                    if counterpart.zone != Zone::Battlefield
                        || !valid_player(counterpart.controller)
                        || !counterpart.characteristics.has_type(CardKind::Creature)
                        || counterpart.object.is_some_and(|other| {
                            participant
                                .object
                                .is_some_and(|object| object.card == other.card)
                        })
                    {
                        return Err(invalid());
                    }
                }
                record
                        .combat
                        .is_some_and(|batch| batch <= id.occurrence.batch)
                        && id.occurrence.batch < rules.next_batch_id
                        && participant.zone == Zone::Battlefield
                        && participant.controller == record.player
                        && *role != HistoryCombatRole::Either
                        && (*role == HistoryCombatRole::Blocker) != counterparts.is_empty()
                        // Sampled rows can retain several anonymous public
                        // appearances. Identified members remain canonical.
                        && counterparts
                            .iter()
                            .filter_map(|appearance| appearance.object.map(|object| object.card))
                            .is_sorted_by(|left, right| left < right)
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
                        completed_cast,
                        completing_spell,
                        exiling_instruction,
                        ..
                    } if (from == &Some(Zone::Battlefield)) != (to == &Some(Zone::Battlefield))
                        && appearance.zone == Zone::Battlefield
                        && appearance.controller == record.player =>
                    {
                        txn.validate_history_appearance(appearance, record.turn)?;
                        if let Some(origin) = exiling_instruction
                            && (*from != Some(Zone::Battlefield)
                                || *to != Some(Zone::Exile)
                                || origin.stack_id.0 >= rules.next_stack_id
                                || !rules.cards.contains_key(&origin.source.card)
                                || origin.successors.len() != appearance.components().len()
                                || !origin.successors.iter().all(|successor| {
                                    successor.face.is_front()
                                        && appearance.components().iter().any(|prior| {
                                            prior.card == successor.card
                                                && prior.incarnation.checked_add(1)
                                                    == Some(successor.incarnation)
                                        })
                                }))
                        {
                            return Err("snapshot history exiling instruction invariant".into());
                        }
                        // CR 608.3f, 707.10: exactly a Stack-to-battlefield
                        // entry names its completing spell, once, and a
                        // retained cast join names the same spell.
                        let resolved = *from == Some(Zone::Stack) && *to == Some(Zone::Battlefield);
                        let carrier = completing_spell.as_ref().is_some_and(|spell| {
                            spell.stack_id.0 < rules.next_stack_id
                                && !spell.x.is_negative()
                                && completed_cast.is_none_or(|cast| {
                                    cast == spell.stack_id && casts.contains_key(&cast)
                                })
                                && carriers.insert(spell.stack_id)
                        });
                        if resolved != carrier
                            || (!resolved
                                && (completed_cast.is_some() || completing_spell.is_some()))
                        {
                            return Err(
                                "snapshot history completing spell movement invariant".into()
                            );
                        }
                        if *to == Some(Zone::Battlefield)
                            && let Some(object) =
                                appearance.object.and_then(|id| txn.current(id).ok())
                            && object.completion_costs.as_deref()
                                != completing_spell
                                    .as_ref()
                                    .map(|s| &s.costs)
                                    .filter(|c| !c.selected.is_empty())
                        {
                            return Err(
                                "snapshot history completing spell movement invariant".into()
                            );
                        }
                        if let Some(spell) = completing_spell {
                            validate_completion(
                                txn,
                                spell,
                                appearance,
                                casts.get(&spell.stack_id).copied(),
                                record.turn,
                            )?;
                        }
                        if *from == Some(Zone::Battlefield) {
                            departures.insert(id, (appearance, record.turn, record.combat));
                        }
                        0
                    }
                    // CR 701.21a: a sacrifice follows its own departure row,
                    // by the controller, with the same appearance.
                    HistoryFact::Sacrificed { appearance }
                        if appearance.controller == record.player
                            && departures.get(id)
                                == Some(&(appearance, record.turn, record.combat)) =>
                    {
                        6
                    }
                    HistoryFact::Damaged { source, amount, .. } if positive(amount) => {
                        txn.validate_history_appearance(source, record.turn)?;
                        1
                    }
                    HistoryFact::Life { amount, .. } if positive(amount) => 2,
                    HistoryFact::Drew {} => 3,
                    HistoryFact::Discarded { .. } => 4,
                    HistoryFact::CreatedToken {} => 5,
                    HistoryFact::KeywordAction { action, completion } => {
                        if let Some(CompletedAction::Player {
                            origin,
                            player,
                            action: completed_action,
                            chosen,
                        }) = completion.as_deref()
                        {
                            if *player != record.player
                                || action != completed_action
                                || !matches!(
                                    action,
                                    mtg_contracts::kir::KeywordAction::Tempt
                                        | mtg_contracts::kir::KeywordAction::ManifestDread
                                )
                                || chosen.is_some() && !action.chooses_object()
                                || !completed.insert(origin)
                                || chosen
                                    .is_some_and(|id| !txn.state.rules.cards.contains_key(&id.card))
                            {
                                return Err(invalid());
                            }
                        } else if let Some(CompletedAction::Object {
                            binding,
                            placements,
                        }) = completion.as_deref()
                        {
                            let object = &binding.participant;
                            txn.validate_fact_identity(object)?;
                            let placed = action_placements.remove(&binding.origin);
                            if binding.action != *action
                                || !matches!(
                                    action,
                                    mtg_contracts::kir::KeywordAction::Explore
                                        | mtg_contracts::kir::KeywordAction::Connive
                                )
                                || !matches!(
                                    binding.role,
                                    Ref::Source
                                        | Ref::Target { .. }
                                        | Ref::BoundVar { .. }
                                        | Ref::EventObject {
                                            role: mtg_contracts::kir::EventObjectRole::Entered
                                                | mtg_contracts::kir::EventObjectRole::Attacked
                                                | mtg_contracts::kir::EventObjectRole::DealtDamage
                                                | mtg_contracts::kir::EventObjectRole::Subject
                                        }
                                )
                                || object.zone != Zone::Battlefield
                                || object.controller != record.player
                                || !completed.insert(&binding.origin)
                                || match placed {
                                    None => !placements.is_empty(),
                                    Some((parent, member)) => {
                                        parent != binding || *placements != [member]
                                    }
                                }
                            {
                                return Err(invalid());
                            }
                        } else if let Some(CompletedAction::Paid {
                            object,
                            action: paid,
                            ..
                        }) = completion.as_deref()
                        {
                            txn.validate_fact_identity(object)?;
                            if paid != action
                                || *action != mtg_contracts::kir::KeywordAction::Exert
                                || object.zone != Zone::Battlefield
                                || object.controller != record.player
                            {
                                return Err(invalid());
                            }
                        } else if *action != mtg_contracts::kir::KeywordAction::Surveil
                            && txn
                                .sampled_history_origin
                                .is_none_or(|origin| record.turn > origin)
                        {
                            return Err(invalid());
                        }
                        7
                    }
                    HistoryFact::CountersPlaced {
                        change,
                        holder,
                        route,
                        action,
                    } => {
                        if let Some(binding) = action.as_deref()
                            && (*route != CounterPlacementRoute::Instruction
                                || binding.participant.controller != record.player
                                || !matches!(change.holder,CounterHolder::Object {object,..} if object==binding.participant.object)
                                || change.counter
                                    != mtg_contracts::kir::CounterKind::PlusOnePlusOne
                                || completed.contains(&binding.origin)
                                || action_placements
                                    .insert(&binding.origin, (binding, id.clone()))
                                    .is_some())
                        {
                            return Err(invalid());
                        }
                        let valid_holder = match (change.holder, holder.as_deref()) {
                            (CounterHolder::Object { object, controller }, Some(facts)) => {
                                txn.validate_fact_identity(facts)?;
                                object == facts.object
                                    && valid_player(controller)
                                    && match facts.zone {
                                        Zone::Battlefield => {
                                            *route != CounterPlacementRoute::Entry
                                                || record.player == controller
                                        }
                                        Zone::Exile => {
                                            controller == facts.owner
                                                && facts.controller == facts.owner
                                                && change.counter.admitted()
                                                && matches!(
                                                    route,
                                                    CounterPlacementRoute::Entry
                                                        | CounterPlacementRoute::Instruction
                                                )
                                        }
                                        _ => false,
                                    }
                            }
                            (CounterHolder::Player { player }, None) => {
                                valid_player(player)
                                    && matches!(
                                        route,
                                        CounterPlacementRoute::Instruction
                                            | CounterPlacementRoute::Damage
                                    )
                            }
                            _ => false,
                        };
                        use mtg_contracts::kir::CounterKind;
                        let valid_kind = match route {
                            CounterPlacementRoute::MainPhaseLore => {
                                change.counter == CounterKind::Lore
                            }
                            CounterPlacementRoute::Megamorph => {
                                change.counter == CounterKind::PlusOnePlusOne
                            }
                            CounterPlacementRoute::Cost => {
                                matches!(change.holder, CounterHolder::Object { .. })
                                    && (change.counter == CounterKind::Loyalty
                                        || change.counter.admitted())
                            }
                            CounterPlacementRoute::Entry | CounterPlacementRoute::Instruction => {
                                true
                            }
                            CounterPlacementRoute::Damage => {
                                let recipient = match change.holder {
                                    CounterHolder::Object { object, .. } => {
                                        DamageRecipient::Permanent { object }
                                    }
                                    CounterHolder::Player { player } => {
                                        DamageRecipient::Player { player }
                                    }
                                };
                                change.counter == recipient.damage_counter()
                            }
                        };
                        if !valid_holder
                            || !valid_kind
                            || !change.placed_by.contains(&record.player)
                            || !change.placed_by.is_sorted_by(|left, right| left < right)
                            || (*route != CounterPlacementRoute::Damage
                                && change.placed_by != [record.player])
                            || change.previous.is_negative()
                            || change.current <= change.previous
                            || change
                                .timestamp
                                .is_some_and(|t| !rules.timestamps.contains(t))
                            || (change.with_entry.is_some()
                                != (*route == CounterPlacementRoute::Entry))
                            || change.with_entry.as_ref().is_some_and(|entry| {
                                change.previous != Quantity::zero()
                                    || entry.occurrence != id.occurrence
                                    || entry.member >= id.member
                            })
                        {
                            return Err(invalid());
                        }
                        let facts = (change, holder, route, record.turn, record.combat);
                        let (prior, players) = counter_placements
                            .entry(id)
                            .or_insert_with(|| (facts, BTreeSet::new()));
                        if *prior != facts || !players.insert(record.player) {
                            return Err(invalid());
                        }
                        continue;
                    }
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
    for (binding, _) in action_placements.values() {
        if !rules.all_frames().any(
            |frame| matches!(frame, Frame::Kernel {task} if task.pending_action()==Some(*binding)),
        ) {
            return Err(invalid());
        }
    }
    if counter_placements.values().any(|((change, ..), players)| {
        !players.iter().copied().eq(change.placed_by.iter().copied())
    }) {
        return Err(invalid());
    }
    Ok(())
}
fn validate_stack_cast_history(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    if !entry.kind.is_spell() {
        return Ok(());
    }
    let cast = txn.state.rules.history.cast(entry.id);
    let valid = if entry.payment.paid.is_none() || txn.is_spell_copy(entry) {
        cast.is_none()
    } else {
        cast.is_some_and(|cast| {
            entry.source.is_some()
                && entry.source == cast.spell.object
                && entry.controller == cast.spell.controller
                && entry.cast_zone() == Some(cast.from)
                && paid_options(txn, entry) == cast.paid_costs
                && txn
                    .stack_mana_value(entry)
                    .is_ok_and(|amount| amount == cast.mana_value)
        })
    };
    if !valid {
        return Err("snapshot history occurrence invariant".into());
    }
    Ok(())
}
fn history_record(
    txn: &RulesTxn,
    id: HistoryId,
    player: PlayerId,
    fact: HistoryFact,
) -> HistoryRecord {
    HistoryRecord {
        id,
        turn: txn.state.rules.turn.number,
        combat: txn.state.rules.history.combat,
        player,
        fact,
    }
}
fn record_cast_history(
    txn: &mut RulesTxn,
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
            let source = ObjectId {
                card: CardId(origin.card),
                incarnation: origin.incarnation,
                face: origin.face,
            };
            let facts = txn.mana_producer_facts(source)?;
            let (key, ability) = txn
                .copiable_values(facts.view())?
                .origin(copiable_identity::AbilityList::Triggered, ability)?;
            spend_triggers.push(SpendTriggerUnits {
                end,
                source,
                key,
                ability,
            });
        }
    }
    let mut cast = txn.history_cast_facts(entry, spent, true)?;
    cast.spend_triggers = spend_triggers;
    let record = txn.history_record(
        HistoryId::Cast(entry.id),
        entry.controller,
        HistoryFact::Cast {
            cast: Box::new(cast),
        },
    );
    txn.rules_mut().history.push(record);
    Ok(())
}
/// CR 702.33d, 702.138b: the options announced for the spell, then its own
/// option that opened the zone it was cast from.
pub(super) fn paid_options(txn: &RulesTxn, entry: &StackInstance) -> Vec<ChosenOption> {
    let mut paid: Vec<_> = (entry.declaration.chosen().iter())
        .map(ChosenOption::without_picks)
        .collect();
    if let Some(cast) = &entry.cast
        && let (Ok(source), Ok(definition)) = (entry.source_id(), txn.stack_definition(entry))
        && let Ok(Some((key, _))) = costs::opening_option(
            txn,
            source.card,
            definition,
            cast.from,
            cast.permission.as_ref(),
        )
    {
        paid.push(ChosenOption::printed(key));
    }
    paid
}
/// CR 702.33d: whether this cast paid one of the options asked about. A
/// keyword names options of another spell, read from the face it was cast as.
fn cast_paid(txn: &RulesTxn, cast: &HistoryCastFacts, asked: &PaidOptions) -> Result<bool, String> {
    match asked {
        PaidOptions::Own(keys) => Ok(cast.paid_costs.iter().any(|row| row.option.is_any(keys))),
        PaidOptions::Keyword(_) if cast.paid_costs.is_empty() => Ok(false),
        PaidOptions::Keyword(keyword) => {
            let spell = cast.spell.object.ok_or("paid option of an unnamed spell")?;
            // A cast record names a card or a cast copy of one (CR 707.12), whose
            // own definition lists the options; a face-down cast pays none.
            let card = txn.physical_definition(spell.card)?;
            let face = card.face(spell.face).ok_or("missing cast face")?;
            Ok((cast.paid_costs.iter())
                .filter_map(|row| row.option.resolve(face))
                .any(|option| option.keyword == Some(*keyword)))
        }
    }
}
fn history_cast_facts(
    txn: &RulesTxn,
    entry: &StackInstance,
    spent: BTreeMap<Color, Quantity>,
    completed: bool,
) -> Result<HistoryCastFacts, String> {
    Ok(HistoryCastFacts {
        spell: Box::new(HistoryAppearance::from(
            &txn.object_before(entry.source_id()?)?,
        )),
        from: entry.cast_facts()?.from,
        step: txn.state.rules.turn.step,
        active: txn.state.rules.turn_owner,
        mana_value: if completed {
            txn.stack_mana_value(entry)?
        } else {
            Quantity::zero()
        },
        spent,
        paid_costs: if completed {
            paid_options(txn, entry)
        } else {
            vec![]
        },
        announcement_sha256: None,
        spend_triggers: vec![],
    })
}
fn read_history(
    txn: &RulesTxn,
    query: &HistoryQuery,
    context: HistoryContext<'_>,
) -> Result<Quantity, String> {
    if query.event.binds_candidate() && context.candidate.is_none() {
        return Err("candidate history requires an object candidate".into());
    }
    // The checker admits a candidate move only as existence this turn.
    if let Some(route) = query.event.candidate_route() {
        let candidate = context.candidate.ok_or("no candidate")?;
        let moved = match route {
            CandidateRoute::Entry => txn.entered_this_turn(candidate)?,
            CandidateRoute::Departure => txn.left_battlefield_this_turn(candidate)?,
        };
        return Ok(Quantity::from(i64::from(moved)));
    }
    let rules = &txn.state.rules;
    if query.window == HistoryWindow::Game {
        if *query == HistoryQuery::temptations() {
            return Ok(rules.players[usize::from(context.controller.0)]
                .temptations
                .clone());
        }
        // CR 903.8, 903.3d: one card's casts from the command zone, keyed
        // by card like the tax, whoever cast it.
        for (counted, object) in [
            (HistoryQuery::source_command_casts(), context.source),
            (HistoryQuery::event_command_casts(), context.event_spell),
        ] {
            if *query == counted {
                let card = object
                    .ok_or("command casts read without their object")?
                    .card;
                return Ok(rules.commanders.casts_of(card));
            }
        }
        if !query.command_zone_casts() {
            return Err("history game aggregate has no retained summary".into());
        }
        // CR 903.8: the game summary and the tax use the same keyed facts.
        return Ok(rules.commanders.casts_from_command(context.controller));
    }

    // CR 400.7d, 702.33d, 707.10: an entering permanent reads the
    // linked choices even for a spell copy. A copy still has no cast
    // or mana receipt. On the stack, read the copy's own choices.
    if let Some(paid) = query.paid_options()
        && *query == HistoryQuery::paid_cost(paid.clone())
        && let PaidOptions::Own(options) = paid
    {
        if let Some(entrant) = context.entrant {
            return Ok(i64::from(payments(txn, entrant, options, None)? > Quantity::zero()).into());
        }
        if let Some(entry) = context.cast.and_then(|id| txn.entry(id).ok())
            && txn.is_spell_copy(entry)
        {
            let paid = times_paid(entry.declaration.chosen(), options);
            return Ok(i64::from(paid > Quantity::zero()).into());
        }
    }

    let staged;
    let (records, turn, combat) = match query.window {
        HistoryWindow::CastInProgress => {
            let entry = context
                .staged_cast
                .ok_or("history requires an announced cast")?;
            let cast = txn.history_cast_facts(entry, BTreeMap::new(), false)?;
            staged = StoredRow::new(txn.history_record(
                HistoryId::Cast(entry.id),
                entry.controller,
                HistoryFact::Cast {
                    cast: Box::new(cast),
                },
            ));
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
    let mut by_player: [Quantity; 4] = Default::default();
    let mut defenders = BTreeSet::new();
    let mut participants = BTreeSet::new();
    let mut colors = BTreeSet::new();
    for record in records {
        if query.window == HistoryWindow::CommittedCast {
            if !matches!(record.id, HistoryId::Cast(id) if Some(id) == context.cast) {
                continue;
            }
        } else if record.turn != turn || combat.is_some_and(|id| record.combat != Some(id)) {
            continue;
        }
        if !context.player_matches(query.player, record.player)
            || !txn.history_matches(&query.event, record, &context)?
        {
            continue;
        }
        match &query.aggregate {
            HistoryAggregate::Exists {} => return Ok(1.into()),
            HistoryAggregate::Count {} => total.add(&1.into()),
            HistoryAggregate::Sum { field } => total.add(&record.field(*field)?),
            // CR 119.3, 120.4, 800.4i: life and damage rows are keyed
            // by the affected player, including one who has left.
            HistoryAggregate::MaxPerPlayer { field } => {
                let weight = match field {
                    Some(field) => record.field(*field)?,
                    None => 1.into(),
                };
                by_player
                    .get_mut(record.player.0 as usize)
                    .ok_or("invalid history seat")?
                    .add(&weight);
            }
            HistoryAggregate::DistinctDefenders {} => {
                if let HistoryFact::Declared {
                    defender: Some(player),
                    ..
                } = record.fact
                    && txn.is_live(player)
                {
                    defenders.insert(player);
                }
            }
            // CR 400.7, 608.2i, 701.27: use the declared incarnation
            // even if it changed faces or left the battlefield.
            HistoryAggregate::DistinctParticipants {} => {
                let HistoryFact::Declared { participant, .. } = &record.fact else {
                    return Err("distinct participants read a non-declaration".into());
                };
                let object = participant.object.ok_or_else(|| {
                    format!(
                        "history declaration {:?} lacks a participant identity",
                        record.id
                    )
                })?;
                participants.insert((object.card, object.incarnation));
            }
            // CR 105.1, 105.2c: the five colours, not colorless.
            HistoryAggregate::Colors {} => {
                let HistoryFact::Cast { cast } = &record.fact else {
                    return Err("spent colours read a non-cast occurrence".into());
                };
                colors.extend(
                    cast.spent
                        .iter()
                        .filter(|(color, paid)| **color != Color::C && **paid != Quantity::zero())
                        .map(|(color, _)| *color),
                );
            }
        }
    }
    Ok(match query.aggregate {
        HistoryAggregate::DistinctDefenders {} => Quantity::from_u64(defenders.len() as u64),
        HistoryAggregate::DistinctParticipants {} => Quantity::from_u64(participants.len() as u64),
        HistoryAggregate::Colors {} => Quantity::from_u64(colors.len() as u64),
        HistoryAggregate::MaxPerPlayer { .. } => by_player.into_iter().max().unwrap_or_default(),
        _ => total,
    })
}
fn history_matches(
    txn: &RulesTxn,
    event: &HistoryEvent,
    record: &HistoryRecord,
    context: &HistoryContext<'_>,
) -> Result<bool, String> {
    let actor = record.player;
    // CR 701.27: transforming changes the face, not the incarnation.
    let same_incarnation = |id: ObjectId| ObjectId {
        face: CardFace::Front,
        ..id
    };
    let identity = |r: &Ref| {
        (r == &Ref::Source)
            .then_some(context.source.map(same_incarnation))
            .flatten()
    };
    let characteristic = |atom: &Atom, characteristics: &Characteristics| {
        atom.matches_characteristics(characteristics) == Some(true)
    };
    let holds = |filter: &Pred, object: Option<ObjectId>, characteristics: &Characteristics| {
        triggers::predicate_holds(filter, object.map(same_incarnation), &identity, &|atom| {
            characteristic(atom, characteristics)
        })
    };
    let appearance_holds = |filter: &Pred, appearance: &HistoryAppearance| {
        holds(filter, appearance.object, &appearance.characteristics)
    };
    Ok(match (event, &record.fact) {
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
                && match paid_cost {
                    Some(asked) => cast_paid(txn, cast, asked)?,
                    None => true,
                }
                && (!exclude_invocation
                    || !matches!(record.id, HistoryId::Cast(id) if Some(id) == context.cast))
                && appearance_holds(spell, &cast.spell)
        }
        (HistoryEvent::Activate { from }, HistoryFact::Activated { from: actual, .. }) => {
            zone_matches(*from, Some(*actual), actor)
        }
        (
            HistoryEvent::Move {
                from,
                to,
                object,
                candidate: false,
            },
            HistoryFact::Moved {
                from: prior,
                to: current,
                appearance,
                ..
            },
        ) => {
            zone_matches(*from, *prior, actor)
                && zone_matches(*to, *current, actor)
                && triggers::predicate_holds(
                    object,
                    appearance.object.map(same_incarnation),
                    &identity,
                    // CR 111.1, 111.7: a token that left is still known as one.
                    &|atom| match atom {
                        Atom::NotToken => {
                            !(appearance.token || txn.is_token_card(appearance.components()))
                        }
                        atom => characteristic(atom, &appearance.characteristics),
                    },
                )
        }
        (
            HistoryEvent::CombatDeclaration {
                role,
                participant,
                counterpart: Some(counterpart),
                candidate: true,
                ..
            },
            HistoryFact::Declared {
                role: HistoryCombatRole::Blocker,
                participant: blocker,
                counterparts,
                ..
            },
        ) => {
            // CR 400.7, 506.4, 509.1g–h: this is the committed pair.
            // The You Cannot Pass! ruling reads characteristics at declaration.
            // https://magic.wizards.com/en/news/feature/the-lord-of-the-rings-tales-of-middle-earth-release-notes
            let is_candidate = |appearance: &HistoryAppearance| {
                appearance.object.is_some()
                    && appearance.object.map(same_incarnation)
                        == context.candidate.map(same_incarnation)
                    && appearance_holds(participant, appearance)
            };
            (matches!(role, HistoryCombatRole::Blocker | HistoryCombatRole::Either)
                && is_candidate(blocker)
                && counterparts
                    .iter()
                    .any(|attacker| appearance_holds(counterpart, attacker)))
                || (matches!(
                    role,
                    HistoryCombatRole::Attacker | HistoryCombatRole::Either
                ) && appearance_holds(counterpart, blocker)
                    && counterparts.iter().any(is_candidate))
        }
        (
            HistoryEvent::CombatDeclaration {
                role,
                participant,
                defender,
                counterpart: None,
                candidate,
            },
            HistoryFact::Declared {
                role: actual_role,
                participant: appearance,
                defender: attacked,
                ..
            },
        ) => {
            // CR 400.7: a candidate is the declared incarnation itself.
            (!candidate
                || appearance.object.is_some()
                    && appearance.object.map(same_incarnation)
                        == context.candidate.map(same_incarnation))
                && (*role == HistoryCombatRole::Either || role == actual_role)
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
        ) => {
            (!combat || *actual_combat)
                && triggers::predicate_holds(
                    source,
                    facts.object.map(same_incarnation),
                    &identity,
                    // CR 702.76a, 702.173a: as it dealt the damage.
                    &|atom| match atom {
                        Atom::ControlledBy { .. } => facts.controller == context.controller,
                        Atom::CommanderOf { .. } => {
                            facts.commander || txn.commander_of(facts.components()).is_some()
                        }
                        Atom::SharesValue { .. } => context.spell.is_some_and(|spell| {
                            let mut types = triggers::CreatureTypeSet::default();
                            types.add(spell);
                            types.shared_by(&facts.characteristics)
                        }),
                        atom => characteristic(atom, &facts.characteristics),
                    },
                )
        }
        (HistoryEvent::Life { gain }, HistoryFact::Life { gain: actual, .. }) => gain == actual,
        (HistoryEvent::Draw {}, HistoryFact::Drew {})
        | (HistoryEvent::CreateToken {}, HistoryFact::CreatedToken {}) => true,
        (
            HistoryEvent::Discard { cycled, card },
            HistoryFact::Discarded {
                cycled: actual,
                card: became,
            },
        ) => {
            (!cycled || *actual)
                && (card.is_empty()
                    || became.is_some_and(|card| {
                        Some(same_incarnation(card)) == context.source.map(same_incarnation)
                    }))
        }
        (
            HistoryEvent::KeywordAction { action },
            HistoryFact::KeywordAction { action: actual, .. },
        ) => action == actual,
        // CR 122.1, 608.2i: the holder as it was just after the placement;
        // a player holding counters is no permanent.
        (
            HistoryEvent::CountersPlaced { holder },
            HistoryFact::CountersPlaced {
                holder: Some(facts),
                ..
            },
        ) => {
            facts.zone == Zone::Battlefield
                && holds(holder, Some(facts.object), &facts.characteristics)
        }
        // CR 701.21a, 608.2h: the permanent as it last existed on the
        // battlefield.
        (HistoryEvent::Sacrifice { object }, HistoryFact::Sacrificed { appearance }) => {
            appearance_holds(object, appearance)
        }
        _ => false,
    })
}

#[cfg(feature = "testkit")]
impl Game {
    /// A history amount as a condition `controller` controls reads it.
    pub fn read_controller_history(
        &self,
        query: &HistoryQuery,
        controller: PlayerId,
    ) -> Result<Quantity, String> {
        self.read_history(query, HistoryContext::for_controller(controller))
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
            (HistoryField::ManaSpent { color: Some(color) }, HistoryFact::Cast { cast }) => {
                Ok(cast.spent.get(&color).cloned().unwrap_or_default())
            }
            (HistoryField::ManaSpent { color: None }, HistoryFact::Cast { cast }) => Ok(cast
                .spent
                .values()
                .fold(Quantity::zero(), |mut total, paid| {
                    total.add(paid);
                    total
                })),
            _ => Err("history occurrence has no selected numeric field".into()),
        }
    }
}

pub(super) fn zone_matches(zone: HistoryZone, actual: Option<Zone>, actor: PlayerId) -> bool {
    match (zone, actual) {
        (HistoryZone::Any, _)
        | (HistoryZone::Battlefield, Some(Zone::Battlefield))
        | (HistoryZone::Hand, Some(Zone::Hand { .. }))
        | (HistoryZone::Graveyard, Some(Zone::Graveyard { .. }))
        | (HistoryZone::Exile, Some(Zone::Exile))
        | (HistoryZone::Command, Some(Zone::Command { .. })) => true,
        (HistoryZone::OwnHand, Some(Zone::Hand { owner }))
        | (HistoryZone::OwnGraveyard, Some(Zone::Graveyard { owner })) => owner == actor,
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
