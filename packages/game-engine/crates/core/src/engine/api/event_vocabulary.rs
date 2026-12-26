//! The vocabulary of committed rule events, their outcomes and the
//! instruction outcomes a resolving invocation records.
use crate::engine::*;

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TokenCreationSpec {
    /// CR 111.3-111.4: make tokens with exactly this recipe's values.
    Recipe {
        token: Box<mtg_contracts::TokenRecipe>,
    },
    /// CR 707.2, 707.9: read the original's copiable values, with the
    /// recipe's exceptions (the resolving node's `Copy` recipe, checked by
    /// the batch).
    Copy {
        original: ObjectId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exceptions: Vec<mtg_contracts::kir::CopyException>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaceChange {
    /// CR 701.27, 712.15: expose the other printed face on the same object.
    OtherPrintedFace,
    /// CR 708.8: a face-down permanent turns face up.
    TurnUp,
    /// CR 708.2a: a face-up permanent turns face down.
    TurnDown { origin: FaceDown },
}

/// CR 401.4: what chose the order of cards put on an end of a library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryOrdering {
    Owner,
    /// Another player, whose order the owner doesn't learn.
    Other,
    Random,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "proposal", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProposedEvent {
    /// The player who chose in secret reveals what `object` keeps.
    RevealChoice {
        object: ObjectId,
        link: u32,
    },
    /// CR 701.37b, 709.5c, 717.2a, 726.1: a permanent or a player gains a
    /// mark it doesn't have; `by` is the player who did it.
    Mark {
        holder: AttachmentHost,
        mark: Mark,
        by: PlayerId,
    },
    /// CR 701.60a, 709.5g: a permanent loses a mark it has.
    Unmark {
        holder: AttachmentHost,
        mark: Mark,
        by: PlayerId,
    },
    /// CR 702.170c, 702.185a: a card in exile.
    MarkExiled {
        object: ObjectId,
        designation: ExileDesignation,
        by: PlayerId,
    },
    CompleteAction {
        completion: Box<CompletedAction>,
    },
    /// An action that [`stands alone`](mtg_contracts::kir::KeywordAction::stands_alone)
    /// and changes nothing itself: what it did is in other events.
    PlayerActed {
        player: PlayerId,
        action: mtg_contracts::kir::KeywordAction,
    },
    ChangeFace {
        object: ObjectId,
        change: FaceChange,
        /// CR 107.3a: the X announced for turning it face up.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<Quantity>,
    },
    Venture {
        player: PlayerId,
        destination: mtg_contracts::dungeons::Dungeon,
    },
    CompleteDungeon {
        player: PlayerId,
        dungeon: mtg_contracts::dungeons::DungeonName,
    },
    /// CR 732.1: it becomes day or night.
    SetDayNight {
        to: mtg_contracts::kir::DayNight,
    },
    /// CR 702.140c, 731.2: the resolving `spell` merges over or under
    /// `object`.
    Mutate {
        object: ObjectId,
        spell: ObjectId,
        over: bool,
    },

    Mill {
        player: PlayerId,
        count: Quantity,
        cards: Vec<ObjectId>,
    },
    /// CR 401.4, 400.7: put `cards`, already in `owner`'s library, on its
    /// `end`, top first in this order or, at random, in an order drawn as
    /// the event applies. The cards need not be contiguous. This is not a
    /// zone change: they keep their incarnations.
    PlaceInLibrary {
        owner: PlayerId,
        cards: Vec<ObjectId>,
        end: LibraryEnd,
        order: LibraryOrdering,
    },
    /// Settle both parts of an inspected library prefix in one occurrence.
    PartitionLibraryTop {
        player: PlayerId,
        looked: Vec<ObjectId>,
        top: Vec<ObjectId>,
        selected: Vec<ObjectId>,
        destination: mtg_contracts::kir::LibraryPartitionDestination,
    },
    /// CR 701.24a: a whole resolving shuffle of one library.
    /// CR 701.24b: the cards left out are not shuffled, and are put on top
    /// until the instruction puts them where it says.
    ShuffleLibrary {
        player: PlayerId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        except: Vec<ObjectId>,
    },
    /// CR 701.20a: a cost, or a card as it is drawn, is revealed from its
    /// player's hand.
    RevealFromHand {
        player: PlayerId,
        objects: Vec<ObjectId>,
        /// The object whose ability or cost reveals them.
        source: Option<ObjectId>,
    },

    Attach {
        object: ObjectId,
        target: Option<ObjectId>,
    },
    ReverseManaActivation {
        receipt: Box<ManaActivationReceipt>,
    },
    DestroyPermanent {
        object: ObjectId,
    },

    /// CR 111.1–3: one simultaneous creation under the creating player's control.
    CreateTokens {
        controller: PlayerId,
        source: Option<ObjectId>,
        count: u32,
        spec: TokenCreationSpec,
        /// CR 614.1c: the tokens enter tapped.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        tapped: bool,
        /// CR 508.4: the tokens enter attacking.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attacking: Option<EntryAttack>,
        /// CR 122.6, 614.1c: each token enters with these counters.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counters: Vec<CounterAmount>,
        /// CR 303.4i: the one permanent an Aura token is created attached to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attached: Option<ObjectId>,
    },
    RemovePlayerCounters {
        player: PlayerId,
        counter: mtg_contracts::kir::PlayerCounterKind,
        amount: Quantity,
    },
    GivePlayerCounters {
        player: PlayerId,
        counters: mtg_contracts::kir::PlayerCounters,
    },
    /// CR 122.1, 701.34a: one atomic placement of one or more kinds on a
    /// permanent, in strictly increasing kind order.
    PutCounters {
        object: ObjectId,
        counters: Vec<CounterAmount>,
    },
    /// Remove one or more kinds in strictly increasing kind order.
    RemoveCounters {
        object: ObjectId,
        counters: Vec<CounterAmount>,
    },
    PayCounterCost {
        object: ObjectId,
        cost: CounterCost,
    },
    CeaseCopy {
        object: ObjectId,
    },
    CeaseToken {
        object: ObjectId,
    },
    Setup {
        action: SetupAction,
    },

    CreateEffect {
        effect: Box<ResolvedEffect>,
    },
    Damage {
        group: Box<DamageGroup>,
    },
    CleanupEffects,
    GainLife {
        player: PlayerId,
        amount: Quantity,
    },
    LoseLife {
        player: PlayerId,
        amount: Quantity,
    },
    CounterStackObject {
        target: StackId,
        countering: StackId,
        /// CR 614.6: where a countered spell goes instead of its owner's
        /// graveyard.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<mtg_contracts::kir::Destination>,
    },
    Sacrifice {
        object: ObjectId,
        player: PlayerId,
    },
    DiscardCard {
        object: ObjectId,
        player: PlayerId,
    },
    PayManaSelected {
        player: PlayerId,
        cost: ManaCost,
        spending: ManaUnits,
    },
    /// CR 401.7: `depth` 1 is the top.
    PutInOwnerLibrary {
        object: ObjectId,
        depth: u32,
    },

    Lose {
        player: PlayerId,
        reason: PlayerLossReason,
    },
    DeclareAttackers {
        attacks: Vec<(ObjectId, PlayerId, Option<ObjectId>)>,
    },
    DeclareBlockers {
        player: PlayerId,
        blocks: Vec<(ObjectId, ObjectId)>,
    },
    /// CR 121.2a: settle the count before any of these draws are attempted.
    DrawInstruction {
        player: PlayerId,
        amount: Quantity,
    },
    /// CR 121.2, 121.4, 903.9b: attempt exactly one card draw.
    DrawAttempt {
        player: PlayerId,
        /// CR 614.5: replacements already applied to this draw's ancestors.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        inherited: Vec<ReplacementKey>,
    },
    /// Clear damage facts on the specified incarnations. A state-based check
    /// expires the since-check fact while leaving numeric damage marked.
    ClearDamage {
        objects: Vec<ObjectId>,
        marked: bool,
    },
    /// CR 506.4: `objects` stop attacking, blocking and being attacked.
    RemoveFromCombat {
        objects: Vec<ObjectId>,
    },
    StateBasedGraveyard {
        object: ObjectId,
        reason: CreatureLossReason,
    },
    Untap {
        object: ObjectId,
    },
    /// CR 106.4: as the step ends (CR 500.5) or, with `all`, because an
    /// effect says so.
    ClearMana {
        player: PlayerId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        all: bool,
    },
    LandPlayed {
        player: PlayerId,
    },
    TurnTransition {
        advance: Box<TurnAdvance>,
    },
    Tap {
        object: ObjectId,
    },
    /// CR 702.26b, d, g, h: `objects` phase out together, with every
    /// attachment the closure of 702.26g adds. One event carries the set
    /// because direct or indirect is decided over the whole set: an Aura
    /// whose host is selected with it phases out indirectly.
    PhaseOut {
        objects: Vec<ObjectId>,
    },
    AddMana {
        player: PlayerId,
        source: ObjectId,
        units: ManaUnits,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        activation: Option<ManaActivationEvidence>,
    },
    Move {
        object: ObjectId,
        destination: Zone,
    },
    LeaveGame {
        object: ObjectId,
        departing_owner: PlayerId,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneRedirect {
    pub proposed_destination: Zone,
    pub destination: Zone,
    pub applied: Vec<ReplacementKey>,
    /// The printed ability of the static rule among `applied`. One at most
    /// applies: each replaces a move to a graveyard with one elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printed: Option<PrintedStatic>,
}

/// The values whose static ability `ability` indexes (CR 113.7a, 707.2), a
/// copied static's included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrintedStatic {
    pub key: crate::engine::copiable_identity::ValuesKey,
    pub ability: u32,
}

/// The game rules that replace a zone change.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MoveRule {
    StackDeparture {
        stack: StackId,
    },
    Buyback {
        stack: StackId,
    },
    Inset {
        stack: StackId,
        finish: mtg_contracts::Finish,
    },
    /// CR 702.88a: the resolving spell's rebound static.
    Rebound {
        stack: StackId,
    },
    /// CR 122.1h: a finality counter exiles it instead.
    Finality,
    Commander,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveOutcome {
    pub previous: ObjectId,
    pub successor: ObjectId,
    pub from: Zone,
    pub destination: Zone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirect: Option<ZoneRedirect>,
    /// CR 731.3: every object a merged permanent became as it left, itself
    /// included, first on top; empty for any other object.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<ComponentMove>,
}

/// CR 731.3: one of the objects a merged permanent was, and what it became.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentMove {
    pub previous: ObjectId,
    pub successor: ObjectId,
    pub destination: Zone,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerDrawAttempts {
    pub player: PlayerId,
    pub attempted: Quantity,
    pub failed: Quantity,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum InstructionOutcome {
    Kernel {
        outcomes: Vec<InstructionOutcome>,
    },

    CounterTransfer {
        receipt: Box<CounterTransferReceipt>,
    },
    CounterPlacements {
        events: Vec<EventId>,
    },
    CounterPrevented {
        target: StackId,
    },
    SetMoved {
        movements: Vec<MoveOutcome>,
    },
    Effect {
        actual: Option<EventFacts>,
    },
    Damage {
        actual: Option<EventFacts>,
    },
    Life {
        actual: Option<EventFacts>,
    },
    StackTargetIllegal {
        target: StackId,
    },
    StackObjectNoLongerPresent {
        target: StackId,
    },
    Countered {
        target: StackId,
        movement: Option<MoveOutcome>,
    },
    PlayerActionSkipped {
        player: PlayerId,
    },
    Sacrificed {
        player: PlayerId,
        movement: Option<MoveOutcome>,
    },
    Drawn {
        player: PlayerId,
        movement: Option<MoveOutcome>,
        failed: bool,
    },
    EachPlayerDrawAttempts {
        players: Vec<PlayerDrawAttempts>,
    },
    DrawAttempts {
        player: PlayerId,
        attempted: Quantity,
        failed: Quantity,
    },
    Discarded {
        player: PlayerId,
        movements: Vec<MoveOutcome>,
    },
    Moved {
        movement: MoveOutcome,
    },
    IllegalTarget {
        target: ObjectId,
    },
    ObjectNoLongerPresent {
        target: ObjectId,
    },
}

impl InstructionOutcome {
    pub(in crate::engine) fn moves(&self) -> impl Iterator<Item = &MoveOutcome> {
        let (single, multiple) = match self {
            Self::Moved { movement } => (Some(movement), &[][..]),
            Self::SetMoved { movements, .. } => (None, movements.as_slice()),
            Self::Effect {
                actual: Some(facts),
            } => (facts.movement.as_ref(), facts.movements.as_slice()),
            _ => (None, &[][..]),
        };
        single.into_iter().chain(multiple)
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    XAnnounced {
        stack_id: StackId,
        player: PlayerId,
        value: Quantity,
    },
    TriggerConditionChecked {
        source: ObjectId,
        controller: PlayerId,
        ability: EffectiveTriggerAbility,
        stage: InterveningStage,
        check: ConditionEvidence,
    },
    TriggeredAbilityNotPlaced {
        trigger_id: TriggerId,
        stack_id: StackId,
        reason: TriggerPlacementFailure,
    },
    TriggerCollected {
        trigger_id: TriggerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectId>,
        player: PlayerId,
        ability: EffectiveTriggerAbility,
        occurrence: TriggerOccurrenceId,
        witness: TriggerEventWitness,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_facts: Option<Box<ObjectBefore>>,
    },
    TriggersOrdered {
        player: PlayerId,
        order: Vec<TriggerId>,
    },
    TriggerPlaced {
        trigger_id: TriggerId,
        stack_id: StackId,
        player: PlayerId,
    },
    TriggeredAbilityCompleted {
        stack_id: StackId,
        resolved: bool,
    },
    AbilityActivated {
        stack_id: StackId,
        source: ObjectId,
        player: PlayerId,
        ability: ability_layers::ActivatedKey,
    },
    AbilityCompleted {
        stack_id: StackId,
    },
    /// CR 702.140d, 731.2: `component` merged over or under `object`.
    Mutated {
        object: ObjectId,
        component: ObjectId,
        over: bool,
    },
    GameDrawn,
    PlayerDeparted {
        player: PlayerId,
    },
    ControlChanged {
        object: ObjectId,
        previous: PlayerId,
        controller: PlayerId,
    },
    StackRemovedForDeparture {
        stack_id: StackId,
        player: PlayerId,
    },
    GameWon {
        winner: PlayerId,
    },
    SpellProposed {
        card: CardId,
        stack_id: StackId,
    },
    SpellCast {
        stack_id: StackId,
    },
    PriorityPassed {
        player: PlayerId,
    },
    SpellCompleted {
        stack_id: StackId,
        resolved: bool,
    },
    CastReversed {
        stack_id: StackId,
        reason: String,
    },
}

/// The exact counter term of an authenticated payment.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "term", rename_all = "snake_case", deny_unknown_fields)]
pub enum CounterCost {
    Place {
        counters: CounterAmount,
    },
    Remove {
        counters: CounterAmount,
    },
    /// CR 606.3–4: the signed term includes the use stamp even at zero.
    Loyalty {
        change: Quantity,
    },
}

/// CR 122.1: `amount` counters of one kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterAmount {
    pub counter: mtg_contracts::kir::CounterKind,
    pub amount: Quantity,
}

/// CR 508.4: what an entrant put onto the battlefield attacking attacks, as
/// evaluated when the effect is performed: a defender its controller
/// chooses as it enters, or the one the effect specifies.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "attack", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntryAttack {
    Chosen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<PlayerId>,
    },
    Defender {
        defender: AttackDefender,
    },
}

/// CR 702.116a: an opponent, or a chosen planeswalker they control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttackDefender {
    pub player: PlayerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planeswalker: Option<ObjectId>,
}
