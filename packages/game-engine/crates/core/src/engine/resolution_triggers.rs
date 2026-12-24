//! Triggered abilities owned by a resolving invocation.
//!
//! A waiting row (CR 603.7) holds an ordinary triggered ability with no card:
//! `triggers::witness` matches its event with every other ability's, and its
//! pending trigger and stack entry carry the evidence. Reflexive rows fire on
//! the invocation's actual payment or on what the step just before did, and
//! keep that evidence themselves. A permanent
//! spell's paid alternative cost can register a step watcher against the
//! battlefield incarnation produced by resolution. An opening-hand reveal
//! registers its printed step watcher before the first turn (CR 103.6b).
//!
//! Modules:
//! - `invariants`: restore and provenance validation for resolution triggers.
//! - `lifecycle`: registration, firing, and retirement.
//! - `taken`: objects and facts a trigger takes from its creator at creation.
//!
//! CR 400.7j, 513.2, 603.7a–e, 603.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::kir::Taken;
use super::tokens::{TokenOrigin, TokenTemplate};
use super::*;
use history_query::{HistoryFact, HistoryId};
use mtg_contracts::kir::{
    self, EventObjectRole, EventPattern, NamedTurn, Node, PlayerExpr, Take, TokenPart, TokenSpec,
    WaitTimes, Waits,
};

mod invariants;
mod lifecycle;
mod taken;

pub(super) use invariants::valid_capture_incarnation;
use invariants::{validate_resolution_trigger_invocation, validate_resolution_triggers};
use lifecycle::{
    collect_reflexive_payment, collect_reflexive_performed, create_delayed_trigger,
    end_waiting_rows, fire_resolution_trigger, opening_hand_revealed, register_resolution_trigger,
    register_spell_departure, resolution_trigger_history_charge, resolution_triggers_in_flight,
    retire_resolution_triggers, reveal_opening_hand_card, start_named_turn_watches,
};

/// CR 603.7a: one trigger a resolution created: its creating invocation and
/// the creator instruction's cursor, which one resolution may reach several
/// times. The cursor is stored once, on the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ResolutionTriggerKey {
    pub(crate) creator: StackId,
    pub(crate) cursor: u32,
}

/// Each creator's rows, in cursor order.
pub(super) type ResolutionTriggerRows = BTreeMap<StackId, Vec<ResolutionTrigger>>;

fn row_of(rows: &ResolutionTriggerRows, key: ResolutionTriggerKey) -> Option<&ResolutionTrigger> {
    rows.get(&key.creator)?
        .iter()
        .find(|row| row.cursor == key.cursor)
}

fn row_mut(
    rows: &mut ResolutionTriggerRows,
    key: ResolutionTriggerKey,
) -> Option<&mut ResolutionTrigger> {
    rows.get_mut(&key.creator)?
        .iter_mut()
        .find(|row| row.cursor == key.cursor)
}

fn keyed_rows(
    rows: &ResolutionTriggerRows,
) -> impl Iterator<Item = (ResolutionTriggerKey, &ResolutionTrigger)> {
    rows.iter().flat_map(|(&creator, rows)| {
        rows.iter().map(move |row| {
            (
                ResolutionTriggerKey {
                    creator,
                    cursor: row.cursor,
                },
                row,
            )
        })
    })
}

fn insert_row(
    txn: &mut RulesTxn,
    creator: StackId,
    mut row: ResolutionTrigger,
) -> Result<(), String> {
    row.begun = row.begun_now(txn)?;
    let rows = txn
        .rules_mut()
        .resolution_triggers
        .entry(creator)
        .or_default();
    match rows.binary_search_by_key(&row.cursor, |row| row.cursor) {
        Ok(_) => Err("duplicate resolution trigger creator".into()),
        Err(at) => {
            rows.insert(at, row);
            Ok(())
        }
    }
}

