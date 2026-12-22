//! Triggered abilities owned by a resolving invocation.
//!
//! Step watchers consume committed step-beginning occurrences.
//! Turn watches observe a captured permanent dying or the next matching cast.
//! Reflexive watchers fire on the invocation's actual payment or move. A permanent
//! spell's paid alternative cost can register a step watcher against the
//! battlefield incarnation produced by resolution. An opening-hand reveal
//! registers its printed step watcher before the first turn (CR 103.6b).
//!
//! CR 400.7j, 513.2, 603.7a–e, 603.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::tokens::{TokenOrigin, TokenTemplate};
use super::*;
use history_query::{HistoryFact, HistoryId};
use mtg_contracts::kir::{
    self, DelayedEvent, EventObjectRole, EventPattern, Node, PlayerExpr, TokenPart, TokenSpec,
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

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Capture {
    /// CR 400.7: the battlefield incarnation one move of `target` produced.
    Moved {
        target: ObjectId,
        actual: MoveOutcome,
    },
    /// CR 111.1, 603.7c, 607.3: every token one creation made, each as the
    /// incarnation that entered, in creation order.
    Created { created: Vec<ObjectId> },
    /// CR 400.7j, 603.7c: a single announced permanent's actual exile.
    Exiled { exiled: Vec<ObjectId> },
    /// CR 603.7c: a legal announced target's incarnation at registration.
    Watched { watched: ObjectId },
    /// CR 603.7c, 731.3c: the original incarnations in the creator's event,
    /// several only for what a merged permanent became.
    EventObject { event_objects: Vec<ObjectId> },
    /// CR 603.7c, 608.2h: a legal stack target's facts as its creator's frame
    /// recorded them at registration; the body reads only its controller.
    Departed { facts: Box<removal::TargetFacts> },
}

impl Capture {
    fn members(&self) -> &[ObjectId] {
        match self {
            Self::Moved { actual, .. } => std::slice::from_ref(&actual.successor),
            Self::Created { created } => created.as_slice(),
            Self::Exiled { exiled } => exiled.as_slice(),
            Self::Watched { watched } => std::slice::from_ref(watched),
            Self::EventObject { event_objects } => event_objects.as_slice(),
            Self::Departed { .. } => &[],
        }
    }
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
    capture: Option<Capture>,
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
        let members = row.capture.iter().flat_map(Capture::members);
        members.map(|id| (*id, None)).chain(source)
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
                let alternate = txn.stack_definition(entry)?.alternative_spell.as_ref();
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
            } => definition.alternative_spell.as_ref(),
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
        event: &DelayedEvent,
        occurrence: &OccurrenceId,
        witness: &TriggerEventWitness,
        turn: u64,
    ) -> bool {
        let (
            Some(slot),
            EventPattern::Dies { object },
            Some(Capture::Watched { watched }),
            TriggerEventWitness::ZoneChange { member, change, .. },
        ) = (
            event.watched_target(),
            &event.pattern,
            &self.capture,
            witness,
        )
        else {
            return false;
        };
        let identity =
            |reference: &kir::Ref| (*reference == kir::Ref::Target { slot }).then_some(*watched);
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

    #[inline]
    fn resolution_trigger_producer<'a>(
        &'a self,
        row: &'a ResolutionTrigger,
        index: u32,
    ) -> Result<(&'a Instruction, &'a [TargetSpec]), String> {
        resolution_trigger_producer(self, row, index)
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

    /// CR 603.7c, 608.2h: the controller a departed captured target had.
    #[inline]
    pub(super) fn captured_controller(&self, frame: &Resolving) -> Result<PlayerId, String> {
        captured_controller(self, frame)
    }

    /// CR 603.7c, 608.2h: departed captures registered by `frame`'s
    /// resolution match the facts it still holds.
    #[inline]
    pub(super) fn validate_departed_captures(&self, frame: &Resolving) -> Result<(), String> {
        validate_departed_captures(self, frame)
    }

    #[inline]
    fn register_resolution_trigger(
        &mut self,
        frame: &Resolving,
        capture: Option<Capture>,
    ) -> Result<ResolutionTriggerKey, String> {
        register_resolution_trigger(self, frame, capture)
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

    /// CR 400.7, 608.2h: resolve the move on the bound graveyard source.
    /// The settled successor, if it entered, is available to later instructions.
    #[inline]
    pub(super) fn move_graveyard_source_to_battlefield(
        &mut self,
        frame: Resolving,
        block: u32,
    ) -> Result<(), String> {
        move_graveyard_source_to_battlefield(self, frame, block)
    }

    #[inline]
    pub(super) fn entry_move_outcome<'a>(
        entry: &StackInstance,
        outcome: &'a InstructionOutcome,
    ) -> Result<Option<&'a MoveOutcome>, String> {
        entry_move_outcome(entry, outcome)
    }

    #[inline]
    pub(super) fn execute_delayed_trigger(
        &mut self,
        frame: Resolving,
        capture_from: Option<u32>,
        capture_event_object: Option<EventObjectRole>,
        capture_target: Option<u32>,
    ) -> Result<(), String> {
        execute_delayed_trigger(
            self,
            frame,
            capture_from,
            capture_event_object,
            capture_target,
        )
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

    #[inline]
    pub(super) fn resolution_capture(&self, frame: &Resolving) -> Result<&[ObjectId], String> {
        resolution_capture(self, frame)
    }

    #[inline]
    pub(super) fn resolution_capture_members(
        &self,
        frame: &Resolving,
    ) -> Result<Vec<ObjectId>, String> {
        resolution_capture_members(self, frame)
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
    let Node::Delayed { event, .. } = txn.resolution_trigger_node(row)? else {
        return Err("expected a delayed trigger".into());
    };
    // A death-watched permanent (CR 400.7) is acted on as its next object,
    // which does not exist while the trigger waits; it shows none.
    let members = match &row.capture {
        Some(Capture::Watched { .. }) if event.watched_target().is_some() => vec![],
        Some(capture) => capture_members(txn, capture),
        None => vec![],
    };
    Ok((row.controller, row.source(), event, row.turn, members))
}

#[inline]
fn resolution_trigger_row(txn: &RulesTxn, key: ResolutionTriggerKey) -> Option<&ResolutionTrigger> {
    row_of(&txn.state.rules.resolution_triggers, key)
}
#[inline]
fn captured_controller(txn: &RulesTxn, frame: &Resolving) -> Result<PlayerId, String> {
    match capture_for(txn, frame)? {
        Capture::Departed { facts } => Ok(facts.controller()),
        _ => Err("captured controller without departed facts".into()),
    }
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
/// The creator program's instruction at `index`, whose result a capture holds.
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
fn resolution_trigger_producer<'a>(
    txn: &'a RulesTxn,
    row: &'a ResolutionTrigger,
    index: u32,
) -> Result<(&'a Instruction, &'a [TargetSpec]), String> {
    let program = creator_program(txn, row)?;
    program
        .instructions
        .get(index as usize)
        .map(|instruction| (instruction, program.targets.as_slice()))
        .filter(|_| index < row.cursor)
        .ok_or_else(|| "missing resolution trigger capture producer".into())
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
    capture: Option<Capture>,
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
        capture,
        firing: None,
        retired: false,
    };
    insert_row(txn, frame.stack_id, row)?;
    txn.check_history_capacity()?;
    Ok(key)
}
/// CR 702.109a, 702.152a: the completion the resolved spell's paid
/// alternative cost set up, read from the face it resolved as.
fn permanent_completion(
    definition: &Definition,
) -> Result<&mtg_contracts::PermanentCompletion, String> {
    definition
        .alternative_cost
        .as_ref()
        .and_then(|cost| cost.permanent_completion.as_ref())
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
        capture: Some(Capture::Moved {
            target: source_facts.object,
            actual: movement,
        }),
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
        capture: None,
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
fn move_graveyard_source_to_battlefield(
    txn: &mut RulesTxn,
    frame: Resolving,
    block: u32,
) -> Result<(), String> {
    let entry = txn.entry(frame.stack_id)?;
    let source = entry.source_id()?;
    let actual = if txn.current(source).is_ok_and(|object| {
        object.zone
            == (Zone::Graveyard {
                owner: entry.controller,
            })
    }) && !txn.state.rules.tokens.contains_key(&source.card)
    {
        let movement = txn.move_object_for(
            source,
            Zone::Battlefield,
            txn.instruction_cause(&frame, block)?,
        )?;
        Some(EventFacts {
            movement: Some(movement),
            ..Default::default()
        })
    } else {
        None
    };
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual })
}
fn front_successor(movement: &MoveOutcome) -> bool {
    movement.successor.card == movement.previous.card
        && movement.successor.face.is_front()
        && movement.previous.incarnation.checked_add(1) == Some(movement.successor.incarnation)
}

