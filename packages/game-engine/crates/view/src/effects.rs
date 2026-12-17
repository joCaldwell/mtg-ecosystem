use super::*;
use mtg_contracts::kir::{
    ChangeOp, CombatProhibitionScope, CombatRequirement, Cond, DamageKindFilter, Destination,
    HistoryZone, MoveSubject, Node, PlayAction, PlayZone, PlayerAction, Pred, SpellRuleGift,
    SubtypeFamily, ZoneExpr,
};
/// CR 611.2c-d, 608.2h: one change of a resolved continuous effect, as the
/// KIR `Change` it came from with each amount read once at resolution and
/// each player fixed.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(rename = "VisibleChange")]
pub enum ResolvedChange {
    /// Layer 7c (CR 613.4c): one signed delta for each entry of the
    /// effect's targets, in the same order (CR 611.2c). A uniform change
    /// repeats one delta; a delta read from each member's own stat
    /// (CR 701.10b) differs per member.
    PowerToughness { deltas: Vec<VisiblePtDelta> },
    /// Layer 7b (CR 613.4b): either characteristic can be left alone.
    SetPowerToughness {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        power: Option<Quantity>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        toughness: Option<Quantity>,
    },
    /// Layer 7d (CR 613.4d): each target's power and toughness trade values
    /// after every other layer-7 effect and counter, so two switches cancel.
    SwitchPowerToughness,
    /// Layer 6.
    AddKeywords { keywords: Vec<KeywordAbility> },
    /// CR 702.16a,g: independent protection abilities.
    QualityProtection { qualities: Vec<Pred> },
    /// Layer 6 (CR 113.10, 613.1f, 613.7b): remove these keywords at this timestamp.
    RemoveKeywords { keywords: Vec<KeywordAbility> },
    /// Layer 6 (CR 113.11): the object loses these keywords and cannot gain them.
    ForbidKeywords { keywords: Vec<KeywordAbility> },
    /// Layer 6 (CR 113.10, 613.1f).
    RemoveAllAbilities { except_own_grants: bool },
    /// Layer 6 (CR 113.10a, 611.2c): the quoted ability the change of the
    /// source face's `step`th resolving grant instruction names, at the same
    /// change position (`Definition::grant_steps`).
    GrantAbility { step: u32 },
    /// Layer 5.
    Colors { op: ChangeOp, colors: Vec<Color> },
    /// Layer 4.
    AddTypes { kinds: Vec<CardKind> },
    /// Layer 4 (CR 205.1b, 205.3d).
    Subtypes {
        op: ChangeOp,
        family: SubtypeFamily,
        subtypes: Vec<String>,
    },
    /// Layer 4 (CR 205.3m).
    AllCreatureTypes,
    /// Layer 2.
    Controller { player: PlayerId },
    /// Layer 2 (CR 108.3): each target's owner.
    Owners,
}
/// CR 613.4c: one member's signed power and toughness delta.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisiblePtDelta {
    pub power: Quantity,
    pub toughness: Quantity,
}
/// How long a resolved effect lasts (CR 611.2a-b, 514.2). In every member
/// that carries it, `turn` is the turn the effect was made in; each member
/// states its own end from it.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "duration", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleDuration {
    /// `turn` is the turn the effect was made in. It ends in the cleanup
    /// step of that turn (CR 514.2).
    EndOfTurn { turn: u64 },
    /// `turn` is the turn the effect was made in. It ends as that turn's
    /// combat phase ends (CR 500.5a, 511.2).
    EndOfCombat { turn: u64 },
    /// Ends as `player`'s next turn begins, or would have begun if `player`
    /// has left the game (CR 611.2a, 800.4m). A seat never sees one that
    /// should already have ended: one made before `player`'s present turn
    /// ended as that turn began. This holds while no extra turns exist.
    UntilTurnOf { player: PlayerId },
    /// `turn` is the turn the effect was made in. It ends in the cleanup
    /// step of `player`'s first turn numbered after `turn` (CR 514.2). If
    /// `player` leaves during that turn, the turn continues and its cleanup
    /// step still ends it (CR 800.4j); if `player` leaves before that turn
    /// begins, it ends as that turn would have begun (CR 800.4m).
    ThroughTurnOf { player: PlayerId, turn: u64 },
    /// Ends as `step` next begins in a turn of `player` (CR 500.4). If
    /// `player` leaves during that turn, the turn continues and the step
    /// still begins (CR 800.4j); if `player` leaves before that turn begins,
    /// it ends as that turn would have begun (CR 800.4m). A seat sees the
    /// effect only while no such beginning has happened since it was made,
    /// so it ends at the next such step from every observation.
    UntilStepOf {
        player: PlayerId,
        step: mtg_contracts::BeginningStep,
    },
    /// CR 611.2b: lasts while `cond` holds, read with the effect's source
    /// and controller. A `pending` effect was created during the current
    /// resolution while `cond` was false and applies nothing yet; it starts
    /// if `cond` holds after an event batch of that resolution.
    AsLongAs { cond: Cond, pending: bool },
    /// No stated end.
    Indefinite {},
}
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct EffectHandle(pub String);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct DamageHandle(pub String);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DamageEffectKind {
    PreventDamage,
    ModifyDamage,
    RedirectDamage,
    ProtectionFromEverything,
    ProtectionFromColor,
    ProtectionFromQuality,
    /// CR 122.1c: a shield counter's prevention effect.
    ShieldCounter,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleDamageEffectCandidate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub effect: EffectHandle,
    pub damage: DamageHandle,
    pub kind: DamageEffectKind,
    pub effect_source: VisibleTarget,
    pub effect_controller: PlayerId,
    pub damage_source: VisibleTarget,
    /// Public last-known face of a departed source (CR 608.2h).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_known_name: Option<String>,
    /// One-based among distinct same-named sources in this offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ordinal: Option<u32>,
    pub amount_before: Quantity,
    pub amount_after: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipient_after: Option<VisibleTarget>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleEffectSource")]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
pub struct VisibleEffectSource<O = ObjectHandle> {
    pub source: VisibleTarget<O>,
    /// CR 113.7a: for a resolved effect, the card whose printed ability or
    /// spell made it, even while `source` is a copy of another card. A granted
    /// ability's effect, a static ability and a shield counter name `source` as
    /// it is now. Empty when no card may be named (CR 708.2a, 111.4).
    pub oracle_id: String,
    pub controller: PlayerId,
}
impl<O> VisibleEffectSource<O> {
    fn convert<T: for<'a> From<&'a O>>(self) -> VisibleEffectSource<T> {
        VisibleEffectSource {
            source: self.source.convert(),
            oracle_id: self.oracle_id,
            controller: self.controller,
        }
    }
}
// Declare each effect once. Stored rows keep the issued integer while the
// public projection exposes its viewer-scoped text.
macro_rules! effect_field {
    ($value:ident) => {
        $value
    };
    ($value:ident, nested) => {
        $value.convert()
    };
    ($value:ident, optional) => {
        $value.map(|row| row.convert())
    };
    ($value:ident, targets) => {
        $value.into_iter().map(|row| row.convert()).collect()
    };
    ($value:ident, optional_handle) => {
        $value.as_ref().map(P::from)
    };
    ($value:ident, handles) => {
        $value.iter().map(P::from).collect()
    };
    ($value:ident, move_subject) => {
        match $value {
            MoveSubject::Target { target } => MoveSubject::Target {
                target: target.convert(),
            },
            MoveSubject::Matching { filter } => MoveSubject::Matching { filter },
            MoveSubject::Captured { objects, filter } => MoveSubject::Captured {
                objects: objects.into_iter().map(|row| row.convert()).collect(),
                filter,
            },
        }
    };
    ($value:ident, combat_scope) => {
        match $value {
            CombatProhibitionScope::Target { target } => CombatProhibitionScope::Target {
                target: target.convert(),
            },
            CombatProhibitionScope::Matching { filter } => CombatProhibitionScope::Matching {
                filter: filter.clone(),
            },
        }
    };
}
macro_rules! visible_effects {
    ($( $variant:ident $(($handle:ident))? {
        $( $(#[$attr:meta])* $field:ident: $ty:ty $(=> $conversion:ident)?, )*
    }, )*) => {
        #[mtg_de::via_value]
        #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
        #[serde(tag = "effect", rename_all = "snake_case", deny_unknown_fields)]
        #[schemars(rename = "VisibleEffect")]
        pub enum VisibleEffect<H = EffectHandle, O = ObjectHandle> {
            $( $variant { $( $handle: H, )? $( $(#[$attr])* $field: $ty, )* }, )*
        }
        impl<H,O> VisibleEffect<H,O> {
            pub fn map_handle<T, P: for<'a> From<&'a O>>(self, convert: impl FnOnce(H) -> T) -> VisibleEffect<T,P> {
                match self {
                    $( Self::$variant { $( $handle, )? $( $field, )* } =>
                        VisibleEffect::$variant { $( $handle: convert($handle), )? $( $field: effect_field!($field $(, $conversion)?), )* }, )*
                }
            }
        }
    }
}

visible_effects! {
    RegenerationShield(handle) {
        origin: VisibleEffectSource<O> => nested,
        target: VisibleTarget<O> => nested,
        duration: VisibleDuration,
    },
    // CR 602.5, 701.35a, 400.7: a resolved ban on activating `abilities`
    // of the announced incarnation. Shaped like `RegenerationShield`.
    ActivationProhibition(handle) {
        origin: VisibleEffectSource<O> => nested,
        target: VisibleTarget<O> => nested,
        abilities: mtg_contracts::kir::ActivationBan,
        duration: VisibleDuration,
    },
    // CR 502.3, 400.7: the incarnation doesn't untap during its
    // controller's untap step; a `next` skip is spent by the first one.
    UntapSkip(handle) {
        origin: VisibleEffectSource<O> => nested,
        target: VisibleTarget<O> => nested,
        next: bool,
        duration: VisibleDuration,
    },
    // CR 707.2, 613.2a, 400.7: the incarnation's copiable values are the
    // card `copied_oracle_id` names; none for face-down or recipe-token
    // values, or while the incarnation is face down to this seat.
    Copy(handle) {
        origin: VisibleEffectSource<O> => nested,
        target: VisibleTarget<O> => nested,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copied_oracle_id: Option<String>,
        duration: VisibleDuration,
    },
    // CR 614.1a, 400.7: a matching move is redirected.
    MoveReplacement(handle) {
        origin: VisibleEffectSource<O> => nested,
        affects: MoveSubject<VisibleTarget<O>> => move_subject,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<ZoneExpr>,
        to: ZoneExpr,
        instead: Destination,
        duration: VisibleDuration,
    },
    CombatProhibition(handle) {
        origin: VisibleEffectSource<O> => nested,
        affects: CombatProhibitionScope<VisibleTarget<O>> => combat_scope,
        restriction: CombatRequirement<PlayerId>,
        duration: VisibleDuration,
    },
    // CR 611.2c, 613.1: one resolved continuous effect on its captured
    // objects, in KIR change order.
    Continuous(handle) {
        origin: VisibleEffectSource<O> => nested,
        targets: Vec<VisibleTarget<O>> => targets,
        changes: Vec<ResolvedChange>,
        duration: VisibleDuration,
    },
    // CR 615.1, 615.7: a resolved prevention effect; `remaining` is the
    // shield left of "the next N damage".
    PreventDamage(handle) {
        origin: VisibleEffectSource<O> => nested,
        kind: DamageKindFilter,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_player: Option<PlayerId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_players: Option<Vec<PlayerId>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        to_object: Option<VisibleTarget<O>> => optional,
        #[serde(skip_serializing_if = "Option::is_none")]
        by_object: Option<VisibleTarget<O>> => optional,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_filter: Option<Pred>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remaining: Option<Quantity>,
        /// CR 615.5. Additional instructions for the damage actually prevented.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<Box<Node>>,
        duration: VisibleDuration,
    },
    AdditionalLandPlays(handle) {
        origin: VisibleEffectSource<O> => nested,
        count: Quantity,
        duration: VisibleDuration,
    },
    // CR 101.2, 611.2c: the players a resolved rule named as it was
    // installed, in seat order, can't take `action`. A named player who
    // has left the game stays listed: the rule still names them.
    PlayerRestriction(handle) {
        origin: VisibleEffectSource<O> => nested,
        players: Vec<PlayerId>,
        action: PlayerAction,
        duration: VisibleDuration,
    },
    PlayerKeywords(handle) {
        origin: VisibleEffectSource<O> => nested,
        players: Vec<PlayerId>,
        keywords: Vec<KeywordAbility>,
        duration: VisibleDuration,
    },
    MaximumHandSize(handle) {
        origin: VisibleEffectSource<O> => nested,
        players: Vec<PlayerId>,
        change: mtg_contracts::kir::HandSizeChange,
        duration: VisibleDuration,
    },
    // CR 615.12: a resolved rule; damage of `kind` can't be prevented.
    DamageCantBePrevented(handle) {
        origin: VisibleEffectSource<O> => nested,
        kind: DamageKindFilter,
        duration: VisibleDuration,
    },
    // CR 113.10, 611.2a, 611.2f: spells `caster` casts from `from` and
    // matching `spells` after the rule was installed get `gives`; a `next`
    // rule only the first such spell, and it leaves this list once spent.
    SpellRule(handle) {
        origin: VisibleEffectSource<O> => nested,
        caster: PlayerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spells: Option<Pred>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<HistoryZone>,
        next: bool,
        gives: SpellRuleGift,
        duration: VisibleDuration,
    },
    // CR 611.2a-b, 400.7: the origin's controller may play or cast these
    // exact exiled cards. An indefinite permission lasts while each card
    // remains exiled.
    PlayPermission(handle) {
        origin: VisibleEffectSource<O> => nested,
        targets: Vec<VisibleTarget<O>> => targets,
        #[serde(default, skip_serializing_if = "PlayZone::is_exile")]
        zone: PlayZone,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter: Option<Pred>,
        action: PlayAction,
        duration: VisibleDuration,
    },
    // CR 603.7, 603.7d-e: a delayed trigger a resolution created, while it
    // waits for its event. `source` is the source's current handle (none once
    // it moved, or for an emblem's); `text` is the creating line; `targets`
    // are the captured objects it will still act on (CR 603.7c).
    DelayedTrigger(handle) {
        controller: PlayerId,
        source: Option<O> => optional_handle,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oracle_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        event: mtg_contracts::kir::DelayedEvent,
        turn: u64,
        targets: Vec<VisibleTarget<O>> => targets,
    },
}
