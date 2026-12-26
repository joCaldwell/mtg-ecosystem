//! The same ordered decision in rules identity space and in one seat's
//! permitted identity space. Only the latter is exported to the host schema.
use super::*;
use mtg_contracts::kir::SplitHalf;
use mtg_contracts::{Color, ManaCost, Quantity};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fmt::Debug;

pub trait Identity: Clone + Debug + Eq + Serialize + DeserializeOwned {}
impl<T: Clone + Debug + Eq + Serialize + DeserializeOwned> Identity for T {}

pub trait Space: Clone + Debug + Eq {
    type Id: Identity;
    type Object: Identity;
    type Stack: Identity;
    type Trigger: Identity;
    type Damage: Identity;
    type Effect: Identity;
    /// An effect that grants an ability, as the grant names it.
    type Granting: Identity;
    type Entity: Identity;
    type Commander: Identity;
    type PreviousCommanderChoice: Identity;
    type TargetSpecs: Identity + Default;
    type CreatureType: Identity;
    type CounterKind: Identity;
    type CardTypeName: Identity;
}

#[derive(Clone, Debug, PartialEq, Eq, JsonSchema)]
pub enum Viewer {}

impl Space for Viewer {
    type Id = DecisionToken;
    type Object = ObjectHandle;
    type Stack = StackHandle;
    type Trigger = TriggerHandle;
    type Damage = DamageHandle;
    type Effect = EffectHandle;
    type Granting = EffectHandle;
    type Entity = PlayerTargetEntity;
    type Commander = String;
    type PreviousCommanderChoice = VisibleCommanderReturnChoice;
    type TargetSpecs = Vec<VisibleTargetSpec>;
    type CreatureType = String;
    type CounterKind = String;
    type CardTypeName = String;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, bound = "")]
#[schemars(
    bound = "S: JsonSchema, S::Id: JsonSchema, Candidate<S>: JsonSchema, Reason<S>: JsonSchema, Shape<S>: JsonSchema"
)]
pub struct Decision<S: Space> {
    #[serde(rename = "token")]
    pub id: S::Id,
    pub player: PlayerId,
    pub reason: Reason<S>,
    pub candidates: Vec<Candidate<S>>,
    pub shape: Shape<S>,
    /// `Answer::Cancel` is legal: a spell or ability is being put on the
    /// stack, or a mana ability activated, and can still be reversed (CR 734.1).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cancel: bool,
    /// `Answer::Back` is legal, and reopens this question; nothing has been
    /// paid since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<BackTo>,
    /// Presentation only. Never removes an announcement or changes a legal answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_hint: Option<ManaHint>,
}

/// The question `Answer::Back` reopens; the choices before it stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BackTo {
    /// CR 601.2b: how the hybrid symbols are paid.
    Announcement,
    /// CR 601.2c: the targets, from the payment of a price they set.
    Targets,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaHint {
    /// The candidates this player provably can't pay for, by index: at
    /// priority, casts, activations, and the special actions that cost mana
    /// (unlock a door, turn face up, foretell, suspend); the casts a
    /// resolving instruction offers; while announcing a spell's costs, its
    /// options; at a question for one target that sets the price, targets.
    ShortCasts {
        candidates: Vec<u32>,
        /// Only while announcing a spell's costs: choosing none of the options
        /// is legal and provably can't be paid either. `candidates` can then
        /// be empty.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        none_short: bool,
    },
    /// A cost announcement's outcomes by candidate index: `short` provably
    /// can't be paid. `announce` pays no life and may be announced by the
    /// host, after which `Answer::Back` is offered: it is the one outcome
    /// left, or the open ones differ only in color and no text reads which
    /// colors are spent.
    CostOutcomes {
        short: Vec<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        announce: Option<u32>,
    },
    /// The greatest X this player could pay for.
    HighestX {
        x: Quantity,
    },
    Insufficient,
}