fn entry_move_outcome<'a>(
    entry: &StackInstance,
    outcome: &'a InstructionOutcome,
) -> Result<Option<&'a MoveOutcome>, String> {
    match outcome {
        InstructionOutcome::Effect { actual: None } => Ok(None),
        InstructionOutcome::Effect {
            actual:
                Some(EventFacts {
                    movement: Some(movement),
                    ..
                }),
        } if movement.previous == entry.source_id()?
            && movement.from
                == (Zone::Graveyard {
                    owner: entry.controller,
                })
            && movement.destination == Zone::Battlefield
            && movement.redirect.is_none()
            && front_successor(movement) =>
        {
            Ok(Some(movement))
        }
        _ => Err("invalid battlefield-entry movement outcome".into()),
    }
}

/// CR 400.7j, 603.7c: only the initial move can provide the object.
/// No object entered if that move was skipped or replaced.
fn captured_entry(outcome: &InstructionOutcome) -> Result<Option<&MoveOutcome>, String> {
    let outcome = match outcome {
        InstructionOutcome::Kernel { outcomes } => {
            let Some(first) = outcomes.first() else {
                return Ok(None);
            };
            first
        }
        _ => outcome,
    };
    let mut moves = outcome.moves();
    let Some(movement) = moves.next() else {
        return Ok(None);
    };
    if moves.next().is_some() {
        return Err("multiple moves for a single battlefield entry".into());
    }
    if movement.destination != Zone::Battlefield || movement.redirect.is_some() {
        return Ok(None);
    }
    if !front_successor(movement) {
        return Err("invalid battlefield-entry movement outcome".into());
    }
    Ok(Some(movement))
}
fn execute_delayed_trigger(
    txn: &mut RulesTxn,
    frame: Resolving,
    capture_from: Option<u32>,
    capture_event_object: Option<EventObjectRole>,
    capture_target: Option<u32>,
) -> Result<(), String> {
    if let Some(slot) = capture_target {
        // CR 608.2b, 603.7c: registration uses the legal announced
        // identity even when a replacement prevented the preceding damage.
        if let Some(&watched) = txn.legal_kernel_object_targets(&frame, &[slot])?.first()
            && txn.is_battlefield_object(watched)
        {
            txn.register_resolution_trigger(&frame, Some(Capture::Watched { watched }))?;
        } else if frame.legal_targets.get(slot as usize) == Some(&true)
            && let Some(facts) = frame.target_facts.get(slot as usize).cloned().flatten()
        {
            // CR 603.7c, 608.2h: a stack target, read later only as the
            // controller it last had. Accepted gap: a spell whose control
            // changes after registration keeps the controller captured here.
            let facts = Box::new(facts);
            txn.register_resolution_trigger(&frame, Some(Capture::Departed { facts }))?;
        }
    } else if let Some(role) = capture_event_object {
        let event_objects = txn
            .entry(frame.stack_id)?
            .kind
            .event_binding()?
            .captured_objects_at_match(role);
        if event_objects.is_empty() {
            return Err("missing delayed capture event object".into());
        }
        txn.register_resolution_trigger(&frame, Some(Capture::EventObject { event_objects }))?;
    } else if let Some(producer) = capture_from {
        let outcome = frame
            .outcomes
            .get(producer as usize)
            .ok_or("missing delayed capture outcome")?;
        let entry = txn.entry(frame.stack_id)?;
        let program = txn.program_for(entry)?;
        let instruction = program
            .instructions
            .get(producer as usize)
            .ok_or("missing delayed capture instruction")?;
        let capture = if let Some((path, recipe)) = instruction.controller_creation() {
            // CR 111.1, 603.7c: capture every actual creation, even tokens
            // already gone. Later steps in the group may install effects.
            let outcomes = match outcome {
                InstructionOutcome::Kernel { outcomes } => outcomes.as_slice(),
                _ => std::slice::from_ref(outcome),
            };
            let mut created = Vec::new();
            for outcome in outcomes {
                if let InstructionOutcome::Effect {
                    actual: Some(actual),
                } = outcome
                    && let Some(creation) = created_by(actual)
                {
                    if creation.controller != entry.controller {
                        return Err("invalid delayed capture controller".into());
                    }
                    created.extend_from_slice(&creation.objects);
                }
            }
            let origin = TokenOrigin {
                stack_id: frame.stack_id,
                key: entry.program_key()?,
                instruction: producer,
                path: path.to_vec(),
            };
            if !created_members_match(
                txn,
                &origin,
                entry.source_id()?,
                entry.controller,
                recipe,
                &created,
            ) {
                return Err("invalid delayed capture creation".into());
            }
            (path.is_empty() || !created.is_empty()).then_some(Capture::Created { created })
        } else if instruction.battlefield_exile_set(&program.targets) {
            // CR 400.7j, 603.7c, 608.2f: every actual battlefield-to-exile
            // successor of the producer, none, one or many, matching its
            // committed exile receipts.
            let mut exiled = Vec::new();
            exiled_members(outcome, &mut exiled);
            let mut recorded = recorded_exile(
                txn,
                frame.stack_id,
                producer,
                entry.source_id()?,
                instruction.source_block(),
                txn.state.rules.turn.number,
                txn.state.rules.next_batch_id,
            )?;
            let mut sorted = exiled.clone();
            sorted.sort();
            recorded.sort();
            if sorted != recorded {
                return Err("delayed capture differs from committed exile".into());
            }
            Some(Capture::Exiled { exiled })
        } else {
            let landed = if instruction.is_entry_effect_move() {
                RulesTxn::entry_move_outcome(entry, outcome)?
            } else {
                captured_entry(outcome)?
            };
            landed.map(|actual| Capture::Moved {
                target: actual.previous,
                actual: actual.clone(),
            })
        };
        if capture.is_some() {
            txn.register_resolution_trigger(&frame, capture)?;
        }
    } else {
        txn.register_resolution_trigger(&frame, None)?;
    }
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}

