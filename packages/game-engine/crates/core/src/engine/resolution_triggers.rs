//! Triggered abilities owned by a resolving invocation.
//!
//! Step watchers consume committed step-beginning occurrences.
//! Turn watches observe a captured permanent dying or the next matching cast.
//! Reflexive watchers fire on the invocation's actual payment or on what the
//! step just before did. A permanent
//! spell's paid alternative cost can register a step watcher against the
//! battlefield incarnation produced by resolution. An opening-hand reveal
//! registers its printed step watcher before the first turn (CR 103.6b).
//!
//! CR 400.7j, 513.2, 603.7a–e, 603.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::kir::Taken;
use super::tokens::{TokenOrigin, TokenTemplate};
use super::*;
use history_query::{HistoryFact, HistoryId};
use mtg_contracts::kir::{
    self, DelayedEvent, EventObjectRole, EventPattern, Node, PlayerExpr, Take, TokenPart, TokenSpec,
};

mod taken;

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

fn insert_row(txn: &mut RulesTxn, creator: StackId, row: ResolutionTrigger) -> Result<(), String> {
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
    /// CR 500.8: the index of the registering phase in its turn's
    /// `schedule.begun`.
    phase: u32,
    step: TurnStep,
    turn_owner: PlayerId,
    controller_upkeeps: u64,
    /// CR 603.7c: what the trigger took from its creator, in the order its
    /// node names them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    taken: Vec<Taken>,
    firing: Option<Firing>,
    retired: bool,
}

/// Whether `step` has begun in `turn` after `from` (a phase index and step
/// of the same turn; the turn's start when `None`), through its current
/// step. `step` must begin once in every phase of its kind.
fn began_since(turn: &TurnState, from: Option<(usize, TurnStep)>, step: TurnStep) -> bool {
    let current = turn.schedule.current();
    turn.schedule
        .begun
        .iter()
        .enumerate()
        .any(|(index, entry)| {
            entry.phase == step.phase()
                && (index < current || turn.step >= step)
                && from.is_none_or(|(phase, at)| index > phase || (index == phase && step > at))
        })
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
    /// CR 603.7c, 700.4: the taken target whose death `event` waits for.
    fn watched(&self, event: &DelayedEvent, take: &[Take]) -> Option<ObjectId> {
        let slot = event.watched_target()?;
        let at = (take.iter()).position(|take| take.from == kir::TakeFrom::Target { slot })?;
        self.taken.get(at)?.members().next()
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
                    mode: entry.mode_mask,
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
                kir::GrantedAbility::Mana(_) => None,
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

    /// The kept values key of the source, which only The Ring lacks.
    fn source_key(&self) -> Result<copiable_identity::ValuesKey, String> {
        self.source_key
            .ok_or_else(|| "resolution trigger has no source key".into())
    }

    /// CR 603.7b–c: a "this turn" watch ends with its registering turn.
    fn watch_expired(&self, txn: &RulesTxn, turn: u64) -> bool {
        self.turn < turn
            && matches!(txn.resolution_trigger_node(self), Ok(Node::Delayed { event, .. }) if event.this_turn)
    }

    fn observes_step(
        &self,
        event: &DelayedEvent,
        occurrence: &OccurrenceId,
        witness: &TriggerEventWitness,
    ) -> bool {
        let TriggerEventWitness::StepBegan { turn, .. } = witness else {
            return false;
        };
        occurrence.batch >= self.first_batch
            && turn.position() > self.position()
            && (!event.next_turn_only || self.turn.checked_add(1) == Some(turn.number))
            && triggers::step_pattern_holds(&event.pattern, witness, self.controller.into())
    }

    /// CR 603.7b–c, 603.10a, 700.4: the looked-back subject is the
    /// registered incarnation. Its characteristics may have changed.
    fn observes_death(
        &self,
        (event, take): (&DelayedEvent, &[Take]),
        occurrence: &OccurrenceId,
        witness: &TriggerEventWitness,
        turn: u64,
    ) -> bool {
        let (
            Some(slot),
            EventPattern::Dies { object },
            Some(watched),
            TriggerEventWitness::ZoneChange { member, change, .. },
        ) = (
            event.watched_target(),
            &event.pattern,
            self.watched(event, take),
            witness,
        )
        else {
            return false;
        };
        let identity =
            |reference: &kir::Ref| (*reference == kir::Ref::Target { slot }).then_some(watched);
        self.turn == turn
            && occurrence.batch >= self.first_batch
            && *occurrence == member.occurrence
            && witness.dies()
            && triggers::holds::<triggers::Frozen<'_>>(
                object,
                None,
                self.controller.into(),
                change.previous,
                &identity,
            )
    }

    /// The registration point in game order (`TurnState::position`).
    fn position(&self) -> (u64, usize, TurnStep) {
        (self.turn, self.phase as usize, self.step)
    }

    /// CR 503.1a, 511.2, 513.2, 603.7b: whether the watched step has begun
    /// since registration. Each checked step begins once in every phase of
    /// its kind, and every turn has each printed phase. Past the
    /// registering turn only the current turn's phases are known, so a step
    /// left in that turn's rest is not counted: the answer may be false for
    /// a step that did begin, never true for one that didn't. A
    /// controller's committed upkeep count tells that player's turns apart
    /// as the seating changes.
    fn step_watch_reached(&self, event: &DelayedEvent, rules: &RulesState) -> Result<bool, String> {
        let EventPattern::StepBegins { step, active } = &event.pattern else {
            return Err("unsupported delayed trigger event".into());
        };
        let step = triggers::beginning_step(*step);
        let now = &rules.turn;
        let since_registration = Some((self.phase as usize, self.step));
        if *active == PlayerExpr::EachPlayer {
            let first = self.turn.saturating_add(u64::from(event.next_turn_only));
            return Ok(if now.number > first.saturating_add(1) {
                true
            } else if now.number == first.saturating_add(1) {
                event.next_turn_only || began_since(now, None, step)
            } else if now.number == first && !event.next_turn_only {
                began_since(now, since_registration, step)
            } else {
                now.number == first && began_since(now, None, step)
            });
        }
        if now.number == self.turn {
            return Ok(
                rules.turn_owner == self.controller && began_since(now, since_registration, step)
            );
        }
        // The upkeep count once the registering turn's upkeep began.
        let registered_before_upkeep =
            self.turn_owner == self.controller && self.step < TurnStep::Upkeep;
        let base = self
            .controller_upkeeps
            .saturating_add(u64::from(registered_before_upkeep));
        let later = rules.players[usize::from(self.controller.0)]
            .upkeeps
            .saturating_sub(base);
        // In the controller's untap step the count still names their
        // previous turn, which has ended.
        let in_counted_turn = rules.turn_owner == self.controller && now.step != TurnStep::Untap;
        Ok(if in_counted_turn {
            later >= 2 || (later == 1 && began_since(now, None, step))
        } else {
            later >= 1
        })
    }

    /// The event a live row fired on.
    pub(super) fn live_witness(&self) -> Option<&TriggerEventWitness> {
        let firing = self.firing.as_ref().filter(|_| !self.retired)?;
        Some(&firing.witness)
    }

    pub(super) fn refresh_source(&mut self, facts: &ObjectBefore) {
        if self.source() == Some(facts.object) && self.firing.is_none() && !self.retired {
            self.origin = Origin::Card(Box::new(facts.clone()));
        }
    }
}

