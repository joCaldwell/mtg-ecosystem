//! Finite CR 611/613 additive effects and CR 614/615/616 damage processing.
//! Applied replacement prefixes are semantic steps; life/marks remain atomic.
//! Exact46-card tables:12 creatures *4 Artists <=48 death triggers per
//! nonempty-stack episode; <=13 other entries gives <=61, below128. Empty-stack
//! permanent casting and no recursion prevent accumulating episodes. Two Healers
//! tap at most once before cleanup, so two Growths +Disfigure +Fog +two shields
//! give <=6 live resolved effects (reviewed cap16). <=24 positive combat edges.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
pub(in crate::engine) mod characteristics;
pub(crate) use characteristics::distinct_values;
pub(super) use characteristics::entry_effect;
pub(in crate::engine) mod damage;
mod damage_invariants;
pub(in crate::engine) mod display;
mod effect_invariants;
mod projection;
mod statics;

/// CR 611.2c-d, 608.2h: one change of a resolved continuous effect (internal rules type).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResolvedChange {
    PowerToughness {
        deltas: Vec<VisiblePtDelta>,
    },
    SetPowerToughness {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        power: Option<Quantity>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        toughness: Option<Quantity>,
    },
    SwitchPowerToughness,
    AddKeywords {
        keywords: Vec<Keyword>,
    },
    QualityProtection {
        qualities: Vec<Pred>,
    },
    RemoveKeywords {
        keywords: Vec<KeywordAbility>,
    },
    ForbidKeywords {
        keywords: Vec<KeywordAbility>,
    },
    RemoveAllAbilities,
    GrantAbility {
        step: u32,
    },
    Colors {
        op: ChangeOp,
        colors: Vec<Color>,
    },
    /// CR 613.1d: a layer-4 change. A chosen subtype is saved as listed
    /// (CR 608.2h).
    Types {
        types: Change,
    },
    Controller {
        player: PlayerId,
    },
    Owners,
    /// CR 701.12b: each captured object goes to the player in its place.
    Exchange {
        controllers: Vec<PlayerId>,
    },
}

/// CR 613.1b: who a resolved control change gives its captured objects to.
#[derive(Clone, Copy)]
pub(super) struct ControlChange<'a> {
    pub(super) targets: &'a [ObjectId],
    to: ControlTo<'a>,
}

#[derive(Clone, Copy)]
enum ControlTo<'a> {
    Player(PlayerId),
    /// CR 108.3: each object's own owner.
    Owners,
    /// The player in each object's place.
    Each(&'a [PlayerId]),
}

impl ControlChange<'_> {
    /// CR 800.4a: each object and the player who gets it, without a player
    /// who has left the game.
    pub(super) fn grants(self, txn: &RulesTxn) -> impl Iterator<Item = (ObjectId, PlayerId)> {
        let grant = move |(place, &object): (usize, &ObjectId)| {
            let player = match self.to {
                ControlTo::Player(player) => player,
                ControlTo::Owners => txn.state.rules.cards[&object.card].owner,
                ControlTo::Each(players) => *players.get(place)?,
            };
            txn.is_live(player).then_some((object, player))
        };
        self.targets.iter().enumerate().filter_map(grant)
    }
}

impl ResolvedChange {
    pub(in crate::engine) fn type_change(&self) -> Option<&Change> {
        match self {
            Self::Types { types } => Some(types),
            _ => None,
        }
    }
}

/// CR 613.4c: one member's signed power and toughness delta.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisiblePtDelta {
    pub power: Quantity,
    pub toughness: Quantity,
}
use mtg_contracts::kir::{
    Amount, Change, ChangeOp, CombatScope, DamageEvent, EventChange, Fixed, Lasting, Layer,
    ManaChange, Node, Past, PlayerExpr, Pred, Ref, ReplacedEvent, SetExpr, StaticRule, Until, Verb,
};
pub(in crate::engine) use statics::{Facts, Holder, ReadAt, StaticChange, UntapStepSet};