impl EffectiveTriggerAbility {
    /// The resolution-created trigger this ability is, if any.
    pub(super) fn followup(self) -> Option<ResolutionTriggerKey> {
        match self {
            Self::Followup { creator, cursor } => Some(ResolutionTriggerKey { creator, cursor }),
            _ => None,
        }
    }
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum CreatorProgram {
    Exception {
        static_index: u32,
        exception_index: u32,
    },
    Spell {
        mode: Option<u8>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        alternate: bool,
    },
    /// The paid alternative cost supplies the trigger printed by this spell.
    PermanentCompletion,
    /// CR 702.88a: the resolved spell's own stack-functioning static
    /// ability supplies the delayed trigger it creates as it departs.
    SpellStatic,
    Activated {
        index: u32,
    },
    /// CR 113.7a: a granted ability's program is on its grantor's values.
    Granted {
        grant: ability_layers::GrantKey,
        key: copiable_identity::ValuesKey,
    },
    Emblem {
        grant: emblems::Emblem,
        index: u32,
    },
    Triggered {
        index: u32,
    },
    /// CR 103.6b: the revealed card's opening-hand action. No invocation
    /// creates it; its creator id is allocated for the row alone.
    OpeningHand,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Firing {
    trigger: TriggerId,
    occurrence: TriggerOccurrenceId,
    witness: TriggerEventWitness,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Origin {
    Card(Box<ObjectBefore>),
    // CR 603.7e, 800.4a: retain the actual event and its match proof even
    // after the live command-zone grant has left with its owner.
    Emblem(Box<StackKind>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolutionTrigger {
    origin: Origin,
    /// CR 113.7a, 712.15: the values whose program created this trigger.
    /// None for The Ring's only (`ResolutionTrigger::source_key`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_key: Option<copiable_identity::ValuesKey>,
    /// CR 701.27g: the source's transform count when this trigger was
    /// created.
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    source_transforms: u32,
    controller: PlayerId,
    creator_program: CreatorProgram,
    cursor: u32,
    first_batch: u64,
    turn: u64,
    /// For a watch for a step: how many it watches for had begun when it was
    /// created, or when the turn it names began. `None` until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    begun: Option<u64>,
    /// CR 603.7c: the extra turn a `NamedTurn::That` watch waits for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    names: Option<ExtraTurnId>,
    /// CR 603.7c: what the trigger took from its creator, in the order its
    /// node names them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    taken: Vec<Taken>,
    /// CR 603.7b: the "next time" a waiting trigger waited for has come.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    used: bool,
    /// CR 603.7b, 514.2: its stated duration ended.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ended: bool,
    /// CR 603.12: what a reflexive trigger fired on, as it was created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    firing: Option<Firing>,
    retired: bool,
}

/// CR 609.7a: what each waiting delayed trigger refers to: its source, as
/// last known, and the objects it was created about.
pub(super) fn named_objects(
    txn: &RulesTxn,
) -> impl Iterator<Item = (ObjectId, Option<&ObjectBefore>)> {
    let rows = keyed_rows(&txn.state.rules.resolution_triggers);
    let waiting = rows.filter(|(_, row)| !row.retired).map(|(_, row)| row);
    waiting.flat_map(|row| {
        let source = row.facts().map(|facts| (facts.object, Some(facts)));
        let members = row.taken.iter().flat_map(Taken::members);
        members.map(|id| (id, None)).chain(source)
    })
}

impl ResolutionTrigger {
    fn facts(&self) -> Option<&ObjectBefore> {
        match &self.origin {
            Origin::Card(facts) => Some(facts),
            Origin::Emblem(_) => None,
        }
    }
    pub(super) fn source(&self) -> Option<ObjectId> {
        self.facts().map(|facts| facts.object)
    }
    /// CR 603.7c: what the trigger took from its creator.
    pub(super) fn taken(&self) -> &[Taken] {
        &self.taken
    }
    fn card_source(&self) -> Result<ObjectId, String> {
        self.source()
            .ok_or_else(|| "expected card-origin trigger".into())
    }
    pub(super) fn emblem(&self) -> Option<(emblems::Emblem, u32)> {
        match self.creator_program {
            CreatorProgram::Emblem { grant, index } => Some((grant, index)),
            _ => None,
        }
    }
}

impl CreatorProgram {
    fn of(txn: &RulesTxn, entry: &StackInstance) -> Result<Self, String> {
        match entry.kind {
            StackKind::Spell => {
                let program = txn.program_for(entry)?;
                let alternate = alternative_program(txn.stack_definition(entry)?);
                Ok(Self::Spell {
                    mode: entry.declaration.modes,
                    alternate: alternate.is_some_and(|other| std::ptr::eq(program, other)),
                })
            }
            StackKind::Activated { ability, .. } => Ok(match ability {
                ActivatedAbilityIdentity::Printed { index } => Self::Activated { index },
                ActivatedAbilityIdentity::Granted { grant } => Self::Granted {
                    grant,
                    key: entry
                        .kind
                        .grantor_key()
                        .ok_or("granted ability without its grantor")?,
                },
                ActivatedAbilityIdentity::Exception {
                    static_index,
                    exception_index,
                } => Self::Exception {
                    static_index,
                    exception_index,
                },
                ActivatedAbilityIdentity::Gained { .. } => {
                    return Err("a stack item holds a gained ability".into());
                }
            }),
            StackKind::Triggered {
                ability: EffectiveTriggerAbility::Intrinsic { index },
                ..
            } => Ok(Self::Triggered { index }),
            StackKind::Triggered {
                ability: EffectiveTriggerAbility::Emblem { emblem, index },
                ..
            } => Ok(Self::Emblem {
                grant: emblem,
                index,
            }),
            // CR 603.7e: a granted trigger's delayed trigger is the granted
            // ability's, read from its grant as an activated one is.
            StackKind::Triggered {
                ability: EffectiveTriggerAbility::Granted { grant, key },
                ..
            } => Ok(Self::Granted { grant, key }),
            StackKind::Triggered {
                ability: EffectiveTriggerAbility::Gained { gained },
                ..
            } => match gained.location {
                GainedAbilityLocation::Exception {
                    static_index,
                    exception_index,
                } => Ok(Self::Exception {
                    static_index,
                    exception_index,
                }),
                GainedAbilityLocation::Printed { .. } => {
                    Err("printed activation as trigger".into())
                }
            },
            StackKind::Triggered { .. } => Err("a resolution trigger cannot create another".into()),
            StackKind::Replacement { .. } => {
                Err("a replacement's body creates no delayed trigger".into())
            }
        }
    }

    fn program(self, definition: &Definition) -> Option<&SpellProgram> {
        match self {
            Self::Spell {
                mode: None,
                alternate: false,
            } => definition.spell.as_ref(),
            Self::Spell {
                mode: None,
                alternate: true,
            } => alternative_program(definition),
            Self::Spell {
                mode: Some(mask),
                alternate: false,
            } => definition.modal_spell.as_ref()?.selections.get(&mask),
            Self::Spell {
                mode: Some(_),
                alternate: true,
            } => None,
            Self::Exception {
                static_index,
                exception_index,
            } => match copiable_identity::exception_ability(
                definition,
                static_index,
                exception_index,
            )
            .ok()?
            {
                kir::GrantedAbility::Activated(a) => Some(&a.program),
                kir::GrantedAbility::Triggered(a) => Some(&a.program),
                kir::GrantedAbility::Mana(_) | kir::GrantedAbility::Keywords(_) => None,
            },
            Self::Activated { index } => {
                definition.activated.get(index as usize).map(|a| &a.program)
            }
            Self::Granted { grant, .. } => ability_layers::granted_activated(definition, grant)
                .map(|a| &a.program)
                .or_else(|_| {
                    ability_layers::granted_triggered(definition, grant).map(|a| &a.program)
                })
                .ok(),
            Self::Triggered { index } => {
                definition.triggered.get(index as usize).map(|a| &a.program)
            }
            // An emblem's program is on the emblem (`creator_program`).
            Self::Emblem { .. } => None,
            Self::PermanentCompletion | Self::SpellStatic => None,
            Self::OpeningHand => match &definition.opening_hand_action {
                Some(OpeningHandAction::Reveal { program }) => Some(program),
                _ => None,
            },
        }
    }
}

impl ResolutionTrigger {
    /// The kept values key of the creating program: the grantor's values
    /// for a granted ability (CR 113.7a), otherwise the source's.
    fn creator_key(&self) -> Result<copiable_identity::ValuesKey, String> {
        match self.creator_program {
            CreatorProgram::Granted { key, .. } => Ok(key),
            _ => self.source_key(),
        }
    }

    /// CR 113.7a, 712.15: the values of its source as last known, if it has
    /// one: those that made the row while the source still has them.
    fn fact_key(&self, txn: &RulesTxn) -> Result<Option<copiable_identity::ValuesKey>, String> {
        match self.facts() {
            Some(facts) if txn.fact_has_values(facts, Some(self.source_key()?))? => {
                Ok(self.source_key)
            }
            Some(facts) => txn.fact_key(facts),
            // An emblem's trigger has no source to key.
            None => Ok(None),
        }
    }

    /// The kept values key of the source, which only The Ring lacks.
    fn source_key(&self) -> Result<copiable_identity::ValuesKey, String> {
        self.source_key
            .ok_or_else(|| "resolution trigger has no source key".into())
    }

    /// CR 603.7c: a watch for a step of one turn ends with that turn, or
    /// when that turn is skipped (CR 614.10).
    fn expired(&self, waits: &Waits, rules: &RulesState) -> bool {
        self.turn < rules.turn.number
            && (waits.turn).is_some_and(|named| self.turn_is_over(named, rules))
    }

    /// How long it waits, when its text says.
    fn lasts<'a>(&self, waits: &'a Waits) -> Option<effects::Lasts<'a>> {
        let until = waits.until.as_ref()?;
        Some(effects::Lasts {
            until,
            turn: self.turn,
            controller: self.controller,
        })
    }

    /// Whether the row can never fire again: its one event came, its
    /// duration ended or its controller left (CR 800.4a).
    fn is_over(&self, txn: &RulesTxn) -> bool {
        self.is_spent()
            || !txn.is_live(self.controller)
            || matches!(txn.resolution_trigger_node(self), Ok(Node::Delayed { waits, .. })
                if self.expired(waits, &txn.state.rules))
    }

    /// Whether the row already did all it will: its one event came, or its
    /// stated duration ended.
    fn is_spent(&self) -> bool {
        self.used || self.ended || self.firing.is_some()
    }

    /// CR 603.7a-b: whether this waiting row sees `event` at all: one after
    /// its creation, while it waits, in the turn it names.
    fn observes(
        &self,
        waits: &Waits,
        event: &TriggerOccurrenceId,
        witness: &TriggerEventWitness,
    ) -> bool {
        (match event {
            TriggerOccurrenceId::Batch(id) => id.batch >= self.first_batch,
            // Collected as they happen, when the row exists or doesn't.
            _ => true,
        }) && waits.turn.is_none_or(|named| {
            matches!(witness, TriggerEventWitness::StepBegan { turn, .. }
                if self.turn_is_named(named, turn))
        })
    }

    /// Whether the turn this watch names is neither the current one nor
    /// still to come.
    fn turn_is_over(&self, named: NamedTurn, rules: &RulesState) -> bool {
        match named {
            NamedTurn::This => self.turn < rules.turn.number,
            NamedTurn::Next => self.turn.saturating_add(1) < rules.turn.number,
            NamedTurn::That => {
                rules.turn.extra != self.names
                    && (rules.turn_order.waiting.iter()).all(|turn| Some(turn.id) != self.names)
            }
        }
    }

    /// Whether `turn` is the one this watch names.
    fn turn_is_named(&self, named: NamedTurn, turn: &TurnState) -> bool {
        match named {
            NamedTurn::This => turn.number == self.turn,
            NamedTurn::Next => self.turn.checked_add(1) == Some(turn.number),
            NamedTurn::That => turn.extra.is_some() && turn.extra == self.names,
        }
    }

    /// How many of the steps this watch waits for have begun; `None` when it
    /// waits for no step, or for one of a turn that isn't the current one.
    fn begun_now(&self, txn: &RulesTxn) -> Result<Option<u64>, String> {
        let Node::Delayed { ability, waits, .. } = txn.resolution_trigger_node(self)? else {
            return Ok(None);
        };
        let Some(EventPattern::StepBegins { step, active }) = ability.condition.event() else {
            return Ok(None);
        };
        let rules = &txn.state.rules;
        if (waits.turn).is_some_and(|named| !self.turn_is_named(named, &rules.turn)) {
            return Ok(None);
        }
        let begun = |player: &state::Player| player.steps.of(*step);
        Ok(Some(if *active == PlayerExpr::EachPlayer {
            rules.players.iter().map(begun).sum()
        } else {
            begun(&rules.players[usize::from(self.controller.0)])
        }))
    }

    /// The event a live reflexive row fired on.
    pub(super) fn live_witness(&self) -> Option<&TriggerEventWitness> {
        let firing = self.firing.as_ref().filter(|_| !self.retired)?;
        Some(&firing.witness)
    }

    pub(super) fn refresh_source(&mut self, facts: &ObjectBefore) {
        if self.source() == Some(facts.object) && !self.is_spent() && !self.retired {
            self.origin = Origin::Card(Box::new(facts.clone()));
        }
    }
}

impl RulesTxn {
    /// CR 603.7: the delayed triggers resolutions created that still wait,
    /// in row order. Reflexive rows never wait.
    #[inline]
    pub(crate) fn pending_delayed_triggers(&self) -> Vec<ResolutionTriggerKey> {
        pending_delayed_triggers(self)
    }

    /// CR 603.7d-e: a waiting delayed trigger's controller, its card source
    /// (none for an emblem's), its event, how long it waits and the captured
    /// objects it will still act on (CR 603.7c).
    #[inline]
    pub(crate) fn delayed_trigger_row(
        &self,
        key: ResolutionTriggerKey,
    ) -> Result<DelayedTriggerRow<'_>, String> {
        delayed_trigger_row(self, key)
    }

    #[inline]
    fn resolution_trigger_root<'a>(
        &'a self,
        row: &'a ResolutionTrigger,
    ) -> Result<&'a Node, String> {
        resolution_trigger_root(self, row)
    }

