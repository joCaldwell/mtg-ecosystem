//! Semantic history from committed occurrences, independent of the trace.
//!
//! Modules:
//! - `eval`: history query evaluation (`read_history`, `history_matches`) and turn-movement lookups.
//! - `invariants`: history ledger and receipt restore validation (`validate_history`).
//!
//! CR 400.7d, 500.7, 506.1, 601.2i, 603.4, 608.2h, 903.8.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::publish::stored_history::StoredRow;
use actuals::CounterPlacementRoute;
use mtg_contracts::kir::{HistoryCombatRole, HistoryEvent, HistoryPlayer, HistoryQuery, Past};

mod eval;
mod invariants;

pub(super) use eval::zone_matches;
use eval::{entered_this_turn, history_matches, read_history, source_successor};
pub(super) use invariants::validate_receipt;
use invariants::{validate_history, validate_history_appearance, validate_stack_cast_history};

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
    Targeting(triggers::TargetOccurrenceId),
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
    /// CR 201.2, 603.6, 603.10a: the names and abilities at entry or
    /// departure. A detached token or a Room can lose those names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<mtg_contracts::KeywordAbility>,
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

impl HistoryAppearance {
    pub(super) fn moved(txn: &RulesTxn, facts: &ObjectBefore) -> Result<Box<Self>, String> {
        Ok(Box::new(Self {
            names: txn
                .fact_names(facts)?
                .into_iter()
                .map(str::to_owned)
                .collect(),
            keywords: facts.keyword_names(),
            ..facts.into()
        }))
    }
}