/// CR 400.7j, 614.6: each successor a battlefield departure left in
/// exile, wherever the outcome tree records it.
fn exiled_members(outcome: &InstructionOutcome, out: &mut Vec<ObjectId>) {
    let mut push = |movement: &MoveOutcome| {
        if movement.from == Zone::Battlefield && movement.destination == Zone::Exile {
            out.extend(movement.landed());
        }
    };
    match outcome {
        InstructionOutcome::Moved { movement } => push(movement),
        InstructionOutcome::SetMoved { movements } => movements.iter().for_each(push),
        InstructionOutcome::Kernel { outcomes } => {
            for outcome in outcomes {
                exiled_members(outcome, out);
            }
        }
        _ => {}
    }
}

/// CR 400.7j, 603.7c: authenticate membership by the producer's committed
/// departures, including an empty result, without depending on trace output.
fn recorded_exile(
    txn: &RulesTxn,
    creator: StackId,
    producer: u32,
    source: ObjectId,
    block: u32,
    turn: u64,
    before_batch: u64,
) -> Result<Vec<ObjectId>, String> {
    let mut found = Vec::new();
    for record in txn.state.rules.history.records.iter().rev() {
        if record.turn < turn {
            break;
        }
        let HistoryFact::Moved {
            exiling_instruction: Some(receipt),
            ..
        } = &record.fact
        else {
            continue;
        };
        if receipt.stack_id != creator || receipt.cursor != producer {
            continue;
        }
        if receipt.source != source
            || receipt.source_block != block
            || record.turn != turn
            || !matches!(&record.id, HistoryId::Actual(id) if id.occurrence.batch < before_batch)
        {
            return Err("invalid committed exile origin".into());
        }
        found.extend_from_slice(&receipt.successors);
    }
    Ok(found)
}