    #[inline]
    fn resolution_trigger_node<'a>(
        &'a self,
        row: &'a ResolutionTrigger,
    ) -> Result<&'a Node, String> {
        resolution_trigger_node(self, row)
    }

    /// CR 113.7a: the values whose program created this trigger.
    #[inline]
    pub(super) fn resolution_trigger_key(
        &self,
        key: ResolutionTriggerKey,
    ) -> Result<copiable_identity::ValuesKey, String> {
        resolution_trigger_key(self, key)
    }

    /// CR 701.27g: the creating source's transform count at creation.
    #[inline]
    pub(super) fn resolution_trigger_transforms(
        &self,
        key: ResolutionTriggerKey,
    ) -> Result<u32, String> {
        resolution_trigger_transforms(self, key)
    }

    #[inline]
    pub(super) fn resolution_trigger_text(
        &self,
        key: ResolutionTriggerKey,
    ) -> Result<(&SpellProgram, Option<&ModalSpell>), String> {
        resolution_trigger_text(self, key)
    }

    /// Each text the trigger can have, one for every choice of its modes.
    pub(super) fn resolution_trigger_programs(
        &self,
        key: ResolutionTriggerKey,
    ) -> Result<impl Iterator<Item = &SpellProgram>, String> {
        let row = self
            .resolution_trigger_row(key)
            .ok_or("missing resolution trigger creator")?;
        Ok(self.resolution_trigger_node(row)?.created_programs())
    }

    /// The row of a resolution-created trigger.
    #[inline]
    pub(super) fn resolution_trigger_row(
        &self,
        key: ResolutionTriggerKey,
    ) -> Option<&ResolutionTrigger> {
        resolution_trigger_row(self, key)
    }

    #[inline]
    fn register_resolution_trigger(
        &mut self,
        frame: &Resolving,
        taken: Vec<Taken>,
    ) -> Result<ResolutionTriggerKey, String> {
        register_resolution_trigger(self, frame, taken)
    }

    /// CR 103.6b, 701.20a: `player` reveals `object` from their opening
    /// hand. Every player learns its identity there, and its printed delayed
    /// trigger is registered under their control.
    #[inline]
    pub(super) fn reveal_opening_hand_card(
        &mut self,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<(), String> {
        reveal_opening_hand_card(self, player, object)
    }

    /// CR 103.6b: whether `object`'s opening-hand reveal was already taken.
    #[inline]
    pub(super) fn opening_hand_revealed(&self, object: ObjectId) -> bool {
        opening_hand_revealed(self, object)
    }

    /// CR 603.7c: every watch that names the turn beginning now waits from
    /// here for that turn's step.
    #[inline]
    pub(super) fn start_named_turn_watches(&mut self) {
        start_named_turn_watches(self)
    }

    /// CR 603.7c, 608.3, 702.88a: capture the incarnation a resolving
    /// spell's departure produced: the permanent its paid cost completes,
    /// or the card its rebound static exiled. That cost or static supplies
    /// the registered body.
    #[inline]
    pub(super) fn register_spell_departure(
        &mut self,
        creator: StackId,
        controller: PlayerId,
        source_facts: ObjectBefore,
        movement: MoveOutcome,
    ) -> Result<(), String> {
        register_spell_departure(self, creator, controller, source_facts, movement)
    }

    #[inline]
    pub(super) fn create_delayed_trigger(
        &mut self,
        frame: &Resolving,
        take: &[Take],
    ) -> Result<(), String> {
        create_delayed_trigger(self, frame, take)
    }

    #[inline]
    pub(super) fn collect_reflexive_payment(
        &mut self,
        payment: &mtg_contracts::kir::ResolutionCost,
        x: Option<Quantity>,
        batch: &CommittedBatch,
    ) -> Result<(), String> {
        collect_reflexive_payment(self, payment, x, batch)
    }

    /// CR 603.12: a performed action allows its independent trigger to
    /// fire.
    #[inline]
    pub(in crate::engine) fn collect_reflexive_performed(
        &mut self,
        event: OccurrenceId,
        movement: Option<MoveOutcome>,
    ) -> Result<(), String> {
        collect_reflexive_performed(self, event, movement)
    }

    /// CR 603.7: the ability a waiting row's trigger is; `None` for the row
    /// of a reflexive trigger (CR 603.12).
    #[inline]
    pub(super) fn waiting_trigger(
        &self,
        key: ResolutionTriggerKey,
    ) -> Result<Option<&TriggeredAbility>, String> {
        waiting_trigger(self, key)
    }

    /// CR 603.7: the waiting rows that see `event`, in row order.
    #[inline]
    pub(super) fn waiting_rows<'a>(
        &'a self,
        event: &'a TriggerOccurrenceId,
        witness: &'a TriggerEventWitness,
    ) -> impl Iterator<Item = Result<WaitingRow<'a>, String>> + 'a {
        waiting_rows(self, event, witness)
    }

    /// CR 603.7b, 514.2: end each waiting row whose stated duration `ends`,
    /// as effects of that duration end.
    pub(super) fn end_waiting_rows(&mut self, ends: impl Fn(effects::Lasts<'_>) -> bool) {
        end_waiting_rows(self, ends)
    }

    /// The abilities that wait now, whatever for.
    pub(super) fn waiting_abilities(&self) -> impl Iterator<Item = &TriggeredAbility> {
        let rows = keyed_rows(&self.state.rules.resolution_triggers);
        let rows = rows.filter(|(_, row)| !row.retired && !row.is_over(self));
        rows.filter_map(|(_, row)| match self.resolution_trigger_node(row) {
            Ok(Node::Delayed { ability, .. }) => Some(&**ability),
            _ => None,
        })
    }

    pub(super) fn waiting_row_used(&self, key: ResolutionTriggerKey) -> bool {
        self.resolution_trigger_row(key)
            .is_none_or(ResolutionTrigger::is_spent)
    }

    /// CR 603.7b: the event a "next time" row waited for came, whether or not
    /// the row triggered.
    #[inline]
    pub(super) fn use_waiting_row(&mut self, key: ResolutionTriggerKey) -> Result<(), String> {
        use_waiting_row(self, key)
    }

    #[inline]
    fn fire_resolution_trigger(
        &mut self,
        key: ResolutionTriggerKey,
        occurrence: TriggerOccurrenceId,
        witness: TriggerEventWitness,
        binding: triggers::EventBinding,
    ) -> Result<(), String> {
        fire_resolution_trigger(self, key, occurrence, witness, binding)
    }

    #[inline]
    pub(super) fn resolution_trigger_created_token(
        &self,
        source: ObjectId,
        origin: Option<&TokenOrigin>,
        recipe: &TokenSpec,
    ) -> Result<bool, String> {
        resolution_trigger_created_token(self, source, origin, recipe)
    }
}