macro_rules! effect_id {
    ($name:ident,$ty:ty) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub $ty);
    };
}
effect_id!(EffectId, u64);
effect_id!(DamageTransactionId, u64);
effect_id!(DamageId, u32);
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "snake_case", deny_unknown_fields)]
pub enum EffectKey {
    Resolved {
        id: EffectId,
    },
    IntrinsicProtectionFromEverything {
        source: ObjectId,
    },
    IntrinsicProtectionFromQuality {
        source: ObjectId,
    },
    IntrinsicProtectionFromColor {
        source: ObjectId,
        color: Color,
    },
    IntrinsicProtectionFromPlayer {
        source: ObjectId,
        player: PlayerId,
    },
    /// CR 615.1, 614.1a: a static ability that replaces, bans or permits
    /// something now.
    StaticAbility {
        ability: ability_layers::StaticKey,
    },
    /// CR 114.4: the emblem its timestamp names, as what gives an ability.
    Emblem {
        timestamp: u64,
    },
    /// CR 122.1c: the single prevention effect that one or more shield
    /// counters on `object` create.
    ShieldCounter {
        object: ObjectId,
    },
    /// CR 603.7: a delayed trigger a resolution created, by its creating
    /// invocation and the creator instruction's cursor, while it waits.
    Delayed {
        creator: StackId,
        cursor: u32,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageKind {
    Combat,
    Noncombat,
}
/// The granted ability whose program created an effect: its grant and the
/// grantor's face (CR 113.7a, 712.15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantedOrigin {
    pub grant: ability_layers::GrantKey,
    /// The grantor's values as the ability was used (CR 113.7a).
    pub key: copiable_identity::ValuesKey,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectOrigin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activated_ability: Option<ability_layers::ActivatedKey>,
    /// CR 113.7a, 113.10a: a granted ability's grant and the grantor face
    /// whose static holds the program that created the effect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted: Option<GrantedOrigin>,
    /// CR 611.3d: the play permission that gave it, by its place on the
    /// face `source_key` names; the program is that permission's rider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<ability_layers::StaticAt>,
    /// CR 113.7a, 712.15: the program key of the stack item that created the
    /// effect: a granted ability's grantor values, else its source's.
    pub source_key: copiable_identity::ValuesKey,
    /// CR 113.7a, 608.2h: the values the source was last known by, only when
    /// another card, `source_key`, lent it the ability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_key: Option<copiable_identity::ValuesKey>,
    /// CR 113.7a, 603.7: the face whose program created the effect, when it
    /// is neither the grantor's nor `source_key` (a follow-up a granted
    /// ability created).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<copiable_identity::ValuesKey>,
    pub stack_id: StackId,
    pub source: ObjectId,
    pub controller: PlayerId,
    pub source_handles: Vec<publish::StoredObjectHandle>,
    pub cursor: u32,
    /// CR 611.2: the node address of the creating step in the instruction
    /// at `cursor` ([`mtg_contracts::kir::Node::performed_once_at`]);
    /// empty for a top-level instruction.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<u32>,
    pub source_block: u32,
    /// CR 608.2h: the source as last known, for an effect whose body still
    /// has to read it ([`ResolvedEffectKind::body`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_facts: Option<Box<ObjectBefore>>,
}
impl EffectOrigin {
    /// CR 113.7a, 113.10a: the face whose program created the effect: its
    /// recorded face, else a granted ability's grantor face, else the
    /// source's.
    pub(crate) fn face_key(&self) -> copiable_identity::ValuesKey {
        self.face
            .or(self.granted.map(|granted| granted.key))
            .unwrap_or(self.source_key)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedEffect {
    pub target_handles: Vec<publish::StoredObjectHandle>,
    pub id: EffectId,
    /// CR 613.7b: the time the effect was created.
    pub timestamp: u64,
    pub origin: EffectOrigin,
    pub duration: EffectDuration,
    pub kind: ResolvedEffectKind,
}
/// CR 611.2a-b, 514.2: how long a resolved effect lasts, read the same way
/// for every kind. `turn` is the turn the effect was created in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectDuration {
    pub until: Until,
    pub turn: u64,
}
/// How long something `controller` made in turn `turn` lasts: a resolved
/// effect, or an ability that waits (CR 603.7b).
#[derive(Clone, Copy)]
pub(in crate::engine) struct Lasts<'a> {
    pub(in crate::engine) until: &'a Until,
    pub(in crate::engine) turn: u64,
    pub(in crate::engine) controller: PlayerId,
}
impl Lasts<'_> {
    pub(in crate::engine) fn outlasts_its_turn(self) -> bool {
        !matches!(self.until, Until::EndOfTurn | Until::EndOfCombat)
    }

