//! The suspended frame: where the rules stopped and the progress needed to
//! continue. A frame names invocations by `StackId` and owns none of them.
use crate::engine::*;

/// Index of the immediate parent in the saved frame stack, bottom first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FrameLink(pub usize);

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Casting {
    /// CR 401.5: the only library tops the continuing look can show during announcement.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub look_tops: Vec<(PlayerId, ObjectId)>,
    /// CR 601.2h: what was picked so far for the costs paid with chosen
    /// objects, a group for each; only while those questions are asked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub picks: Vec<Vec<ObjectId>>,
    #[serde(default, skip_serializing_if = "AnnouncementOrigin::is_spell")]
    pub origin: AnnouncementOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spending: Option<BTreeMap<Color, Quantity>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delve: Option<Vec<ObjectId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// CR 702.51a, 702.126a: the permanents reserved to tap for the cost,
    /// each with the keyword and symbol it pays.
    pub tap_payment: Option<Vec<(ObjectId, mtg_view::TapPay)>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spending_restricted: Vec<RestrictedMana>,
    pub stack_id: StackId,
    pub original_object: ObjectId,
    /// CR 734.1: the card's place in the graveyard or library it was cast
    /// from, counted from the top; a reversed cast restores it.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub pile_slot: Option<usize>,
    /// CR 734.1: the card a spell was cast with from exile or a graveyard, as
    /// it was; a reversed cast restores it. Hidden: no seat's view reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Box<cast_from::CastFrom>>,
    pub prior_passes: Vec<PlayerId>,
    pub mana_activations: Vec<ManaActivationReceipt>,
    pub undo_mana: bool,
    /// CR 701.23e: announcing this spell from its owner's hand consumed one
    /// publicly known copy of its identity there; a reversal restores it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub revealed_hand_consumed: bool,
    /// CR 608.2g: the suspended resolution this cast returns to; no
    /// player receives priority after it is cast.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<FrameLink>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resolving {
    /// The evaluated step that owns this suspended procedure. Its address
    /// names the original KIR node and its parent receives the actual result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) procedure: Option<FrameLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entrant_draw: Option<Box<ObjectBefore>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fight: Option<Box<[ObjectBefore; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition_check: Option<ConditionEvidence>,
    pub stack_id: StackId,
    pub cursor: u32,
    pub legal_targets: Vec<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_facts: Vec<Option<TargetFacts>>,
    pub outcomes: Vec<InstructionOutcome>,
    /// CR 608.2c: what the named steps so far did, for the later words that
    /// read them.
    #[serde(default, skip_serializing_if = "kir::nothing_kept")]
    pub(in crate::engine) kept: kir::KeptSteps,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case", deny_unknown_fields)]
pub enum Frame {
    BattlefieldEntry {
        entry: Box<battlefield_entry::PendingEntry>,
    },
    LinkedReturn {
        group: Box<linked_returns::PendingReturn>,
    },
    /// CR 616.1: the affected object's controller orders noncommuting
    /// replacements; the answered step replays from `order.resume`.
    ReplacementOrder {
        order: Box<replacement::PendingOrder>,
    },
    Kernel {
        task: Box<kir::Task>,
    },
    SettleBatch {
        batch: Box<PendingBatch>,
    },

    /// CR305.6/605.3: select an intrinsic ability before activation or costs.
    ManaSourceChoice {
        player: PlayerId,
        source: ObjectId,
        scope: ManaSourceScope,
        resume: FrameLink,
    },

    LegendRule {
        resume: FrameLink,
        groups: Vec<Vec<ObjectId>>,
        kept: Vec<ObjectId>,
    },
    /// CR 702.94a: `player` may reveal `object`, drawn in `batch` as the
    /// first card they drew this turn, under its static `ability`. The
    /// draw that drew it continues from `resume`.
    RevealAsDrawn {
        player: PlayerId,
        object: ObjectId,
        batch: u64,
        ability: u32,
        resume: FrameLink,
    },
    AdditionalCosts {
        cast: Casting,
    },
    ChooseModes {
        cast: Casting,
    },
    AnnounceX {
        cast: Casting,
    },
    AnnounceCounterRemoval {
        cast: Casting,
    },
    HybridCost {
        cast: Casting,
    },
    ChosenObjectCost {
        cast: Casting,
        counter_source: Option<ObjectId>,
    },
    ResolutionPayment {
        frame: Resolving,
        payment: ResolutionPayment,
    },
    /// CR 116.2b, 702.37e: paying a morph cost to turn a permanent face up.
    SpecialAction {
        payment: face_down::SpecialPayment,
    },
    /// CR 508.1h–j, 509.1d–f: paying a declaration's locked-in cost.
    DeclarationPayment {
        payment: declaration_cost::DeclarationPayment,
    },

    ManaAbility {
        activation: Box<ManaActivation>,
    },
    /// CR 605.4a: choose a child mana ability's output while the parent
    /// production and any suspended payment remain committed in order.
    ManaTrigger {
        mana: Box<ManaChildren>,
    },
    Setup,

    CounterPlacement {
        transaction: CounterPlacementTransaction,
    },
    TriggerOrder {
        placement: TriggerPlacement,
    },
    TriggerTargets {
        placement: TriggerPlacement,
        stack_id: StackId,
    },
    /// CR 603.3d, 601.2d: the controller divides a triggered ability's
    /// amount among its targets as it is put on the stack.
    TriggerDivide {
        placement: TriggerPlacement,
        stack_id: StackId,
    },
    EntityTargets {
        cast: Casting,
    },
    /// CR 601.2d: the caster divides the amount among the announced targets.
    Divide {
        cast: Casting,
    },
    StackTargets {
        cast: Casting,
    },
    PlayerTargets {
        cast: Casting,
    },
    SpendMana {
        cast: Casting,
    },
    ResolutionChoice {
        frame: Resolving,
        choice: ResolutionChoice,
    },
    CommanderReturn {
        object: ObjectId,
        destination: Zone,
        continuation: CommanderContinuation,
    },
    Attackers,
    Blockers {
        remaining: Vec<PlayerId>,
    },
    Damage,
    DamageChoice {
        source: ObjectId,
    },
    Discard {
        player: PlayerId,
        count: usize,
    },
    CleanupClear,
    Stabilize {
        resume: FrameLink,
        cleanup: bool,
        changed: bool,
    },
    Draw,
    TurnDraw {
        player: PlayerId,
        remaining: DrawProgress,
    },
    /// CR 502.3: the active player is choosing what untaps under a limit.
    UntapStep {
        choice: UntapChoice,
    },
    Priority,
    Transition,
    EnterStep,
    Targets {
        cast: Casting,
    },
    Mana {
        cast: Casting,
    },
    Payment {
        cast: Casting,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        order: Option<activation_payment::PaymentOrder>,
    },
    Resolve {
        frame: Resolving,
    },
    Fault {
        reason: String,
    },
    Finished {
        winner: PlayerId,
    },
}

/// CR 121.2a, 121.6b: the settled originals and one remaining count
/// per ancestor replacement. Siblings share only their parents' keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawProgress {
    pub originals: Quantity,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<(ReplacementKey, Quantity)>,
}