/// CR 400.7j, 603.7c: every captured member is a live exile incarnation,
/// and the set is exactly the producer's committed exile receipts.
fn validate_exile_capture(
    txn: &RulesTxn,
    creator: StackId,
    row: &ResolutionTrigger,
    index: u32,
    source_block: u32,
) -> Result<(), String> {
    let Some(Capture::Exiled { exiled }) = &row.capture else {
        return Err("resolution trigger lacks an exile capture".into());
    };
    for id in exiled {
        if id.incarnation == 0
            || !id.face.is_front()
            || txn
                .physical_definition(id.card)
                .ok()
                .and_then(|card| card.face(id.face))
                .is_none()
            || txn
                .state
                .rules
                .objects
                .get(&id.card)
                .is_some_and(|current| {
                    current.id.incarnation < id.incarnation
                        || (current.id.incarnation == id.incarnation && current.zone != Zone::Exile)
                })
        {
            return Err("resolution trigger exiled incarnation invariant".into());
        }
    }
    // CR 603.7a-b: the next end step is in the creating turn or the next.
    // A retired watch can outlive the ledger's two-turn horizon; the
    // accepted-input replay still proves its original committed movement.
    if !row.retired || row.turn >= txn.state.rules.turn.number.saturating_sub(1) {
        let mut recorded = recorded_exile(
            txn,
            creator,
            index,
            row.card_source()?,
            source_block,
            row.turn,
            row.first_batch,
        )?;
        let mut sorted = exiled.clone();
        sorted.sort();
        recorded.sort();
        if sorted != recorded {
            return Err("resolution trigger committed exile invariant".into());
        }
    }
    Ok(())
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
    let key = txn.register_resolution_trigger(&frame, None)?;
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
    let key = txn.register_resolution_trigger(&frame, None)?;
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
    let observes = |row: &ResolutionTrigger, watch: &DelayedEvent| match (event, witness) {
        (TriggerOccurrenceId::Batch(id), _) => {
            row.observes_step(watch, id, witness)
                || row.observes_death(watch, id, witness, txn.state.rules.turn.number)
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
        if let Node::Delayed { event: pattern, .. } = txn.resolution_trigger_node(row)?
            && observes(row, pattern)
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
/// CR 603.7c: membership survives the departure of any captured incarnation.
fn resolution_capture<'a>(txn: &'a RulesTxn, frame: &Resolving) -> Result<&'a [ObjectId], String> {
    capture_for(txn, frame).map(Capture::members)
}

fn capture_for<'a>(txn: &'a RulesTxn, frame: &Resolving) -> Result<&'a Capture, String> {
    let StackKind::Triggered { ability, .. } = txn.entry(frame.stack_id)?.kind else {
        return Err("capture read outside a resolution-created ability".into());
    };
    ability
        .followup()
        .and_then(|key| txn.resolution_trigger_row(key))
        .and_then(|row| row.capture.as_ref())
        .ok_or_else(|| "missing resolution trigger capture".into())
}