    /// CR 514.2: "until end of turn" effects end in this cleanup step. One
    /// lasting until the end of its controller's next turn ends in the
    /// cleanup step of a later turn that player takes. CR 800.4j: a turn
    /// whose player left continues to completion, so `turn_owner` (not the
    /// active player, who is then none) names whose turn's end this is.
    pub(in crate::engine) fn survives_cleanup(self, turn_owner: PlayerId, turn: u64) -> bool {
        match self.until {
            Until::EndOfControllerNextTurn => turn_owner != self.controller || turn <= self.turn,
            _ => self.outlasts_its_turn(),
        }
    }
}
impl ResolvedEffect {
    pub(in crate::engine) fn lasts(&self) -> Lasts<'_> {
        Lasts {
            until: &self.duration.until,
            turn: self.duration.turn,
            controller: self.origin.controller,
        }
    }

    /// CR 611.2a: the player whose next turn an effect "during [their] next
    /// turn" waits for.
    pub(in crate::engine) fn next_turn_of(&self) -> Option<PlayerId> {
        if self.duration.until != Until::DuringNextTurn {
            return None;
        }
        match &self.kind {
            ResolvedEffectKind::PlayerRestriction { players, .. } => match players.as_slice() {
                [player] => Some(*player),
                _ => None,
            },
            ResolvedEffectKind::Combat {
                affects: CombatScope::Matching { of, .. },
                ..
            } => *of,
            ResolvedEffectKind::Permit { players, .. } => match players.as_slice() {
                [player] => Some(*player),
                _ => None,
            },
            _ => None,
        }
    }

    /// CR 601.2e: see [`ResolvedEffectKind::Permit`].
    pub(in crate::engine) fn over(&self) -> bool {
        matches!(self.kind, ResolvedEffectKind::Permit { over: true, .. })
    }

    pub(super) fn additional_land_plays(&self, player: PlayerId, turn: u64) -> Option<&Quantity> {
        match &self.kind {
            ResolvedEffectKind::AdditionalLandPlays { count }
                if self.origin.controller == player && self.duration.turn == turn =>
            {
                Some(count)
            }
            _ => None,
        }
    }
}
/// CR 608.2h, 611.2c: the captured objects `event` can happen to, when it
/// names them and can happen to nothing else.
fn happens_to(event: &ReplacedEvent, bound: &replacement::Bindings) -> Option<Vec<ObjectId>> {
    let of = match event {
        ReplacedEvent::Move { object, .. } | ReplacedEvent::Destroy { object, .. } => {
            object.named()?.0
        }
        ReplacedEvent::Damage(DamageEvent {
            to: Some(to),
            involving: None,
            ..
        }) => {
            let (of, _) = to.permanents.as_ref()?.named()?;
            match &to.players {
                None => of,
                Some(PlayerExpr::Is { who }) if who == of => of,
                Some(_) => return None,
            }
        }
        ReplacedEvent::Damage(_)
        | ReplacedEvent::DrawCard { .. }
        | ReplacedEvent::GainLife { .. }
        | ReplacedEvent::LoseLife { .. }
        | ReplacedEvent::Mill { .. }
        | ReplacedEvent::PutCounters { .. }
        | ReplacedEvent::ProduceMana
        | ReplacedEvent::CreateTokens { .. } => return None,
    };
    match bound.get(of)? {
        replacement::Bound::One {
            entity: TargetEntity::Object { object },
        } => Some(vec![*object]),
        replacement::Bound::One {
            entity: TargetEntity::Player { .. },
        }
        | replacement::Bound::Value { .. } => None,
        replacement::Bound::Objects { objects } => Some(objects.clone()),
    }
}
impl ResolvedEffectKind {
    /// CR 614.6, 615.5: what the effect does besides changing its event.
    pub(super) fn body(&self) -> Option<&mtg_contracts::kir::Node> {
        match self {
            Self::Replacement { replacement, .. } => replacement.then.as_deref(),
            _ => None,
        }
    }

    /// CR 702.16e,j: only the grant protecting this hit's player prevents damage.
    fn protects_player(&self, recipient: &DamageRecipient) -> bool {
        matches!((self, recipient), (Self::PlayerKeywords { players, keywords }, DamageRecipient::Player { player })
            if players.contains(player) && keywords.contains(&KeywordAbility::ProtectionFromEverything))
    }

