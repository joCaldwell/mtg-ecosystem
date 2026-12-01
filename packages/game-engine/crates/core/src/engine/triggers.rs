//! Event witnesses identify what happened. The trigger invocation's event
//! binding owns the captured object, its frozen facts and its seat handles.
use super::*;
use crate::query::{self, ObjectFacts, Tri};
use mtg_contracts::kir::{self, Atom, EventPattern, PlayerExpr, Pred, Ref};
use std::borrow::Cow;

mod grouping;
mod targeting;
pub(super) use targeting::TargetTriggerDraft;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TriggerId(pub u64);
pub fn is_zero(value: &u64) -> bool {
    *value == 0
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingTrigger {
    /// CR 113.7a, 712.18: the face whose ability triggered.
    #[serde(default, skip_serializing_if = "CardFace::is_front")]
    pub source_face: CardFace,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    death_controller: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_condition: Option<ConditionEvidence>,
    /// CR 601.2, 603.4: the completed spell whose entry triggered this
    /// ability, kept when its condition reads that cast.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_cast: Option<EntryCast>,
    pub id: TriggerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ObjectId>,
    pub controller: PlayerId,
    pub ability: EffectiveTriggerAbility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_facts: Option<ObjectBefore>,
    pub(super) source_handles: Vec<publish::StoredObjectHandle>,
    event: TriggerOccurrenceId,
    pub witness: TriggerEventWitness,
    pub(super) binding: EventBinding,
}
impl PendingTrigger {
    /// The pending ability's intervening-condition bindings (CR 603.4).
    fn instance(&self) -> TriggerInstance<'_> {
        TriggerInstance {
            ability: self.ability,
            source: self.source,
            face: self.source_face,
            controller: self.controller,
            source_facts: self.source_facts.as_ref(),
            witness: &self.witness,
            entry_cast: self.entry_cast,
        }
    }
    fn source_id(&self) -> Result<ObjectId, String> {
        self.source
            .ok_or_else(|| "this trigger has no object source".into())
    }

    /// CR 733.1: whether this trigger came from one of these members'
    /// occurrences; a reversed cost reverses every member of each.
    pub(super) fn caused_by_any(&self, events: &[EventId]) -> bool {
        matches!(&self.event, TriggerOccurrenceId::Batch(id)
            if events.iter().any(|event| event.occurrence == *id))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerPlacement {
    pub(super) resume: FrameLink,
    cleanup: bool,
    changed: bool,
    remaining: Vec<PlayerId>,
    before: u64,
    order: Vec<TriggerId>,
}
/// Batch occurrences and completed casts have independent identity domains.
/// The untagged batch alternative preserves the existing {batch,path} bytes;
/// cast IDs name the real SpellCast event, not an invented event-group slot.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TriggerOccurrenceId {
    Batch(OccurrenceId),
    Cast(CastOccurrenceId),
    Target(TargetOccurrenceId),
    /// CR 603.7a: one unit of a cast's mana; each carries its own delayed
    /// trigger, so the spent units are counted apart.
    ManaSpent(ManaSpentOccurrenceId),
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaSpentOccurrenceId {
    pub cast: StackId,
    pub unit: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CastOccurrenceId {
    pub cast: StackId,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetOccurrenceId {
    pub targeting: StackId,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TriggerMovement {
    Entry,
    Death,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct TriggerMember<'a> {
    source: Option<ObjectId>,
    face: CardFace,
    ability: EffectiveTriggerAbility,
    event: &'a TriggerOccurrenceId,
    subject: Option<ObjectId>,
    damage: Option<DamageId>,
    group_player: Option<PlayerId>,
}

#[derive(Default)]
struct TriggerOccurrences<'a> {
    members: BTreeSet<TriggerMember<'a>>,
    movements: BTreeSet<(
        ObjectId,
        CardFace,
        EffectiveTriggerAbility,
        ObjectId,
        TriggerMovement,
    )>,
}

/// Semantic per-turn player ledger, independent of observers and tracing:
/// successful casts, draws, life gains, attacks and departures this turn, whether
/// or not any observer was on the battlefield (CR 603.2). Original physical
/// seats never compact on departure (CR 601.2i/800.4).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnCastHistory {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub attacked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub creature_died: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub permanent_left: bool,
    #[serde(default, skip_serializing_if = "TurnCastHistory::is_zero")]
    pub hand_casts: u32,
    #[serde(default, skip_serializing_if = "TurnCastHistory::is_zero")]
    pub graveyard_casts: u32,
    #[serde(default, skip_serializing_if = "TurnCastHistory::is_zero")]
    pub graveyard_activations: u32,
    /// CR 601.2i: successfully exercised limited permissions this turn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::engine) play_permission_uses: Vec<casting::PlayPermissionUse>,
    /// Combat damage actually dealt to this seat, keyed by source incarnation.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub combat_damage_sources: BTreeSet<ObjectId>,
    #[serde(default, skip_serializing_if = "TurnCastHistory::quantity_is_zero")]
    pub life_gained: Quantity,
    #[serde(default, skip_serializing_if = "TurnCastHistory::quantity_is_zero")]
    pub life_lost: Quantity,
    /// CR 603.6a: each entry counts by its controller and resulting types.
    #[serde(default, skip_serializing_if = "TurnCastHistory::quantity_is_zero")]
    pub artifacts_entered: Quantity,
    #[serde(default, skip_serializing_if = "TurnCastHistory::quantity_is_zero")]
    pub creatures_entered: Quantity,
    #[serde(default, skip_serializing_if = "TurnCastHistory::quantity_is_zero")]
    pub nonlands_entered: Quantity,
    pub any_cast: bool,
    pub exile_cast: bool,
    pub mana_value: Quantity,
    /// CR 601.2i: each spell this player cast this turn, frozen on the stack
    /// as it became cast, in order ("your Nth [filtered] spell").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spells: Vec<ObjectBefore>,
    /// CR 121.2: cards this player drew this turn.
    #[serde(default, skip_serializing_if = "TurnCastHistory::is_zero")]
    pub draws: u32,
    /// CR 119.9: life-gain events of this player this turn.
    #[serde(default, skip_serializing_if = "TurnCastHistory::is_zero")]
    pub life_gains: u32,
    /// CR 111.2: tokens this player created this turn.
    #[serde(default, skip_serializing_if = "TurnCastHistory::is_zero")]
    pub tokens_created: u32,
    /// CR 702.29a: cards this player cycled this turn.
    #[serde(default, skip_serializing_if = "TurnCastHistory::is_zero")]
    pub cycles: u32,
}
impl TurnCastHistory {
    /// CR 500, 601.2i: the exact measurement of `fact` for `player`; the
    /// one reading shared by intervening "if" clauses and activation
    /// conditions. "A creature died" reads every seat.
    pub(super) fn measure(
        history: &[TurnCastHistory; 4],
        player: PlayerId,
        fact: mtg_contracts::kir::TurnFact,
    ) -> Result<Quantity, String> {
        use mtg_contracts::kir::TurnFact::*;
        let row = history
            .get(player.0 as usize)
            .ok_or("invalid turn history seat")?;
        let quantity = |n: u32| Quantity::from(i64::from(n));
        let spells = |keep: &dyn Fn(&Characteristics) -> bool| {
            u32::try_from(
                row.spells
                    .iter()
                    .filter(|spell| keep(&spell.characteristics))
                    .count(),
            )
            .map(quantity)
            .map_err(|_| "turn history count limit".to_string())
        };
        Ok(match fact {
            Attacked => quantity(u32::from(row.attacked)),
            CreatureDied => quantity(u32::from(history.iter().any(|seat| seat.creature_died))),
            CreatureDiedUnderYourControl => quantity(u32::from(row.creature_died)),
            PermanentLeftUnderYourControl => quantity(u32::from(row.permanent_left)),
            SpellsCast => spells(&|_| true)?,
            NoncreatureSpellsCast => spells(&|c| !c.has_type(CardKind::Creature))?,
            // CR 304.1, 307.1: a spell with either card type counts once.
            InstantOrSorcerySpellsCast => {
                spells(&|c| c.has_type(CardKind::Instant) || c.has_type(CardKind::Sorcery))?
            }
            SpellsCastFromHand => quantity(row.hand_casts),
            SpellsCastFromGraveyard => quantity(row.graveyard_casts),
            AbilitiesActivatedFromGraveyard => quantity(row.graveyard_activations),
            CardsDrawn => quantity(row.draws),
            LifeGained => row.life_gained.clone(),
            TokensCreated => quantity(row.tokens_created),
            ArtifactsEnteredUnderYourControl => row.artifacts_entered.clone(),
            CreaturesEnteredUnderYourControl => row.creatures_entered.clone(),
            NonlandPermanentsEnteredUnderYourControl => row.nonlands_entered.clone(),
            CreaturesEnteredUnderOpponentsControl => {
                let mut total = Quantity::zero();
                // CR 102.3: this is turn history, including a physical
                // opponent seat whose player has since left the game.
                for (seat, row) in history.iter().enumerate() {
                    if seat != player.0 as usize {
                        total.add(&row.creatures_entered);
                    }
                }
                total
            }
        })
    }
    fn quantity_is_zero(value: &Quantity) -> bool {
        *value == Quantity::zero()
    }
    fn is_zero(value: &u32) -> bool {
        *value == 0
    }
}
/// CR 400.7: "This ability triggers only once each turn" was used this turn
/// by this incarnation's intrinsic ability on this face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerUse {
    pub source: ObjectId,
    #[serde(default, skip_serializing_if = "CardFace::is_front")]
    pub face: CardFace,
    pub ability: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CastHistoryFacts {
    pub turn_number: u64,
    pub first_overall: bool,
    pub first_from_exile: bool,
}
testkit_fields! {
    /// Frozen CR 601.2i event facts. The caster is not the active player.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct CastOccurrence {
        pub history: CastHistoryFacts,
        pub x: Option<Quantity>,
        pub stack_id: StackId,
        pub caster: PlayerId,
        pub cast_from: Zone,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub(crate) priority_paid_exile: bool,
        pub spell: ObjectBefore,
        /// CR 603.2: the spell's count among the matching spells of the
        /// observer's turn ordinal, recorded only for such an observer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub nth: Option<u32>,
        /// CR 702.40a: number of spells already cast when this spell was cast.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub(super) turn_casts_through_event: Option<[u32; 4]>,
        /// CR 707.10c: the exact target and its handles survive removal
        /// of the original spell, and even removal of the target.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub(super) copy_target: Option<spell_copy::CopyTarget>,
        /// CR 601.2c: the permanents the spell targets as it becomes cast.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub targets: Vec<ObjectId>,
        /// Those permanents' facts as the spell became cast, recorded only
        /// for an observer whose pattern reads them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub(crate) target_facts: Vec<ObjectBefore>,
        /// CR 903.3: the caster's commanders' creature types as the spell
        /// became cast, recorded only for an observer whose pattern compares
        /// the spell with them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub(crate) comparison_types: Vec<CreatureTypeSet>,
    }
}

/// CR 205.3m, 903.3: the creature types a player's commanders have. Only a
/// creature has creature types (kindred is not an admitted card type); one
/// that is every creature type has each of them (CR 702.73a).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreatureTypeSet {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub every: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
}

impl CreatureTypeSet {
    pub(crate) fn add(&mut self, c: &Characteristics) {
        if !c.has_type(CardKind::Creature) {
            return;
        }
        self.every |= c.all_creature_types;
        for subtype in c.subtypes.iter().filter(|s| kir::is_creature_subtype(s)) {
            if let Err(at) = self.types.binary_search(subtype) {
                self.types.insert(at, subtype.clone());
            }
        }
    }
    /// Whether the object shares at least one creature type with the set.
    pub(crate) fn shared_by(&self, c: &Characteristics) -> bool {
        let mut own = CreatureTypeSet::default();
        own.add(c);
        (own.every && (self.every || !self.types.is_empty()))
            || (self.every && !own.types.is_empty())
            || own
                .types
                .iter()
                .any(|t| self.types.binary_search(t).is_ok())
    }
    fn valid(&self) -> bool {
        self.types.windows(2).all(|pair| pair[0] < pair[1])
            && self.types.iter().all(|t| kir::is_creature_subtype(t))
    }
}

/// CR 106.6, 903.3: whether a mana-spent trigger's spell predicate holds of
/// the cast spell. Set comparisons read the witness; every other
/// atom reads the spell's frozen facts on the stack (CR 601.2i).
fn spent_on(spell: &Pred, cast: &CastOccurrence, you: PlayerId) -> bool {
    let facts = Frozen {
        facts: &cast.spell,
        token: false,
        live: true,
    };
    let identity = |_: &Ref| None;
    let mut comparisons = cast.comparison_types.iter();
    spell.0.iter().all(|atom| match atom {
        Atom::SharesCreatureTypeWith { .. } => comparisons
            .next()
            .is_some_and(|types| types.shared_by(&cast.spell.characteristics)),
        atom => holds(
            &Pred(vec![atom.clone()]),
            Some(&facts),
            you,
            cast.spell.object,
            &identity,
        ),
    })
}

/// CR 603.7e: the producer a unit's delayed trigger names.
pub(crate) fn mana_origin(object: ObjectId) -> mtg_contracts::ManaOrigin {
    mtg_contracts::ManaOrigin {
        card: object.card.0,
        incarnation: object.incarnation,
        face: object.face,
    }
}

/// Whether some pool holds a unit whose delayed trigger names `object`.
pub(crate) fn pools_mana_from(rules: &state::RulesTables, object: ObjectId) -> bool {
    let origin = mana_origin(object);
    rules.players.iter().any(|p| {
        p.restricted_mana.iter().any(|unit| {
            unit.restriction
                .spend_trigger()
                .is_some_and(|(_, o)| o == origin)
        })
    })
}

/// CR 106.4: emptied mana takes its delayed triggers with it.
pub(crate) fn forget_spent_origins(rules: &mut state::RulesTables) {
    let mut ledger = std::mem::take(&mut rules.mana_origin_facts);
    ledger.retain(|fact| pools_mana_from(rules, fact.object));
    rules.mana_origin_facts = ledger;
}

fn type_comparison_sets(spell: &Pred) -> impl Iterator<Item = &kir::SetExpr> {
    spell.0.iter().filter_map(|atom| match atom {
        Atom::SharesCreatureTypeWith { set } => Some(set),
        _ => None,
    })
}
/// The occurrence's player and object facts as the ability triggered.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventBinding {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) player: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) object: Option<Box<ObjectBefore>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) amount: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) last_known: Option<Box<ObjectBefore>>,
    /// Per-seat handles for a public event object used by the resolving body.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) object_handles: Vec<publish::StoredObjectHandle>,
}

impl EventBinding {
    /// CR 603.2, 608.2h: the player an event reference in `role` names: the
    /// controller recorded with the event object as the event occurred
    /// ("whenever a creature an opponent controls enters, that player ..."),
    /// or else the occurrence's own player.
    pub(super) fn role_player(&self, role: kir::EventPlayerRole) -> Option<PlayerId> {
        match role {
            kir::EventPlayerRole::ControllerOfEventObject => {
                self.object.as_deref().map(|object| object.controller)
            }
            _ => self.player,
        }
    }

    pub(super) fn reads_departure(
        &self,
        witness: &TriggerEventWitness,
        facts: &ObjectBefore,
    ) -> bool {
        !witness.looks_back()
            && self.object.as_ref().is_some_and(|object| {
                object.object == facts.object && object.zone == Zone::Battlefield
            })
    }

    pub(super) fn refresh(&mut self, witness: &TriggerEventWitness, facts: &ObjectBefore) {
        if self.reads_departure(witness, facts) {
            self.last_known = Some(Box::new(facts.clone()));
        }
    }

    fn validate(&self, game: &RulesTxn, witness: &TriggerEventWitness) -> Result<(), String> {
        let expected = witness.binding_subject();
        if self.player != witness.binding_player()
            || self.amount.as_ref() != witness.event_amount()
            || self.object.as_ref().map(|facts| facts.object) != expected
            || self
                .player
                .is_some_and(|player| !game.state.rules.original_seating.contains(&player))
        {
            return Err("invalid triggered event binding".into());
        }
        if let Some(facts) = &self.object {
            game.validate_fact_identity(facts)?;
            if (witness.looks_back() && facts.zone != Zone::Battlefield)
                || game
                    .state
                    .rules
                    .cards
                    .get(&facts.object.card)
                    .is_none_or(|card| card.owner != facts.owner)
            {
                return Err("invalid triggered event object facts".into());
            }
        }
        if let Some(facts) = &self.last_known {
            if self.object.as_ref().is_none_or(|original| {
                original.object != facts.object || original.zone != Zone::Battlefield
            }) || facts.zone != Zone::Battlefield
                || witness.looks_back()
            {
                return Err("invalid event object last-known facts".into());
            }
            game.validate_fact_identity(facts)?;
        }
        if !self.object_handles.is_empty()
            && (self.object_handles.len() != 4
                || self.object.as_ref().is_none_or(|facts| {
                    Some(facts.object) != witness.subject()
                        || facts.zone != Zone::Battlefield
                        || !game
                            .state
                            .rules
                            .original_seating
                            .contains(&facts.controller)
                        || !game
                            .state
                            .rules
                            .original_seating
                            .contains(&facts.default_controller)
                }))
        {
            return Err("invalid event object handles".into());
        }
        Ok(())
    }
}