fn resolution_capture_members(txn: &RulesTxn, frame: &Resolving) -> Result<Vec<ObjectId>, String> {
    Ok(capture_members(txn, capture_for(txn, frame)?))
}

/// CR 400.7, 712.15, 702.26b, 603.7c: changing zones makes a new object;
/// transforming keeps the incarnation. The captured objects still where the
/// trigger expects them, as their current face, for resolving and for the
/// waiting row alike.
fn capture_members(txn: &RulesTxn, capture: &Capture) -> Vec<ObjectId> {
    capture
        .members()
        .iter()
        .filter_map(|member| {
            let current = txn.state.rules.objects.get(&member.card)?;
            let present = match capture {
                Capture::Exiled { .. } => current.zone == Zone::Exile,
                // CR 400.7, 702.88a: the card a rebound static exiled.
                Capture::Moved { actual, .. } if actual.destination == Zone::Exile => {
                    current.zone == Zone::Exile
                }
                // CR 400.7e, 603.7c: the captured successor card, still the
                // graveyard incarnation the trigger saw.
                Capture::EventObject { .. } if matches!(current.zone, Zone::Graveyard { .. }) => {
                    true
                }
                _ => current.present_on_battlefield(),
            };
            (current.id.incarnation == member.incarnation && present).then_some(current.id)
        })
        .collect()
}