    /// CR 611.2c, 400.7: the incarnations this effect binds as it is created;
    /// their handles are captured with it.
    pub(super) fn bound_objects(&self) -> std::borrow::Cow<'_, [ObjectId]> {
        match self {
            Self::Continuous { targets, .. }
            | Self::Copy { targets, .. }
            | Self::Permit {
                objects: targets, ..
            } => targets.into(),
            Self::Replacement { bound, .. } | Self::CantBeReplaced { bound, .. } => {
                bound.objects().into()
            }
            Self::ActivationProhibition { target, .. }
            | Self::UntapSkip { target, .. }
            | Self::Combat {
                affects: CombatScope::Target { target },
                ..
            } => std::slice::from_ref(target).into(),
            Self::Combat {
                affects: CombatScope::Matching { .. },
                ..
            }
            | Self::AdditionalLandPlays { .. }
            | Self::PlayerRestriction { .. }
            | Self::PlayerKeywords { .. }
            | Self::MaximumHandSize { .. }
            | Self::SpellRule { .. }
            | Self::DamageCantBePrevented { .. } => std::borrow::Cow::default(),
        }
    }
    /// CR 400.7, 611.2c: the only objects this effect can act on, so it does
    /// nothing once all have left; `None` if it isn't limited to certain
    /// objects. Unlike [`Self::bound_objects`] it leaves out damage sources
    /// and redirection recipients: damage from a source that has left still
    /// matters (CR 609.7a, 608.2h).
    pub(super) fn only_objects(&self) -> Option<std::borrow::Cow<'_, [ObjectId]>> {
        match self {
            Self::Continuous { targets, .. } | Self::Copy { targets, .. } => Some(targets.into()),
            Self::Permit { objects, .. } => (!objects.is_empty()).then(|| objects.into()),
            Self::Replacement {
                replacement, bound, ..
            } => happens_to(&replacement.event, bound).map(Into::into),
            Self::CantBeReplaced { event, bound } => happens_to(event, bound).map(Into::into),
            Self::ActivationProhibition { target, .. }
            | Self::UntapSkip { target, .. }
            | Self::Combat {
                affects: CombatScope::Target { target },
                ..
            } => Some(std::slice::from_ref(target).into()),
            Self::Combat {
                affects: CombatScope::Matching { .. },
                ..
            }
            | Self::AdditionalLandPlays { .. }
            | Self::PlayerRestriction { .. }
            | Self::PlayerKeywords { .. }
            | Self::MaximumHandSize { .. }
            | Self::SpellRule { .. }
            | Self::DamageCantBePrevented { .. } => None,
        }
    }
    /// The objects an effect-creation event's footprint records (`batch.rs`
    /// `facts`). Narrower than [`Self::bound_objects`]: it leaves out play
    /// permissions, move replacements and damage prevention.
    pub(super) fn footprint_objects(&self) -> std::borrow::Cow<'_, [ObjectId]> {
        match self {
            Self::Continuous { targets, .. } | Self::Copy { targets, .. } => targets.into(),
            Self::Replacement { .. } => match self.shields() {
                Some(target) => vec![target].into(),
                None => std::borrow::Cow::default(),
            },
            Self::ActivationProhibition { target, .. }
            | Self::UntapSkip { target, .. }
            | Self::Combat {
                affects: CombatScope::Target { target },
                ..
            } => std::slice::from_ref(target).into(),
            Self::Permit { .. }
            | Self::Combat {
                affects: CombatScope::Matching { .. },
                ..
            }
            | Self::AdditionalLandPlays { .. }
            | Self::PlayerRestriction { .. }
            | Self::PlayerKeywords { .. }
            | Self::MaximumHandSize { .. }
            | Self::SpellRule { .. }
            | Self::CantBeReplaced { .. }
            | Self::DamageCantBePrevented { .. } => std::borrow::Cow::default(),
        }
    }
    /// CR 701.19a: the one permanent whose destruction this replaces.
    pub(super) fn shields(&self) -> Option<ObjectId> {
        match self {
            Self::Replacement {
                replacement, bound, ..
            } if matches!(replacement.event, ReplacedEvent::Destroy { .. }) => {
                bound.objects().first().copied()
            }
            _ => None,
        }
    }
    /// CR 400.7, 611.2c: the incarnation an effect acts on alone, so it ends
    /// as that incarnation moves (`regeneration.rs`).
    pub(super) fn ends_with_incarnation(&self) -> Option<ObjectId> {
        match self {
            Self::Replacement { .. } => self.shields(),
            Self::UntapSkip { target, .. } => Some(*target),
            Self::Copy { targets, .. } => match targets.as_slice() {
                [only] => Some(*only),
                _ => None,
            },
            Self::CantBeReplaced { bound, .. } => match bound.objects().as_slice() {
                [only] => Some(*only),
                _ => None,
            },
            Self::Continuous { .. }
            | Self::Combat { .. }
            | Self::AdditionalLandPlays { .. }
            | Self::PlayerRestriction { .. }
            | Self::PlayerKeywords { .. }
            | Self::MaximumHandSize { .. }
            | Self::DamageCantBePrevented { .. }
            | Self::ActivationProhibition { .. }
            | Self::SpellRule { .. }
            | Self::Permit { .. } => None,
        }
    }
    /// CR 607.2a: a permission to play whatever its source has exiled.
    pub(super) fn reads_linked_exile(&self) -> bool {
        matches!(self, Self::Permit { permit, .. }
            if matches!(permit.cards, SetExpr::Past { of: Past::Linked { .. }, .. }))
    }
    /// CR 611.2a: whether `verb` is the kind of KIR step that creates this
    /// effect; the sites that pair a step with its effect check the rest.
    pub(super) fn produced_by(&self, verb: &Verb) -> bool {
        match self {
            Self::Continuous { .. }
                if verb.entry_changes().is_some()
                    || matches!(
                        verb,
                        Verb::ExchangeLife { .. } | Verb::ExchangeControl { .. }
                    ) =>
            {
                true
            }
            Self::Continuous { .. } | Self::Copy { .. } => matches!(verb, Verb::Continuous(_)),
            Self::Replacement { .. } => matches!(verb, Verb::InstallReplacement { .. }),
            Self::Permit { .. } => matches!(verb, Verb::Permit { .. }),
            Self::AdditionalLandPlays { .. } => matches!(verb, Verb::AdditionalLandPlays { .. }),
            Self::Combat { .. } => matches!(verb, Verb::SetCombatRules { .. }),
            Self::PlayerRestriction { .. }
            | Self::PlayerKeywords { .. }
            | Self::MaximumHandSize { .. }
            | Self::DamageCantBePrevented { .. }
            | Self::ActivationProhibition { .. }
            | Self::UntapSkip { .. }
            | Self::CantBeReplaced { .. }
            | Self::SpellRule { .. } => matches!(verb, Verb::InstallRule { .. }),
        }
    }
    /// CR 613.1b: this effect's change of control.
    pub(super) fn control_change(&self) -> Option<ControlChange<'_>> {
        let Self::Continuous {
            targets, changes, ..
        } = self
        else {
            return None;
        };
        changes.iter().find_map(|change| {
            let to = match change {
                ResolvedChange::Controller { player } => ControlTo::Player(*player),
                ResolvedChange::Owners => ControlTo::Owners,
                ResolvedChange::Exchange { controllers } => ControlTo::Each(controllers),
                _ => return None,
            };
            Some(ControlChange { targets, to })
        })
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResolvedEffectKind {
    /// CR 614.1, 615.1: an installed replacement effect. `remaining` is what
    /// is left of a CR 615.7 shield.
    Replacement {
        replacement: Box<mtg_contracts::kir::Replacement>,
        bound: replacement::Bindings,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remaining: Option<Quantity>,
    },
    /// CR 611.2a-d, 613.1: one resolved continuous effect. Its changes
    /// apply to the incarnations captured as it began, in the KIR verb's
    /// change order, each in its own layer, with every amount read once
    /// (CR 608.2h). `announced_x` is the X the amounts read, kept so state
    /// validation can re-derive them.
    Continuous {
        targets: Vec<ObjectId>,
        changes: Vec<ResolvedChange>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        announced_x: Option<Quantity>,
    },
    /// CR 707.2, 613.2a: a layer-1 copy effect. These captured incarnations'
    /// copiable values are `values`, read once from the original as the
    /// effect began (CR 707.2b, 611.2c); a later one wins (CR 613.7b).
    Copy {
        targets: Vec<ObjectId>,
        values: CopiedValues,
    },
    /// CR 508.1c-d, 509.1b, 611.2c: combat rules in force on one captured
    /// object, or on the current creatures of a class.
    Combat {
        affects: CombatScope<ObjectId, PlayerId, ObjectId>,
        rules: Vec<combat::LiveRule>,
    },
    AdditionalLandPlays {
        count: Quantity,
    },
    /// CR 101.2, 611.2c: the players the rule named as it was installed
    /// can't take `action` (`Verb::InstallRule`).
    PlayerRestriction {
        players: Vec<PlayerId>,
        action: mtg_contracts::kir::PlayerAction,
    },
    PlayerKeywords {
        players: Vec<PlayerId>,
        keywords: Vec<KeywordAbility>,
    },
    MaximumHandSize {
        players: Vec<PlayerId>,
        change: mtg_contracts::kir::HandSizeChange,
    },
    /// CR 615.12: damage of `kind` can't be prevented
    /// (`Verb::InstallRule`; the checker admits no source or recipient).
    DamageCantBePrevented {
        kind: mtg_contracts::kir::DamageKindFilter,
    },
    /// CR 602.5, 701.35a, 400.7: the activated abilities `abilities` names
    /// of this captured incarnation can't be activated, whoever controls it
    /// (`Verb::InstallRule`).
    ActivationProhibition {
        target: ObjectId,
        abilities: mtg_contracts::kir::ActivationBan,
    },
    /// CR 502.3, 400.7: this captured incarnation doesn't untap during its
    /// controller's untap step (`Verb::InstallRule`). A `next` rule is spent
    /// as that step's untap commits; either ends as the permanent leaves.
    /// `of`: only in that player's untap step, whoever controls it then.
    UntapSkip {
        target: ObjectId,
        next: bool,
        of: Option<PlayerId>,
    },
    /// CR 614.17, 701.19c: no effect that watches exactly `event` applies
    /// (`Verb::InstallRule`).
    CantBeReplaced {
        event: ReplacedEvent,
        bound: replacement::Bindings,
    },
    /// CR 113.10, 611.2a, 611.2f, 601.2i: a rule over the spells `caster`
    /// casts from `from` while the effect lasts (`Verb::InstallRule`). A
    /// `next` rule is spent by the first matching spell put on the stack
    /// (CR 601.2a) and stays, naming it, until it ends.
    SpellRule {
        caster: PlayerId,
        spells: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<mtg_contracts::kir::HistoryZone>,
        next: bool,
        gives: SpellGift,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spent_by: Option<StackId>,
    },
    /// CR 611.2c, 400.7: named cards and ability recipients are
    /// incarnation-bound. A rules change can keep a live filter.
    Permit {
        permit: mtg_contracts::kir::Permit,
        /// CR 611.2c: who may play them; none where each card's owner may.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        players: Vec<PlayerId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        objects: Vec<ObjectId>,
        /// CR 608.2h: whose zone "that player's graveyard" was as it began.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<PlayerId>,
        /// CR 601.2i, 305.1: the plays made under it, if it says how many it
        /// allows, each with the types of its spell if that is how many for
        /// each type.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        used: Vec<Vec<CardKind>>,
        /// CR 601.2e: its duration has ended. It opens nothing any more, but
        /// a spell cast under it may still be on the stack, so the record
        /// stays until the turn's cleanup.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        over: bool,
    },
}
/// What a spell rule gives each spell it applies to (`kir::SpellRuleGift`).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "gift", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpellGift {
    /// CR 113.7a, 113.10a: the cast trigger of the install step `step` of
    /// the effect's face (`Definition::grant_steps`); the effect keeps no
    /// copy, so a stacked trigger reads it from the face.
    Trigger { step: u32 },
    /// CR 101.2.
    CantBeCountered,
    /// CR 702.51a, 702.126a.
    TapPayment {
        keyword: mtg_contracts::kir::TapKeyword,
    },
    /// CR 118.9: the cast option of the install step `step`, as a trigger's.
    Option { step: u32 },
    /// CR 601.3b.
    AsThoughFlash,
    /// CR 614.1c.
    Follows { does: mtg_contracts::kir::Follows },
    /// CR 601.2f, 608.2h: the change, `times` over if the rule counted
    /// something as it was installed.
    Cost {
        change: ManaChange,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        times: Option<Quantity>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedDamage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_appearance: Option<Box<ObjectBefore>>,
    pub source_handles: Vec<publish::StoredObjectHandle>,
    pub id: DamageId,
    pub source: ObjectBefore,
    pub controller: PlayerId,
    pub original_recipient: DamageRecipient,
    pub recipient: DamageRecipient,
    pub original_amount: Quantity,
    pub amount: Quantity,
    pub applied: Vec<EffectKey>,
    /// CR 615.12: what deals this damage says it can't be prevented.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unpreventable: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageApplication {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualification: Option<Box<DamageReplacementQualification>>,
    pub damage: DamageId,
    pub effect: EffectKey,
    pub before: Quantity,
    pub after: Quantity,
    pub prevented: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipient_after: Option<DamageRecipient>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageReplacementQualification {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<Pred>,
    pub effect_source: ObjectBefore,
    pub damage_source: ObjectBefore,
    /// CR 113.7a: the text of an ability that something gave the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given: Option<ability_layers::StaticOrigin>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActualDamage {
    pub id: DamageId,
    pub source: ObjectBefore,
    pub controller: PlayerId,
    pub recipient: DamageRecipient,
    pub amount: Quantity,
    /// CR 120.10: on the last of a permanent's simultaneous hits, how much
    /// damage they dealt it beyond what was lethal.
    #[serde(default, skip_serializing_if = "Quantity::is_zero")]
    pub excess: Quantity,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageGroup {
    pub id: DamageTransactionId,
    pub kind: DamageKind,
    pub entries: Vec<PreparedDamage>,
    pub applications: Vec<DamageApplication>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageEffectCandidate {
    pub effect: EffectKey,
    pub damage: DamageId,
}

impl DamageGroup {
    /// Each application, with its hit and whom the damage would be dealt to
    /// as it applied, in order.
    pub(super) fn received(
        &self,
    ) -> impl Iterator<Item = (&PreparedDamage, DamageRecipient, &DamageApplication)> {
        let mut moved = BTreeMap::new();
        self.applications.iter().filter_map(move |application| {
            let hit = self.entries.get(application.damage.0 as usize)?;
            let to = *moved.get(&hit.id).unwrap_or(&hit.original_recipient);
            if let Some(recipient) = application.recipient_after {
                moved.insert(hit.id, recipient);
            }
            Some((hit, to, application))
        })
    }
}

impl DamageRecipient {
    pub(super) fn entity(&self) -> TargetEntity {
        match *self {
            Self::Player { player } => TargetEntity::Player { player },
            Self::Permanent { object } => TargetEntity::Object { object },
        }
    }
}

/// A setter's place in the timestamp order: its timestamp and, for a static
/// ability, its source's APNAP rank (`Object::keyword_rank`); `None` for a
/// resolved effect.
type Stamp = (u64, Option<u8>);

// CR 613.7m: simultaneous objects of different controllers go in APNAP
// order, one controller's in object-table order. CR 613.7n puts an entrant's
// own static effect before a simultaneous resolved setter on it.
fn latest_setter<T>(setters: impl Iterator<Item = (Stamp, T)>) -> Option<T> {
    setters
        .max_by_key(|((time, rank), _)| (*time, rank.unwrap_or(u8::MAX)))
        .map(|(_, value)| value)
}

/// The duration a resolving instruction gives the effect it creates: its
/// verb's own `until`, otherwise this turn (CR 514.2).
fn instruction_until(verb: Option<&Verb>) -> Until {
    match verb {
        Some(
            Verb::Continuous(Lasting {
                hold: Fixed { until, .. },
                ..
            })
            | Verb::InstallReplacement { until, .. }
            | Verb::InstallRule { until, .. }
            | Verb::SetCombatRules { until, .. }
            | Verb::Permit { until, .. },
        ) => until.clone(),
        Some(verb)
            if verb.entry_changes().is_some()
                || matches!(
                    verb,
                    Verb::ExchangeLife { .. } | Verb::ExchangeControl { .. }
                ) =>
        {
            Until::Indefinite
        }
        _ => Until::EndOfTurn,
    }
}