/// A row that waits for its event: a holder of one triggered ability.
pub(super) struct WaitingRow<'a> {
    pub(super) key: ResolutionTriggerKey,
    pub(super) row: &'a ResolutionTrigger,
    pub(super) definition: &'a TriggeredAbility,
    /// Whether its event uses it up (CR 603.7b).
    pub(super) once: bool,
}

impl WaitingRow<'_> {
    pub(super) fn ability(&self) -> EffectiveTriggerAbility {
        EffectiveTriggerAbility::Followup {
            creator: self.key.creator,
            cursor: self.key.cursor,
        }
    }

    pub(super) fn controller(&self) -> PlayerId {
        self.row.controller
    }

    /// CR 113.7a, 603.7d-e: its source as last known, and the values of it
    /// that made the row.
    pub(super) fn source_values(
        &self,
        txn: &RulesTxn,
    ) -> Result<(Option<&ObjectBefore>, Option<copiable_identity::ValuesKey>), String> {
        Ok((self.row.facts(), self.row.fact_key(txn)?))
    }
}

fn waiting_trigger(
    txn: &RulesTxn,
    key: ResolutionTriggerKey,
) -> Result<Option<&TriggeredAbility>, String> {
    let row = row_of(&txn.state.rules.resolution_triggers, key)
        .ok_or("missing resolution trigger creator")?;
    Ok(match txn.resolution_trigger_node(row)? {
        Node::Delayed { ability, .. } => Some(ability),
        _ => None,
    })
}