/// CR 111.1, 603.7c, 614.16: a member result and Capture::Created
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

fn validate_event_capture(
    txn: &RulesTxn,
    creator: StackId,
    row: &ResolutionTrigger,
    role: EventObjectRole,
) -> Result<(), String> {
    let Some(Capture::EventObject { event_objects }) = &row.capture else {
        return Err("delayed trigger is missing its event object capture".into());
    };
    // The creator's binding is available on the stack or while detached.
    // After its release, accepted-input replay proves the registration.
    if matches!(&row.origin,Origin::Emblem(invocation) if invocation.event_binding()?.captured_objects_at_match(role) != *event_objects)
        || event_objects.is_empty()
        || event_objects.iter().any(|object| {
            !txn.state.rules.cards.contains_key(&object.card)
                || !valid_capture_incarnation(txn, *object)
        })
        || txn.entry(creator).is_ok_and(|entry| {
            entry
                .kind
                .event_binding()
                .ok()
                .map(|binding| binding.captured_objects_at_match(role))
                .as_ref()
                != Some(event_objects)
        })
    {
        return Err("delayed event object capture invariant".into());
    }
    Ok(())
}

/// CR 603.7c: a captured target is the bound target while the creator is
/// on the stack.
fn validate_target_capture(
    txn: &RulesTxn,
    creator: StackId,
    row: &ResolutionTrigger,
    slot: u32,
) -> Result<(), String> {
    let watched = match &row.capture {
        Some(Capture::Watched { watched }) => *watched,
        // Checked against the creator's frame while it resolves.
        Some(Capture::Departed { .. }) => return Ok(()),
        _ => return Err("delayed target capture is missing".into()),
    };
    if !valid_capture_incarnation(txn, watched)
        || txn
            .entry(creator)
            .is_ok_and(|entry| txn.bound_object_target(entry, slot as usize) != Some(&watched))
    {
        return Err("delayed target capture invariant".into());
    }
    Ok(())
}