impl<S: Space> Decision<S> {
    /// The shape's structural check, plus `Answer::Cancel` and
    /// `Answer::Back` where offered.
    pub fn check(&self, answer: &Answer) -> Result<(), String> {
        match answer {
            Answer::Cancel if self.cancel => Ok(()),
            Answer::Cancel => Err("cancel not offered".into()),
            Answer::Back if self.back.is_some() => Ok(()),
            Answer::Back => Err("back not offered".into()),
            _ => self.shape.check(answer),
        }
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "candidate",
    rename_all = "snake_case",
    deny_unknown_fields,
    bound = ""
)]
#[schemars(
    bound = "S: JsonSchema, S::Object: JsonSchema, S::Stack: JsonSchema, S::Effect: JsonSchema, S::Granting: JsonSchema, S::Damage: JsonSchema, S::Trigger: JsonSchema, S::CreatureType: JsonSchema, S::CounterKind: JsonSchema, S::CardTypeName: JsonSchema"
)]
pub enum Candidate<S: Space> {
    Object {
        object: S::Object,
    },
    Stack {
        stack: S::Stack,
    },
    Player {
        player: PlayerId,
    },
    Trigger {
        trigger: S::Trigger,
    },
    Replacement {
        choice: ReplacementOption<S>,
    },
    Color {
        color: Color,
    },
    /// CR 601.2h: positions in the invocation's nonmana term list.
    CostTerm {
        order: Vec<u8>,
    },
    CreatureType {
        kind: S::CreatureType,
    },
    /// CR 205.3i: one land type a value choice names.
    LandType {
        #[schemars(with = "String")]
        kind: mtg_contracts::kir::LandType,
    },
    /// "Choose odd or even."
    Parity {
        odd: bool,
    },
    /// CR 122.5: a kind present on the permanent supplying a counter.
    CounterKind {
        counter: S::CounterKind,
    },
    /// CR 205.2a: one card type a value choice names.
    CardType {
        kind: S::CardTypeName,
    },
    /// CR 608.2d: one option of a resolving instruction choice, by its
    /// position among the printed options; for a vote (CR 701.38a), one
    /// word by its position among the words voted between.
    Instruction {
        index: u8,
    },
    ManaBundle {
        symbols: Vec<Color>,
    },
    ManaAbility {
        ability: ManaAbilityIdentity<S::Object, S::Granting>,
    },
    /// CR 601.2b, 601.2f: one way to change how a spell is cast.
    CastOption {
        /// Its name, unique within this question.
        option: u32,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mana: Option<ManaCost>,
        /// CR 118.9: it stands in place of the mana cost.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        instead: bool,
        /// CR 702.174a: the opponent this choice names.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<PlayerId>,
        /// CR 113.7: the permanent whose ability gives it, if not the spell.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<S::Object>,
    },
    Modes {
        /// Zero-based printed mode indices, with repeats.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        chosen_modes: Vec<u8>,
    },
    /// CR 601.2b, 107.4e-f: one announcement of the hybrid and Phyrexian
    /// symbols: the mana they add and the life they pay.
    CostOutcome {
        cost: ManaCost,
        #[serde(default, skip_serializing_if = "crate::visible::quantity_is_zero")]
        life: Quantity,
    },
    Flag {
        flag: Flag,
    },
    Action {
        action: Action<S>,
    },
}

/// The offered instance, paired with its hit when a shield may cover several hits.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    deny_unknown_fields,
    bound = ""
)]
#[schemars(
    bound = "S: JsonSchema, S::Object: JsonSchema, S::Effect: JsonSchema, S::Damage: JsonSchema"
)]
pub enum ReplacementOption<S: Space> {
    /// CR 616.1: the effect that changes a counted event, and the object it
    /// comes from while that exists.
    Effect {
        effect: S::Effect,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<S::Object>,
    },
    Damage {
        effect: S::Effect,
        damage: S::Damage,
    },
    Move {
        destination: Zone,
        grants_play: bool,
        shuffles: bool,
        /// The effect that moves it there; none for a game rule.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effect: Option<S::Effect>,
    },
    /// CR 616.1: the effect, a regeneration shield or a shield counter's
    /// (CR 122.1c), that replaces the affected permanent's destruction.
    Destroy { effect: S::Effect },
}