fn waiting_rows<'a>(
    txn: &'a RulesTxn,
    event: &'a TriggerOccurrenceId,
    witness: &'a TriggerEventWitness,
) -> impl Iterator<Item = Result<WaitingRow<'a>, String>> + 'a {
    let rows = keyed_rows(&txn.state.rules.resolution_triggers);
    let rows = rows.filter(|(_, row)| !row.retired && !row.is_spent());
    rows.filter_map(move |(key, row)| {
        let node = match txn.resolution_trigger_node(row) {
            Ok(node) => node,
            Err(reason) => return Some(Err(reason)),
        };
        let Node::Delayed { ability, waits, .. } = node else {
            return None;
        };
        (row.observes(waits, event, witness) && !row.is_over(txn)).then(|| {
            Ok(WaitingRow {
                key,
                row,
                definition: ability,
                once: waits.times == WaitTimes::Next,
            })
        })
    })
}

fn use_waiting_row(txn: &mut RulesTxn, key: ResolutionTriggerKey) -> Result<(), String> {
    let row = row_mut(&mut txn.rules_mut().resolution_triggers, key);
    row.ok_or("missing resolution trigger")?.used = true;
    Ok(())
}

fn pending_delayed_triggers(txn: &RulesTxn) -> Vec<ResolutionTriggerKey> {
    keyed_rows(&txn.state.rules.resolution_triggers)
        .filter(|(_, row)| {
            !row.retired
                && !row.is_over(txn)
                && matches!(txn.resolution_trigger_node(row), Ok(Node::Delayed { .. }))
        })
        .map(|(key, _)| key)
        .collect()
}
pub(crate) type DelayedTriggerRow<'a> = (
    PlayerId,
    Option<ObjectId>,
    &'a EventPattern,
    // How long it waits, and the turn it was created in.
    (&'a Waits, u64),
    Vec<ObjectId>,
);