impl RulesTxn {
    /// CR 603.7: the delayed triggers resolutions created that still wait,
    /// in row order: not retired or firing, a live controller, and not past
    /// a "this turn" watch. Reflexive rows never wait.
    #[inline]
    pub(crate) fn pending_delayed_triggers(&self) -> Vec<ResolutionTriggerKey> {
        pending_delayed_triggers(self)
    }

    /// CR 603.7d-e: a waiting delayed trigger's controller, its card source
    /// (none for an emblem's), its event, the turn that created it and the
    /// captured objects it will still act on (CR 603.7c).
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
    pub(super) fn resolution_trigger_program(
        &self,
        key: ResolutionTriggerKey,
    ) -> Result<&SpellProgram, String> {
        resolution_trigger_program(self, key)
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

    /// CR 103.8: the first turn's owner is fixed when setup finishes; the
    /// rows setup registered get that owner.
    #[inline]
    pub(super) fn stamp_opening_hand_turn_owner(&mut self, owner: PlayerId) {
        stamp_opening_hand_turn_owner(self, owner)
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
    pub(super) fn execute_delayed_trigger(
        &mut self,
        frame: Resolving,
        take: &[Take],
    ) -> Result<(), String> {
        execute_delayed_trigger(self, frame, take)
    }

    #[inline]
    pub(super) fn collect_reflexive_payment(
        &mut self,
        payment: &mtg_contracts::kir::ResolutionCost,
        batch: &CommittedBatch,
    ) -> Result<(), String> {
        collect_reflexive_payment(self, payment, batch)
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

    #[inline]
    pub(super) fn collect_delayed_triggers(
        &mut self,
        before: &RulesTxn,
        event: &TriggerOccurrenceId,
        witness: &TriggerEventWitness,
    ) -> Result<(), String> {
        collect_delayed_triggers(self, before, event, witness)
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

fn pending_delayed_triggers(txn: &RulesTxn) -> Vec<ResolutionTriggerKey> {
    let turn = txn.state.rules.turn.number;
    keyed_rows(&txn.state.rules.resolution_triggers)
        .filter(|(_, row)| {
            !row.retired
                && row.firing.is_none()
                && txn.is_live(row.controller)
                && !row.watch_expired(txn, turn)
                && matches!(txn.resolution_trigger_node(row), Ok(Node::Delayed { .. }))
        })
        .map(|(key, _)| key)
        .collect()
}
pub(crate) type DelayedTriggerRow<'a> = (
    PlayerId,
    Option<ObjectId>,
    &'a DelayedEvent,
    u64,
    Vec<ObjectId>,
);

fn delayed_trigger_row(
    txn: &RulesTxn,
    key: ResolutionTriggerKey,
) -> Result<DelayedTriggerRow<'_>, String> {
    let row = row_of(&txn.state.rules.resolution_triggers, key).ok_or("missing delayed trigger")?;
    let Node::Delayed { event, take, .. } = txn.resolution_trigger_node(row)? else {
        return Err("expected a delayed trigger".into());
    };
    // A death-watched permanent (CR 400.7) is acted on as its next object,
    // which does not exist while the trigger waits; it shows none.
    let watched = row.watched(event, take);
    let members = row.taken.iter().flat_map(|taken| taken.live(txn));
    let members = members.filter(|id| Some(*id) != watched).collect();
    Ok((row.controller, row.source(), event, row.turn, members))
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
        return Ok(&permanent_completion(creator_definition(txn, row)?)?.delayed);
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
        .map(|(trigger, _)| trigger)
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
fn resolution_trigger_program(
    txn: &RulesTxn,
    key: ResolutionTriggerKey,
) -> Result<&SpellProgram, String> {
    let row = txn
        .resolution_trigger_row(key)
        .ok_or("missing resolution trigger creator")?;
    match txn.resolution_trigger_node(row)? {
        Node::Delayed { program, .. } | Node::Reflexive { program, .. } => Ok(program),
        _ => Err("invalid resolution trigger creator node".into()),
    }
}
fn register_resolution_trigger(
    txn: &mut RulesTxn,
    frame: &Resolving,
    taken: Vec<Taken>,
) -> Result<ResolutionTriggerKey, String> {
    let key = ResolutionTriggerKey {
        creator: frame.stack_id,
        cursor: frame.cursor,
    };
    let entry = txn.entry(frame.stack_id)?;
    if !txn.is_live(entry.controller) {
        return Ok(key);
    }
    // CR 608.2h, 702.26b: use the creating invocation's last-known
    // appearance when its source has left or phased out.
    let creator_program = CreatorProgram::of(txn, entry)?;
    let (origin, source_key, source_transforms) = match creator_program {
        CreatorProgram::Emblem { grant, .. } => (
            Origin::Emblem(Box::new(entry.kind.clone())),
            grant.source.face(),
            0,
        ),
        _ => (
            Origin::Card(Box::new(txn.source_facts(entry)?)),
            Some(entry.program_key()?),
            txn.current(entry.source_id()?).map_or(0, |o| o.transforms),
        ),
    };
    let row = ResolutionTrigger {
        origin,
        source_key,
        source_transforms,
        controller: entry.controller,
        creator_program,
        cursor: frame.cursor,
        first_batch: txn.state.rules.next_batch_id,
        turn: txn.state.rules.turn.number,
        phase: txn.state.rules.turn.schedule.current() as u32,
        step: txn.state.rules.turn.step,
        turn_owner: txn.state.rules.turn_owner,
        controller_upkeeps: txn.state.rules.players[usize::from(entry.controller.0)].upkeeps,
        taken,
        firing: None,
        retired: false,
    };
    insert_row(txn, frame.stack_id, row)?;
    txn.check_history_capacity()?;
    Ok(key)
}
/// CR 612: the program the face's announced alternative gives the spell.
fn alternative_program(definition: &Definition) -> Option<&SpellProgram> {
    definition.alternative()?.1.program()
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
fn register_spell_departure(
    txn: &mut RulesTxn,
    creator: StackId,
    controller: PlayerId,
    source_facts: ObjectBefore,
    movement: MoveOutcome,
) -> Result<(), String> {
    if !txn.is_live(controller) {
        return Ok(());
    }
    // CR 702.109a, 702.88a, 603.7d: dash's and rebound's stack-functioning
    // static abilities are the admission fence's static exceptions. The
    // resolved spell and its controller supply the delayed ability's source
    // and controller.
    let creator_program = if movement.destination == Zone::Exile {
        CreatorProgram::SpellStatic
    } else {
        CreatorProgram::PermanentCompletion
    };
    let row = ResolutionTrigger {
        source_key: Some(copiable_identity::ValuesKey::of_spell(source_facts.object)),
        source_transforms: 0,
        controller,
        creator_program,
        cursor: 0,
        first_batch: txn.state.rules.next_batch_id,
        turn: txn.state.rules.turn.number,
        phase: txn.state.rules.turn.schedule.current() as u32,
        step: txn.state.rules.turn.step,
        turn_owner: txn.state.rules.turn_owner,
        controller_upkeeps: txn.state.rules.players[usize::from(controller.0)].upkeeps,
        taken: vec![Taken::became(0, &movement, controller)],
        origin: Origin::Card(Box::new(source_facts)),
        firing: None,
        retired: false,
    };
    insert_row(txn, creator, row)?;
    txn.check_history_capacity()?;
    Ok(())
}
fn reveal_opening_hand_card(
    txn: &mut RulesTxn,
    player: PlayerId,
    object: ObjectId,
) -> Result<(), String> {
    if txn.zone(object) != Some(Zone::Hand { owner: player }) || opening_hand_revealed(txn, object)
    {
        return Err("invalid opening-hand reveal".into());
    }
    // CR 103.6b: the revealed card is the source and still in hand, so no source handle.
    let hand = Zone::Hand { owner: player };
    publish::table_events::push_reveal(
        txn,
        crate::engine::kir::Shown::All,
        player,
        hand,
        &[object],
        None,
    )?;
    txn.remember_revealed_hand_cards(player, &[object])?;
    let creator = StackId(txn.state.rules.next_stack_id);
    txn.rules_mut().next_stack_id = creator.0.checked_add(1).ok_or("stack ID resource limit")?;
    let source_facts = txn.object_before(object)?;
    let row = ResolutionTrigger {
        source_key: Some(txn.values_key(object)?),
        source_transforms: source_facts.transforms,
        controller: player,
        creator_program: CreatorProgram::OpeningHand,
        cursor: 0,
        first_batch: txn.state.rules.next_batch_id,
        turn: txn.state.rules.turn.number,
        phase: txn.state.rules.turn.schedule.current() as u32,
        step: txn.state.rules.turn.step,
        turn_owner: txn.state.rules.turn_owner,
        controller_upkeeps: txn.state.rules.players[usize::from(player.0)].upkeeps,
        origin: Origin::Card(Box::new(source_facts)),
        taken: vec![],
        firing: None,
        retired: false,
    };
    insert_row(txn, creator, row)?;
    txn.check_history_capacity()?;
    Ok(())
}
fn opening_hand_revealed(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.state
        .rules
        .resolution_triggers
        .values()
        .flatten()
        .any(|row| {
            row.creator_program == CreatorProgram::OpeningHand && row.source() == Some(object)
        })
}
fn stamp_opening_hand_turn_owner(txn: &mut RulesTxn, owner: PlayerId) {
    for row in txn.rules_mut().resolution_triggers.values_mut().flatten() {
        if row.creator_program == CreatorProgram::OpeningHand {
            row.turn_owner = owner;
        }
    }
}
fn execute_delayed_trigger(
    txn: &mut RulesTxn,
    frame: Resolving,
    take: &[Take],
) -> Result<(), String> {
    let (entries, found) = taken::take_entries(txn, &frame, take)?;
    if found {
        let key = txn.register_resolution_trigger(&frame, entries)?;
        if let Some(row) = txn.resolution_trigger_row(key) {
            let trigger = txn.resolution_trigger_node(row)?;
            taken::validate_taken(txn, key.creator, row, trigger)?;
        }
    }
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}

/// CR 603.12: the controller's payment `batch` of `payment` creates the
/// final reflexive trigger, whatever replacement changed the paid action's
/// result (CR 118.12).
fn collect_reflexive_payment(
    txn: &mut RulesTxn,
    payment: &mtg_contracts::kir::ResolutionCost,
    batch: &CommittedBatch,
) -> Result<(), String> {
    let frame = txn.kernel_root()?.clone();
    let controller = txn.entry(frame.stack_id)?.controller;
    let [occurrence] = batch.occurrences.as_slice() else {
        return Err("reflexive payment must have one occurrence".into());
    };
    let paid = PaidResolutionCost::of(controller, occurrence)
        .filter(|paid| paid.pays(payment))
        .ok_or("reflexive trigger requires actual payment")?;
    let entries = taken::take_reflexive(txn, &frame)?;
    let key = txn.register_resolution_trigger(&frame, entries)?;
    let witness = TriggerEventWitness::ResolutionPaid {
        player: controller,
        payment: paid,
    };
    // CR 603.12, 608.2h: the body reads a sacrificed permanent as it last
    // existed on the battlefield.
    let binding =
        triggers::EventBinding::from_witness(&witness, None, txn, txn, &batch.before.objects)?;
    txn.fire_resolution_trigger(
        key,
        TriggerOccurrenceId::Batch(occurrence.id.clone()),
        witness,
        binding,
    )
}
/// CR 603.12, 603.12a: the controller's action, whose first occurrence is
/// `event`, was performed; the trigger fires once for it.
fn collect_reflexive_performed(
    txn: &mut RulesTxn,
    event: OccurrenceId,
    movement: Option<MoveOutcome>,
) -> Result<(), String> {
    let frame = txn.kernel_root()?.clone();
    if !txn.is_live(txn.entry(frame.stack_id)?.controller) {
        return Ok(());
    }
    let entries = taken::take_reflexive(txn, &frame)?;
    let key = txn.register_resolution_trigger(&frame, entries)?;
    let witness = TriggerEventWitness::ResolutionPerformed { movement };
    let binding = txn.followup_event_binding(&witness)?;
    txn.fire_resolution_trigger(key, TriggerOccurrenceId::Batch(event), witness, binding)
}
fn collect_delayed_triggers(
    txn: &mut RulesTxn,
    before: &RulesTxn,
    event: &TriggerOccurrenceId,
    witness: &TriggerEventWitness,
) -> Result<(), String> {
    if !matches!(
        witness,
        TriggerEventWitness::StepBegan { .. } | TriggerEventWitness::SpellCast { .. }
    ) && !witness.dies()
    {
        return Ok(());
    }
    let observes =
        |row: &ResolutionTrigger, watch: &DelayedEvent, take: &[Take]| match (event, witness) {
            (TriggerOccurrenceId::Batch(id), _) => {
                row.observes_step(watch, id, witness)
                    || row.observes_death((watch, take), id, witness, txn.state.rules.turn.number)
            }
            // CR 603.7a–b: cast collection runs synchronously at payment.
            // A response cast before the creator resolves sees no such watch.
            (TriggerOccurrenceId::Cast(id), TriggerEventWitness::SpellCast { cast }) => {
                id.cast == cast.stack_id
                    && row.turn == txn.state.rules.turn.number
                    && triggers::cast_spell_holds(
                        txn,
                        &watch.pattern,
                        cast,
                        row.controller.into(),
                        true,
                        &|_| None,
                    )
            }
            _ => false,
        };
    let mut ready = Vec::new();
    let unreserved = txn.remaining_stack_slots();
    let mut overflow = false;
    for (key, row) in keyed_rows(&txn.state.rules.resolution_triggers) {
        if row.retired || row.firing.is_some() || !txn.is_live(row.controller) {
            continue;
        }
        if let Node::Delayed {
            event: pattern,
            take,
            ..
        } = txn.resolution_trigger_node(row)?
            && observes(row, pattern, take)
        {
            if ready.len() == unreserved {
                overflow = true;
                break;
            }
            ready.push(key);
        }
    }
    if overflow {
        return txn.preflight_trigger_emission(ready.len() + 1);
    }
    if ready.is_empty() {
        return Ok(());
    }
    txn.preflight_trigger_emission(ready.len())?;
    let frozen;
    let witness = if let TriggerEventWitness::SpellCast { cast } = witness {
        // CR 707.10: the spell may leave the stack before the copy resolves.
        let entry = txn.top()?;
        if entry.id != cast.stack_id {
            return Err("delayed cast announcement stack identity invariant".into());
        }
        let mut cast = cast.clone();
        cast.announcement = Some(txn.freeze_spell_announcement(entry)?);
        frozen = TriggerEventWitness::SpellCast { cast };
        &frozen
    } else {
        witness
    };
    let binding = triggers::EventBinding::from_witness(witness, None, before, txn, &[])?;
    for key in ready {
        txn.fire_resolution_trigger(key, event.clone(), witness.clone(), binding.clone())?;
    }
    Ok(())
}
fn fire_resolution_trigger(
    txn: &mut RulesTxn,
    key: ResolutionTriggerKey,
    occurrence: TriggerOccurrenceId,
    witness: TriggerEventWitness,
    binding: triggers::EventBinding,
) -> Result<(), String> {
    let row = txn
        .resolution_trigger_row(key)
        .ok_or("missing resolution trigger")?;
    if row.firing.is_some() || row.retired {
        return Err("resolution trigger already fired".into());
    }
    let (controller, source_facts) = (row.controller, row.facts().cloned());
    let source_key = match &source_facts {
        Some(facts) if txn.fact_has_values(facts, Some(row.source_key()?))? => row.source_key,
        Some(facts) => txn.fact_key(facts)?,
        // An emblem's trigger has no source to key.
        None => None,
    };
    let id = txn.enqueue_trigger(
        (
            EffectiveTriggerAbility::Followup {
                creator: key.creator,
                cursor: key.cursor,
            },
            source_key,
        ),
        controller.into(),
        source_facts,
        None,
        None,
        None,
        (occurrence.clone(), witness.clone(), binding, 0),
    )?;
    row_mut(&mut txn.rules_mut().resolution_triggers, key)
        .ok_or("missing resolution trigger")?
        .firing = Some(Firing {
        trigger: id,
        occurrence,
        witness,
    });
    txn.check_history_capacity()?;
    Ok(())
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
        if row.source() != Some(source) || row.firing.is_none() {
            continue;
        }
        let program = txn.resolution_trigger_program(key)?;
        if tokens::matches_origin_recipe(program, origin, recipe) {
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
        .all(|id| id.incarnation == 0 && txn.token_face_admitted(*id))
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
    fn resolution_triggers_in_flight(&self) -> BTreeSet<ResolutionTriggerKey> {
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

fn resolution_triggers_in_flight(txn: &RulesTxn) -> BTreeSet<ResolutionTriggerKey> {
    let creator = EffectiveTriggerAbility::followup;
    let rules = &txn.state.rules;
    rules
        .pending_triggers
        .iter()
        .filter_map(|trigger| creator(trigger.ability))
        .chain(
            rules
                .stack
                .iter()
                .chain(rules.detached.values())
                .filter_map(|entry| match entry.kind {
                    StackKind::Triggered { ability, .. } => creator(ability),
                    _ => None,
                }),
        )
        .collect()
}
fn retire_resolution_triggers(txn: &mut RulesTxn) {
    if txn.state.rules.resolution_triggers.is_empty() {
        return;
    }
    let in_flight = txn.resolution_triggers_in_flight();
    let retired: Vec<_> = keyed_rows(&txn.state.rules.resolution_triggers)
        .filter_map(|(id, row)| {
            (!row.retired
                && (row.firing.is_some()
                    || !txn.is_live(row.controller)
                    || row.watch_expired(txn, txn.state.rules.turn.number))
                && !in_flight.contains(&id))
            .then_some(id)
        })
        .collect();
    if !retired.is_empty() {
        let rows = &mut txn.rules_mut().resolution_triggers;
        for id in retired {
            row_mut(rows, id)
                .expect("collected from the same table")
                .retired = true;
        }
    }
}
fn resolution_trigger_history_charge(txn: &RulesTxn) -> usize {
    txn.state
        .rules
        .resolution_triggers
        .values()
        .flatten()
        .fold(0usize, |total, row| {
            total.saturating_add(stored_history::payload_charge(row))
        })
}
fn validate_resolution_trigger_invocation(
    txn: &RulesTxn,
    key: ResolutionTriggerKey,
    source: Option<ObjectId>,
    controller: PlayerId,
    id: TriggerId,
    occurrence: &TriggerOccurrenceId,
    witness: &TriggerEventWitness,
) -> Result<(), String> {
    let row = txn
        .resolution_trigger_row(key)
        .ok_or("missing resolution trigger origin")?;
    if row.retired
        || row.source() != source
        || row.controller != controller
        || !row.firing.as_ref().is_some_and(|f| {
            f.trigger == id && &f.occurrence == occurrence && &f.witness == witness
        })
    {
        return Err("resolution trigger firing provenance invariant".into());
    }
    Ok(())
}

pub(super) fn valid_capture_incarnation(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.physical_definition(object.card)
        .ok()
        .and_then(|card| card.face(object.face))
        .is_some()
        && txn
            .state
            .rules
            .objects
            .get(&object.card)
            .is_none_or(|current| object.incarnation <= current.id.incarnation)
}

/// CR 603.7a–b, 707.10: replay proves the first matching cast after
/// registration. Its announcement receipt lasts only while in flight.
fn validate_cast_watch(
    txn: &RulesTxn,
    row: &ResolutionTrigger,
    event: &DelayedEvent,
) -> Result<(), String> {
    let Some(firing) = &row.firing else {
        return Ok(());
    };
    let (TriggerOccurrenceId::Cast(id), TriggerEventWitness::SpellCast { cast }) =
        (&firing.occurrence, &firing.witness)
    else {
        return Err("invalid delayed cast occurrence".into());
    };
    let rules = &txn.state.rules;
    if id.cast != cast.stack_id
        || id.cast.0 >= rules.next_stack_id
        || cast.caster != row.controller
        || cast.spell.controller != row.controller
        || cast.spell.zone != Zone::Stack
        || !valid_capture_incarnation(txn, cast.spell.object)
        || !cast.comparison_types.is_empty()
        || !cast.target_facts.is_empty()
        || cast.announcement.is_none()
    {
        return Err("delayed cast witness invariant".into());
    }
    // The ledger keeps the current and preceding turns. Retired rows
    // outlive both the announcement digest and eventually the ledger.
    if row.turn >= rules.turn.number.saturating_sub(1)
        && !rules.history.records.iter().any(|r| {
            r.id == HistoryId::Cast(id.cast) && r.turn == row.turn && r.player == row.controller
        })
    {
        return Err("delayed cast turn invariant".into());
    }
    if !row.retired
        && (!txn.valid_cast_facts(cast)?
            || !txn.validate_frozen_announcement(cast, true)?
            || !triggers::cast_spell_holds(
                txn,
                &event.pattern,
                cast,
                row.controller.into(),
                true,
                &|_| None,
            ))
    {
        return Err("delayed cast evidence invariant".into());
    }
    Ok(())
}

fn validate_death_watch(
    txn: &RulesTxn,
    row: &ResolutionTrigger,
    (event, take): (&DelayedEvent, &[Take]),
) -> Result<(), String> {
    let watched = (row.watched(event, take)).ok_or("delayed watch is missing its target")?;
    let rules = &txn.state.rules;
    let card = rules
        .cards
        .get(&watched.card)
        .ok_or("delayed watch target has no card identity")?;
    if let Some(firing) = &row.firing {
        let (
            TriggerOccurrenceId::Batch(occurrence),
            TriggerEventWitness::ZoneChange { member, change, .. },
        ) = (&firing.occurrence, &firing.witness)
        else {
            return Err("invalid delayed death occurrence".into());
        };
        // CR 400.7, 603.7c: the old and new identities belong to the same
        // committed departure. Accepted-input replay also proves the lookback facts.
        if occurrence.batch >= rules.next_batch_id
            || !row.observes_death((event, take), occurrence, &firing.witness, row.turn)
            || change.successor.card != watched.card
            || watched.incarnation.checked_add(1) != Some(change.successor.incarnation)
            || change.destination != (Zone::Graveyard { owner: card.owner })
            || (row.turn >= rules.turn.number.saturating_sub(1)
                && !rules.history.records.iter().any(|record| {
                    record.turn == row.turn
                        && matches!(&record.id, HistoryId::Actual(id) if id == member)
                        && matches!(&record.fact, HistoryFact::Moved { from, to, appearance, .. }
                            if *from == Some(change.from) && *to == Some(change.destination)
                                && appearance.object == Some(watched))
                }))
        {
            return Err("delayed death occurrence evidence invariant".into());
        }
    }
    Ok(())
}

fn validate_resolution_triggers(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let seated = |player| rules.original_seating.contains(&player);
    let in_flight = txn.resolution_triggers_in_flight();
    let mut consumed_ids = BTreeSet::new();
    if rules
        .resolution_triggers
        .values()
        .any(|rows| rows.is_empty() || !rows.is_sorted_by(|a, b| a.cursor < b.cursor))
    {
        return Err("resolution trigger rows must be keyed once in cursor order".into());
    }
    for (key, row) in keyed_rows(&rules.resolution_triggers) {
        let creator = key.creator;
        let expired = row.watch_expired(txn, rules.turn.number);
        if creator.0 >= rules.next_stack_id
            || row.first_batch > rules.next_batch_id
            || row.turn == 0
            || row.position() > rules.turn.position()
            || (row.turn == rules.turn.number
                && rules
                    .turn
                    .schedule
                    .begun
                    .get(row.phase as usize)
                    .is_none_or(|entry| entry.phase != row.step.phase()))
            || !seated(row.turn_owner)
            || (row.turn == rules.turn.number && row.turn_owner != rules.turn_owner)
            || !seated(row.controller)
            || row.controller_upkeeps > rules.players[usize::from(row.controller.0)].upkeeps
            || (row.firing.is_none() && row.retired != (expired || !txn.is_live(row.controller)))
            || in_flight.contains(&key) != (row.firing.is_some() && !row.retired)
        {
            return Err("resolution trigger time or retirement invariant".into());
        }
        if let Origin::Card(facts) = &row.origin {
            let source = facts.object;
            if row.emblem().is_some()
                || rules.objects.get(&source.card).is_some_and(|object| {
                    object.id.incarnation < source.incarnation
                        || (object.id == source && object.zone != facts.zone)
                })
                || rules
                    .cards
                    .get(&source.card)
                    .is_none_or(|card| card.owner != facts.owner)
                || !seated(facts.controller)
                || !seated(facts.default_controller)
                // CR 712.15: only a transforming card changes face or count.
                || (row.source_transforms > 0
                    && !txn.physical_definition(source.card)?.transforms())
                || rules.objects.get(&source.card).is_some_and(|object| {
                    object.id == source && object.transforms < row.source_transforms
                })
            {
                return Err("resolution trigger origin invariant".into());
            }
            txn.validate_fact_identity(facts)?;

            if matches!(
                row.creator_program,
                CreatorProgram::Spell { .. }
                    | CreatorProgram::PermanentCompletion
                    | CreatorProgram::SpellStatic
            ) && (facts.zone != Zone::Stack || facts.controller != row.controller)
            {
                return Err("resolution trigger spell controller invariant".into());
            }
            // CR 103.6b: a reveal row's source is the card in its revealer's
            // hand at registration, and no invocation holds its creator id.
            if row.creator_program == CreatorProgram::OpeningHand
                && (facts.zone
                    != (Zone::Hand {
                        owner: row.controller,
                    })
                    || facts.owner != row.controller
                    || row.cursor != 0
                    || !row.taken.is_empty()
                    || txn.entry(creator).is_ok())
            {
                return Err("resolution trigger opening-hand invariant".into());
            }
        } else if let Origin::Emblem(invocation) = &row.origin {
            let (grant, index) = row.emblem().ok_or("missing command-zone origin")?;
            if row.source_transforms != 0
                || row.source_key != grant.source.face()
                || txn
                    .entry(creator)
                    .is_ok_and(|entry| entry.kind != **invocation)
            {
                return Err("wrong emblem creator key".into());
            }
            txn.validate_emblem_registration(invocation, grant, index, row.controller)?;
        }
        if let Ok(entry) = txn.entry(creator)
            && (entry.source != row.source()
                || entry.controller != row.controller
                || CreatorProgram::of(txn, entry)? != row.creator_program
                // CR 707.10: a copy was never cast or activated, so paid nothing.
                || (entry.paid.is_none() && !txn.is_spell_copy(entry) && entry.copy_of.is_none())
                || !rules.resumes(creator))
        {
            return Err("resolution trigger creator invocation invariant".into());
        }
        if let Some(firing) = &row.firing
            && (firing.trigger.0 >= rules.next_trigger_id || !consumed_ids.insert(firing.trigger))
        {
            return Err("duplicate or invalid resolution trigger firing".into());
        }
        let node = txn.resolution_trigger_node(row)?;
        taken::validate_taken(txn, creator, row, node)?;
        match node {
            Node::Delayed { event, .. } if matches!(event.pattern, EventPattern::Cast { .. }) => {
                validate_cast_watch(txn, row, event)?;
            }
            Node::Delayed { event, take, .. } if event.watched_target().is_some() => {
                validate_death_watch(txn, row, (event, take))?;
            }
            Node::Delayed { event, .. } => {
                if let Some(firing) = &row.firing {
                    let (
                        TriggerOccurrenceId::Batch(event_id),
                        TriggerEventWitness::StepBegan {
                            turn,
                            owner,
                            active,
                        },
                    ) = (&firing.occurrence, &firing.witness)
                    else {
                        return Err("invalid delayed trigger occurrence".into());
                    };
                    // Replay proves the occurrence was actually committed.
                    // Check that this witness fits the registration and the
                    // turn progress recorded in the restored state.
                    if !seated(*owner)
                        || active.is_some_and(|p| p != *owner)
                        || (turn.number == row.turn && *owner != row.turn_owner)
                        || (turn.number == rules.turn.number && *owner != rules.turn_owner)
                        || turn.position() > rules.turn.position()
                        || event_id.batch >= rules.next_batch_id
                        || !row.observes_step(event, event_id, &firing.witness)
                    {
                        return Err("delayed trigger step evidence invariant".into());
                    }
                } else if !row.retired && row.step_watch_reached(event, rules)? {
                    return Err("delayed trigger already passed its matching step".into());
                }
            }
            Node::Reflexive {
                when: mtg_contracts::kir::ReflexiveWhen::Paid,
                ..
            } => {
                let (_, payment, _) = txn
                    .resolution_trigger_root(row)?
                    .reflexive_payment()
                    .ok_or("reflexive trigger without its payment")?;
                if !matches!(&row.firing,
                        Some(Firing { occurrence: TriggerOccurrenceId::Batch(event), witness: TriggerEventWitness::ResolutionPaid { player, payment: paid }, .. })
                        if event.path.is_empty() && event.batch.checked_add(1) == Some(row.first_batch)
                            && *player == row.controller && paid.pays(payment))
                {
                    return Err("reflexive trigger payment evidence invariant".into());
                }
            }
            Node::Reflexive {
                when: mtg_contracts::kir::ReflexiveWhen::Did { of },
                ..
            } => {
                let Some(Firing {
                    occurrence: TriggerOccurrenceId::Batch(event),
                    witness: TriggerEventWitness::ResolutionPerformed { movement },
                    ..
                }) = &row.firing
                else {
                    return Err("reflexive trigger is missing performed evidence".into());
                };
                use mtg_contracts::kir::{Atom, EventObjectRole, EventPattern, Ref, SetExpr, Verb};
                // CR 603.12: the producer is the step just before the
                // trigger, so its last batch is the one just before the
                // trigger's registration.
                let program = creator_program(txn, row)?;
                let verb = (of.kept_id())
                    .and_then(|id| super::kir::NamedStep::find(program, row.cursor, id))
                    .ok_or("reflexive trigger without its producer")
                    .and_then(|step| {
                        mtg_contracts::kir::performed_producer(step.node)
                            .map_err(|rejection| rejection.detail())
                    })?;
                let reached = mtg_contracts::kir::performed_movement(verb);
                if event.batch.checked_add(1) != Some(row.first_batch)
                    || movement.is_some() != reached.is_some()
                {
                    return Err("reflexive trigger performed evidence invariant".into());
                }
                // CR 608.2c, 614.6: only a move reads where its object went;
                // its result already holds only objects that arrived there.
                let Some(movement) = movement else {
                    continue;
                };
                let Verb::Move {
                    what: SetExpr::One { object },
                    ..
                } = verb
                else {
                    return Err("reflexive movement without its producer".into());
                };
                let expected = super::kir::result_zone(
                    &reached.ok_or("reflexive movement without a result zone")?,
                )?;
                let matching_subject = match object {
                    Ref::Source => movement.previous == row.card_source()?,
                    Ref::EventObject {
                        role: EventObjectRole::ZoneChangeSuccessor,
                    } if let CreatorProgram::Triggered { index } = row.creator_program => {
                        let definition = txn.face_definition(row.source_key()?)?;
                        let origin = definition
                            .triggered
                            .get(index as usize)
                            .ok_or("missing reflexive event source")?;
                        match origin.condition.event() {
                            Some(EventPattern::Dies { object })
                                if object.0.contains(&Atom::Is {
                                    object: Ref::Source,
                                }) =>
                            {
                                movement.previous.card == row.card_source()?.card
                                    && row.card_source()?.incarnation.checked_add(1)
                                        == Some(movement.previous.incarnation)
                                    && matches!(movement.from, Zone::Graveyard { .. })
                            }
                            Some(EventPattern::Enters { object, .. })
                                if object.0.contains(&Atom::Is {
                                    object: Ref::Source,
                                }) =>
                            {
                                movement.previous == row.card_source()?
                                    && movement.from == Zone::Battlefield
                            }
                            // CR 603.8: a state trigger supplies no successor.
                            None => false,
                            Some(_) => true,
                        }
                    }
                    _ => true,
                };
                if !matching_subject
                    || movement.destination != expected
                    || movement.redirect.as_ref().is_some_and(|redirect| {
                        redirect.proposed_destination != expected
                            || redirect.destination != expected
                    })
                    || movement.previous.card != movement.successor.card
                    || movement.previous.incarnation.checked_add(1)
                        != Some(movement.successor.incarnation)
                    || movement.from == movement.destination
                    || !rules.cards.contains_key(&movement.previous.card)
                    || txn.current(movement.previous).is_ok()
                    || rules
                        .objects
                        .get(&movement.successor.card)
                        .is_some_and(|current| {
                            current.id.incarnation < movement.successor.incarnation
                                || (current.id.incarnation == movement.successor.incarnation
                                    && (current.id != movement.successor
                                        || current.zone != expected))
                        })
                {
                    return Err("reflexive trigger movement evidence invariant".into());
                }
            }
            _ => return Err("invalid resolution trigger origin node".into()),
        }
    }
    Ok(())
}