/// CR 116.2b: which permission turns a face-down permanent face up, named
/// even when both costs are equal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FaceUpRoute {
    /// CR 702.37e, 702.168d: its face-up morph or megamorph cost.
    Morph,
    /// CR 701.40b: a manifested creature card's mana cost.
    ManaCost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Flag {
    Accept,
    Decline,
    Keep,
    Mulligan,
    CommandZone,
    Destination,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    deny_unknown_fields,
    bound = ""
)]
#[schemars(bound = "S: JsonSchema, S::Object: JsonSchema, S::Granting: JsonSchema")]
pub enum Action<S: Space> {
    Pass,
    PlayLand {
        object: S::Object,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        under: Option<Under<S::Object>>,
    },
    PlayLandBackFace {
        object: S::Object,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        under: Option<Under<S::Object>>,
    },
    Cast {
        card: S::Object,
    },
    CastBackFace {
        card: S::Object,
    },
    // CR 702.102a: a split card with fuse cast from its owner's hand as
    // both halves.
    CastFused {
        card: S::Object,
    },
    CastGranted {
        card: S::Object,
        face: ViewCardFace,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        under: Option<Under<S::Object>>,
    },
    // CR 702.37a-c: cast face down as a 2/2 creature for {3}; CR 702.37e,
    // 116.2b: the special action turning a face-down permanent face up.
    CastFaceDown {
        card: S::Object,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        under: Option<Under<S::Object>>,
    },
    TurnFaceUp {
        object: S::Object,
        route: FaceUpRoute,
    },
    /// CR 116.2b, 702.143a: exile this card from hand face down (foretell).
    ExileFromHand {
        card: S::Object,
    },
    /// CR 709.5e, 116.2m: unlock a locked half of this Room.
    UnlockDoor {
        permanent: S::Object,
        half: SplitHalf,
    },
    ActivateMana {
        object: S::Object,
    },
    ActivateAbility {
        object: S::Object,
        ability: ActivatedAbilityIdentity<S::Object, S::Granting>,
    },
}

/// CR 601.2a, 611.2-3: which of a player's permissions a play uses, where
/// several differ. None: the only one, or the one that needs no name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, bound(deserialize = "O: Deserialize<'de>"))]
#[schemars(rename = "PlayedUnder")]
pub struct Under<O> {
    /// The permanent that gives it, or the card itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<O>,
    /// Which one, among several under that name.
    #[serde(default, skip_serializing_if = "is_first")]
    pub nth: u8,
}

fn is_first(nth: &u8) -> bool {
    *nth == 0
}

impl<O> Under<O> {
    pub fn name(source: Option<O>, nth: u8) -> Option<Self> {
        (source.is_some() || nth > 0).then_some(Self { source, nth })
    }

    pub fn try_map<T, E>(&self, map: impl FnOnce(&O) -> Result<T, E>) -> Result<Under<T>, E> {
        Ok(Under {
            source: self.source.as_ref().map(map).transpose()?,
            nth: self.nth,
        })
    }
}

/// The action displayed for an object selected to pay a checked cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    rename_all = "snake_case",
    deny_unknown_fields,
    bound(deserialize = "C: Deserialize<'de>")
)]
#[schemars(rename = "CostChoiceAction")]
pub enum CostChoiceAction<C = String> {
    Discard,
    Exile {
        from: CostZone,
    },
    Reveal,
    ReturnToHand,
    Sacrifice,
    Tap,
    Untap,
    Exert,
    Behold,
    Unattach,
    PlaceCounters {
        counter: C,
        amount: Quantity,
    },
    /// CR 118.3, 601.2h: no kind means one counter of any kind present.
    RemoveCounters {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        counter: Option<C>,
        amount: Quantity,
    },
}

impl<C> CostChoiceAction<C> {
    pub fn map_counter<D>(self, f: impl FnOnce(C) -> D) -> CostChoiceAction<D> {
        match self {
            Self::Discard => CostChoiceAction::Discard,
            Self::Exile { from } => CostChoiceAction::Exile { from },
            Self::Reveal => CostChoiceAction::Reveal,
            Self::ReturnToHand => CostChoiceAction::ReturnToHand,
            Self::Sacrifice => CostChoiceAction::Sacrifice,
            Self::Tap => CostChoiceAction::Tap,
            Self::Untap => CostChoiceAction::Untap,
            Self::Exert => CostChoiceAction::Exert,
            Self::Behold => CostChoiceAction::Behold,
            Self::Unattach => CostChoiceAction::Unattach,
            Self::PlaceCounters { counter, amount } => CostChoiceAction::PlaceCounters {
                counter: f(counter),
                amount,
            },
            Self::RemoveCounters { counter, amount } => CostChoiceAction::RemoveCounters {
                counter: counter.map(f),
                amount,
            },
        }
    }
}