fn delayed_trigger_row(
    txn: &RulesTxn,
    key: ResolutionTriggerKey,
) -> Result<DelayedTriggerRow<'_>, String> {
    let row = row_of(&txn.state.rules.resolution_triggers, key).ok_or("missing delayed trigger")?;
    let Node::Delayed { ability, waits, .. } = txn.resolution_trigger_node(row)? else {
        return Err("expected a delayed trigger".into());
    };
    let event = (ability.condition.event()).ok_or("delayed trigger without an event")?;
    // A permanent it waits to see leave (CR 400.7) is acted on as its next
    // object, which does not exist while the trigger waits; it shows none.
    let watched = |taken: &Taken| {
        let object = kir::Ref::kept(taken.id(), kir::StepRole::Objects);
        event.looks_back()
            && (event.object()).is_some_and(|pred| pred.0.contains(&kir::Atom::Is { object }))
    };
    let members = (row.taken.iter())
        .filter(|taken| !watched(taken))
        .flat_map(|taken| taken.live(txn))
        .collect();
    Ok((
        row.controller,
        row.source(),
        event,
        (waits, row.turn),
        members,
    ))
}

#[inline]
fn resolution_trigger_row(txn: &RulesTxn, key: ResolutionTriggerKey) -> Option<&ResolutionTrigger> {
    row_of(&txn.state.rules.resolution_triggers, key)
}
fn resolution_trigger_root<'a>(
    txn: &'a RulesTxn,
    row: &'a ResolutionTrigger,
) -> Result<&'a Node, String> {
    if row.creator_program == CreatorProgram::PermanentCompletion {
        return (permanent_completion(creator_definition(txn, row)?)?
            .delayed
            .as_ref())
        .ok_or_else(|| "missing completion delayed trigger".into());
    }
    if row.creator_program == CreatorProgram::SpellStatic {
        return creator_definition(txn, row)?
            .rebound
            .as_ref()
            .ok_or_else(|| "missing rebound delayed trigger".into());
    }
    let program = creator_program(txn, row)?;
    // CR 603.7a: the admitted creators end the program; the tier fence
    // proves which trailing instructions they are.
    let Instruction::Kernel { node, .. } = program
        .instructions
        .get(row.cursor as usize)
        .ok_or("invalid resolution trigger creator cursor")?;
    Ok(node)
}
/// The definition holding the creator program: the grantor's face for a
/// granted ability (CR 113.7a), otherwise the source's.
fn creator_definition<'a>(
    txn: &'a RulesTxn,
    row: &ResolutionTrigger,
) -> Result<&'a Definition, String> {
    txn.face_definition(row.creator_key()?)
}
/// The program whose resolution created `row`.
fn creator_program<'a>(
    txn: &'a RulesTxn,
    row: &ResolutionTrigger,
) -> Result<&'a SpellProgram, String> {
    if let CreatorProgram::Emblem { grant, index } = row.creator_program {
        let ability = txn.emblem_abilities(&grant)?.0.get(index as usize);
        return ability
            .map(|ability| &ability.program)
            .ok_or_else(|| "missing emblem creator program".into());
    }
    row.creator_program
        .program(creator_definition(txn, row)?)
        .ok_or_else(|| "missing resolution trigger creator program".into())
}
fn resolution_trigger_node<'a>(
    txn: &'a RulesTxn,
    row: &'a ResolutionTrigger,
) -> Result<&'a Node, String> {
    txn.resolution_trigger_root(row)?
        .resolution_followup()
        .ok_or_else(|| "missing final resolution trigger".into())
}
fn resolution_trigger_key(
    txn: &RulesTxn,
    key: ResolutionTriggerKey,
) -> Result<copiable_identity::ValuesKey, String> {
    txn.resolution_trigger_row(key)
        .ok_or("missing resolution trigger creator")?
        .creator_key()
}
fn resolution_trigger_transforms(txn: &RulesTxn, key: ResolutionTriggerKey) -> Result<u32, String> {
    Ok(txn
        .resolution_trigger_row(key)
        .ok_or("missing resolution trigger creator")?
        .source_transforms)
}
/// The program of the created trigger and the modes it offers (CR 700.2b).
fn resolution_trigger_text(
    txn: &RulesTxn,
    key: ResolutionTriggerKey,
) -> Result<(&SpellProgram, Option<&ModalSpell>), String> {
    let row = txn
        .resolution_trigger_row(key)
        .ok_or("missing resolution trigger creator")?;
    match txn.resolution_trigger_node(row)? {
        Node::Delayed { ability, .. } => Ok((&ability.program, ability.modal.as_ref())),
        Node::Reflexive { program, modal, .. } => Ok((program, modal.as_deref())),
        _ => Err("invalid resolution trigger creator node".into()),
    }
}
/// The program one of the face's options gives the spell.
fn alternative_program(definition: &Definition) -> Option<&SpellProgram> {
    Some(optional_costs::other_program(definition)?.1)
}
/// CR 702.109a, 702.152a: the completion the resolved spell's paid
/// alternative cost set up, read from the face it resolved as.
fn permanent_completion(
    definition: &Definition,
) -> Result<&mtg_contracts::PermanentCompletion, String> {
    definition
        .alternative()
        .and_then(|(_, option)| option.completion.as_ref())
        .ok_or_else(|| "missing alternative-cost completion".into())
}
fn resolution_trigger_created_token(
    txn: &RulesTxn,
    source: ObjectId,
    origin: Option<&TokenOrigin>,
    recipe: &TokenSpec,
) -> Result<bool, String> {
    let Some(origin) = origin else {
        return Ok(false);
    };
    for (key, row) in keyed_rows(&txn.state.rules.resolution_triggers) {
        // One that waits for each such event keeps no mark of having come.
        let fires_again = matches!(txn.resolution_trigger_node(row)?,
            Node::Delayed { waits, .. } if waits.times == WaitTimes::Each);
        if row.source() != Some(source) || !(row.used || row.firing.is_some() || fires_again) {
            continue;
        }
        let mut programs = txn.resolution_trigger_programs(key)?;
        if programs.any(|program| tokens::matches_origin_recipe(program, origin, recipe)) {
            return Ok(true);
        }
    }
    Ok(false)
}
/// CR 111.1, 603.7c, 614.16: a member result and a taken entry
/// both use the objects of the actual creation after replacements.
pub(super) fn created_by(actual: &EventFacts) -> Option<&TokenCreation> {
    actual
        .creation
        .as_ref()
        .filter(|creation| !creation.objects.is_empty())
}