/// Actual trigger-event evidence, independent of whether the event has an object.
/// Source/controller facts are frozen separately at collection (CR 603.3a).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum TriggerEventWitness {
    /// CR 603.2c: the qualifying members of one committed group, in actual order.
    Grouped {
        player: Option<PlayerId>,
        members: Vec<GroupMember>,
    },
    /// CR 122.6–7: settled balances and the holder's appearance after the change.
    CounterChanged {
        member: EventId,
        change: Box<CounterChange>,
        holder: Box<ObjectBefore>,
    },
    /// CR 122.6, 714.2b: actual count change on the same incarnation.
    LorePlaced {
        member: EventId,
        change: Box<CounterChange>,
    },
    /// CR 603.6a, 603.10: an entry whose pattern read the entering
    /// permanent's characteristics, with the facts it was matched on.
    Entered {
        movement: Option<MoveOutcome>,
        entrant: Box<ObjectBefore>,
    },
    /// Immutable damage-time facts, independent of departure-refreshed source
    /// LKI. The transaction identifies the original frozen damage group.
    DamageDealt {
        kind: DamageKind,
        transaction: DamageTransactionId,
        damage: Box<ActualDamage>,
        /// CR 109.2/603.10: creature filters inspect the exact permanent at
        /// the damage event, separately from assigned damage-source LKI.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_source: Option<Box<ObjectBefore>>,
    },
    CreatureAttacked {
        attacker: Box<ObjectBefore>,
        defender_player_id: PlayerId,
        /// CR 506.5: the only creature declared as an attacker.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        alone: bool,
        /// CR 702.149a: another creature of greater power was declared too.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        outpowered: bool,
        /// CR 702.105a: the defender had the most life or tied for most
        /// life among the players in the game.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        most_life: bool,
    },
    PlayerAttacked {
        attacker: PlayerId,
        defender: PlayerId,
    },
    AttackDeclared {
        player: PlayerId,
        attackers: Vec<ObjectBefore>,
    },
    AttackerUnblocked {
        attacker: Box<ObjectBefore>,
        defender: PlayerId,
        controller_at_match: PlayerId,
    },
    BecameTarget {
        target: Box<ObjectBefore>,
        target_controller_live: bool,
        actor: PlayerId,
        is_spell: bool,
        controller_at_match: PlayerId,
    },
    CardDrawn {
        player: PlayerId,
        controller_at_match: PlayerId,
        /// The draw's count this turn, recorded for a turn-ordinal observer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        nth: Option<u32>,
    },
    /// CR 119.9: one source's positive life gain for one player.
    LifeGained {
        player: PlayerId,
        amount: Quantity,
        controller_at_match: PlayerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        nth: Option<u32>,
    },
    /// CR 701.9a: a completed discard from hand to graveyard.
    Discarded {
        player: PlayerId,
        movement: MoveOutcome,
        controller_at_match: PlayerId,
        /// CR 702.29a, 702.29f: discarded to pay its own cycling or
        /// typecycling cost.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cycled: bool,
        /// CR 603.10: the discarded card where it was put, retained only
        /// when the pattern read its characteristics.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<Box<ObjectBefore>>,
        /// The cycle's count this turn, recorded for a turn-ordinal observer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        nth: Option<u32>,
    },
    /// CR 509.3a: a declared blocker, as it was before the declaration.
    Blocked {
        blocker: Box<ObjectBefore>,
        controller_at_match: PlayerId,
    },
    /// CR 509.3c: an attacker that became blocked, as it was before.
    BecameBlocked {
        attacker: Box<ObjectBefore>,
        controller_at_match: PlayerId,
        /// CR 506.2, 702.130a: the player it was attacking.
        defender: PlayerId,
    },
    /// CR 509.3b, 509.3f: one declared blocking pair, both as they were
    /// before the declaration, observed from the blocker's side.
    BlockedCreature {
        blocker: Box<ObjectBefore>,
        attacker: Box<ObjectBefore>,
        controller_at_match: PlayerId,
    },
    /// CR 509.3d, 509.3f: the same pair observed from the attacker's side.
    BlockedByCreature {
        attacker: Box<ObjectBefore>,
        blocker: Box<ObjectBefore>,
        controller_at_match: PlayerId,
    },
    /// CR 120.3, 603.2c: a permanent dealt positive damage by one
    /// simultaneous damage event, as it was when the damage was dealt.
    PermanentDamaged {
        kind: DamageKind,
        recipient: Box<ObjectBefore>,
        controller_at_match: PlayerId,
        /// CR 120.3, 603.2c: the total damage this event dealt to it.
        amount: Quantity,
    },
    /// CR 701.21a, 603.10a: a sacrificed permanent, with its battlefield
    /// facts immediately before the move.
    Sacrificed {
        player: PlayerId,
        object: Box<ObjectBefore>,
        controller_at_match: PlayerId,
    },
    SpellCast {
        cast: Box<CastOccurrence>,
    },
    ZoneChange {
        member: EventId,
        change: MoveOutcome,
    },
    TokenEntered {
        object: ObjectId,
    },
    Tapped {
        object: ObjectId,
        controller: PlayerId,
    },
    /// CR 702.37e, 708.8: the source was turned face up under `controller`.
    TurnedFaceUp {
        object: ObjectId,
        controller: PlayerId,
    },
    PermanentLeftGame {
        object: ObjectId,
        owner: PlayerId,
    },
    ResolutionPaid {
        player: PlayerId,
        cost: ManaCost,
    },
    ResolutionMoved {
        movement: MoveOutcome,
    },
    StepBegan {
        turn: TurnState,
        owner: PlayerId,
        active: Option<PlayerId>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupMember {
    pub id: EventId,
    pub witness: TriggerEventWitness,
}
/// Multiple witness views can describe one committed occurrence (CR 603.2c).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum WitnessMember {
    Actual(EventId),
    BlockPair {
        blocker: ObjectId,
        attacker: ObjectId,
    },
}

struct ActualTriggerContext<'a> {
    prior: &'a RulesTxn,
    members: &'a [Actual],
    all: &'a [Vec<Actual>],
    member: Option<WitnessMember>,
    seen: &'a mut BTreeSet<(WitnessMember, ObjectId, EffectiveTriggerAbility)>,
}

impl TriggerEventWitness {
    fn committed_member(&self, members: &[Actual]) -> Option<WitnessMember> {
        match self {
            Self::CounterChanged { member, change, .. } | Self::LorePlaced { member, change } => {
                Some(WitnessMember::Actual(
                    change.with_entry.as_ref().unwrap_or(member).clone(),
                ))
            }
            Self::ZoneChange { member, .. } => Some(WitnessMember::Actual(member.clone())),
            Self::Sacrificed { object, .. } => members
                .iter()
                .find(|member| {
                    matches!(
                        member.facet(FacetKind::ZoneAction),
                        Some(Facet::ZoneAction(ZoneAction::Sacrifice { .. }))
                    ) && member
                        .departure()
                        .is_some_and(|(prior, _)| prior.object == object.object)
                })
                .map(|member| WitnessMember::Actual(member.id.clone())),
            Self::Discarded { movement, .. } => members
                .iter()
                .find(|member| member.zone_change() == Some(movement))
                .map(|member| WitnessMember::Actual(member.id.clone())),
            Self::DamageDealt { damage, .. } => members
                .iter()
                .find(|member| matches!(member.facet(FacetKind::Damage), Some(Facet::Damage { hit, .. }) if hit.id == damage.id))
                .map(|member| WitnessMember::Actual(member.id.clone())),
            Self::TokenEntered { object } => members
                .iter()
                .find(|member| member.entrant() == Some(*object))
                .map(|member| WitnessMember::Actual(member.id.clone())),
            Self::BlockedCreature {
                blocker, attacker, ..
            }
            | Self::BlockedByCreature {
                blocker, attacker, ..
            } => Some(WitnessMember::BlockPair {
                blocker: blocker.object,
                attacker: attacker.object,
            }),
            _ => None,
        }
    }

    pub fn subject(&self) -> Option<ObjectId> {
        match self {
            Self::CounterChanged { holder, .. } => Some(holder.object),
            Self::Entered { entrant, .. } => Some(entrant.object),
            Self::BecameTarget { target, .. } => Some(target.object),
            Self::ZoneChange { change: m, .. } => Some(if m.destination == Zone::Battlefield {
                m.successor
            } else {
                m.previous
            }),
            Self::LorePlaced { change, .. } => match change.holder {
                CounterHolder::Permanent { object, .. } => Some(object),
                CounterHolder::Player { .. } => None,
            },
            Self::TokenEntered { object }
            | Self::Tapped { object, .. }
            | Self::TurnedFaceUp { object, .. }
            | Self::PermanentLeftGame { object, .. } => Some(*object),
            Self::CreatureAttacked { attacker, .. } | Self::AttackerUnblocked { attacker, .. } => {
                Some(attacker.object)
            }
            Self::DamageDealt { damage, .. } => Some(damage.source.object),
            Self::Sacrificed { object, .. } => Some(object.object),
            // CR 509.3b, 509.3d: a pair's subject is the other creature,
            // so each pair is a distinct occurrence member for the source.
            Self::Blocked { blocker: o, .. }
            | Self::BecameBlocked { attacker: o, .. }
            | Self::BlockedCreature { attacker: o, .. }
            | Self::BlockedByCreature { blocker: o, .. }
            | Self::PermanentDamaged { recipient: o, .. } => Some(o.object),
            Self::Discarded { movement, .. } => Some(movement.previous),
            Self::LifeGained { .. }
            | Self::Grouped { .. }
            | Self::PlayerAttacked { .. }
            | Self::AttackDeclared { .. }
            | Self::StepBegan { .. }
            | Self::SpellCast { .. }
            | Self::CardDrawn { .. }
            | Self::ResolutionPaid { .. }
            | Self::ResolutionMoved { .. } => None,
        }
    }
    fn binding_subject(&self) -> Option<ObjectId> {
        match self {
            Self::SpellCast { cast } => Some(cast.spell.object),
            Self::Discarded { movement, .. } => Some(movement.successor),
            Self::ZoneChange { change, .. } if !self.looks_back() => Some(change.successor),
            _ => self.subject(),
        }
    }

    fn bound_facts(&self) -> Option<&ObjectBefore> {
        match self {
            Self::CounterChanged { holder, .. } => Some(holder),
            Self::Entered { entrant, .. } => Some(entrant),
            Self::CreatureAttacked { attacker, .. }
            | Self::AttackerUnblocked { attacker, .. }
            | Self::BecameBlocked { attacker, .. }
            | Self::BlockedCreature { attacker, .. } => Some(attacker),
            Self::Blocked { blocker, .. } | Self::BlockedByCreature { blocker, .. } => {
                Some(blocker)
            }
            Self::BecameTarget { target, .. } => Some(target),
            Self::PermanentDamaged { recipient, .. } => Some(recipient),
            Self::Sacrificed { object, .. } => Some(object),
            Self::SpellCast { cast } => Some(&cast.spell),
            Self::DamageDealt {
                damage,
                match_source,
                ..
            } => Some(match_source.as_deref().unwrap_or(&damage.source)),
            _ => None,
        }
    }

    fn binding_player(&self) -> Option<PlayerId> {
        match self {
            Self::Grouped { player, .. } => *player,
            Self::DamageDealt { damage, .. } => match damage.recipient {
                DamageRecipient::Player { player } => Some(player),
                DamageRecipient::Permanent { .. } => None,
            },
            _ => self.event_player(),
        }
    }

    /// CR 603.2, 608.2h: the number the event carried ("that much").
    pub(super) fn event_amount(&self) -> Option<&Quantity> {
        match self {
            Self::DamageDealt { damage, .. } => Some(&damage.amount),
            Self::PermanentDamaged { amount, .. } | Self::LifeGained { amount, .. } => Some(amount),
            _ => None,
        }
    }

    pub(super) fn event_player(&self) -> Option<PlayerId> {
        match self {
            Self::StepBegan { active, .. } => *active,
            Self::CardDrawn { player, .. }
            | Self::LifeGained { player, .. }
            | Self::Discarded { player, .. }
            | Self::Sacrificed { player, .. } => Some(*player),
            // CR 508.5: the defending player for this attack occurrence.
            Self::CreatureAttacked {
                defender_player_id, ..
            } => Some(*defender_player_id),
            Self::AttackerUnblocked { defender, .. } | Self::BecameBlocked { defender, .. } => {
                Some(*defender)
            }
            Self::PlayerAttacked { attacker, .. } => Some(*attacker),
            Self::SpellCast { cast } => Some(cast.caster),
            _ => None,
        }
    }
    /// CR 603.10a: leaves-the-battlefield events look back in time.
    fn looks_back(&self) -> bool {
        self.leaves() || matches!(self, Self::Sacrificed { .. })
    }
    /// CR 603.6c: a zone change or a phased-in permanent leaving the game.
    fn leaves(&self) -> bool {
        matches!(self, Self::PermanentLeftGame { .. })
            || matches!(self, Self::ZoneChange { change: m, .. } if m.from == Zone::Battlefield && m.destination != Zone::Battlefield)
    }
    fn dies(&self) -> bool {
        matches!(self, Self::ZoneChange { change: m, .. } if m.from == Zone::Battlefield && matches!(m.destination, Zone::Graveyard { .. }))
    }
    fn enters(&self) -> bool {
        matches!(self, Self::TokenEntered { .. } | Self::Entered { .. })
            || matches!(self, Self::ZoneChange { change: m, .. } if m.destination == Zone::Battlefield && m.from != Zone::Battlefield)
    }
}
/// CR 603.10: the facts an event froze for its object, read as the object
/// was at that moment: the entering permanent, the declared attacker, the
/// cast spell or the damage source's battlefield appearance.
pub(super) struct Frozen<'a> {
    pub(super) facts: &'a ObjectBefore,
    pub(super) token: bool,
    pub(super) live: bool,
}

impl ObjectFacts for Frozen<'_> {
    fn zone(&self) -> Zone {
        self.facts.zone
    }
    fn owner(&self) -> Option<PlayerId> {
        Some(self.facts.owner)
    }
    fn controller(&self) -> PlayerId {
        self.facts.controller
    }
    fn phased_out(&self) -> bool {
        false
    }
    fn tapped(&self) -> bool {
        self.facts.tapped
    }
    fn is_token(&self) -> bool {
        self.token
    }
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn has_keyword(&self, keyword: KeywordAbility) -> Tri {
        self.facts.keywords.contains(&keyword).into()
    }
    fn controller_is_live(&self) -> Tri {
        self.live.into()
    }
    fn attacking(&self) -> Tri {
        Tri::Unknown
    }
    fn blocking(&self) -> Tri {
        Tri::Unknown
    }
}

/// CR 603.2: whether an event's object `subject` satisfies an event
/// predicate for an ability controlled by `you`. `identity` resolves the
/// source and its host; `facts` are the object's facts at the event, absent
/// when only identity is compared.
pub(super) fn holds<F: ObjectFacts>(
    pred: &Pred,
    facts: Option<&F>,
    you: PlayerId,
    subject: ObjectId,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    pred.0.iter().all(|atom| match atom {
        Atom::Is { object } => identity(object) == Some(subject),
        Atom::IsNot { object } => identity(object) != Some(subject),
        Atom::AnyOf { alternatives } => alternatives
            .iter()
            .any(|p| holds(p, facts, you, subject, identity)),
        _ => facts.is_some_and(|f| query::matches_atom(f, you, atom) == Tri::Yes),
    })
}

/// The identity atoms alone: what a snapshot can recheck for an event that
/// retained no facts for its object.
fn identity_holds(
    pred: &Pred,
    subject: ObjectId,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    pred.0.iter().all(|atom| match atom {
        Atom::Is { object } => identity(object) == Some(subject),
        Atom::IsNot { object } => identity(object) != Some(subject),
        Atom::AnyOf { alternatives } => alternatives
            .iter()
            .any(|p| identity_holds(p, subject, identity)),
        _ => true,
    })
}

/// CR 109.5, 102.3, 800.4j: whether the event's player is in an event
/// player expression. Each player also matches a turn without an active
/// player; "you" and "an opponent" need that player.
fn player_in(expr: &PlayerExpr, player: Option<PlayerId>, you: PlayerId) -> bool {
    match expr {
        PlayerExpr::EachPlayer => true,
        PlayerExpr::EachOpponent => player.is_some_and(|p| p != you),
        PlayerExpr::Is {
            who: Ref::Controller { .. },
        } => player == Some(you),
        _ => false,
    }
}

/// CR 508.3c–d: evaluate the whole declaration, independently of how many
/// separate attackers also cause ordinary attack triggers.
fn attack_declaration_holds<'a>(
    pattern: &EventPattern,
    witness: &'a TriggerEventWitness,
    you: PlayerId,
    facts: impl Fn(&'a ObjectBefore, &Pred) -> bool,
) -> bool {
    let EventPattern::AttackDeclaration {
        player,
        attackers: pred,
        cmp,
        count,
    } = pattern
    else {
        return false;
    };
    let TriggerEventWitness::AttackDeclared {
        player: active,
        attackers,
    } = witness
    else {
        return false;
    };
    if !player_in(player, Some(*active), you) {
        return false;
    }
    let matches = attackers
        .iter()
        .filter(|attacker| facts(attacker, pred))
        .count();
    match cmp {
        mtg_contracts::kir::Cmp::AtLeast => matches >= *count as usize,
        mtg_contracts::kir::Cmp::Exactly => matches == *count as usize,
        mtg_contracts::kir::Cmp::AtMost => false,
    }
}

/// CR 603.2: an ordinal pattern's witness records the count it matched at,
/// and only such a witness does. Replay proves the count itself.
fn ordinal_evidence(pattern: &EventPattern, nth: Option<u32>) -> bool {
    pattern.nth().map(|ordinal| ordinal.nth) == nth
}

fn step_matches(step: BeginningStep, turn: &TurnState) -> bool {
    matches!(
        (step, turn.step),
        (BeginningStep::Upkeep, TurnStep::Upkeep)
            | (BeginningStep::Draw, TurnStep::Draw)
            | (BeginningStep::PrecombatMain, TurnStep::PrecombatMain)
            | (BeginningStep::End, TurnStep::End)
            | (BeginningStep::BeginningOfCombat, TurnStep::BeginningCombat)
            | (BeginningStep::EndOfCombat, TurnStep::EndCombat)
            | (BeginningStep::PostcombatMain, TurnStep::PostcombatMain)
    )
}

// CR 109.5/603.3a/603.10: an ordinary trigger observes its source's
// controller at the occurrence, independently of the controller of the damage
// invocation and of assignment-time source facts. A pattern that reads the
// source's characteristics reads its live, nontoken battlefield appearance;
// one that only compares identity reads the actual damage source.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
#[cfg(feature = "testkit")]
pub fn damage_matches(
    condition: &TriggerCondition,
    source: ObjectId,
    controller: PlayerId,
    kind: DamageKind,
    damage: &ActualDamage,
    match_source: Option<&ObjectBefore>,
) -> bool {
    let identity = |r: &Ref| (*r == Ref::Source).then_some(source);
    condition.pattern().alternatives().any(|pattern| {
        let appearance = match_source.map(|facts| Frozen {
            facts,
            token: false,
            live: true,
        });
        pattern.object().is_some_and(Pred::reads_characteristics) == appearance.is_some()
            && grouping::damage_holds(pattern, kind, damage, appearance, controller, &identity)
    })
}

/// CR 603.10a: a trigger on an opponent's creature dying freezes that
/// creature's last controller with the invocation.
pub(crate) fn binds_death_controller(ability: &TriggeredAbility) -> bool {
    *ability.condition.pattern() == EventPattern::opponent_creature_dies()
}

/// A resolving modifier can name a public object from the event (CR 603.10).
fn captures_event_object_handles(ability: &TriggeredAbility) -> bool {
    ability.programs().any(|program| {
        program.instructions.iter().any(|i| {
            matches!(
                i.verb(),
                Some(kir::Verb::ModifyUntil {
                    what: kir::SetExpr::One {
                        object: Ref::EventObject { .. }
                    },
                    ..
                })
            )
        })
    })
}

impl TriggerEventWitness {
    pub(super) fn comparison_player(&self, role: kir::EventPlayerRole) -> Option<PlayerId> {
        match (self, role) {
            (Self::Entered { entrant, .. }, kir::EventPlayerRole::ControllerOfEventObject) => {
                Some(entrant.controller)
            }
            (Self::StepBegan { active, .. }, kir::EventPlayerRole::ActivePlayer) => *active,
            _ => None,
        }
    }
}

impl StackKind {
    /// CR 202.3e: the triggering spell's mana value on the stack, its
    /// announced X included, as recorded when it became cast. That record
    /// is also its last known value once the spell has left the stack.
    pub(super) fn cast_mana_value(&self) -> Result<Quantity, String> {
        match self {
            Self::Triggered {
                witness: TriggerEventWitness::SpellCast { cast },
                ..
            } => {
                let mut value = cast.spell.characteristics.printed_mana_value();
                if let Some(x) = &cast.x {
                    value.add(x);
                }
                Ok(value)
            }
            _ => Err("cast mana value outside a spell-cast trigger".into()),
        }
    }