impl<S: Space> Action<S> {
    /// CR 709.3, 712.8, 702.102a: the ordinary action casting `card` as `face`.
    pub fn cast(card: S::Object, face: mtg_contracts::CardFace) -> Self {
        match face {
            mtg_contracts::CardFace::Front => Self::Cast { card },
            mtg_contracts::CardFace::Back => Self::CastBackFace { card },
            mtg_contracts::CardFace::Fused => Self::CastFused { card },
        }
    }
    /// CR 305.1, 712.8: the action playing `object` as `face`; a fused
    /// split spell is never a land (CR 702.102b).
    pub fn play_land(
        object: S::Object,
        face: mtg_contracts::CardFace,
        under: Option<Under<S::Object>>,
    ) -> Option<Self> {
        match face {
            mtg_contracts::CardFace::Front => Some(Self::PlayLand { object, under }),
            mtg_contracts::CardFace::Back => Some(Self::PlayLandBackFace { object, under }),
            mtg_contracts::CardFace::Fused => None,
        }
    }
}

impl<C> From<&mtg_contracts::Things> for CostChoiceAction<C> {
    fn from(cost: &mtg_contracts::Things) -> Self {
        use mtg_contracts::{Act, CostCardZone};
        let from = (cost.any_of.first()).map_or(CostCardZone::Graveyard, |part| part.zone);
        match cost.act {
            Act::Discard => Self::Discard,
            Act::Exile => Self::Exile { from: from.into() },
            Act::Reveal => Self::Reveal,
            Act::Return => Self::ReturnToHand,
            Act::Sacrifice => Self::Sacrifice,
            Act::Tap => Self::Tap,
            Act::Untap => Self::Untap,
            Act::Exert => Self::Exert,
            Act::Behold => Self::Behold,
            Act::Unattach => Self::Unattach,
        }
    }
}