impl From<&ObjectBefore> for HistoryAppearance {
    fn from(facts: &ObjectBefore) -> Self {
        Self {
            names: vec![],
            keywords: vec![],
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
    /// CR 115.1, 601.2c: what the record's player targeted, once each; for a
    /// changed target only what is new.
    Targeted {
        objects: Vec<ObjectId>,
        spell: bool,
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
    /// CR 404.1: this card was put into its owner's graveyard, the record's
    /// player's. A merged permanent leaves a row for each card, a token none.
    EnteredGraveyard {
        from: Zone,
        card: Box<HistoryAppearance>,
    },
    /// CR 404.1: this card left the record's player's graveyard.
    LeftGraveyard {
        card: Box<HistoryAppearance>,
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
    /// CR 120.3c-e: damage dealt to a permanent the record's player
    /// controlled, as it was right after. Not a [`Self::Damaged`] player.
    ObjectDamaged {
        object: Box<HistoryAppearance>,
        source: Box<HistoryAppearance>,
        combat: bool,
        amount: Quantity,
        /// CR 120.10: how much of all the damage dealt to it at once was more
        /// than lethal, on the last row of that damage.
        #[serde(default, skip_serializing_if = "Quantity::is_zero")]
        excess: Quantity,
    },
    Life {
        gain: bool,
        amount: Quantity,
    },
    Drew {},
    Discarded {
        cycled: bool,
        /// CR 400.7: the object the card became.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<ObjectId>,
    },
    CreatedToken {},
    CountersChanged {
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
    Did {
        action: mtg_contracts::kir::EventAct,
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
            lock: (object.zone == Zone::Battlefield).then(|| rooms::LockState::of(&object.marks)),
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
    /// CR 601.2h: the mana that paid for it.
    pub spent: ManaUnits,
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
    /// CR 500.7, 800.4i: the number of each player's own last turn that is
    /// over; none for one who left, once their next turn would have begun.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub last_turns: BTreeMap<PlayerId, u64>,
}

/// CR 500.7: whether the row is an attack of its player's own last turn.
fn in_last_turn(last_turns: &BTreeMap<PlayerId, u64>, record: &HistoryRecord) -> bool {
    last_turns.get(&record.player) == Some(&record.turn)
        && matches!(
            record.fact,
            HistoryFact::Declared {
                role: HistoryCombatRole::Attacker,
                ..
            }
        )
}

impl HistoryLedger {
    pub fn push(&mut self, record: HistoryRecord) {
        self.records.push(StoredRow::new(record));
    }

    /// Turn `turn` begins after one of `ended`; the turns of the players of
    /// `gone`, who left the game, would have begun before it.
    pub(super) fn rotate(
        &mut self,
        turn: u64,
        ended: PlayerId,
        gone: impl Iterator<Item = PlayerId>,
    ) {
        self.last_turns.insert(ended, turn.saturating_sub(1));
        for player in gone {
            self.last_turns.remove(&player);
        }
        let last_turns = &self.last_turns;
        self.records.retain(|record| {
            record.turn >= turn.saturating_sub(1) || in_last_turn(last_turns, record)
        });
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

    /// CR 700.14: whether paying for this spell brought the mana its caster
    /// spent on spells that turn from less than `amount` to at least that.
    pub(super) fn expended(&self, id: StackId, amount: u32) -> bool {
        let Some(paid) = (self.records.iter()).position(|row| row.id == HistoryId::Cast(id)) else {
            return false;
        };
        let (row, amount) = (&self.records[paid], Quantity::from_u64(amount.into()));
        let mut total = Quantity::zero();
        for earlier in &self.records[..=paid] {
            let HistoryFact::Cast { cast } = &earlier.fact else {
                continue;
            };
            if (earlier.player, earlier.turn) != (row.player, row.turn) {
                continue;
            }
            if earlier.id == row.id && total >= amount {
                return false;
            }
            total.add(&cast.spent.total());
        }
        total >= amount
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
        use mtg_contracts::kir::{Ref, SetExpr, Verb, ZoneExpr};
        // CR 400.7, 608.2f: the zone each card came from, where the text
        // names it; any other set may span zones.
        let from = match producer {
            Verb::Move { what, .. } => match what {
                SetExpr::Past {
                    of: Past::Step { .. },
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

    /// CR 120.10: the damage beyond lethal that these events dealt.
    pub(super) fn excess_damage(&self, events: &[OccurrenceId]) -> Quantity {
        let first = events.iter().map(|event| event.batch).min();
        let mut total = Quantity::zero();
        for row in self.records.iter().rev() {
            let HistoryId::Actual(id) = &row.id else {
                continue;
            };
            if first.is_none_or(|first| id.occurrence.batch < first) {
                break;
            }
            if let HistoryFact::ObjectDamaged { excess, .. } = &row.fact
                && events.contains(&id.occurrence)
            {
                total.add(excess);
            }
        }
        total
    }

    /// The committed cast identified by this exact battlefield entry.
    pub(super) fn completed_cast(&self, change: &MoveOutcome) -> Option<StackId> {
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
            (appearance.object == Some(change.successor)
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
    /// CR 608.2h: the candidate as it was, when it is asked about as such.
    pub candidate_before: Option<&'a ObjectBefore>,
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
            candidate_before: None,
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
            HistoryPlayer::EventPlayer { .. } | HistoryPlayer::EventParticipant => {
                Some(player) == self.event_player
            }
            HistoryPlayer::CandidateController => Some(player) == self.candidate_controller,
            HistoryPlayer::Target { .. } | HistoryPlayer::BoundVar { .. } => {
                Some(player) == self.bound_player
            }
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
        spent: &ManaUnits,
    ) -> Result<(), String> {
        record_cast_history(self, entry, spent)
    }

    #[inline]
    fn history_cast_facts(
        &self,
        entry: &StackInstance,
        spent: ManaUnits,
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

    /// CR 400.7j: the card the payment of a cost put into a public zone as
    /// it took `paid`, while it is still there.
    pub(super) fn became(&self, paid: ObjectId) -> Option<ObjectId> {
        let row = self.state.rules.objects.get(&paid.card)?;
        (matches!(row.zone, Zone::Graveyard { .. } | Zone::Exile)
            && paid.incarnation.checked_add(1) == Some(row.id.incarnation))
        .then_some(row.id)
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

    /// CR 608.2i: what the record says of one object and its controller, asked
    /// by an ability of `source` that `you` control.
    /// CR 702.33d: whether the spell cast as `spell` paid one of the options
    /// `asked` about.
    pub(super) fn cast_paid(&self, spell: StackId, asked: &mtg_contracts::PaidOptions) -> bool {
        (self.state.rules.history.cast(spell))
            .is_some_and(|cast| eval::cast_paid(self, cast, asked).unwrap_or(false))
    }

    pub(super) fn history_of(
        &self,
        (object, controller): (ObjectId, PlayerId),
        query: &HistoryQuery,
        you: PlayerId,
        source: Option<ObjectId>,
    ) -> Option<Quantity> {
        let context = HistoryContext {
            candidate: Some(object),
            candidate_controller: Some(controller),
            source,
            ..HistoryContext::for_controller(you)
        };
        self.read_history(query, context).ok()
    }

    /// CR 608.2h: [`Self::history_of`] an object as it was.
    pub(super) fn history_before(
        &self,
        before: &ObjectBefore,
        query: &HistoryQuery,
        you: PlayerId,
        source: Option<ObjectId>,
    ) -> Option<Quantity> {
        let context = HistoryContext {
            candidate: Some(before.object),
            candidate_controller: Some(before.controller),
            candidate_before: Some(before),
            source,
            ..HistoryContext::for_controller(you)
        };
        self.read_history(query, context).ok()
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
    spent: &ManaUnits,
) -> Result<(), String> {
    let mut spend_triggers = Vec::new();
    let mut end = 0u32;
    for unit in spent {
        let rule = unit.kind.rule.as_ref();
        if let Some((ability, origin)) = rule.and_then(|rule| rule.spend_trigger()) {
            end = end
                .checked_add(unit.amount.to_u32().ok_or("mana-spent unit count limit")?)
                .ok_or("mana-spent unit count limit")?;
            let source = ObjectId {
                card: CardId(origin.card),
                incarnation: origin.incarnation,
                face: origin.face,
            };
            let (card, face) = origin.definition;
            let key = copiable_identity::ValuesKey::printed(CardId(card), face);
            spend_triggers.push(SpendTriggerUnits {
                end,
                source,
                key,
                ability,
            });
        }
    }
    let mut cast = txn.history_cast_facts(entry, spent.remembered(), true)?;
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

fn history_cast_facts(
    txn: &RulesTxn,
    entry: &StackInstance,
    spent: ManaUnits,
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