    pub(super) fn event_binding(&self) -> Result<&EventBinding, String> {
        match self {
            Self::Triggered { binding, .. } => Ok(binding),
            _ => Err("event binding outside a triggered invocation".into()),
        }
    }
}

fn entry_witness(
    entrant: &ObjectBefore,
    witness: &TriggerEventWitness,
) -> Result<TriggerEventWitness, String> {
    let movement = match witness {
        TriggerEventWitness::ZoneChange { change, .. } => Some(change.clone()),
        TriggerEventWitness::TokenEntered { .. } => None,
        _ => return Err("missing actual entry movement".into()),
    };
    Ok(TriggerEventWitness::Entered {
        movement,
        entrant: Box::new(entrant.clone()),
    })
}

impl RulesTxn {
    pub(crate) fn stack_limit(&self) -> usize {
        #[cfg(feature = "testkit")]
        if let Some(limit) = self.prepared.stack_limit {
            return limit;
        }
        capacities::STACK_LIMIT
    }
    // CR 603.2c/603.10/701.26a: observe the source after a committed tap.
    // Entry tapped, an attempted tap of a tapped object, and mana reversal
    // have no tap occurrence. The player who caused the tap is irrelevant.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    fn source_tap_witness(&self, object: ObjectId) -> Result<Option<TriggerEventWitness>, String> {
        let current = self.current(object)?;
        Ok((current.present_on_battlefield()
            && current.tapped
            && !self.printed_abilities_lost(object)?
            && self
                .copiable_definition(object)?
                .triggered
                .iter()
                .any(|ability| {
                    ability
                        .condition
                        .pattern()
                        .alternatives()
                        .any(|pattern| matches!(pattern, EventPattern::BecomesTapped { .. }))
                }))
        .then_some(TriggerEventWitness::Tapped {
            object,
            controller: current.controller,
        }))
    }

    // CR 702.37e, 708.8: observe the source after it is turned face up,
    // with the abilities it now has. Entry abilities do not trigger.
    fn source_face_up_witness(
        &self,
        object: ObjectId,
    ) -> Result<Option<TriggerEventWitness>, String> {
        let current = self.current(object)?;
        Ok((current.present_on_battlefield()
            && !current.face_down
            && self
                .copiable_definition(object)?
                .triggered
                .iter()
                .any(|ability| {
                    ability
                        .condition
                        .pattern()
                        .alternatives()
                        .any(|pattern| matches!(pattern, EventPattern::TurnedFaceUp { .. }))
                }))
        .then_some(TriggerEventWitness::TurnedFaceUp {
            object,
            controller: current.controller,
        }))
    }

    /// The witness a creation, entry or movement member offers matching:
    /// a zone change, a token entering without a move, or a permanent
    /// leaving the game (CR 603.6a, 603.6c, 111.13).
    pub(super) fn actual_witness(actual: &Actual) -> Option<TriggerEventWitness> {
        match actual.facet(FacetKind::Moved) {
            Some(Facet::Moved { change, .. }) => Some(TriggerEventWitness::ZoneChange {
                member: actual.id.clone(),
                change: change.clone(),
            }),
            Some(Facet::LeftGame {
                object,
                prior: Some(_),
                owner,
                ..
            }) => Some(TriggerEventWitness::PermanentLeftGame {
                object: *object,
                owner: *owner,
            }),
            Some(_) => None,
            None => actual
                .entrant()
                .map(|object| TriggerEventWitness::TokenEntered { object }),
        }
    }

    // CR 603.2c/603.3a/603.10a: one match per actual occurrence, with
    // pre-event lookback for dies and post-event observers for enters. An
    // atomic simultaneous group shares one observer view, including sources
    // that die together. LeaveGame/exile/replaced command moves are not dies.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    pub(crate) fn collect_triggers(
        &mut self,
        before: &RulesTxn,
        occurrences: &[OccurrenceResult],
        actuals: &[Vec<Actual>],
    ) -> Result<(), String> {
        if occurrences.len() != actuals.len() {
            return Err("trigger collection actual invariant".into());
        }
        let mut gains_so_far = before
            .state
            .rules
            .cast_history
            .each_ref()
            .map(|row| row.life_gains);
        let mut cycles_so_far = before
            .state
            .rules
            .cast_history
            .each_ref()
            .map(|row| row.cycles);
        let mut draws_so_far = before
            .state
            .rules
            .cast_history
            .each_ref()
            .map(|row| row.draws);
        for (occurrence, members) in occurrences.iter().zip(actuals) {
            let mut taps = members
                .iter()
                .filter_map(|member| match member.facet(FacetKind::TapStatus) {
                    Some(Facet::TapStatus {
                        object,
                        tapped: true,
                    }) => Some(*object),
                    _ => None,
                })
                .peekable();
            let mut witnesses = match &occurrence.proposed {
                // CR 508.1f-m/508.2a-b/508.3a/508.4, 603.2c/g: only
                // the completed, validated declaration is an attack event.
                // Each member shares the real batch occurrence but freezes its
                // own exact attacker/defender. Taps, combat flags and entry
                // attacking never fabricate occurrences. Capture pre-event
                // attacker facts, not mutable later combat membership.
                // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
                ProposedEvent::DeclareAttackers { .. } => {
                    let attacks = &occurrence.actual.attacks;
                    let active = before
                        .state
                        .rules
                        .active
                        .ok_or("attack declaration has no active player")?;
                    let mut witnesses = Vec::new();
                    let mut declared = Vec::with_capacity(attacks.len());
                    let mut defenders = BTreeSet::new();
                    // CR 508.1m, 603.10, 702.149a, 702.105a: training and
                    // dethrone read the completed declaration, with the
                    // continuous effects that apply once the attackers have
                    // tapped; the attack itself is matched on prior facts.
                    let power = |object: ObjectId| -> Result<Option<Quantity>, String> {
                        Ok(self.characteristics(object)?.power)
                    };
                    let life = |p: PlayerId| &self.state.rules.players[p.0 as usize].life;
                    let most = self.apnap_players().into_iter().map(life).max().cloned();
                    for (attacker, defender, planeswalker) in attacks {
                        let prior = before.object_before(*attacker)?;
                        // CR 508.1k: only creatures still controlled by the
                        // active player become attacking at the declaration.
                        let current = self.object_before(*attacker)?;
                        if current.controller == active
                            && current.characteristics.has_type(CardKind::Creature)
                        {
                            declared.push(current);
                            if planeswalker.is_none() {
                                defenders.insert(*defender);
                            }
                        }
                        let mut outpowered = false;
                        if let Some(own) = power(*attacker)? {
                            for (other, _, _) in attacks {
                                if other != attacker && power(*other)?.is_some_and(|p| p > own) {
                                    outpowered = true;
                                }
                            }
                        }
                        let most_life = planeswalker.is_none()
                            && self.is_live(*defender)
                            && most.as_ref() == Some(life(*defender));
                        // The declaration leaf applies its taps internally
                        // (508.1f). Vigilance leaves the source untapped.
                        if taps.next_if_eq(attacker).is_some()
                            && let Some(tap) = self.source_tap_witness(*attacker)?
                        {
                            witnesses.push(tap);
                        }
                        witnesses.push(TriggerEventWitness::CreatureAttacked {
                            attacker: Box::new(prior),
                            defender_player_id: *defender,
                            // CR 506.5: only the declaration's sole attacker.
                            alone: attacks.len() == 1,
                            outpowered,
                            most_life,
                        });
                    }
                    for defender in defenders {
                        witnesses.push(TriggerEventWitness::PlayerAttacked {
                            attacker: active,
                            defender,
                        });
                    }
                    if !declared.is_empty() {
                        witnesses.push(TriggerEventWitness::AttackDeclared {
                            player: active,
                            attackers: declared,
                        });
                    }
                    witnesses
                }
                // CR 509.1h, 509.3g, 802.4: one declaration for each actual
                // defending player. A previously blocked attacker stays blocked.
                ProposedEvent::DeclareBlockers { player, .. } => self
                    .state
                    .rules
                    .combat
                    .iter()
                    .filter(|attack| attack.defender == *player && !attack.blocked)
                    .map(|attack| {
                        let attacker = self.object_before(attack.attacker)?;
                        Ok(TriggerEventWitness::AttackerUnblocked {
                            defender: *player,
                            controller_at_match: attacker.controller,
                            attacker: Box::new(attacker),
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?,
                ProposedEvent::ChangeFace {
                    object,
                    change: mtg_contracts::kir::FaceChange::RevealFront,
                } => self.source_face_up_witness(*object)?.into_iter().collect(),
                // CR 603.2b/503.1a/504.1/117.5: collect at the actual
                // boundary; EnterStep still owns the normal draw/replacement.
                // Stabilization/APNAP placement follows those entry actions.
                ProposedEvent::TurnTransition { next, owner } => {
                    vec![TriggerEventWitness::StepBegan {
                        turn: next.clone(),
                        owner: *owner,
                        active: self.state.rules.active,
                    }]
                }

                _ => vec![],
            };
            for member in members {
                // CR 120.4b, 120.8, 510.2, 603.2g, 615.6: only positive
                // published hits witness damage dealt by a source.
                if let Some(Facet::Damage {
                    transaction,
                    kind,
                    hit,
                    ..
                }) = member.facet(FacetKind::Damage)
                    && matches!(hit.recipient, DamageRecipient::Player { .. })
                {
                    witnesses.push(TriggerEventWitness::DamageDealt {
                        kind: *kind,
                        transaction: *transaction,
                        damage: hit.clone(),
                        match_source: None,
                    });
                }
            }
            for member in members {
                if let Some(Facet::Draw {
                    player,
                    status: DrawStatus::Completed,
                }) = member.facet(FacetKind::Draw)
                {
                    let count = draws_so_far
                        .get_mut(player.0 as usize)
                        .ok_or("invalid turn history seat")?;
                    *count = count.checked_add(1).ok_or("turn history count limit")?;
                    witnesses.push(TriggerEventWitness::CardDrawn {
                        player: *player,
                        controller_at_match: *player,
                        nth: Some(*count),
                    });
                }
            }
            // Creation, entry and movement match their facets, never the
            // outcome or batch cause.
            witnesses.extend(members.iter().filter_map(Self::actual_witness));
            for object in taps {
                witnesses.extend(self.source_tap_witness(object)?);
            }
            // CR 119.9, 120.3f: each source's positive life gain is its own
            // life-gain event; lifelink gains arrive grouped by source.
            for member in members {
                let Some(Facet::Life(change)) = member.facet(FacetKind::Life) else {
                    continue;
                };
                if change.current > change.previous {
                    let count = gains_so_far
                        .get_mut(change.player.0 as usize)
                        .ok_or("invalid turn history seat")?;
                    *count = count.checked_add(1).ok_or("turn history count limit")?;
                    witnesses.push(TriggerEventWitness::LifeGained {
                        player: change.player,
                        amount: change.amount(),
                        controller_at_match: change.player,
                        nth: Some(*count),
                    });
                }
            }
            // CR 509.3a, 509.3c: each declared blocker once, and each attacker
            // that was unblocked until this declaration, as they were before.
            if !occurrence.actual.blocks.is_empty() {
                let (mut blockers, mut attackers) = (BTreeSet::new(), BTreeSet::new());
                for (blocker, attacker) in &occurrence.actual.blocks {
                    // CR 509.3b, 509.3d: every pair, from each side.
                    let (b, a) = (
                        Box::new(before.object_before(*blocker)?),
                        Box::new(before.object_before(*attacker)?),
                    );
                    witnesses.push(TriggerEventWitness::BlockedCreature {
                        controller_at_match: b.controller,
                        blocker: b.clone(),
                        attacker: a.clone(),
                    });
                    witnesses.push(TriggerEventWitness::BlockedByCreature {
                        controller_at_match: a.controller,
                        attacker: a,
                        blocker: b,
                    });
                    if blockers.insert(*blocker) {
                        let facts = before.object_before(*blocker)?;
                        witnesses.push(TriggerEventWitness::Blocked {
                            controller_at_match: facts.controller,
                            blocker: Box::new(facts),
                        });
                    }
                    if attackers.insert(*attacker)
                        && let Some(attack) = before
                            .state
                            .rules
                            .combat
                            .iter()
                            .find(|a| a.attacker == *attacker && !a.blocked)
                    {
                        let facts = before.object_before(*attacker)?;
                        witnesses.push(TriggerEventWitness::BecameBlocked {
                            controller_at_match: facts.controller,
                            attacker: Box::new(facts),
                            defender: attack.defender,
                        });
                    }
                }
            }
            // CR 120.3, 603.2c: each permanent dealt positive damage by this
            // simultaneous event, once however many sources dealt it.
            let damaged = members.iter().filter_map(|member| {
                let Some(Facet::Damage { kind, hit, .. }) = member.facet(FacetKind::Damage) else {
                    return None;
                };
                match hit.recipient {
                    DamageRecipient::Permanent { object } => Some((*kind, object, &hit.amount)),
                    DamageRecipient::Player { .. } => None,
                }
            });
            let mut totals: Vec<(DamageKind, ObjectId, Quantity)> = Vec::new();
            for (kind, object, amount) in damaged {
                match totals.iter_mut().find(|(_, seen, _)| *seen == object) {
                    Some((_, _, total)) => total.add(amount),
                    None => totals.push((kind, object, amount.clone())),
                }
            }
            for (kind, object, amount) in totals {
                if before
                    .current(object)
                    .is_ok_and(|o| o.present_on_battlefield())
                {
                    let facts = before.object_before(object)?;
                    witnesses.push(TriggerEventWitness::PermanentDamaged {
                        kind,
                        controller_at_match: facts.controller,
                        recipient: Box::new(facts),
                        amount,
                    });
                }
            }
            // CR 701.9a, 701.21a, 702.29d: the action and the move share
            // one member. Cycle and discard are two predicates on one witness.
            for member in members {
                match member.facet(FacetKind::ZoneAction) {
                    Some(Facet::ZoneAction(ZoneAction::Sacrifice { player })) => {
                        let (prior, _) = member.departure().ok_or("missing sacrifice prior")?;
                        witnesses.push(TriggerEventWitness::Sacrificed {
                            player: *player,
                            object: Box::new(prior.clone()),
                            controller_at_match: *player,
                        });
                    }
                    Some(Facet::ZoneAction(ZoneAction::Discard { player, cycled })) => {
                        let nth = if *cycled {
                            let count = cycles_so_far
                                .get_mut(player.0 as usize)
                                .ok_or("invalid turn history seat")?;
                            *count = count.checked_add(1).ok_or("turn history count limit")?;
                            Some(*count)
                        } else {
                            None
                        };
                        witnesses.push(TriggerEventWitness::Discarded {
                            player: *player,
                            movement: member
                                .zone_change()
                                .ok_or("missing discard movement")?
                                .clone(),
                            controller_at_match: *player,
                            cycled: *cycled,
                            card: None,
                            nth,
                        });
                    }
                    _ => {}
                }
            }
            // CR 122.6, 714.2b: entry and ordinary placement share the
            // same lore facet. Chapters cross upward, never on a removal.
            witnesses.extend(members.iter().filter_map(|actual| {
                let change = actual.counters()?;
                (change.counter == kir::CounterKind::Lore
                    && change.current > change.previous
                    && matches!(change.holder, CounterHolder::Permanent { .. }))
                .then(|| TriggerEventWitness::LorePlaced {
                    member: actual.id.clone(),
                    change: Box::new(change.clone()),
                })
            }));
            for member in members {
                if let Some(change) = member.counters()
                    && let CounterHolder::Permanent { object, .. } = change.holder
                    && change.current != change.previous
                    && self
                        .current(object)
                        .is_ok_and(Object::present_on_battlefield)
                {
                    witnesses.push(TriggerEventWitness::CounterChanged {
                        member: member.id.clone(),
                        change: Box::new(change.clone()),
                        holder: Box::new(self.object_before(object)?),
                    });
                }
            }
            let mut seen = BTreeSet::new();
            for witness in witnesses {
                self.collect_designation_trigger(&occurrence.id, &witness)?;
                self.collect_resolution_step(&occurrence.id, &witness)?;
                if witness.dies()
                    || witness.enters()
                    || matches!(
                        witness,
                        TriggerEventWitness::StepBegan { .. }
                            | TriggerEventWitness::CreatureAttacked { .. }
                            | TriggerEventWitness::AttackDeclared { .. }
                            | TriggerEventWitness::PlayerAttacked { .. }
                            | TriggerEventWitness::CardDrawn { .. }
                            | TriggerEventWitness::AttackerUnblocked { .. }
                            | TriggerEventWitness::DamageDealt { .. }
                            | TriggerEventWitness::Tapped { .. }
                            | TriggerEventWitness::TurnedFaceUp { .. }
                            | TriggerEventWitness::LifeGained { .. }
                            | TriggerEventWitness::Discarded { .. }
                            | TriggerEventWitness::Sacrificed { .. }
                            | TriggerEventWitness::Blocked { .. }
                            | TriggerEventWitness::BlockedCreature { .. }
                            | TriggerEventWitness::BlockedByCreature { .. }
                            | TriggerEventWitness::BecameBlocked { .. }
                            | TriggerEventWitness::PermanentDamaged { .. }
                            | TriggerEventWitness::LorePlaced { .. }
                            | TriggerEventWitness::CounterChanged { .. }
                    )
                    || witness.leaves()
                {
                    self.collect_trigger_witness(
                        Some(ActualTriggerContext {
                            prior: before,
                            members,
                            all: actuals,
                            member: witness.committed_member(members),
                            seen: &mut seen,
                        }),
                        TriggerOccurrenceId::Batch(occurrence.id.clone()),
                        witness,
                    )?;
                }
            }
        }
        Ok(())
    }
    // CR 601.2i/603.2g/603.3: only the complete successful casting path calls
    // this, after every cost and the real SpellCast event, before priority/SBAs.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    /// CR 115.9b, 601.2c: the cast spell's announced targets that are
    /// permanents still on the battlefield, in announcement order.
    fn present_targets<'a>(&'a self, cast: &'a CastOccurrence) -> impl Iterator<Item = &'a Object> {
        cast.targets
            .iter()
            .filter_map(|t| self.current(*t).ok().filter(|o| o.present_on_battlefield()))
    }
    pub(crate) fn collect_cast_triggers(
        &mut self,
        entry: &StackInstance,
        spent: &[RestrictedMana],
    ) -> Result<(), String> {
        let completed = self.top()?;
        if completed.id != entry.id || !completed.kind.is_spell() || completed.paid.is_none() {
            return Err("cast occurrence requires a completed paid spell".into());
        }
        let prior = self
            .state
            .rules
            .cast_history
            .get(entry.controller.0 as usize)
            .ok_or("invalid cast history seat")?;
        // CR 601.2i, 603.2: freeze one count through this cast for all
        // observers. The staged collector will append the cast to the ledger.
        let mut counts = [0; 4];
        for (count, history) in counts.iter_mut().zip(&self.state.rules.cast_history) {
            *count = u32::try_from(history.spells.len()).map_err(|_| "turn history count limit")?;
        }
        let caster_count = &mut counts[entry.controller.0 as usize];
        *caster_count = caster_count
            .checked_add(1)
            .ok_or("turn history count limit")?;
        let witness = TriggerEventWitness::SpellCast {
            cast: Box::new(CastOccurrence {
                history: CastHistoryFacts {
                    turn_number: self.state.rules.turn.number,
                    first_overall: !prior.any_cast,
                    first_from_exile: entry.cast_from == Zone::Exile && !prior.exile_cast,
                },
                x: entry.x.clone(),
                stack_id: entry.id,
                caster: entry.controller,
                cast_from: entry.cast_from,
                priority_paid_exile: entry.cast_from == Zone::Exile,
                spell: self.object_before(entry.source_id()?)?,
                nth: None,
                turn_casts_through_event: Some(counts),
                copy_target: None,
                targets: Self::targeted_permanents(entry).into_iter().collect(),
                target_facts: vec![],
                comparison_types: vec![],
            }),
        };
        let TriggerEventWitness::SpellCast { cast } = &witness else {
            return Err("cast occurrence witness invariant".into());
        };
        let cast = cast.clone();
        self.collect_trigger_witness(
            None,
            TriggerOccurrenceId::Cast(CastOccurrenceId { cast: entry.id }),
            witness,
        )?;
        let mut staged = self.fork();
        staged.in_rule_step = self.in_rule_step;
        match staged.collect_mana_spent_triggers(*cast, spent) {
            Ok(()) => {
                self.commit_staged_state(staged);
                Ok(())
            }
            Err(reason) => {
                self.rules_mut().typed_fault = staged.state.rules.typed_fault.clone();
                Err(reason)
            }
        }
    }

    /// CR 106.6, 603.7a, 603.7e: each spent unit whose mana ability created
    /// a delayed trigger triggers it when its spell matches, controlled by
    /// that ability's controller, the caster whose pool held the unit. Its
    /// source is the producer, read now or as it last existed (CR 608.2h).
    fn collect_mana_spent_triggers(
        &mut self,
        cast: CastOccurrence,
        spent: &[RestrictedMana],
    ) -> Result<(), String> {
        let mut unit = 0u32;
        for spent in spent {
            let Some((ability, origin)) = spent.restriction.spend_trigger() else {
                continue;
            };
            let source = ObjectId {
                card: CardId(origin.card),
                incarnation: origin.incarnation,
                face: origin.face,
            };
            let definition = self
                .face_definition(source.card, source.face)?
                .triggered
                .get(ability as usize)
                .cloned()
                .ok_or("missing mana-spent trigger")?;
            let EventPattern::ManaSpent { spell } = definition.condition.pattern() else {
                return Err("mana-spent trigger pattern invariant".into());
            };
            let mut cast = cast.clone();
            cast.comparison_types = type_comparison_sets(spell)
                .map(|set| self.set_creature_types(cast.caster, set))
                .collect::<Result<_, _>>()?;
            let matched = spent_on(spell, &cast, cast.caster);
            let count = spent.amount.to_u32().ok_or("mana-spent unit count limit")?;
            for _ in 0..count {
                let occurrence = TriggerOccurrenceId::ManaSpent(ManaSpentOccurrenceId {
                    cast: cast.stack_id,
                    unit,
                });
                unit = unit.checked_add(1).ok_or("mana-spent unit count limit")?;
                if !matched {
                    continue;
                }
                let ledger = &self.state.rules.mana_origin_facts;
                let facts = match ledger.binary_search_by_key(&source, |fact| fact.object) {
                    Ok(at) => ledger[at].clone(),
                    Err(_) => self.object_before(source)?,
                };
                let witness = TriggerEventWitness::SpellCast {
                    cast: Box::new(cast.clone()),
                };
                let binding = self.followup_event_binding(&witness)?;
                self.enqueue_trigger(
                    EffectiveTriggerAbility::Intrinsic { index: ability },
                    cast.caster,
                    Some(facts),
                    None,
                    (None, None),
                    (occurrence, witness, binding),
                )?;
            }
        }
        Ok(())
    }

    /// CR 205.3m, 608.2h: read types from the objects in an audited set.
    fn set_creature_types(
        &self,
        player: PlayerId,
        set: &kir::SetExpr,
    ) -> Result<CreatureTypeSet, String> {
        let kir::SetExpr::Matching { zone, filter } = set else {
            return Err("unsupported creature type comparison set".into());
        };
        let mut types = CreatureTypeSet::default();
        for object in self.state.rules.objects.values() {
            let facts = self.object_facts(object);
            if query::matches_zone_pred(&facts, player, zone, filter) != Tri::Yes {
                continue;
            }
            let characteristics = facts
                .derived()
                .ok_or_else(|| "missing comparison set characteristics".to_string())?;
            types.add(&characteristics);
        }
        Ok(types)
    }
    fn collect_trigger_witness(
        &mut self,
        before: Option<ActualTriggerContext<'_>>,
        event: TriggerOccurrenceId,
        witness: TriggerEventWitness,
    ) -> Result<(), String> {
        // Prepare the complete payload/history transaction off-state as well.
        // Even a direct collector failure publishes no sibling, handle or trace.
        let mut staged = self.fork();
        staged.in_rule_step = self.in_rule_step;
        match staged.collect_trigger_witness_staged(before, event, witness) {
            Ok(()) => {
                self.commit_staged_state(staged);
                Ok(())
            }
            Err(reason) => {
                self.rules_mut().typed_fault = staged.state.rules.typed_fault.clone();
                Err(reason)
            }
        }
    }
    fn collect_trigger_witness_staged(
        &mut self,
        mut before: Option<ActualTriggerContext<'_>>,
        event: TriggerOccurrenceId,
        witness: TriggerEventWitness,
    ) -> Result<(), String> {
        // Inside the full collector transaction, including the zero-match case.
        // Never consume on proposal, failed payment or a failed sibling batch.
        if let TriggerEventWitness::SpellCast { cast } = &witness {
            // CR 202.3e, 608.2i: measure mana value on the stack with paid X,
            // independently of costs and the card's later zone.
            let mana_value = self.stack_mana_value(self.top()?)?;
            let row = self
                .rules_mut()
                .cast_history
                .get_mut(cast.caster.0 as usize)
                .ok_or("invalid cast history seat")?;
            row.any_cast = true;
            row.exile_cast |= cast.cast_from == Zone::Exile;
            row.mana_value.add(&mana_value);
            row.spells.push(cast.spell.clone());
            let zone_count = match cast.cast_from {
                Zone::Hand { owner } if owner == cast.caster => Some(&mut row.hand_casts),
                Zone::Graveyard { .. } => Some(&mut row.graveyard_casts),
                _ => None,
            };
            if let Some(count) = zone_count {
                *count = count.checked_add(1).ok_or("turn history count limit")?;
            }
        }
        let dies = witness.dies();
        let enters = witness.enters();

        let subject = witness.subject();
        let after = self.fork();
        let observers = if witness.looks_back() {
            before
                .as_ref()
                .ok_or("leave trigger requires actual pre-event lookback")?
                .prior
        } else {
            &after
        };
        // Capture from the actual event's resulting game, including genuine
        // legacy leaves. Prepared damage retains assignment-time facts, while
        // a damage source's predicate reads this exact incarnation still on
        // the battlefield under the continuous effects that exist now (603.10).
        let damage_match_source = match &witness {
            TriggerEventWitness::DamageDealt { damage, .. } => {
                observers.settled_damage_source(damage)?
            }
            _ => None,
        };
        // CR 700.4, 603.10a: a dying object is read on the battlefield
        // immediately before the event.
        let dying = if dies || witness.leaves() {
            let subject = subject.ok_or("missing object trigger subject")?;
            observers
                .current(subject)
                .ok()
                .filter(|o| o.present_on_battlefield())
        } else {
            None
        };
        let mut event_binding = None;
        let token = |object: ObjectId| observers.state.rules.tokens.contains_key(&object.card);
        // Filled once per actual entry, only for observers that need its characteristics.
        let mut entry_facts = None;
        // CR 702.29c: the discarded card observes its own discard from the
        // graveyard it was put into.
        let discarded = match &witness {
            TriggerEventWitness::Discarded { movement, .. }
                if matches!(movement.destination, Zone::Graveyard { .. }) =>
            {
                Some(movement.successor)
            }
            _ => None,
        };
        let cast_source = match &witness {
            TriggerEventWitness::SpellCast { cast } => Some(cast.spell.object),
            _ => None,
        };
        for object in observers
            .state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.present_on_battlefield() || Some(o.id) == discarded || Some(o.id) == cast_source
            })
            .filter(|o| {
                !matches!(
                    &witness,
                    TriggerEventWitness::Tapped { .. }
                        | TriggerEventWitness::TurnedFaceUp { .. }
                        | TriggerEventWitness::LorePlaced { .. }
                ) || Some(o.id) == subject
            })
        // CR 113.10, 603.10: an object without its abilities, read when
        // the observers are, has no triggered ability to trigger.
        {
            if observers.printed_abilities_lost(object.id)? {
                continue;
            }
            let you = object.controller;
            let identity = |r: &Ref| match r {
                Ref::Source => Some(object.id),
                Ref::AttachedTo => object.attached_to.and_then(AttachmentHost::object),
                _ => None,
            };
            for (ability, definition) in observers
                .copiable_definition(object.id)?
                .triggered
                .iter()
                .enumerate()
            {
                for pattern in definition.condition.pattern().alternatives() {
                    let mut entry_witness = None;
                    if pattern.casts_source() != (object.zone == Zone::Stack) {
                        continue;
                    }
                    let matches = match pattern {
                        // CR 106.6, 603.7a: only spending the unit raises it.
                        EventPattern::ManaSpent { .. } => false,
                        EventPattern::SagaChapter { number } => matches!(
                            &witness,
                            TriggerEventWitness::LorePlaced { change, .. }
                                if subject == Some(object.id)
                                    && sagas::crosses_chapter(&change.previous, &change.current, *number)
                        ),
                        EventPattern::CounterThreshold {
                            object: pred,
                            counter,
                            threshold,
                            increasing,
                        } => {
                            matches!(&witness, TriggerEventWitness::CounterChanged { change, holder, .. }
                                if change.counter == *counter
                                    && change.crosses(*threshold, *increasing)
                                    && holds(pred, Some(&Frozen {
                                        facts: holder,
                                        token: token(holder.object),
                                        live: observers.is_live(holder.controller),
                                    }), you, holder.object, &identity))
                        }
                        EventPattern::Enters { object: pred } => {
                            enters && {
                                let subject = subject.ok_or("missing entrant identity")?;
                                if pred.reads_characteristics()
                                    || captures_event_object_handles(definition)
                                {
                                    if entry_facts.is_none() {
                                        entry_facts = Some(observers.object_before(subject)?);
                                    }
                                    let entrant =
                                        entry_facts.as_ref().ok_or("missing entrant facts")?;
                                    let facts = Frozen {
                                        facts: entrant,
                                        token: token(subject),
                                        live: observers.is_live(entrant.controller),
                                    };
                                    let found = entrant.zone == Zone::Battlefield
                                        && holds(pred, Some(&facts), you, subject, &identity);
                                    if found {
                                        entry_witness =
                                            Some(self::entry_witness(entrant, &witness)?);
                                    }
                                    found
                                } else {
                                    holds(pred, None::<&Frozen>, you, subject, &identity)
                                }
                            }
                        }
                        EventPattern::Dies { object: pred } => {
                            dies && dying.is_some_and(|dying| {
                                holds(
                                    pred,
                                    Some(&observers.object_facts(dying)),
                                    you,
                                    dying.id,
                                    &identity,
                                )
                            })
                        }
                        EventPattern::BecomesTapped { object: pred } => {
                            matches!(&witness, TriggerEventWitness::Tapped { object: tapped, .. }
                            if observers.current(*tapped).is_ok_and(|t| {
                                holds(pred, Some(&observers.object_facts(t)), you, *tapped, &identity)
                            }))
                        }
                        EventPattern::TurnedFaceUp { object: pred } => {
                            matches!(&witness, TriggerEventWitness::TurnedFaceUp { object: turned, .. }
                            if observers.current(*turned).is_ok_and(|t| {
                                holds(pred, Some(&observers.object_facts(t)), you, *turned, &identity)
                            }))
                        }
                        EventPattern::Attacks { attacker: pred } => {
                            matches!(&witness, TriggerEventWitness::CreatureAttacked { attacker, .. }
                            if holds(pred, Some(&Frozen {
                                facts: attacker,
                                token: token(attacker.object),
                                live: observers.is_live(attacker.controller),
                            }), you, attacker.object, &identity))
                        }
                        EventPattern::AttachedPlayerAttacked => {
                            matches!(&witness, TriggerEventWitness::PlayerAttacked { defender, .. }
                            if object.attached_to == Some(AttachmentHost::Player { player: *defender }))
                        }
                        EventPattern::AttackDeclaration { .. } => {
                            attack_declaration_holds(pattern, &witness, you, |attacker, pred| {
                                holds(
                                    pred,
                                    Some(&Frozen {
                                        facts: attacker,
                                        token: token(attacker.object),
                                        live: observers.is_live(attacker.controller),
                                    }),
                                    you,
                                    attacker.object,
                                    &identity,
                                )
                            })
                        }
                        // CR 506.5, 702.83a: "attacks alone"; CR 702.149a: with a
                        // greater-power attacker; CR 702.105a: the player with
                        // the most life.
                        EventPattern::AttacksAlone { attacker: pred }
                        | EventPattern::AttacksWithGreaterPower { attacker: pred }
                        | EventPattern::AttacksPlayerWithMostLife { attacker: pred } => {
                            matches!(&witness, TriggerEventWitness::CreatureAttacked { attacker, alone, outpowered, most_life, .. }
                            if match pattern {
                                EventPattern::AttacksAlone { .. } => *alone,
                                EventPattern::AttacksWithGreaterPower { .. } => *outpowered,
                                _ => *most_life,
                            } && holds(pred, Some(&Frozen {
                                facts: attacker,
                                token: token(attacker.object),
                                live: observers.is_live(attacker.controller),
                            }), you, attacker.object, &identity))
                        }
                        EventPattern::Cast {
                            caster,
                            spell,
                            targets_source,
                            target,
                            ..
                        } => {
                            matches!(&witness, TriggerEventWitness::SpellCast { cast }
                            if player_in(caster, Some(cast.caster), you)
                                && (!*targets_source || cast.targets.contains(&object.id))
                                // CR 601.2c, 115.9b: a targeted permanent as
                                // cast; a card in another zone, or a target
                                // that left while costs were paid, is none.
                                && (target.is_empty() || observers.present_targets(cast).any(|o| {
                                    holds(target, Some(&observers.object_facts(o)), you, o.id, &identity)
                                }))
                                && holds(spell, Some(&Frozen {
                                    facts: &cast.spell,
                                    token: false,
                                    live: observers.is_live(cast.caster),
                                }), you, cast.spell.object, &identity))
                        }
                        EventPattern::AttacksUnblocked { attacker: pred } => {
                            matches!(&witness, TriggerEventWitness::AttackerUnblocked { attacker, .. }
                            if holds(pred, Some(&Frozen {
                                facts: attacker,
                                token: token(attacker.object),
                                live: observers.is_live(attacker.controller),
                            }), you, attacker.object, &identity))
                        }
                        EventPattern::Draws { player, .. } => {
                            matches!(&witness, TriggerEventWitness::CardDrawn { player: drawing, .. }
                            if player_in(player, Some(*drawing), you))
                        }
                        EventPattern::StepBegins {
                            step,
                            active: player,
                        } => {
                            matches!(&witness, TriggerEventWitness::StepBegan { turn, active, .. }
                            if step_matches(*step, turn) && player_in(player, *active, you))
                        }
                        EventPattern::DealsDamage { .. } => {
                            matches!(&witness, TriggerEventWitness::DamageDealt { kind, damage, .. }
                            if grouping::damage_holds(
                                pattern,
                                *kind,
                                damage,
                                damage_match_source.as_deref().map(|facts| observers.frozen_event_fact(facts)),
                                you,
                                &identity,
                            ))
                        }
                        EventPattern::Grouped { pattern, by }
                            if (enters
                                || matches!(witness, TriggerEventWitness::DamageDealt { .. }))
                                && before.is_some() =>
                        {
                            entry_witness = observers.grouped_match(
                                before.as_ref().expect("committed event scope"),
                                pattern,
                                *by,
                                you,
                                &identity,
                            )?;
                            entry_witness.is_some()
                        }
                        EventPattern::Grouped { .. } => false,
                        EventPattern::GainsLife { player, .. } => {
                            matches!(&witness, TriggerEventWitness::LifeGained { player: gaining, .. }
                            if player_in(player, Some(*gaining), you))
                        }
                        // CR 603.10, 702.29d: the discarded card as it is now;
                        // a cycle is a discard.
                        EventPattern::Discards {
                            player,
                            card,
                            cycled,
                            ..
                        } => {
                            matches!(&witness, TriggerEventWitness::Discarded {
                                player: discarding, movement, cycled: was_cycled, ..
                            }
                            if player_in(player, Some(*discarding), you)
                                && (!*cycled || *was_cycled)
                                && if card.reads_characteristics() {
                                    observers.current(movement.successor).is_ok_and(|c| {
                                        holds(card, Some(&observers.object_facts(c)), you,
                                            movement.successor, &identity)
                                    })
                                } else {
                                    identity_holds(card, movement.successor, &identity)
                                })
                        }
                        // CR 603.10a: the sacrificed permanent as it last
                        // existed on the battlefield.
                        EventPattern::Sacrifices {
                            player,
                            object: pred,
                        } => {
                            matches!(&witness, TriggerEventWitness::Sacrificed { player: actor, object: sacrificed, .. }
                            if player_in(player, Some(*actor), you)
                                && sacrificed.zone == Zone::Battlefield
                                && holds(pred, Some(&Frozen {
                                    facts: sacrificed,
                                    token: token(sacrificed.object),
                                    live: observers.is_live(sacrificed.controller),
                                }), you, sacrificed.object, &identity))
                        }
                        EventPattern::LeavesBattlefield {
                            object: pred,
                            without_dying,
                        } => {
                            witness.leaves()
                                && !(*without_dying && witness.dies())
                                && dying.is_some_and(|leaving| {
                                    holds(
                                        pred,
                                        Some(&observers.object_facts(leaving)),
                                        you,
                                        leaving.id,
                                        &identity,
                                    )
                                })
                        }
                        EventPattern::Blocks { blocker: pred } => {
                            matches!(&witness, TriggerEventWitness::Blocked { blocker: facts, .. }
                            if holds(pred, Some(&Frozen {
                                facts,
                                token: token(facts.object),
                                live: observers.is_live(facts.controller),
                            }), you, facts.object, &identity))
                        }
                        // CR 509.3b, 509.3d, 509.3f: one pair, both creatures as
                        // they were declared.
                        EventPattern::BlockingPair {
                            subject,
                            attacker: attacker_pred,
                            blocker: blocker_pred,
                        } => {
                            let pair = match (subject, &witness) {
                                (
                                    kir::BlockingSubject::Blocker,
                                    TriggerEventWitness::BlockedCreature {
                                        blocker, attacker, ..
                                    },
                                )
                                | (
                                    kir::BlockingSubject::Attacker,
                                    TriggerEventWitness::BlockedByCreature {
                                        blocker,
                                        attacker,
                                        ..
                                    },
                                ) => Some((attacker, blocker)),
                                _ => None,
                            };
                            pair.is_some_and(|(attacker, blocker)| {
                                [(attacker_pred, attacker), (blocker_pred, blocker)]
                                    .into_iter()
                                    .all(|(pred, facts)| {
                                        holds(
                                            pred,
                                            Some(&Frozen {
                                                facts,
                                                token: token(facts.object),
                                                live: observers.is_live(facts.controller),
                                            }),
                                            you,
                                            facts.object,
                                            &identity,
                                        )
                                    })
                            })
                        }
                        EventPattern::BecomesBlocked { attacker: pred } => {
                            matches!(&witness, TriggerEventWitness::BecameBlocked { attacker: facts, .. }
                            if holds(pred, Some(&Frozen {
                                facts,
                                token: token(facts.object),
                                live: observers.is_live(facts.controller),
                            }), you, facts.object, &identity))
                        }
                        EventPattern::IsDealtDamage {
                            object: pred,
                            combat,
                        } => {
                            matches!(&witness, TriggerEventWitness::PermanentDamaged { kind, recipient: facts, .. }
                            if (!*combat || *kind == DamageKind::Combat)
                                && holds(pred, Some(&Frozen {
                                    facts,
                                    token: token(facts.object),
                                    live: observers.is_live(facts.controller),
                                }), you, facts.object, &identity))
                        }
                        EventPattern::BecomesTarget { .. } | EventPattern::AnyOf { .. } => false,
                    };
                    // CR 603.2: an ordinal event triggers only as the turn's Nth
                    // matching event, counted from the ledger it already joined.
                    let nth = match pattern.nth() {
                        Some(ordinal) if matches => self
                            .turn_count(pattern, &witness, you)?
                            .filter(|count| *count == ordinal.nth),
                        _ => None,
                    };
                    // "Triggers only once each turn": this incarnation's use, read
                    // from the live ledger so simultaneous occurrences see it.
                    let use_key = definition.condition.once_each_turn().then(|| TriggerUse {
                        source: object.id,
                        face: object.face(),
                        ability: ability as u32,
                    });
                    if matches
                    && (pattern.nth().is_none() || nth.is_some())
                    && use_key.is_none_or(|key| !self.state.rules.trigger_uses.contains(&key))
                    // CR 102.1, 500.1: "during your turn".
                    && (!definition.condition.your_turn() || self.state.rules.active == Some(you))
                    && matches!(
                        (definition.functioning_zone, object.zone),
                        (FunctioningZone::Battlefield, Zone::Battlefield)
                            | (FunctioningZone::Stack, Zone::Stack)
                            | (FunctioningZone::Graveyard, Zone::Graveyard { .. })
                    )
                    && observers.is_live(object.controller)
                    {
                        let mut matched_witness = entry_witness.unwrap_or_else(|| witness.clone());
                        if let TriggerEventWitness::CardDrawn {
                            controller_at_match,
                            ..
                        }
                        | TriggerEventWitness::AttackerUnblocked {
                            controller_at_match,
                            ..
                        }
                        | TriggerEventWitness::LifeGained {
                            controller_at_match,
                            ..
                        }
                        | TriggerEventWitness::Discarded {
                            controller_at_match,
                            ..
                        }
                        | TriggerEventWitness::Sacrificed {
                            controller_at_match,
                            ..
                        }
                        | TriggerEventWitness::Blocked {
                            controller_at_match,
                            ..
                        }
                        | TriggerEventWitness::BlockedCreature {
                            controller_at_match,
                            ..
                        }
                        | TriggerEventWitness::BlockedByCreature {
                            controller_at_match,
                            ..
                        }
                        | TriggerEventWitness::BecameBlocked {
                            controller_at_match,
                            ..
                        }
                        | TriggerEventWitness::PermanentDamaged {
                            controller_at_match,
                            ..
                        } = &mut matched_witness
                        {
                            *controller_at_match = you;
                        }
                        match &mut matched_witness {
                            TriggerEventWitness::CardDrawn { nth: slot, .. }
                            | TriggerEventWitness::LifeGained { nth: slot, .. }
                            | TriggerEventWitness::Discarded { nth: slot, .. } => *slot = nth,
                            TriggerEventWitness::SpellCast { cast } => {
                                cast.nth = nth;
                                if spell_copy::program_copies_spell(&definition.program) {
                                    cast.copy_target =
                                        observers.copy_target_from_entry(observers.top()?)?;
                                }
                            }
                            _ => {}
                        }
                        if let TriggerEventWitness::SpellCast { cast } = &mut matched_witness
                            && matches!(pattern, EventPattern::Cast { target, .. } if !target.is_empty())
                        {
                            let facts = observers
                                .present_targets(cast)
                                .map(|o| observers.object_before(o.id))
                                .collect::<Result<_, _>>()?;
                            cast.target_facts = facts;
                        }
                        // The discarded card is evidence only when the pattern
                        // read its characteristics.
                        if let TriggerEventWitness::Discarded { movement, card, .. } =
                            &mut matched_witness
                            && pattern.object().is_some_and(Pred::reads_characteristics)
                        {
                            *card = Some(Box::new(observers.object_before(movement.successor)?));
                        }
                        if let TriggerEventWitness::DamageDealt { match_source, .. } =
                            &mut matched_witness
                        {
                            // The appearance is evidence only when the pattern
                            // read the source's characteristics.
                            *match_source =
                                if pattern.object().is_some_and(Pred::reads_characteristics) {
                                    damage_match_source.clone()
                                } else {
                                    None
                                };
                        }
                        if event_binding.is_none() {
                            event_binding = Some(EventBinding {
                                player: witness.binding_player(),
                                amount: witness.event_amount().cloned(),
                                last_known: None,
                                object_handles: vec![],
                                object: damage_match_source
                                    .as_deref()
                                    .or_else(|| witness.bound_facts())
                                    .cloned()
                                    .map(Ok)
                                    .or_else(|| {
                                        witness
                                            .binding_subject()
                                            .map(|id| observers.object_before(id))
                                    })
                                    .transpose()?
                                    .map(Box::new),
                            });
                        }
                        let source_facts = observers.object_before(object.id)?;
                        let ability = EffectiveTriggerAbility::Intrinsic {
                            index: u32::try_from(ability)
                                .map_err(|_| "trigger ability index limit")?,
                        };
                        let member_key = before.as_ref().and_then(|context| {
                            context
                                .member
                                .as_ref()
                                .map(|member| (member.clone(), source_facts.object, ability))
                        });
                        if let (Some(context), Some(key)) = (&before, &member_key)
                            && context.seen.contains(key)
                        {
                            break;
                        }
                        // CR 603.4: the first of the condition's two reads.
                        let condition = choices::intervening(definition)?;
                        let entry_cast = condition.as_ref().and_then(|condition| {
                            before.as_ref().and_then(|context| {
                                context.prior.trigger_entry_cast(
                                    condition,
                                    context.members,
                                    &witness,
                                )
                            })
                        });
                        let match_condition = condition
                            .as_ref()
                            .map(|condition| {
                                observers.check_trigger_condition(
                                    condition,
                                    &TriggerInstance {
                                        ability,
                                        source: Some(object.id),
                                        face: face_after(
                                            source_facts.object.face,
                                            source_facts.transforms,
                                        ),
                                        controller: you,
                                        source_facts: Some(&source_facts),
                                        witness: &matched_witness,
                                        entry_cast,
                                    },
                                    TriggerStage::Match,
                                )
                            })
                            .transpose()?;
                        let death_controller = if binds_death_controller(definition) {
                            Some(
                                observers
                                    .current(subject.ok_or("missing object trigger subject")?)?
                                    .controller,
                            )
                        } else {
                            None
                        };
                        if let Some(check) = &match_condition {
                            self.record_event(Event::TriggerConditionChecked {
                                source: source_facts.object,
                                controller: source_facts.controller,
                                ability,
                                stage: InterveningStage::Match {
                                    occurrence: event.clone(),
                                },
                                check: check.clone(),
                            })?;
                            if !check.passed {
                                continue;
                            }
                        }
                        if let (Some(context), Some(key)) = (&mut before, member_key) {
                            context.seen.insert(key);
                        }
                        // CR 603.4: only an ability that actually triggered uses its limit.
                        if let Some(key) = use_key
                            && !self.rules_mut().trigger_uses.insert(key)
                        {
                            return Err("trigger limit already used".into());
                        }
                        let mut binding =
                            if matches!(matched_witness, TriggerEventWitness::Grouped { .. }) {
                                self.followup_event_binding(&matched_witness)?
                            } else {
                                event_binding
                                    .clone()
                                    .ok_or("missing collected event binding")?
                            };
                        if captures_event_object_handles(definition) {
                            let facts = binding
                                .object
                                .as_ref()
                                .filter(|facts| facts.zone == Zone::Battlefield)
                                .ok_or("missing public event object binding")?;
                            if !matches!(
                                matched_witness,
                                TriggerEventWitness::Entered { .. }
                                    | TriggerEventWitness::CreatureAttacked { .. }
                                    | TriggerEventWitness::BlockedByCreature { .. }
                            ) || Some(facts.object) != matched_witness.subject()
                            {
                                return Err("bound event object has no typed witness".into());
                            }
                            binding.object_handles =
                                self.capture_trigger_source_handles(facts.object)?;
                        }
                        self.enqueue_trigger(
                            ability,
                            source_facts.controller,
                            Some(source_facts),
                            death_controller,
                            (match_condition, entry_cast),
                            (event.clone(), matched_witness, binding),
                        )?;

                        // A single witness can satisfy multiple alternatives (CR 603.2c).
                        break;
                    }
                }
            }
        }
        self.check_history_capacity()?;
        Ok(())
    }
    /// The once-each-turn key a pending intrinsic trigger would have
    /// recorded: its source incarnation, the face up as it triggered and its
    /// ability index. Only a limited ability ever records it.
    pub(super) fn trigger_use(trigger: &PendingTrigger) -> Option<TriggerUse> {
        match trigger.ability {
            EffectiveTriggerAbility::Intrinsic { index } => Some(TriggerUse {
                source: trigger.source?,
                face: trigger.source_face,
                ability: index,
            }),
            _ => None,
        }
    }
    /// The turn ledger's spells are this turn's frozen casts by their row's
    /// seat; a limited trigger's use names a card of this game. Replay
    /// proves the counts and uses themselves.
    pub(super) fn validate_turn_history(&self) -> Result<(), String> {
        for (seat, row) in self.state.rules.cast_history.iter().enumerate() {
            if row.attacked && seat != self.state.rules.turn_owner.0 as usize
                || u64::from(row.hand_casts) + u64::from(row.graveyard_casts)
                    > row.spells.len() as u64
                || row.creature_died && !row.permanent_left
                || row.artifacts_entered.is_negative()
                || row.creatures_entered.is_negative()
                || row.nonlands_entered.is_negative()
                || row.life_lost.is_negative()
                || row.life_gained < Quantity::from(i64::from(row.life_gains))
                || (row.life_gained == Quantity::zero()) != (row.life_gains == 0)
            {
                return Err("snapshot turn history invariant".into());
            }
            if row
                .play_permission_uses
                .windows(2)
                .any(|pair| pair[0].permission >= pair[1].permission)
                || row
                    .play_permission_uses
                    .iter()
                    .map(|used| u64::from(used.count))
                    .sum::<u64>()
                    > row.spells.len() as u64
                || !row.play_permission_uses.iter().all(|used| {
                    self.play_permission_limit(used.permission)
                        .is_some_and(|limit| {
                            used.count > 0
                                && used.count <= limit.maximum
                                && (!limit.only_your_turn
                                    || seat == self.state.rules.turn_owner.0 as usize)
                        })
                })
            {
                return Err("snapshot play permission use invariant".into());
            }
            for spell in &row.spells {
                self.validate_fact_identity(spell)?;
                if spell.controller.0 as usize != seat
                    || spell.zone != Zone::Stack
                    || self
                        .state
                        .rules
                        .cards
                        .get(&spell.object.card)
                        .is_none_or(|c| c.owner != spell.owner)
                {
                    return Err("snapshot turn cast history invariant".into());
                }
            }
        }
        if self.state.rules.trigger_uses.iter().any(|key| {
            self.effective_trigger(
                key.source,
                key.face,
                EffectiveTriggerAbility::Intrinsic { index: key.ability },
            )
            .map_or(true, |ability| !ability.condition.once_each_turn())
        }) {
            return Err("snapshot trigger use invariant".into());
        }
        Ok(())
    }
    /// CR 603.2: the event's count among the current turn's events that
    /// match an ordinal pattern, from the turn ledger the event has joined.
    /// "Your/their Nth" counts the event player's events; `any_player`
    /// counts every player's spells. A filtered spell ordinal counts only
    /// spells that matched the filter as they were cast.
    fn turn_count(
        &self,
        pattern: &EventPattern,
        witness: &TriggerEventWitness,
        you: PlayerId,
    ) -> Result<Option<u32>, String> {
        let rows = &self.state.rules.cast_history;
        let row = |player: PlayerId| {
            rows.get(player.0 as usize)
                .ok_or_else(|| "invalid turn history seat".to_string())
        };
        Ok(match (pattern, witness) {
            (
                EventPattern::Cast {
                    spell,
                    nth: Some(ordinal),
                    ..
                },
                TriggerEventWitness::SpellCast { cast },
            ) => {
                let seats: Vec<&TurnCastHistory> = if ordinal.any_player {
                    rows.iter().collect()
                } else {
                    vec![row(cast.caster)?]
                };
                let count = seats
                    .into_iter()
                    .flat_map(|r| &r.spells)
                    .filter(|facts| {
                        holds(
                            spell,
                            Some(&Frozen {
                                facts,
                                token: false,
                                live: self.is_live(facts.controller),
                            }),
                            you,
                            facts.object,
                            &|_: &Ref| None,
                        )
                    })
                    .count();
                Some(u32::try_from(count).map_err(|_| "turn history count limit")?)
            }
            (EventPattern::Draws { .. }, TriggerEventWitness::CardDrawn { nth, .. }) => *nth,
            (EventPattern::GainsLife { .. }, TriggerEventWitness::LifeGained { nth, .. }) => *nth,
            (
                EventPattern::Discards { cycled: true, .. },
                TriggerEventWitness::Discarded {
                    cycled: true, nth, ..
                },
            ) => *nth,
            _ => None,
        })
    }
    pub(super) fn followup_event_binding(
        &self,
        witness: &TriggerEventWitness,
    ) -> Result<EventBinding, String> {
        Ok(EventBinding {
            player: witness.binding_player(),
            amount: witness.event_amount().cloned(),
            last_known: None,
            object_handles: vec![],
            object: witness
                .bound_facts()
                .cloned()
                .map(Ok)
                .or_else(|| {
                    witness
                        .binding_subject()
                        .map(|subject| self.object_before(subject))
                })
                .transpose()?
                .map(Box::new),
        })
    }

    pub(super) fn enqueue_trigger(
        &mut self,
        ability: EffectiveTriggerAbility,
        controller: PlayerId,
        source_facts: Option<ObjectBefore>,
        death_controller: Option<PlayerId>,
        (match_condition, entry_cast): (Option<ConditionEvidence>, Option<EntryCast>),
        (occurrence, witness, binding): (TriggerOccurrenceId, TriggerEventWitness, EventBinding),
    ) -> Result<TriggerId, String> {
        self.preflight_trigger_emission(1)?;
        let id = TriggerId(self.state.rules.next_trigger_id);
        self.rules_mut().next_trigger_id += 1;
        let source = source_facts.as_ref().map(|fact| fact.object);
        let source_handles = source
            .map(|source| self.capture_trigger_source_handles(source))
            .transpose()?
            .unwrap_or_default();
        let source_face = source_facts.as_ref().map_or(CardFace::Front, |fact| {
            face_after(fact.object.face, fact.transforms)
        });
        self.rules_mut().pending_triggers.push(PendingTrigger {
            source_face,
            death_controller,
            match_condition,
            entry_cast,
            id,
            source,
            controller,
            ability,
            source_facts: source_facts.clone(),
            source_handles,
            event: occurrence.clone(),
            witness: witness.clone(),
            binding,
        });
        self.record_event(Event::TriggerCollected {
            trigger_id: id,
            source,
            player: controller,
            ability,
            occurrence,
            witness,
            source_facts: source_facts.map(Box::new),
        })?;
        Ok(id)
    }

    pub(crate) fn preflight_trigger_emission(&mut self, additional: usize) -> Result<(), String> {
        self.check_stack_capacity(additional)?;
        let additional = u64::try_from(additional).map_err(|_| "trigger ID resource limit")?;
        if self
            .state
            .rules
            .next_trigger_id
            .checked_add(additional)
            .is_none()
        {
            return Err(self.capacity_error(RuleFault::TriggerIdCapacityExceeded {
                next: self.state.rules.next_trigger_id,
                additional,
            }));
        }
        self.preflight_stack_ids(additional)
    }
    pub(super) fn preflight_stack_ids(&mut self, additional: u64) -> Result<(), String> {
        // One stack ID per pending trigger, plus any new entries.
        let pending = u64::try_from(self.state.rules.pending_triggers.len())
            .map_err(|_| "stack ID resource limit")?;
        let requested = pending
            .checked_add(additional)
            .ok_or("stack ID resource limit")?;
        if u64::from(self.state.rules.next_stack_id)
            .checked_add(requested)
            .is_none_or(|end| end > u64::from(u32::MAX))
        {
            return Err(self.capacity_error(RuleFault::StackIdCapacityExceeded {
                next: self.state.rules.next_stack_id,
                additional: requested,
            }));
        }
        Ok(())
    }
    pub(super) fn apnap_seats(&self) -> impl Iterator<Item = PlayerId> {
        let anchor = self.state.rules.turn_owner.0;
        (0..4).map(move |offset| PlayerId((anchor + offset) % 4))
    }
    pub(super) fn apnap_players(&self) -> Vec<PlayerId> {
        self.apnap_seats().filter(|p| self.is_live(*p)).collect()
    }
    pub(crate) fn begin_trigger_placement(
        &mut self,
        resume: Frame,
        cleanup: bool,
        changed: bool,
    ) -> Result<bool, String> {
        if self.state.rules.pending_triggers.is_empty() {
            return Ok(false);
        }
        let live = self.live_players();
        self.rules_mut()
            .pending_triggers
            .retain(|t| live.contains(&t.controller));
        if self.state.rules.pending_triggers.is_empty() {
            return Ok(false);
        }
        self.rules_mut().frame = Frame::TriggerOrder {
            placement: TriggerPlacement {
                resume: self.save_frame(resume),
                cleanup,
                changed,
                remaining: self.apnap_players(),
                before: self.state.rules.next_trigger_id,
                order: vec![],
            },
        };
        Ok(true)
    }
    fn group_ids(&self, placement: &TriggerPlacement) -> Vec<TriggerId> {
        let Some(player) = placement.remaining.first() else {
            return vec![];
        };
        self.state
            .rules
            .pending_triggers
            .iter()
            .filter(|t| t.id.0 < placement.before && t.controller == *player)
            .map(|t| t.id)
            .collect()
    }
    pub(crate) fn trigger_order_ids(&self) -> Vec<TriggerId> {
        if let Frame::TriggerOrder { placement } = &self.state.rules.frame {
            if placement.order.is_empty() {
                self.group_ids(placement)
            } else {
                vec![]
            }
        } else {
            vec![]
        }
    }

    pub(super) fn trigger_request(&self) -> Result<Option<Decision<Rules>>, String> {
        let Frame::TriggerOrder { placement } = &self.state.rules.frame else {
            return Ok(None);
        };
        let ids = self.trigger_order_ids();
        if ids.len() < 2 {
            return Ok(None);
        }
        let player = *placement
            .remaining
            .first()
            .ok_or("missing trigger controller")?;
        let count = ids.len() as u32;
        Ok(Some(
            self.order(
                player,
                Reason::OrderTriggers,
                ids.into_iter()
                    .map(|trigger| Candidate::Trigger { trigger })
                    .collect(),
                count,
            ),
        ))
    }

    fn finish_trigger_placement(&mut self, placement: TriggerPlacement) -> Result<(), String> {
        self.rules_mut().frame = Frame::Stabilize {
            resume: placement.resume,
            cleanup: placement.cleanup,
            changed: placement.changed,
        };
        Ok(())
    }
    // CR 117.5/603.3b-d: finish all SBAs first; place each controller's
    // triggers in their chosen bottom-to-top order, active player first.
    // Targets are chosen as each invocation is placed, with no priority or
    // mana window between placements. Then check SBAs/pending triggers again.
    pub(super) fn trigger_step(&mut self, frame: Frame) -> Result<(), String> {
        match frame {
            Frame::TriggerOrder { mut placement } => {
                if !placement.order.is_empty() {
                    let id = placement.order.remove(0);
                    let index = self
                        .state
                        .rules
                        .pending_triggers
                        .iter()
                        .position(|t| t.id == id)
                        .ok_or("missing ordered trigger")?;
                    let trigger = self.rules_mut().pending_triggers.remove(index);
                    trigger.binding.validate(self, &trigger.witness)?;
                    self.validate_match_condition(
                        &trigger.instance(),
                        trigger.match_condition.as_ref(),
                    )?;
                    if !self.is_live(trigger.controller) {
                        self.rules_mut().frame = Frame::TriggerOrder { placement };
                        return Ok(());
                    }
                    let stack_id = StackId(self.state.rules.next_stack_id);
                    self.rules_mut().next_stack_id = self
                        .state
                        .rules
                        .next_stack_id
                        .checked_add(1)
                        .ok_or("stack ID resource limit")?;
                    let targeted = match trigger.ability {
                        EffectiveTriggerAbility::Intrinsic { .. } => {
                            let ability = self.effective_trigger(
                                trigger.source_id()?,
                                trigger.source_face,
                                trigger.ability,
                            )?;
                            !ability.program.targets.is_empty() || ability.modal.is_some()
                        }
                        EffectiveTriggerAbility::Followup { creator } => {
                            !self.resolution_trigger_program(creator)?.targets.is_empty()
                        }
                        EffectiveTriggerAbility::Rule { .. } => false,
                    };
                    let zero = ManaCost {
                        generic: Quantity::zero(),
                        colored: vec![],
                    };
                    // CR 701.27f: the transform count as an ability is put on
                    // the stack, or as a delayed trigger was created.
                    let source_transforms = match trigger.ability {
                        EffectiveTriggerAbility::Followup { creator } => {
                            self.resolution_trigger_transforms(creator)?
                        }
                        EffectiveTriggerAbility::Intrinsic { .. } => {
                            self.current(trigger.source_id()?).map_or_else(
                                |_| trigger.source_facts.as_ref().map_or(0, |f| f.transforms),
                                |o| o.transforms,
                            )
                        }
                        EffectiveTriggerAbility::Rule { .. } => 0,
                    };
                    self.rules_mut().stack.push(StackInstance {
                        target_triggers: vec![],
                        mode_mask: None,
                        hybrid_colors: vec![],
                        cost_lock: None,
                        selected_additional_costs: None,

                        x: None,
                        death_controller: trigger.death_controller,
                        sacrificed: None,
                        sacrificed_set: vec![],
                        chosen_payment: vec![],
                        effect_source_handles: vec![],
                        source_facts: trigger.source_facts.clone(),
                        entity_targets: vec![],
                        announced_entity_targets: vec![],
                        stack_targets: vec![],
                        announced_stack_targets: vec![],
                        source_face: trigger.source_face,
                        source_transforms,
                        kind: StackKind::Triggered {
                            match_condition: trigger.match_condition,
                            entry_cast: trigger.entry_cast,
                            ability: trigger.ability,

                            source_handles: trigger.source_handles,
                            trigger_id: id,
                            event: trigger.event,
                            witness: trigger.witness,
                            binding: trigger.binding,
                        },
                        player_targets: vec![],
                        id: stack_id,
                        source: trigger.source,
                        controller: trigger.controller,
                        targets: vec![],
                        announced_targets: vec![vec![]; 4],
                        paid: (!targeted).then_some(zero.clone()),
                        mana_uncounterable: false,
                        without_mana_cost: false,
                        cast_children: vec![],
                        departure: StackDeparture::Unchanged,
                        total_cost: zero,
                        play_permission: None,
                        cast_from: trigger
                            .source_facts
                            .as_ref()
                            .map_or(Zone::Stack, |f| f.zone),
                    });
                    placement.changed |= placement.cleanup;
                    self.rules_mut().passes.clear();
                    if targeted {
                        self.rules_mut().frame = Frame::TriggerTargets {
                            placement,
                            stack_id,
                        };
                    } else {
                        self.record_event(Event::TriggerPlaced {
                            trigger_id: id,
                            stack_id,
                            player: trigger.controller,
                        })?;
                        self.rules_mut().frame = Frame::TriggerOrder { placement };
                    }
                } else if self.trigger_request()?.is_some() {
                    let input = self
                        .rules_mut()
                        .pending
                        .take()
                        .ok_or("missing trigger ordering input")?;
                    let order = input.triggers()?;
                    self.record_event(Event::TriggersOrdered {
                        player: input.player,
                        order: order.clone(),
                    })?;
                    placement.order = order;
                    self.rules_mut().frame = Frame::TriggerOrder { placement };
                } else if placement.remaining.is_empty() {
                    self.finish_trigger_placement(placement)?;
                } else {
                    let candidates = self.group_ids(&placement);
                    if candidates.is_empty() {
                        placement.remaining.remove(0);
                    } else {
                        placement.order = candidates;
                    }
                    self.rules_mut().frame = Frame::TriggerOrder { placement };
                }
            }
            Frame::TriggerTargets {
                placement,
                stack_id,
            } => {
                if !self.top_has_target_domain()? {
                    self.rules_mut().pending = None;
                    return self.reject_trigger_placement(
                        placement,
                        stack_id,
                        TriggerPlacementFailure::NoLegalTargets,
                    );
                }
                if self.unbound_modes(self.top()?)? {
                    return self.bind_trigger_modes(placement, stack_id);
                }
                if self.program()?.targets.first().is_some_and(|t| {
                    matches!(
                        t.domain,
                        TargetDomain::BattlefieldPermanent
                            | TargetDomain::ControlledBattlefieldPermanent
                            | TargetDomain::BattlefieldCreature
                            | TargetDomain::ControlledBattlefieldCreature
                            | TargetDomain::OwnGraveyardCreatureCard
                            | TargetDomain::GraveyardCard { .. }
                            | TargetDomain::OwnGraveyardCard
                    )
                }) {
                    return self.bind_trigger_object_targets(placement, stack_id);
                }
                if self.program()?.targets.first().is_some_and(|t| {
                    matches!(
                        t.domain,
                        TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker
                    )
                }) {
                    return self.bind_trigger_entity_targets(placement, stack_id);
                }
                let input = self
                    .rules_mut()
                    .pending
                    .take()
                    .ok_or("missing trigger target input")?;
                let players = input.players()?;
                let top = self
                    .rules_mut()
                    .stack
                    .last_mut()
                    .ok_or("missing targeted trigger")?;
                if top.id != stack_id {
                    return Err("targeted trigger identity invariant".into());
                }
                let StackKind::Triggered { trigger_id, .. } = top.kind else {
                    return Err("targeted trigger kind invariant".into());
                };
                top.player_targets = players;
                top.paid = Some(top.total_cost.clone());
                let controller = top.controller;
                self.record_event(Event::TriggerPlaced {
                    trigger_id,
                    stack_id,
                    player: controller,
                })?;
                self.rules_mut().frame = Frame::TriggerOrder { placement };
            }
            _ => return Err("trigger placement frame invariant".into()),
        }
        Ok(())
    }
    pub(super) fn revalidate_trigger_departure(&mut self) -> Result<(), String> {
        let live = self.live_players();
        self.rules_mut()
            .pending_triggers
            .retain(|t| live.contains(&t.controller));
        let revalidate = |mut placement: TriggerPlacement, game: &RulesTxn| {
            placement.remaining.retain(|p| game.is_live(*p));
            placement.order.retain(|id| {
                game.state
                    .rules
                    .pending_triggers
                    .iter()
                    .any(|t| t.id == *id)
            });
            placement
        };
        match &self.state.rules.frame {
            Frame::TriggerOrder { placement } => {
                self.rules_mut().frame = Frame::TriggerOrder {
                    placement: revalidate(placement.clone(), self),
                };
                if self
                    .state
                    .rules
                    .pending
                    .as_ref()
                    .is_some_and(|p| self.validate_pending(p).is_err())
                {
                    self.rules_mut().pending = None;
                }
            }
            Frame::TriggerTargets {
                placement,
                stack_id,
            } => {
                let stack_id = *stack_id;
                let placement = revalidate(placement.clone(), self);
                if !self.state.rules.stack.iter().any(|s| s.id == stack_id) {
                    self.rules_mut().pending = None;
                    self.rules_mut().frame = Frame::TriggerOrder { placement };
                } else {
                    self.rules_mut().frame = Frame::TriggerTargets {
                        placement,
                        stack_id,
                    };
                    if self
                        .state
                        .rules
                        .pending
                        .as_ref()
                        .is_some_and(|p| self.validate_pending(p).is_err())
                    {
                        self.rules_mut().pending = None;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn validate_trigger_source(
        &self,
        source: ObjectId,
        face: CardFace,
        ability: EffectiveTriggerAbility,
        controller: PlayerId,
        fact: &ObjectBefore,
        handles: &[publish::StoredObjectHandle],
    ) -> Result<(), String> {
        let intrinsic = match ability {
            EffectiveTriggerAbility::Intrinsic { .. } => {
                Some(self.effective_trigger(source, face, ability)?)
            }
            EffectiveTriggerAbility::Followup { .. } => None,
            EffectiveTriggerAbility::Rule { .. } => {
                return Err("object source on a rule trigger".into());
            }
        };
        // CR 712.18: only a transforming card's ability can come from a
        // face other than the one its incarnation entered with. A bound
        // entrant's witness preserves its controller at entry even if a
        // later departure refreshes the source facts under different control.
        if controller.0 >= 4
            || (face != source.face && !self.definition(source.card)?.transforms())
            || fact.object != source
            || fact.owner
                != self
                    .state
                    .rules
                    .cards
                    .get(&source.card)
                    .ok_or("snapshot unknown trigger source")?
                    .owner
            || fact.controller.0 >= 4
            || fact.default_controller.0 >= 4
            || intrinsic.is_some_and(|definition| {
                // CR 702.29c: a discard of this card triggers from the
                // graveyard it was put into, under its owner's control.
                let graveyard = definition.condition.pattern().discards_source();
                let (expected, actual) = if graveyard {
                    (
                        FunctioningZone::Graveyard,
                        Zone::Graveyard { owner: fact.owner },
                    )
                } else if definition.condition.pattern().casts_source() {
                    (FunctioningZone::Stack, Zone::Stack)
                } else {
                    (FunctioningZone::Battlefield, Zone::Battlefield)
                };
                definition.functioning_zone != expected
                    || fact.zone != actual
                    || (graveyard
                        && (fact.controller != fact.owner || controller != fact.owner))
                    // CR 603.3a: a spell's ability is controlled by the
                    // spell's controller, who may have cast another
                    // player's card (CR 608.2g).
                    || (expected == FunctioningZone::Stack && controller != fact.controller)
                    || (*definition.condition.pattern() == EventPattern::self_enters()
                        && !captures_event_object_handles(&definition)
                        && fact.controller != controller)
            })
            || handles.len() != 4
        {
            return Err("snapshot trigger source invariant".into());
        }
        self.validate_fact_identity(fact)
    }
    fn valid_entry_subject(
        &self,
        entrant: &ObjectBefore,
        movement: Option<&MoveOutcome>,
    ) -> Result<bool, String> {
        self.validate_fact_identity(entrant)?;
        let token = self.state.rules.tokens.get(&entrant.object.card);
        let actual_entry = match movement {
            Some(m) => {
                token.is_none_or(|t| {
                    t.is_copy() && m.from == Zone::Stack && m.previous.incarnation == 0
                }) && m.destination == Zone::Battlefield
                    && match m.from {
                        Zone::Battlefield => false,
                        Zone::Stack | Zone::Exile => true,
                        Zone::Hand { owner }
                        | Zone::Library { owner }
                        | Zone::Command { owner }
                        | Zone::Graveyard { owner } => owner == entrant.owner,
                    }
                    && m.successor == entrant.object
                    && m.previous.card == m.successor.card
                    && m.previous.incarnation.checked_add(1) == Some(m.successor.incarnation)
            }
            None => {
                token.is_some_and(|t| !t.is_copy())
                    && entrant.object.incarnation == 0
                    && entrant.default_controller == entrant.owner
            }
        };
        // The historical controller is a seat of this game, though that
        // player may since have left it (CR 800.4a).
        let seated = |p: PlayerId| self.state.rules.original_seating.contains(&p);
        Ok(actual_entry
            && seated(entrant.controller)
            && seated(entrant.default_controller)
            && entrant.marked_damage == Quantity::zero()
            && !entrant.deathtouch_damage
            && !entrant.attack_ready
            && self
                .state
                .rules
                .cards
                .get(&entrant.object.card)
                .is_some_and(|c| c.owner == entrant.owner))
    }
    fn valid_cast_facts(&self, cast: &CastOccurrence) -> Result<bool, String> {
        self.validate_fact_identity(&cast.spell)?;
        Ok(cast.history.turn_number > 0
            && cast.history.turn_number <= self.state.rules.turn.number
            && (!cast.history.first_from_exile || cast.cast_from == Zone::Exile)
            && (!cast.history.first_overall
                || cast.cast_from != Zone::Exile
                || cast.history.first_from_exile)
            && cast.stack_id.0 < self.state.rules.next_stack_id
            && cast.caster.0 < 4
            && cast.spell.controller == cast.caster
            && cast.spell.default_controller.0 < 4
            && cast.spell.zone == Zone::Stack
            && !self
                .state
                .rules
                .tokens
                .contains_key(&cast.spell.object.card)
            && !cast.spell.characteristics.has_type(CardKind::Land)
            && self
                .state
                .rules
                .cards
                .get(&cast.spell.object.card)
                .is_some_and(|c| c.owner == cast.spell.owner)
            && (matches!(cast.cast_from, Zone::Hand { owner } | Zone::Command { owner } | Zone::Graveyard { owner } if owner == cast.spell.owner)
                || cast.cast_from == Zone::Exile)
            && (!cast.priority_paid_exile || cast.cast_from == Zone::Exile)
            && cast.x.as_ref().is_none_or(|x| !x.is_negative())
            && cast
                .targets
                .iter()
                .all(|t| self.state.rules.cards.contains_key(&t.card)))
    }

    fn validate_trigger_witness(
        &self,
        source: ObjectId,
        face: CardFace,
        ability: EffectiveTriggerAbility,
        controller: PlayerId,
        death_controller: Option<PlayerId>,
        evidence: (&TriggerEventWitness, bool),
    ) -> Result<(), String> {
        let definition = self.effective_trigger(source, face, ability)?;
        let pattern = definition.condition.pattern();
        let mut alternatives = pattern.alternatives();
        let first = alternatives.next().ok_or("missing trigger event")?;
        let check = |pattern| {
            self.validate_trigger_branch(
                source,
                controller,
                death_controller,
                (&definition, pattern, evidence),
            )
        };
        let result = check(first);
        if result.is_ok() || alternatives.any(|branch| check(branch).is_ok()) {
            Ok(())
        } else {
            result
        }
    }

    fn validate_trigger_branch(
        &self,
        source: ObjectId,
        controller: PlayerId,
        death_controller: Option<PlayerId>,
        (definition, pattern, (witness, has_object_handles)): (
            &TriggeredAbility,
            &EventPattern,
            (&TriggerEventWitness, bool),
        ),
    ) -> Result<(), String> {
        // CR 500.1: no turn ends while the ability waits or is on the stack,
        // so "during your turn" still names the current active player.
        if definition.condition.your_turn() && self.state.rules.active != Some(controller) {
            return Err("snapshot your-turn trigger outside its controller's turn".into());
        }
        // The accepted-input journal authenticates the historical attachment;
        // an observer can move to another creature before its ability resolves,
        // so a host is any object other than the source itself.
        let identity = |subject: ObjectId| {
            move |r: &Ref| match r {
                Ref::Source => Some(source),
                Ref::AttachedTo => (subject != source).then_some(subject),
                _ => None,
            }
        };
        let token = |object: ObjectId| self.state.rules.tokens.contains_key(&object.card);
        // CR 800.4a: the frozen facts are the object's at the event, when its
        // controller was in the game; a later departure does not undo them.
        let frozen = |facts| Frozen {
            facts,
            token: token(facts.object),
            live: true,
        };
        // CR 700.4: a pattern that names a creature reviewed the dying or
        // entering card as a creature card.
        let creature_card = |pred: &Pred, object: ObjectId| -> Result<bool, String> {
            Ok(!pred.0.contains(&Atom::Type {
                kind: CardKind::Creature,
            }) || self.object_creature_possible(object)?)
        };
        // CR 603.10a: exactly the reviewed opponent-death row freezes the
        // dying creature's controller, pending or on the stack alike.
        let binds_object = captures_event_object_handles(definition);
        if binds_object != has_object_handles
            || (binds_object
                && !matches!(
                    witness,
                    TriggerEventWitness::Entered { .. }
                        | TriggerEventWitness::CreatureAttacked { .. }
                        | TriggerEventWitness::BlockedByCreature { .. }
                ))
        {
            return Err("snapshot event object handles invariant".into());
        }
        let binds = binds_death_controller(definition);
        if death_controller.is_some() != binds
            || death_controller.is_some_and(|p| p.0 >= 4 || p == controller)
        {
            return Err("snapshot X/death LKI binding invariant".into());
        }
        let valid = match witness {
            TriggerEventWitness::Grouped { player, members } => {
                self.valid_grouped_match(source, controller, definition, pattern, *player, members)?
            }
            TriggerEventWitness::CounterChanged {
                member,
                change,
                holder,
            } => {
                self.validate_fact_identity(holder)?;
                holder.zone == Zone::Battlefield
                    && matches!(change.holder, CounterHolder::Permanent { object, controller }
                        if object == holder.object && controller == holder.controller)
                    && !change.previous.is_negative()
                    && !change.current.is_negative()
                    && change.placed_by.is_none_or(|player| player.0 < 4)
                    && change
                        .timestamp
                        .is_none_or(|timestamp| timestamp < self.state.rules.next_batch_id)
                    && change.with_entry.as_ref().is_none_or(|entry| {
                        change.previous == Quantity::zero()
                            && entry.occurrence == member.occurrence
                            && entry.member < member.member
                    })
                    && matches!(pattern, EventPattern::CounterThreshold { object: pred, counter, threshold, increasing }
                        if change.counter == *counter
                            && change.crosses(*threshold, *increasing)
                            && holds(pred, Some(&frozen(holder)), controller, holder.object,
                                &identity(holder.object)))
            }
            TriggerEventWitness::LorePlaced { member, change } => {
                witness.subject() == Some(source)
                    && matches!(change.holder, CounterHolder::Permanent { controller, .. }
                        if controller.0 < 4)
                    && change.counter == kir::CounterKind::Lore
                    && change.placed_by.is_some_and(|player| player.0 < 4)
                    && change
                        .timestamp
                        .is_some_and(|ts| ts < self.state.rules.next_batch_id)
                    && change.with_entry.as_ref().is_none_or(|entry| {
                        change.previous == Quantity::zero()
                            && entry.occurrence == member.occurrence
                            && entry.member < member.member
                    })
                    && matches!(pattern, EventPattern::SagaChapter { number }
                        if sagas::crosses_chapter(&change.previous, &change.current, *number))
            }
            TriggerEventWitness::ResolutionPaid { .. }
            | TriggerEventWitness::ResolutionMoved { .. } => false,
            TriggerEventWitness::PermanentLeftGame { object, owner } => {
                self.state
                    .rules
                    .cards
                    .get(&object.card)
                    .is_some_and(|card| card.owner == *owner)
                    && !self.is_live(*owner)
                    && matches!(pattern, EventPattern::LeavesBattlefield { object: pred, .. }
                        if identity_holds(pred, *object, &identity(*object)))
            }
            TriggerEventWitness::DamageDealt {
                kind,
                transaction,
                damage,
                match_source,
            } => {
                let fact = &damage.source;
                self.validate_fact_identity(fact)?;
                if let Some(appearance) = match_source {
                    self.validate_fact_identity(appearance)?;
                    if appearance.object != fact.object
                        || appearance.owner != fact.owner
                        || appearance.default_controller != fact.default_controller
                        || appearance.controller.0 >= 4
                        || appearance.default_controller.0 >= 4
                        || appearance.marked_damage.is_negative()
                    {
                        return Err("snapshot damage match appearance invariant".into());
                    }
                }
                transaction.0 < self.state.rules.next_damage_transaction_id
                    && (damage.id.0 as usize) < self.damage_limit()
                    && damage.amount > Quantity::zero()
                    // CR 120.2, 510.1: combat damage comes from battlefield
                    // creatures; noncombat damage may also come from a
                    // resolving instant or sorcery on the stack. A permanent
                    // spell deals no damage there (CR 608.3).
                    && (fact.zone == Zone::Battlefield
                        || (*kind != DamageKind::Combat
                            && fact.zone == Zone::Stack
                            && (fact.characteristics.has_type(CardKind::Instant)
                                || fact.characteristics.has_type(CardKind::Sorcery))))
                    // CR 510.1: only creatures deal combat damage.
                    && (*kind != DamageKind::Combat
                        || fact.characteristics.has_type(CardKind::Creature))
                    && (*kind != DamageKind::Combat || fact.controller == damage.controller)
                    && fact.controller.0 < 4
                    && damage.controller.0 < 4
                    && controller.0 < 4
                    && fact.default_controller.0 < 4
                    && self
                        .state
                        .rules
                        .cards
                        .get(&fact.object.card)
                        .is_some_and(|c| c.owner == fact.owner)
                    && matches!(damage.recipient, DamageRecipient::Player { player } if player.0 < 4)
                    && pattern.object().is_some_and(Pred::reads_characteristics) == match_source.is_some()
                    && grouping::damage_holds(
                        pattern,
                        *kind,
                        damage,
                        match_source.as_deref().map(frozen),
                        controller,
                        &identity(fact.object),
                    )
                    && death_controller.is_none()
                // No live source/recipient or current combat requirement. CR
                // 113.7a/800.4 preserve a surviving controller's invocation.
                // Accepted-input replay proves actual member/kind/final amount
                // and the separately frozen match appearance, including coherent
                // rehashed lies that satisfy these guards.
            }
            TriggerEventWitness::PlayerAttacked { attacker, defender } => {
                matches!(pattern, EventPattern::AttachedPlayerAttacked)
                    && attacker != defender
                    && self.state.rules.original_seating.contains(attacker)
                    && self.state.rules.original_seating.contains(defender)
                    && self.state.rules.turn_owner == *attacker
                    && death_controller.is_none()
            }
            TriggerEventWitness::AttackDeclared { player, attackers } => {
                let mut distinct = BTreeSet::new();
                for attacker in attackers {
                    self.validate_fact_identity(attacker)?;
                    if attacker.zone != Zone::Battlefield
                        || attacker.controller != *player
                        || !attacker.characteristics.has_type(CardKind::Creature)
                        || !distinct.insert(attacker.object)
                    {
                        return Err("snapshot attack declaration member invariant".into());
                    }
                }
                !attackers.is_empty()
                    && self.state.rules.original_seating.contains(player)
                    && death_controller.is_none()
                    && attack_declaration_holds(pattern, witness, controller, |attacker, pred| {
                        holds(
                            pred,
                            Some(&frozen(attacker)),
                            controller,
                            attacker.object,
                            &identity(attacker.object),
                        )
                    })
            }
            TriggerEventWitness::CreatureAttacked {
                attacker,
                defender_player_id,
                alone,
                outpowered,
                most_life,
                ..
            } => {
                // CR 603.3a: the controller of the attacking source at the
                // event controls its own attack trigger.
                if attacker.object == source && attacker.controller != controller {
                    return Err("snapshot invalid self-attack trigger controller".into());
                }
                self.validate_fact_identity(attacker)?;
                attacker.zone == Zone::Battlefield
                    && !attacker.tapped
                    && (attacker.attack_ready || attacker.keywords.contains(&KeywordAbility::Haste))
                    && !attacker.keywords.contains(&KeywordAbility::Defender)
                    && attacker.controller.0 < 4
                    && attacker.default_controller.0 < 4
                    && defender_player_id.0 < 4
                    && *defender_player_id != attacker.controller
                    && self
                        .state
                        .rules
                        .cards
                        .get(&attacker.object.card)
                        .is_some_and(|c| c.owner == attacker.owner)
                    && attacker.characteristics.has_type(CardKind::Creature)
                    && match pattern {
                        EventPattern::Attacks { attacker: pred } => holds(
                            pred,
                            Some(&frozen(attacker)),
                            controller,
                            attacker.object,
                            &identity(attacker.object),
                        ),
                        EventPattern::AttacksAlone { attacker: pred }
                        | EventPattern::AttacksWithGreaterPower { attacker: pred }
                        | EventPattern::AttacksPlayerWithMostLife { attacker: pred } => {
                            (match pattern {
                                EventPattern::AttacksAlone { .. } => *alone,
                                EventPattern::AttacksWithGreaterPower { .. } => *outpowered,
                                _ => *most_life,
                            }) && holds(
                                pred,
                                Some(&frozen(attacker)),
                                controller,
                                attacker.object,
                                &identity(attacker.object),
                            )
                        }
                        _ => false,
                    }
                    && death_controller.is_none()
                // Deliberately no current combat/player-liveness requirement:
                // CR 113.7a/800.4 preserve a surviving controller's invocation.
                // Accepted-input replay proves the actual declaration/facts.
            }
            TriggerEventWitness::BecameTarget {
                target,
                target_controller_live,
                actor,
                is_spell,
                controller_at_match,
            } => {
                *controller_at_match == controller
                    && self.valid_target_match(
                        source,
                        controller,
                        pattern,
                        Frozen {
                            live: *target_controller_live,
                            ..frozen(target)
                        },
                        *actor,
                        *is_spell,
                    )?
            }
            TriggerEventWitness::AttackerUnblocked {
                attacker,
                defender,
                controller_at_match,
            } => {
                self.validate_fact_identity(attacker)?;
                *controller_at_match == controller
                    && attacker.zone == Zone::Battlefield
                    && attacker.characteristics.has_type(CardKind::Creature)
                    && self.state.rules.original_seating.contains(defender)
                    && self
                        .state
                        .rules
                        .original_seating
                        .contains(&attacker.controller)
                    && self
                        .state
                        .rules
                        .original_seating
                        .contains(&attacker.default_controller)
                    && *defender != attacker.controller
                    && (attacker.object != source || attacker.controller == controller)
                    && self
                        .state
                        .rules
                        .cards
                        .get(&attacker.object.card)
                        .is_some_and(|card| card.owner == attacker.owner)
                    && matches!(pattern, EventPattern::AttacksUnblocked { attacker: pred }
                        if holds(pred, Some(&frozen(attacker)), controller, attacker.object, &identity(attacker.object)))
            }
            TriggerEventWitness::CardDrawn {
                player,
                controller_at_match,
                nth,
            } => {
                *controller_at_match == controller
                    && self.state.rules.original_seating.contains(player)
                    && ordinal_evidence(pattern, *nth)
                    && matches!(pattern, EventPattern::Draws { player: expected, .. }
                        if player_in(expected, Some(*player), controller))
            }
            // CR 119.9: replay proves the actual gain and its turn count.
            TriggerEventWitness::LifeGained {
                player,
                amount,
                controller_at_match,
                nth,
            } => {
                *controller_at_match == controller
                    && *amount > Quantity::zero()
                    && self.state.rules.original_seating.contains(player)
                    && ordinal_evidence(pattern, *nth)
                    && matches!(pattern, EventPattern::GainsLife { player: expected, .. }
                        if player_in(expected, Some(*player), controller))
                    && death_controller.is_none()
            }
            TriggerEventWitness::Discarded {
                player,
                movement,
                controller_at_match,
                cycled,
                card,
                nth,
            } => {
                if let Some(facts) = card {
                    self.validate_fact_identity(facts)?;
                }
                *controller_at_match == controller
                    && self.state.rules.original_seating.contains(player)
                    && movement.from == (Zone::Hand { owner: *player })
                    && matches!(movement.destination, Zone::Graveyard { .. })
                    && ordinal_evidence(pattern, *nth)
                    && (nth.is_none() || *cycled)
                    && matches!(pattern, EventPattern::Discards { player: expected, card: pred, cycled: cycle, .. }
                    if player_in(expected, Some(*player), controller)
                        && (!*cycle || *cycled)
                        // Accepted-input replay proves the cost that
                        // discarded it and the frozen card facts.
                        && match card {
                            Some(facts) => pred.reads_characteristics()
                                && facts.object == movement.successor
                                && facts.owner == *player
                                && holds(pred, Some(&frozen(facts)), controller,
                                    facts.object, &identity(facts.object)),
                            None => !pred.reads_characteristics()
                                && identity_holds(pred, movement.successor,
                                    &identity(movement.successor)),
                        })
                    && death_controller.is_none()
            }
            TriggerEventWitness::BlockedCreature {
                blocker,
                attacker,
                controller_at_match,
            }
            | TriggerEventWitness::BlockedByCreature {
                blocker,
                attacker,
                controller_at_match,
                ..
            } => {
                self.validate_fact_identity(blocker)?;
                self.validate_fact_identity(attacker)?;
                let blocker_side = matches!(witness, TriggerEventWitness::BlockedCreature { .. });
                let (source_facts, other_facts, pred, other) = match pattern {
                    EventPattern::BlockingPair {
                        subject: kir::BlockingSubject::Blocker,
                        blocker: pred,
                        attacker: other,
                    } if blocker_side => (blocker, attacker, pred, other),
                    EventPattern::BlockingPair {
                        subject: kir::BlockingSubject::Attacker,
                        attacker: pred,
                        blocker: other,
                    } if !blocker_side => (attacker, blocker, pred, other),
                    _ => return Err("snapshot blocking pair witness mismatch".into()),
                };
                let seated = |facts: &ObjectBefore| {
                    facts.zone == Zone::Battlefield
                        && facts.characteristics.has_type(CardKind::Creature)
                        && self
                            .state
                            .rules
                            .original_seating
                            .contains(&facts.controller)
                        && self
                            .state
                            .rules
                            .original_seating
                            .contains(&facts.default_controller)
                        && self
                            .state
                            .rules
                            .cards
                            .get(&facts.object.card)
                            .is_some_and(|card| card.owner == facts.owner)
                };
                // Accepted-input replay proves the declaration itself.
                *controller_at_match == controller
                    && seated(blocker)
                    && seated(attacker)
                    && blocker.object != attacker.object
                    && blocker.controller != attacker.controller
                    && holds(
                        pred,
                        Some(&frozen(source_facts)),
                        controller,
                        source_facts.object,
                        &identity(source_facts.object),
                    )
                    && holds(
                        other,
                        Some(&frozen(other_facts)),
                        controller,
                        other_facts.object,
                        &identity(other_facts.object),
                    )
                    && death_controller.is_none()
            }
            TriggerEventWitness::Blocked {
                blocker: facts,
                controller_at_match,
            }
            | TriggerEventWitness::BecameBlocked {
                attacker: facts,
                controller_at_match,
                ..
            }
            | TriggerEventWitness::PermanentDamaged {
                recipient: facts,
                controller_at_match,
                ..
            } => {
                self.validate_fact_identity(facts)?;
                if let TriggerEventWitness::PermanentDamaged { amount, .. } = witness
                    && *amount <= Quantity::zero()
                {
                    return Err("snapshot damaged permanent amount invariant".into());
                }
                if let TriggerEventWitness::BecameBlocked { defender, .. } = witness
                    && (!self.state.rules.original_seating.contains(defender)
                        || *defender == facts.controller)
                {
                    return Err("snapshot blocked attacker defender invariant".into());
                }
                let matched = match (witness, pattern) {
                    (
                        TriggerEventWitness::Blocked { .. },
                        EventPattern::Blocks { blocker: pred },
                    )
                    | (
                        TriggerEventWitness::BecameBlocked { .. },
                        EventPattern::BecomesBlocked { attacker: pred },
                    ) => {
                        facts.characteristics.has_type(CardKind::Creature)
                            && holds(
                                pred,
                                Some(&frozen(facts)),
                                controller,
                                facts.object,
                                &identity(facts.object),
                            )
                    }
                    (
                        TriggerEventWitness::PermanentDamaged { kind, .. },
                        EventPattern::IsDealtDamage {
                            object: pred,
                            combat,
                        },
                    ) => {
                        (!*combat || *kind == DamageKind::Combat)
                            && holds(
                                pred,
                                Some(&frozen(facts)),
                                controller,
                                facts.object,
                                &identity(facts.object),
                            )
                    }
                    _ => false,
                };
                matched
                    && *controller_at_match == controller
                    && facts.zone == Zone::Battlefield
                    && self
                        .state
                        .rules
                        .original_seating
                        .contains(&facts.controller)
                    && self
                        .state
                        .rules
                        .cards
                        .get(&facts.object.card)
                        .is_some_and(|c| c.owner == facts.owner)
                    && death_controller.is_none()
            }
            TriggerEventWitness::Sacrificed {
                player,
                object,
                controller_at_match,
            } => {
                self.validate_fact_identity(object)?;
                *controller_at_match == controller
                    && object.zone == Zone::Battlefield
                    && object.controller == *player
                    && self.state.rules.original_seating.contains(player)
                    && self
                        .state
                        .rules
                        .cards
                        .get(&object.object.card)
                        .is_some_and(|c| c.owner == object.owner)
                    && matches!(pattern, EventPattern::Sacrifices { player: expected, object: pred }
                        if player_in(expected, Some(*player), controller)
                            && holds(pred, Some(&frozen(object)), controller, object.object,
                                &identity(object.object)))
                    && death_controller.is_none()
            }
            TriggerEventWitness::SpellCast { cast } => {
                for facts in &cast.target_facts {
                    self.validate_fact_identity(facts)?;
                }
                // The recorded facts are the announced targets still on the
                // battlefield as the spell became cast, in order (CR 115.9b),
                // and only for an observer that read them.
                let reads_targets =
                    matches!(pattern, EventPattern::Cast { target, .. } if !target.is_empty());
                let mut announced = cast.targets.iter();
                self.valid_cast_facts(cast)?
                    && ordinal_evidence(pattern, cast.nth)
                    && self.validate_cast_copy_target(
                        cast,
                        spell_copy::program_copies_spell(&definition.program),
                    )?
                    && cast.turn_casts_through_event.is_some_and(|counts| {
                        cast.history.turn_number == self.state.rules.turn.number
                            && counts
                                .get(cast.caster.0 as usize)
                                .and_then(|count| count.checked_sub(1))
                                .and_then(|index| {
                                    self.state
                                        .rules
                                        .cast_history
                                        .get(cast.caster.0 as usize)?
                                        .spells
                                        .get(index as usize)
                                })
                                .is_some_and(|fact| fact.object == cast.spell.object)
                            && counts
                                .iter()
                                .zip(&self.state.rules.cast_history)
                                .all(|(&count, history)| count as usize <= history.spells.len())
                    })
                    && (reads_targets || cast.target_facts.is_empty())
                    && cast
                        .target_facts
                        .iter()
                        .all(|f| f.zone == Zone::Battlefield && announced.any(|t| *t == f.object))
                    && cast.comparison_types.iter().all(CreatureTypeSet::valid)
                    && match pattern {
                        // CR 106.6, 603.7e: the unit's own caster controls the
                        // trigger; replay proves the unit was spent.
                        EventPattern::ManaSpent { spell } => {
                            controller == cast.caster
                                && cast.comparison_types.len()
                                    == type_comparison_sets(spell).count()
                                && spent_on(spell, cast, controller)
                        }
                        _ => {
                            cast.comparison_types.is_empty()
                                && matches!(pattern, EventPattern::Cast { caster, spell, targets_source, target, .. }
                        if player_in(caster, Some(cast.caster), controller)
                            && (!*targets_source || cast.targets.contains(&source))
                            && (target.is_empty() || cast.target_facts.iter().any(|f| {
                                f.zone == Zone::Battlefield
                                    && holds(target, Some(&frozen(f)), controller, f.object,
                                        &identity(f.object))
                            }))
                            && holds(spell, Some(&Frozen { facts: &cast.spell, token: false,
                                live: true }), controller,
                                cast.spell.object, &identity(cast.spell.object)))
                        }
                    }
                    && death_controller.is_none()
            }

            TriggerEventWitness::StepBegan {
                turn,
                owner,
                active,
            } => {
                turn.number > 0
                    && turn.number <= self.state.rules.turn.number
                    && owner.0 < 4
                    && active.is_none_or(|p| p == *owner)
                    && matches!(pattern, EventPattern::StepBegins { step, active: player }
                        if step_matches(*step, turn) && player_in(player, *active, controller))
                    && death_controller.is_none()
            }
            TriggerEventWitness::TokenEntered { object } => {
                self.state
                    .rules
                    .tokens
                    .get(&object.card)
                    .is_some_and(|t| !t.is_copy())
                    && object.incarnation == 0
                    && matches!(pattern, EventPattern::Enters { object: pred }
                        if !pred.reads_characteristics() && !binds_object
                            && identity_holds(pred, *object, &identity(*object)))
                    && death_controller.is_none()
            }
            TriggerEventWitness::Tapped {
                object,
                controller: at_tap,
            } => {
                matches!(pattern, EventPattern::BecomesTapped { object: pred }
                    if pred.is_ref(Ref::Source) && identity_holds(pred, *object, &identity(*object)))
                    && *object == source
                    && *at_tap == controller
                    && death_controller.is_none()
            }
            TriggerEventWitness::TurnedFaceUp {
                object,
                controller: at_turn,
            } => {
                matches!(pattern, EventPattern::TurnedFaceUp { object: pred }
                    if pred.is_ref(Ref::Source) && identity_holds(pred, *object, &identity(*object)))
                    && *object == source
                    && *at_turn == controller
                    && death_controller.is_none()
            }
            TriggerEventWitness::Entered {
                entrant, movement, ..
            } => {
                death_controller.is_none()
                    && self.valid_entry_subject(entrant, movement.as_ref())?
                    && entrant.zone == Zone::Battlefield
                    && matches!(pattern, EventPattern::Enters { object: pred }
                        if (pred.reads_characteristics() || binds_object)
                            && (entrant.object != source || entrant.controller == controller)
                            && holds(pred, Some(&frozen(entrant)), controller, entrant.object,
                                &identity(entrant.object)))
            }
            TriggerEventWitness::ZoneChange { change: m, .. } => {
                let subject = if witness.enters() {
                    m.successor
                } else {
                    m.previous
                };
                self.state.rules.cards.contains_key(&m.previous.card)
                    && m.successor.card == m.previous.card
                    && m.previous.incarnation.checked_add(1) == Some(m.successor.incarnation)
                    && (match pattern {
                        EventPattern::Dies { object: pred } => {
                            witness.dies()
                                && self
                                    .state
                                    .rules
                                    .cards
                                    .get(&subject.card)
                                    .is_some_and(|card| {
                                        m.destination == (Zone::Graveyard { owner: card.owner })
                                    })
                                && identity_holds(pred, subject, &identity(subject))
                                && creature_card(pred, subject)?
                        }
                        // CR 603.6c: replay proves the departed facts.
                        EventPattern::LeavesBattlefield {
                            object: pred,
                            without_dying,
                        } => {
                            witness.leaves()
                                && !(*without_dying && witness.dies())
                                && identity_holds(pred, subject, &identity(subject))
                        }
                        // An entry whose pattern read characteristics
                        // retains them as `Entered`.
                        EventPattern::Enters { object: pred } => {
                            witness.enters()
                                && !pred.reads_characteristics()
                                && !binds_object
                                && identity_holds(pred, subject, &identity(subject))
                        }
                        _ => false,
                    })
            }
        };
        if !valid {
            return Err("snapshot trigger event witness invariant".into());
        }
        Ok(())
    }
    fn valid_trigger_occurrence(
        &self,
        event: &TriggerOccurrenceId,
        witness: &TriggerEventWitness,
    ) -> bool {
        match (event, witness) {
            (TriggerOccurrenceId::Cast(id), TriggerEventWitness::SpellCast { cast }) => {
                id.cast == cast.stack_id && id.cast.0 < self.state.rules.next_stack_id
            }
            (TriggerOccurrenceId::ManaSpent(id), TriggerEventWitness::SpellCast { cast }) => {
                id.cast == cast.stack_id && id.cast.0 < self.state.rules.next_stack_id
            }
            (
                TriggerOccurrenceId::Target(id),
                TriggerEventWitness::BecameTarget {
                    target,
                    actor,
                    is_spell,
                    ..
                },
            ) => {
                id.targeting.0 < self.state.rules.next_stack_id
                    && self.entry(id.targeting).map_or(true, |entry| {
                        entry.controller == *actor
                            && entry.kind.is_spell() == *is_spell
                            && Self::targeted_permanents(entry).contains(&target.object)
                            && self.stack_entry_complete(entry)
                    })
            }
            (
                TriggerOccurrenceId::Batch(id),
                TriggerEventWitness::LorePlaced { member, .. }
                | TriggerEventWitness::CounterChanged { member, .. }
                | TriggerEventWitness::ZoneChange { member, .. },
            ) => member.occurrence == *id && id.batch < self.state.rules.next_batch_id,
            (TriggerOccurrenceId::Batch(id), TriggerEventWitness::Grouped { members, .. }) => {
                members
                    .first()
                    .is_some_and(|member| member.id.occurrence == *id)
                    && id.batch < self.state.rules.next_batch_id
            }
            (TriggerOccurrenceId::Batch(id), w) => {
                !matches!(
                    w,
                    TriggerEventWitness::SpellCast { .. }
                        | TriggerEventWitness::BecameTarget { .. }
                ) && id.batch < self.state.rules.next_batch_id
            }
            _ => false,
        }
    }

    fn validate_trigger_occurrence<'a>(
        source: Option<ObjectId>,
        face: CardFace,
        ability: EffectiveTriggerAbility,
        event: &'a TriggerOccurrenceId,
        witness: &TriggerEventWitness,
        seen: &mut TriggerOccurrences<'a>,
    ) -> Result<(), String> {
        if matches!(ability, EffectiveTriggerAbility::Followup { .. }) {
            return Ok(());
        }
        let subject = witness.subject();
        let damage_member = match witness {
            TriggerEventWitness::DamageDealt { damage, .. } => Some(damage.id),
            _ => None,
        };
        let group_player = match witness {
            TriggerEventWitness::Grouped { player, .. } => *player,
            _ => None,
        };
        if !seen.members.insert(TriggerMember {
            source,
            face,
            ability,
            event,
            subject,
            damage: damage_member,
            group_player,
        }) {
            return Err("snapshot duplicate trigger occurrence".into());
        }
        // CR 400.7, 603.2c: a particular incarnation enters once and dies
        // once, even if a saved trigger gives it a second occurrence ID.
        let movement = if witness.enters() {
            Some(TriggerMovement::Entry)
        } else if witness.dies() {
            Some(TriggerMovement::Death)
        } else {
            None
        };
        if let Some(movement) = movement
            && let Some(subject) = subject
            && let Some(source) = source
            && !seen
                .movements
                .insert((source, face, ability, subject, movement))
        {
            return Err("snapshot duplicate trigger movement".into());
        }
        Ok(())
    }
    pub(crate) fn validate_trigger_entry(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<TriggerId>, String> {
        let StackKind::Triggered {
            ability,

            source_handles,
            trigger_id,
            event,
            witness,
            match_condition,
            entry_cast,
            binding,
        } = &entry.kind
        else {
            return Ok(None);
        };
        binding.validate(self, witness)?;
        if let EffectiveTriggerAbility::Rule { ability } = *ability {
            self.validate_rule_trigger(ability, entry.controller, witness)?;
            if entry.source.is_some()
                || entry.source_facts.is_some()
                || !source_handles.is_empty()
                || match_condition.is_some()
                || entry_cast.is_some()
                || entry.death_controller.is_some()
                || entry.cast_from != Zone::Stack
                || entry.source_transforms != 0
                || entry.source_face != CardFace::Front
                || self.bound_target_count(entry) != 0
                || entry.total_cost.generic != Quantity::zero()
                || !entry.total_cost.colored.is_empty()
                || entry.paid.as_ref() != Some(&entry.total_cost)
                || trigger_id.0 >= self.state.rules.next_trigger_id
                || !self.valid_trigger_occurrence(event, witness)
            {
                return Err("snapshot source-independent trigger invariant".into());
            }
            return Ok(Some(*trigger_id));
        }
        self.validate_trigger_source(
            entry.source_id()?,
            entry.program_face(),
            *ability,
            entry.controller,
            entry
                .source_facts
                .as_ref()
                .ok_or("snapshot missing triggered source facts")?,
            source_handles,
        )?;
        self.validate_match_condition(
            &entry.trigger_instance().ok_or("missing trigger instance")?,
            match_condition.as_ref(),
        )?;
        if let EffectiveTriggerAbility::Followup { creator } = *ability {
            self.validate_resolution_trigger_invocation(
                creator,
                entry.source_id()?,
                entry.controller,
                *trigger_id,
                event,
                witness,
            )?;
            if entry.death_controller.is_some() || !binding.object_handles.is_empty() {
                return Err("resolution trigger has intrinsic event facts".into());
            }
        } else {
            self.validate_trigger_witness(
                entry.source_id()?,
                entry.program_face(),
                *ability,
                entry.controller,
                entry.death_controller,
                (witness, !binding.object_handles.is_empty()),
            )?;
        }
        if trigger_id.0 >= self.state.rules.next_trigger_id
            || !self.valid_trigger_occurrence(event, witness)
            || entry.cast_from
                != entry
                    .source_facts
                    .as_ref()
                    .ok_or("missing trigger facts")?
                    .zone
            || (!entry.targets.is_empty()
                && self.program_for(entry)?.targets.first().is_none_or(|t| {
                    !matches!(
                        t.domain,
                        TargetDomain::BattlefieldPermanent
                            | TargetDomain::BattlefieldCreature
                            | TargetDomain::ControlledBattlefieldPermanent
                            | TargetDomain::ControlledBattlefieldCreature
                            | TargetDomain::OwnGraveyardCreatureCard
                            | TargetDomain::GraveyardCard { .. }
                            | TargetDomain::OwnGraveyardCard
                    )
                }))
            || !entry.stack_targets.is_empty()
            || entry.total_cost
                != (ManaCost {
                    generic: Quantity::zero(),
                    colored: vec![],
                })
        {
            return Err("snapshot triggered invocation invariant".into());
        }
        Ok(Some(*trigger_id))
    }
    pub(crate) fn validate_trigger_state(&self) -> Result<(), String> {
        if self.state.rules.pending_triggers.len() + self.state.rules.stack.len()
            > self.stack_limit()
        {
            return Err("snapshot trigger/stack resource bound".into());
        }
        let mut ids = BTreeSet::new();
        let mut occurrences = TriggerOccurrences::default();
        for trigger in &self.state.rules.pending_triggers {
            trigger.binding.validate(self, &trigger.witness)?;
            if !self.is_live(trigger.controller)
                || trigger.id.0 >= self.state.rules.next_trigger_id
                || !ids.insert(trigger.id)
                || !self.valid_trigger_occurrence(&trigger.event, &trigger.witness)
            {
                return Err("snapshot pending trigger identity invariant".into());
            }
            if let EffectiveTriggerAbility::Rule { ability } = trigger.ability {
                self.validate_rule_trigger(ability, trigger.controller, &trigger.witness)?;
                if trigger.source.is_some()
                    || trigger.source_facts.is_some()
                    || !trigger.source_handles.is_empty()
                    || trigger.source_face != CardFace::Front
                    || trigger.death_controller.is_some()
                    || trigger.match_condition.is_some()
                    || trigger.entry_cast.is_some()
                {
                    return Err("snapshot source-independent pending trigger invariant".into());
                }
            } else {
                self.validate_trigger_source(
                    trigger.source_id()?,
                    trigger.source_face,
                    trigger.ability,
                    trigger.controller,
                    trigger
                        .source_facts
                        .as_ref()
                        .ok_or("missing pending trigger source facts")?,
                    &trigger.source_handles,
                )?;
                self.validate_match_condition(
                    &trigger.instance(),
                    trigger.match_condition.as_ref(),
                )?;
                if let EffectiveTriggerAbility::Followup { creator } = trigger.ability {
                    self.validate_resolution_trigger_invocation(
                        creator,
                        trigger.source_id()?,
                        trigger.controller,
                        trigger.id,
                        &trigger.event,
                        &trigger.witness,
                    )?;
                    if trigger.death_controller.is_some()
                        || !trigger.binding.object_handles.is_empty()
                    {
                        return Err("resolution trigger has intrinsic event facts".into());
                    }
                } else {
                    self.validate_trigger_witness(
                        trigger.source_id()?,
                        trigger.source_face,
                        trigger.ability,
                        trigger.controller,
                        trigger.death_controller,
                        (&trigger.witness, !trigger.binding.object_handles.is_empty()),
                    )?;
                }
            }
            Self::validate_trigger_occurrence(
                trigger.source,
                trigger.source_face,
                trigger.ability,
                &trigger.event,
                &trigger.witness,
                &mut occurrences,
            )?;
        }
        for entry in self
            .state
            .rules
            .stack
            .iter()
            .chain(self.state.rules.detached.values())
        {
            if let Some(id) = self.validate_trigger_entry(entry)?
                && !ids.insert(id)
            {
                return Err("snapshot duplicate trigger identity".into());
            }
            if let StackKind::Triggered {
                ability,
                event,
                witness,
                ..
            } = &entry.kind
            {
                Self::validate_trigger_occurrence(
                    entry.source,
                    entry.program_face(),
                    *ability,
                    event,
                    witness,
                    &mut occurrences,
                )?;
            }
        }
        if let Frame::TriggerOrder { placement } | Frame::TriggerTargets { placement, .. } =
            &self.state.rules.frame
        {
            if placement.before > self.state.rules.next_trigger_id
                || placement.remaining.iter().any(|p| !self.is_live(*p))
                || placement.remaining.iter().collect::<BTreeSet<_>>().len()
                    != placement.remaining.len()
                || placement.order.iter().collect::<BTreeSet<_>>().len() != placement.order.len()
                || placement.order.iter().any(|id| {
                    !self.state.rules.pending_triggers.iter().any(|t| {
                        t.id == *id
                            && t.id.0 < placement.before
                            && Some(&t.controller) == placement.remaining.first()
                    })
                })
            {
                return Err("snapshot APNAP placement invariant".into());
            }
            if let Frame::TriggerTargets { stack_id, .. } = &self.state.rules.frame {
                let top = self.top()?;
                if top.id != *stack_id
                    || !matches!(top.kind, StackKind::Triggered { .. })
                    || top.paid.is_some()
                    || self.bound_target_count(top) != 0
                    || Some(&top.controller) != placement.remaining.first()
                {
                    return Err("snapshot triggered target frame invariant".into());
                }
            }
        }
        Ok(())
    }
}

impl RulesTxn {
    fn bind_trigger_entity_targets(
        &mut self,
        placement: TriggerPlacement,
        stack_id: StackId,
    ) -> Result<(), String> {
        let input = self
            .rules_mut()
            .pending
            .take()
            .ok_or("missing trigger entity targets")?;
        let entities = input.entities()?;
        self.validate_entity_targets(input.player, &entities)?;
        let announced = (0..4)
            .map(|v| {
                entities
                    .iter()
                    .map(|t| match t {
                        TargetEntity::Player { .. } => Ok(None),
                        TargetEntity::Object { object } => self
                            .object_handle_id(PlayerId(v), *object)
                            .cloned()
                            .map(Some),
                    })
                    .collect::<Result<Vec<_>, String>>()
            })
            .collect::<Result<Vec<_>, _>>()?;
        let top = self
            .rules_mut()
            .stack
            .last_mut()
            .ok_or("missing triggered invocation")?;
        if top.id != stack_id {
            return Err("trigger identity".into());
        }
        let StackKind::Triggered { trigger_id, .. } = top.kind else {
            return Err("trigger kind".into());
        };
        top.entity_targets = entities;
        top.announced_entity_targets = announced;
        top.paid = Some(top.total_cost.clone());
        let player = top.controller;
        self.record_event(Event::TriggerPlaced {
            trigger_id,
            stack_id,
            player,
        })?;
        self.stage_target_triggers()?;
        self.finish_target_triggers(stack_id)?;
        self.rules_mut().frame = Frame::TriggerOrder { placement };
        Ok(())
    }
    pub(super) fn reject_trigger_placement(
        &mut self,
        placement: TriggerPlacement,
        stack_id: StackId,
        reason: TriggerPlacementFailure,
    ) -> Result<(), String> {
        let top = self.top()?;
        let StackKind::Triggered { trigger_id, .. } = top.kind else {
            return Err("rejected placement is not a trigger".into());
        };
        if top.id != stack_id {
            return Err("rejected placement is not the top trigger".into());
        }
        self.rules_mut().stack.pop();
        self.record_event(Event::TriggeredAbilityNotPlaced {
            trigger_id,
            stack_id,
            reason,
        })?;
        self.rules_mut().frame = Frame::TriggerOrder { placement };
        Ok(())
    }

    pub(super) fn bind_trigger_object_targets(
        &mut self,
        placement: TriggerPlacement,
        stack_id: StackId,
    ) -> Result<(), String> {
        let input = self
            .rules_mut()
            .pending
            .take()
            .ok_or("missing creature-trigger targets")?;

        let objects = input.objects()?;
        let announced = (0..4)
            .map(|v| {
                objects
                    .iter()
                    .map(|o| self.object_handle_id(PlayerId(v), *o).cloned())
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<Vec<_>, _>>()?;
        let top = self
            .rules_mut()
            .stack
            .last_mut()
            .ok_or("missing targeted creature trigger")?;
        if top.id != stack_id {
            return Err("wrong targeted creature trigger".into());
        }
        let StackKind::Triggered { trigger_id, .. } = top.kind else {
            return Err("wrong creature trigger kind".into());
        };
        top.targets = objects;
        top.announced_targets = announced;
        top.paid = Some(top.total_cost.clone());
        let player = top.controller;
        self.record_event(Event::TriggerPlaced {
            trigger_id,
            stack_id,
            player,
        })?;
        self.stage_target_triggers()?;
        self.finish_target_triggers(stack_id)?;
        self.rules_mut().frame = Frame::TriggerOrder { placement };
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "origin", rename_all = "snake_case", deny_unknown_fields)]
pub enum EffectiveTriggerAbility {
    Intrinsic { index: u32 },
    Followup { creator: StackId },
    Rule { ability: RuleTriggeredAbility },
}

impl RulesTxn {
    pub(super) fn effective_trigger(
        &self,
        source: ObjectId,
        face: CardFace,
        ability: EffectiveTriggerAbility,
    ) -> Result<std::borrow::Cow<'_, mtg_contracts::TriggeredAbility>, String> {
        match ability {
            EffectiveTriggerAbility::Intrinsic { index } => self
                .face_definition(source.card, face)?
                .triggered
                .get(index as usize)
                .map(std::borrow::Cow::Borrowed)
                .ok_or_else(|| "missing intrinsic triggered definition".into()),
            EffectiveTriggerAbility::Followup { .. } | EffectiveTriggerAbility::Rule { .. } => {
                Err("trigger has no intrinsic definition".into())
            }
        }
    }
}

fn trigger_history_charge(witness: &TriggerEventWitness) -> usize {
    match witness {
        TriggerEventWitness::SpellCast { cast } => stored_history::payload_charge(&cast.history),
        _ => 0,
    }
}
pub fn entry_history_charge(entry: &StackInstance) -> usize {
    match &entry.kind {
        StackKind::Triggered {
            witness, binding, ..
        } => {
            trigger_history_charge(witness).saturating_add(stored_history::payload_charge(binding))
        }
        _ => 0,
    }
}
impl RulesTxn {
    pub(crate) fn trigger_payload_charge(&self) -> usize {
        let mut charge = self.resolution_trigger_history_charge();
        // Cascade/owned-child frames already charge their complete payload.
        for t in &self.state.rules.pending_triggers {
            charge = charge
                .saturating_add(trigger_history_charge(&t.witness))
                .saturating_add(stored_history::payload_charge(&t.binding));
        }
        let rules = &self.state.rules;
        for s in rules.stack.iter().chain(rules.detached.values()) {
            charge = charge.saturating_add(entry_history_charge(s));
        }

        charge
    }
}