/// Describes why a decision was issued. During execution a rule may inspect a
/// recomputed reason. Only the shape determines whether an answer is legal.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "reason",
    rename_all = "snake_case",
    deny_unknown_fields,
    bound = ""
)]
#[schemars(
    description = "Display facts. Bounds and joint constraints are carried by the shape.",
    bound = "S: JsonSchema, S::Object: JsonSchema, S::Entity: JsonSchema, S::Commander: JsonSchema, S::PreviousCommanderChoice: JsonSchema, S::TargetSpecs: JsonSchema, S::CounterKind: JsonSchema, S::CardTypeName: JsonSchema"
)]
pub enum Reason<S: Space> {
    Priority,
    Targets {
        specs: S::TargetSpecs,
    },
    Mana {
        source: Option<S::Object>,
    },
    Attackers,
    Blockers,
    CombatDamage {
        source: S::Object,
        power: Quantity,
    },
    Discard,
    CommanderReturn {
        object: Option<S::Object>,
        designation: S::Commander,
        destination: Zone,
        previous: Vec<S::PreviousCommanderChoice>,
    },
    OptionalEffect,
    /// CR 508.1g: the declared attackers whose optional cost to attack is
    /// paid, out of those that offer one.
    OptionalAttackCosts,
    /// CR 101.4b: public choices already made for this same instruction,
    /// as the number of cards each player chose to draw. An "up to N" draw
    /// asks a number from 0 to N; any other asks Accept or Decline.
    OptionalResolution {
        previous: Vec<(PlayerId, Quantity)>,
    },
    /// CR 508.4: what an entering creature attacks. The shape identifies the
    /// legal players and permanents.
    AttackDestination {
        /// Which of the several tokens one effect creates asks.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<TokenOf>,
        /// What those entering with it attack, in the order they were asked.
        previous: Vec<S::Entity>,
    },
    OrderTriggers,
    OrderCosts,
    OpeningHand {
        mulligans_taken: u8,
        bottom_if_mulligan: u8,
    },
    BottomOpening,
    /// CR 103.6: pick a card in your kept opening hand to take its opening-hand
    /// action with, or none to finish.
    OpeningHandAction,
    Sacrifice,
    SacrificeCost,
    ChosenObjectCost {
        action: CostChoiceAction<S::CounterKind>,
    },
    ForcedSacrifice,
    /// CR 101.4, 101.4b: choose for `member`, one of the players a choice is
    /// made for in APNAP order: one permanent of each of the `types`, one type
    /// per slot, or with no types the objects a counted choice takes. The
    /// picks already announced are the view's `choosing`.
    ChooseForEach {
        member: PlayerId,
        types: Vec<S::CardTypeName>,
    },
    AnnounceX,
    /// CR 601.2d, 603.3d: divide an amount among the announced targets,
    /// at least one to each.
    Divide,
    /// CR 601.2b, 602.2b: announce how many counters to remove as a cost.
    CounterRemovalCost {
        source: S::Object,
        counter: S::CounterKind,
    },
    LegendRule {
        previous: Vec<S::Object>,
    },
    /// CR 502.3, 101.2: pick what untaps: every permanent one limit allows,
    /// or under several limits one more, after the `previous` picks.
    UntapStep {
        previous: Vec<S::Object>,
    },
    /// CR 502.3: which of the offered permanents "you may choose not to
    /// untap" stay tapped: none to all.
    StayTapped,
    AdditionalCosts,
    ChooseModes,
    ManaCostChoices,
    ManaAbility {
        source: S::Object,
    },
    ManaColor {
        source: Option<S::Object>,
        /// Mana added by this choice, omitted when totals differ or a
        /// replacement changes the amount. Excludes separate triggers.
        #[serde(skip_serializing_if = "Option::is_none")]
        amount: Option<Quantity>,
    },
    SpendMana {
        source: Option<S::Object>,
    },
    ResolveDiscard,
    /// CR 701.23a-d: the cards found in the decider's own library. The
    /// shape's bounds say how many must be found.
    SearchLibrary,
    /// CR 701.22a, 701.25a: choose which looked-at cards leave the prefix.
    LibraryPartition {
        destination: LibraryPartitionEnd,
    },
    /// CR 701.22a, 701.25a: the cards going back on top, topmost first.
    OrderLibraryTop,
    /// CR 701.22a: the cards going to the bottom, in their final order from
    /// the top of that group down.
    OrderLibraryBottom,
    /// CR 303.4f: the object an Aura put onto the battlefield without being
    /// cast enters attached to. The slot's subject is the Aura.
    EntryAttachment,
    /// CR 608.2d: choose a public object while applying an instruction.
    ResolveObjectChoice,
    /// CR 608.2d: choose public players or objects while applying an instruction.
    ResolveEntityChoice,
    /// CR 608.2d: name a value of `kind` (CR 205.3m creature type, CR 205.2a
    /// card type) or choose one of an instruction's options while applying
    /// it. CR 601.2h also lets a payer choose which kind of counter to remove.
    ChooseValue {
        kind: ChooseValueKind,
    },
    /// CR 608.2d: the found land to put onto the battlefield tapped.
    /// CR 701.20e, 608.2d: choose among cards only the chooser looked at.
    ChooseInspected,
    /// CR 700.3a,d: pick the first pile, leaving the rest in the second.
    SeparatePiles,
    /// CR 608.2c-d: choose cards of the decider's own hand or graveyard while
    /// applying an instruction. The shape's bounds say how many must be chosen.
    ResolveCardChoice,
    /// CR 615.7, 616.1: choose a replacement, a hit for a shield, or a
    /// value for a replacement already applying. Hidden subjects are omitted.
    Replacement {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        affected: Option<S::Entity>,
    },
}

/// One of the tokens a single effect creates, counted from one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TokenOf {
    pub number: u32,
    pub of: u32,
}