/// CR 111.1, 603.7c, 607.3: read the exact ordered result of the producing
/// instruction. Identity rows remain available after any members cease to exist.
pub(super) fn created_members_match(
    txn: &RulesTxn,
    origin: &TokenOrigin,
    source: ObjectId,
    controller: PlayerId,
    parts: &[TokenPart],
    created: &[ObjectId],
) -> bool {
    let rules = &txn.state.rules;
    // CR 707.8a: each created token's recorded face is the one it entered
    // with, at its first incarnation.
    created
        .iter()
        .all(|id| id.incarnation == 0 && faces::token_admitted(txn, *id))
        && rules
            .tokens
            .iter()
            .filter(|(_, identity)| identity.origin.as_ref() == Some(origin))
            .map(|(&card, identity)| {
                let recipe_matches = identity
                    .spec
                    .creation_recipe()
                    .is_some_and(|created| parts.iter().any(|part| part.token.made(&created)))
                    || matches!(&identity.spec, TokenTemplate::TokenCopy { .. })
                        && TokenPart::sole_copy(parts).is_some();
                (identity.source == source
                    && recipe_matches
                    && rules
                        .cards
                        .get(&card)
                        .is_some_and(|card| card.owner == controller))
                .then_some(card)
            })
            .eq(created.iter().map(|id| Some(id.card)))
}

impl RulesTxn {
    #[inline]
    fn resolution_triggers_in_flight(&self) -> BTreeMap<ResolutionTriggerKey, BTreeSet<TriggerId>> {
        resolution_triggers_in_flight(self)
    }

    #[inline]
    pub(super) fn retire_resolution_triggers(&mut self) {
        retire_resolution_triggers(self)
    }

    #[inline]
    pub(super) fn resolution_trigger_history_charge(&self) -> usize {
        resolution_trigger_history_charge(self)
    }

    #[inline]
    pub(super) fn validate_resolution_trigger_invocation(
        &self,
        key: ResolutionTriggerKey,
        source: Option<ObjectId>,
        controller: PlayerId,
        id: TriggerId,
        occurrence: &TriggerOccurrenceId,
        witness: &TriggerEventWitness,
    ) -> Result<(), String> {
        validate_resolution_trigger_invocation(
            self, key, source, controller, id, occurrence, witness,
        )
    }

    #[inline]
    pub(super) fn validate_resolution_triggers(&self) -> Result<(), String> {
        validate_resolution_triggers(self)
    }
}