/// CR 603.7a–b, 707.10: replay proves the first matching cast after
/// registration. Its announcement receipt lasts only while in flight.
fn validate_cast_watch(
    txn: &RulesTxn,
    row: &ResolutionTrigger,
    event: &DelayedEvent,
) -> Result<(), String> {
    if row.capture.is_some() {
        return Err("delayed cast cannot capture an object".into());
    }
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
    creator: StackId,
    row: &ResolutionTrigger,
    event: &DelayedEvent,
    slot: u32,
) -> Result<(), String> {
    let Some(Capture::Watched { watched }) = row.capture else {
        return Err("delayed watch is missing its target capture".into());
    };
    let rules = &txn.state.rules;
    let card = rules
        .cards
        .get(&watched.card)
        .ok_or("delayed watch target has no card identity")?;
    if !valid_capture_incarnation(txn, watched)
        || txn
            .entry(creator)
            .is_ok_and(|entry| txn.bound_object_target(entry, slot as usize) != Some(&watched))
    {
        return Err("delayed watch target capture invariant".into());
    }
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
            || !row.observes_death(event, occurrence, &firing.witness, row.turn)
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

fn validate_departed_captures(txn: &RulesTxn, frame: &Resolving) -> Result<(), String> {
    let Some(rows) = txn.state.rules.resolution_triggers.get(&frame.stack_id) else {
        return Ok(());
    };
    for row in rows {
        let Some(Capture::Departed { facts }) = &row.capture else {
            continue;
        };
        let Node::Delayed {
            capture_target: Some(slot),
            ..
        } = txn.resolution_trigger_node(row)?
        else {
            return Err("departed capture without a captured target".into());
        };
        if frame.legal_targets.get(*slot as usize) != Some(&true)
            || frame
                .target_facts
                .get(*slot as usize)
                .and_then(Option::as_ref)
                != Some(&**facts)
        {
            return Err("departed target capture invariant".into());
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
        let from_completion = matches!(
            row.creator_program,
            CreatorProgram::PermanentCompletion | CreatorProgram::SpellStatic
        );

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
                    || row.capture.is_some()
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
        match txn.resolution_trigger_node(row)? {
            Node::Delayed { event, .. } if matches!(event.pattern, EventPattern::Cast { .. }) => {
                validate_cast_watch(txn, row, event)?;
            }
            Node::Delayed {
                event,
                capture_from: None,
                capture_event_object: None,
                capture_target,
                ..
            } if let Some(slot) = event.watched_target() => {
                if *capture_target != Some(slot) {
                    return Err("delayed watch target capture invariant".into());
                }
                validate_death_watch(txn, creator, row, event, slot)?;
            }
            Node::Delayed {
                capture_from: None,
                capture_event_object: None,
                capture_target: Some(slot),
                ..
            } => validate_target_capture(txn, creator, row, *slot)?,
            Node::Delayed {
                event,
                capture_from,
                capture_event_object,
                ..
            } => {
                // CR 111.1, 603.7c: the instruction whose result was captured.
                let producer = capture_from
                    .map(|index| txn.resolution_trigger_producer(row, index))
                    .transpose()?;
                if let Some(role) = capture_event_object {
                    validate_event_capture(txn, creator, row, *role)?;
                } else if let Some((index, (instruction, targets))) = capture_from.zip(producer)
                    && instruction.battlefield_exile_set(targets)
                {
                    validate_exile_capture(txn, creator, row, index, instruction.source_block())?;
                } else if matches!(
                    row.capture,
                    Some(
                        Capture::Exiled { .. }
                            | Capture::Watched { .. }
                            | Capture::EventObject { .. }
                    )
                ) {
                    return Err("resolution trigger has no capture producer".into());
                } else if let Some(Capture::Created { created }) = &row.capture {
                    let source = row.card_source()?;
                    // CR 603.7e: tokens carry the key of their creator's
                    // source.
                    let key = row.source_key()?;
                    let holds = capture_from
                        .zip(
                            producer.and_then(|(instruction, _)| instruction.controller_creation()),
                        )
                        .is_some_and(|(instruction, (path, recipe))| {
                            created_members_match(
                                txn,
                                &TokenOrigin {
                                    stack_id: creator,
                                    key,
                                    instruction,
                                    path: path.to_vec(),
                                },
                                source,
                                row.controller,
                                recipe,
                                created,
                            )
                        });
                    if !holds {
                        return Err("resolution trigger created capture invariant".into());
                    }
                } else if let Some(Capture::Moved {
                    target,
                    actual: movement,
                }) = &row.capture
                {
                    let capture_target = *target;
                    let landed = if row.creator_program == CreatorProgram::SpellStatic {
                        Zone::Exile
                    } else {
                        Zone::Battlefield
                    };
                    let bound = if from_completion {
                        movement.from == Zone::Stack && capture_target == row.card_source()?
                    } else {
                        movement.redirect.is_none()
                            && match producer {
                                Some((i, _)) if i.is_entry_effect_move() => {
                                    capture_target == row.card_source()?
                                        && movement.from
                                            == (Zone::Graveyard {
                                                owner: row.controller,
                                            })
                                        && row
                                            .facts()
                                            .is_some_and(|facts| facts.owner == row.controller)
                                }
                                Some((i, _)) => Instruction::captures_battlefield_move(
                                    std::slice::from_ref(i),
                                    i.source_block(),
                                ),
                                None => false,
                            }
                    };
                    if !bound
                        || movement.previous != capture_target
                        || movement.destination != landed
                        || !front_successor(movement)
                        || txn
                            .physical_definition(capture_target.card)
                            .ok()
                            .and_then(|card| card.face(capture_target.face))
                            .is_none()
                        || txn.current(movement.previous).is_ok()
                        || rules
                            .objects
                            .get(&capture_target.card)
                            .is_some_and(|object| {
                                object.id.incarnation < movement.successor.incarnation
                                    || (object.id.incarnation == movement.successor.incarnation
                                        && object.zone != landed)
                            })
                    {
                        return Err("resolution trigger captured incarnation invariant".into());
                    }
                } else if from_completion || capture_from.is_some() {
                    return Err("resolution trigger lacks captured movement".into());
                }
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
                if row.capture.is_some()
                    || !matches!(&row.firing,
                        Some(Firing { occurrence: TriggerOccurrenceId::Batch(event), witness: TriggerEventWitness::ResolutionPaid { player, payment: paid }, .. })
                        if event.path.is_empty() && event.batch.checked_add(1) == Some(row.first_batch)
                            && *player == row.controller && paid.pays(payment))
                {
                    return Err("reflexive trigger payment evidence invariant".into());
                }
            }
            Node::Reflexive {
                when: mtg_contracts::kir::ReflexiveWhen::Performed { step },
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
                let Node::Seq(nodes) = txn.resolution_trigger_root(row)? else {
                    return Err("reflexive trigger without its sequence".into());
                };
                // CR 603.12: the producer is the step just before the
                // trigger, so its last batch is the one just before the
                // trigger's registration.
                let adjacent = nodes.get(*step as usize + 1).is_some_and(|node| {
                    matches!(node, Node::Reflexive {
                        when: mtg_contracts::kir::ReflexiveWhen::Performed { step: read },
                        ..
                    } if read == step)
                });
                let verb = nodes
                    .get(*step as usize)
                    .filter(|_| adjacent)
                    .ok_or("reflexive trigger without its producer")
                    .and_then(|node| {
                        mtg_contracts::kir::performed_producer(node)
                            .map_err(|rejection| rejection.detail())
                    })?;
                if row.capture.is_some()
                    || event.batch.checked_add(1) != Some(row.first_batch)
                    || movement.is_some() != matches!(verb, Verb::Move { .. })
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
                    to,
                } = verb
                else {
                    return Err("reflexive movement without its producer".into());
                };
                let expected = RulesTxn::result_zone(
                    kir::move_result_zone(to).ok_or("reflexive movement without a result zone")?,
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