impl<S: Space> Reason<S> {
    /// Stable discriminant for a decision in the viewer's stored knowledge.
    pub fn code(&self) -> u8 {
        match self {
            Self::Priority => 0,
            Self::Targets { .. } => 1,
            Self::Mana { .. } => 2,
            Self::Attackers => 3,
            Self::Blockers => 4,
            Self::CombatDamage { .. } => 5,
            Self::Discard => 6,
            Self::CommanderReturn { .. } => 7,
            // 8, 10 and 40 are reserved for retired replacement reasons.
            Self::OptionalEffect => 9,
            Self::OrderTriggers => 11,
            Self::OpeningHand { .. } => 12,
            Self::BottomOpening => 13,
            Self::Sacrifice => 14,
            Self::SacrificeCost => 15,
            Self::ForcedSacrifice => 16,
            Self::AnnounceX => 17,
            Self::LegendRule { .. } => 18,
            Self::AdditionalCosts => 19,
            Self::ManaCostChoices => 20,
            Self::ManaAbility { .. } => 21,
            Self::ManaColor { .. } => 22,
            Self::SpendMana { .. } => 23,
            Self::ResolveDiscard => 24,
            Self::SearchLibrary => 25,
            Self::LibraryPartition {
                destination: LibraryPartitionEnd::Bottom,
            } => 26,
            Self::LibraryPartition {
                destination: LibraryPartitionEnd::Graveyard,
            } => 27,
            Self::OrderLibraryTop => 28,
            Self::OrderLibraryBottom => 29,
            Self::EntryAttachment => 30,
            Self::ChooseModes => 31,
            Self::ChosenObjectCost { .. } => 32,
            Self::ResolveObjectChoice => 35,
            Self::ChooseInspected => 37,
            Self::ResolveCardChoice => 38,
            Self::AttackDestination { .. } => 39,
            Self::ChooseValue { .. } => 41,
            Self::OptionalResolution { .. } => 42,
            Self::ResolveEntityChoice => 43,
            Self::Replacement { .. } => 44,
            Self::OrderCosts => 45,
            Self::CounterRemovalCost { .. } => 46,
            Self::OpeningHandAction => 47,
            Self::UntapStep { .. } => 48,
            Self::Divide => 49,
            Self::ChooseForEach { .. } => 50,
            Self::SeparatePiles => 51,
            Self::OptionalAttackCosts => 52,
            Self::StayTapped => 53,
        }
    }
}
impl<S: Space> Decision<S> {
    pub fn index(&self, candidate: &Candidate<S>) -> Option<u32> {
        self.candidates
            .iter()
            .position(|row| row == candidate)
            .and_then(|i| i.try_into().ok())
    }
    pub fn candidate(&self, index: u32) -> Result<&Candidate<S>, String> {
        self.candidates
            .get(index as usize)
            .ok_or_else(|| "index outside decision candidates".into())
    }
    /// The one player a pick names.
    pub fn picked_player(&self, answer: &Answer) -> Option<PlayerId> {
        let Answer::Pick { picks } = answer else {
            return None;
        };
        match (
            &picks[..],
            self.candidates.get(*picks.first()?.first()? as usize)?,
        ) {
            ([_], Candidate::Player { player }) => Some(*player),
            _ => None,
        }
    }

    /// Read an indexed announcement in printed order, including repeats
    /// across all filled slots (CR 700.2d).
    pub fn selected_modes(&self, answer: &Answer) -> Result<Vec<u8>, String> {
        let (Reason::ChooseModes, Answer::Pick { picks }) = (&self.reason, answer) else {
            return Err("expected a mode selection".into());
        };
        self.shape.check(answer)?;
        let mut modes = vec![];
        for &index in picks.iter().flatten() {
            let Candidate::Modes { chosen_modes } = self.candidate(index)? else {
                return Err("expected a mode row".into());
            };
            modes.extend_from_slice(chosen_modes);
        }
        modes.sort_unstable();
        Ok(modes)
    }

    /// Canonical answers to a bounded mode pick, keyed by printed indices
    /// in resolution order (CR 700.2d). Repeated modes keep their multiplicity.
    pub fn mode_answers(&self) -> BTreeMap<Vec<u8>, Answer> {
        let mut answers = BTreeMap::new();
        let (Reason::ChooseModes, Shape::Pick { slots, .. }) = (&self.reason, &self.shape) else {
            return answers;
        };
        // One bounded ordinary slot (or complete vectors), plus an optional
        // all-modes slot. Enumerate independently of the legal program keys.
        if !(1..=2).contains(&slots.len())
            || slots.iter().any(|slot| {
                slot.max as usize > ModalSpell::MAX_MODES
                    || (slot.max > 1 && slot.allowed.len() > ModalSpell::MAX_MODES)
            })
        {
            return answers;
        }
        let mut drafts = vec![(0, vec![vec![]; slots.len()])];
        while let Some((slot, picks)) = drafts.pop() {
            for i in slot..slots.len() {
                if picks[i].len() >= slots[i].max as usize {
                    continue;
                }
                for &index in &slots[i].allowed {
                    if picks[i]
                        .last()
                        .is_none_or(|&last| last < index || (slots[i].repeat && last == index))
                    {
                        let mut next = picks.clone();
                        next[i].push(index);
                        drafts.push((i, next));
                    }
                }
            }
            let answer = Answer::Pick { picks };
            if let Ok(modes) = self.selected_modes(&answer) {
                answers.insert(modes, answer);
            }
        }
        answers
    }

    pub fn pick_one(&self, candidate: &Candidate<S>) -> Result<Answer, String> {
        let index = self.index(candidate).ok_or("candidate not offered")?;
        let answer = Answer::Pick {
            picks: vec![vec![index]],
        };
        self.shape.check(&answer)?;
        Ok(answer)
    }
}
