//! View-owned display types and IR-to-display formatters.
//! Keeps wire schemas independent of Card IR enums and ASTs.
use super::*;
use mtg_contracts::{ManaUntil, SourceMark, mana_spend::Fund};

pub(crate) fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

pub(crate) fn is_zero_u8(value: &u8) -> bool {
    *value == 0
}

/// CR 731.2: one card or token of a merged permanent, as one viewer sees it.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleComponent {
    /// The printed card; empty for a token and for a face-down card this
    /// viewer may not look at (CR 708.5).
    pub oracle_id: String,
    /// Its printed or token name; absent where the viewer may not look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// CR 702.140e: the rules text its abilities have here, as its own or
    /// copied values print it; absent for a component that gives none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// CR 731.2e: it is face down, on top or covered.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub face_down: bool,
}

/// Public text from a current ability, independent of any printed card or action key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct VisibleAbilityLine(pub String);

/// CR 602.5: a rule that forbids activating abilities of a permanent.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleActivationBan {
    /// The name of the rule's source; absent while that is face down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The source's line that makes the rule.
    pub text: String,
    pub abilities: mtg_contracts::kir::ActivationBan,
}

/// CR 702.143c, 716.3d: public exile play-permission designation.
#[mtg_de::via_value]
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum VisibleExileDesignation {
    Adventure,
    Foretold,
    /// CR 702.170c.
    Plotted,
    /// CR 702.185b.
    Warped,
}

impl From<mtg_contracts::ExileDesignation> for VisibleExileDesignation {
    fn from(d: mtg_contracts::ExileDesignation) -> Self {
        match d {
            mtg_contracts::ExileDesignation::Adventure => Self::Adventure,
            mtg_contracts::ExileDesignation::Foretold => Self::Foretold,
            mtg_contracts::ExileDesignation::Plotted => Self::Plotted,
            mtg_contracts::ExileDesignation::Warped => Self::Warped,
        }
    }
}

/// What happens to a pick: another player's announced one (CR 101.4c, 400.2:
/// only `kept` or `sacrificed`), or one this seat is asked for (CR 608.2c-d:
/// never `sacrificed`).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VisiblePickFate {
    Kept,
    Sacrificed,
    Untapped,
    Tapped,
    Destroyed,
    Proliferated,
}

impl From<mtg_contracts::PickFate> for VisiblePickFate {
    fn from(fate: mtg_contracts::PickFate) -> Self {
        match fate {
            mtg_contracts::PickFate::Kept => Self::Kept,
            mtg_contracts::PickFate::Sacrificed => Self::Sacrificed,
        }
    }
}

/// CR 602.2b, 701.13a: zone an exile cost takes its card from.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CostZone {
    Battlefield,
    BattlefieldOrGraveyard,
    Graveyard,
    Hand,
}

impl From<mtg_contracts::CostCardZone> for CostZone {
    fn from(zone: mtg_contracts::CostCardZone) -> Self {
        match zone {
            mtg_contracts::CostCardZone::Battlefield => Self::Battlefield,
            mtg_contracts::CostCardZone::BattlefieldOrGraveyard => Self::BattlefieldOrGraveyard,
            mtg_contracts::CostCardZone::Graveyard | mtg_contracts::CostCardZone::AnyGraveyard => {
                Self::Graveyard
            }
            mtg_contracts::CostCardZone::Hand => Self::Hand,
        }
    }
}

/// CR 701.22a, 701.25a: destination for cards leaving a library-top partition.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LibraryPartitionEnd {
    Bottom,
    Graveyard,
}

impl From<mtg_contracts::kir::LibraryPartitionDestination> for LibraryPartitionEnd {
    fn from(dest: mtg_contracts::kir::LibraryPartitionDestination) -> Self {
        match dest {
            mtg_contracts::kir::LibraryPartitionDestination::Bottom => Self::Bottom,
            mtg_contracts::kir::LibraryPartitionDestination::Graveyard => Self::Graveyard,
        }
    }
}

/// The kind of value a `Reason::ChooseValue` decision asks for.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChooseValueKind {
    CounterKind,
    CreatureType,
    LandType,
    CardType,
    Number,
    Parity,
    Colors,
    CardName,
    Instruction,
    Dungeon,
    Room,
    /// One of several printed words: a vote when the question names one.
    Word,
}

impl From<mtg_contracts::kir::ValueKind> for ChooseValueKind {
    fn from(kind: mtg_contracts::kir::ValueKind) -> Self {
        match kind {
            mtg_contracts::kir::ValueKind::CounterKind => Self::CounterKind,
            mtg_contracts::kir::ValueKind::CreatureType => Self::CreatureType,
            mtg_contracts::kir::ValueKind::LandType => Self::LandType,
            mtg_contracts::kir::ValueKind::Number => Self::Number,
            mtg_contracts::kir::ValueKind::Parity => Self::Parity,
            mtg_contracts::kir::ValueKind::CardType => Self::CardType,
            mtg_contracts::kir::ValueKind::Colors => Self::Colors,
            mtg_contracts::kir::ValueKind::CardName => Self::CardName,
            mtg_contracts::kir::ValueKind::Instruction => Self::Instruction,
            mtg_contracts::kir::ValueKind::Vote => Self::Word,
        }
    }
}

/// CR 701.67a, 702.51a, 702.66a, 702.126a: the keyword under which a tapped
/// permanent, or for delve a card exiled from the graveyard, pays a cost.
#[mtg_de::via_value]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TapPayKind {
    Convoke,
    Improvise,
    Waterbend,
    Delve,
}

impl TapPayKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Convoke => "convoke",
            Self::Improvise => "improvise",
            Self::Waterbend => "waterbend",
            Self::Delve => "delve",
        }
    }
}

impl From<mtg_contracts::kir::TapKeyword> for TapPayKind {
    fn from(k: mtg_contracts::kir::TapKeyword) -> Self {
        match k {
            mtg_contracts::kir::TapKeyword::Convoke => Self::Convoke,
            mtg_contracts::kir::TapKeyword::Improvise => Self::Improvise,
        }
    }
}

/// CR 712.6, 716.4: selected face of a card on the wire.
#[mtg_de::via_value]
#[derive(
    Clone,
    Copy,
    Default,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ViewCardFace {
    #[default]
    Front,
    Back,
    Fused,
}

impl ViewCardFace {
    pub fn is_front(&self) -> bool {
        *self == Self::Front
    }
}

impl From<mtg_contracts::CardFace> for ViewCardFace {
    fn from(face: mtg_contracts::CardFace) -> Self {
        match face {
            mtg_contracts::CardFace::Front => Self::Front,
            mtg_contracts::CardFace::Back => Self::Back,
            mtg_contracts::CardFace::Fused => Self::Fused,
        }
    }
}

impl From<ViewCardFace> for mtg_contracts::CardFace {
    fn from(face: ViewCardFace) -> Self {
        match face {
            ViewCardFace::Front => Self::Front,
            ViewCardFace::Back => Self::Back,
            ViewCardFace::Fused => Self::Fused,
        }
    }
}

/// How the two printed parts of a physical card relate for display.
#[mtg_de::via_value]
#[derive(
    Clone,
    Copy,
    Default,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ViewFaceLayout {
    #[default]
    Single,
    ModalDoubleFaced,
    Transforming,
    Adventurer,
    Omen,
    Prototype,
    Preparation,
    Split,
}

impl From<mtg_contracts::FaceLayout> for ViewFaceLayout {
    fn from(layout: mtg_contracts::FaceLayout) -> Self {
        match layout {
            mtg_contracts::FaceLayout::Single => Self::Single,
            mtg_contracts::FaceLayout::ModalDoubleFaced => Self::ModalDoubleFaced,
            mtg_contracts::FaceLayout::Transforming => Self::Transforming,
            mtg_contracts::FaceLayout::Inset(mtg_contracts::Inset::Adventure) => Self::Adventurer,
            mtg_contracts::FaceLayout::Inset(mtg_contracts::Inset::Preparation) => {
                Self::Preparation
            }
            mtg_contracts::FaceLayout::Inset(mtg_contracts::Inset::Prototype) => Self::Prototype,
            mtg_contracts::FaceLayout::Inset(mtg_contracts::Inset::Omen) => Self::Omen,
            mtg_contracts::FaceLayout::Split => Self::Split,
        }
    }
}

impl From<ViewFaceLayout> for mtg_contracts::FaceLayout {
    fn from(layout: ViewFaceLayout) -> Self {
        match layout {
            ViewFaceLayout::Single => Self::Single,
            ViewFaceLayout::ModalDoubleFaced => Self::ModalDoubleFaced,
            ViewFaceLayout::Transforming => Self::Transforming,
            ViewFaceLayout::Adventurer => Self::Inset(mtg_contracts::Inset::Adventure),
            ViewFaceLayout::Preparation => Self::Inset(mtg_contracts::Inset::Preparation),
            ViewFaceLayout::Prototype => Self::Inset(mtg_contracts::Inset::Prototype),
            ViewFaceLayout::Omen => Self::Inset(mtg_contracts::Inset::Omen),
            ViewFaceLayout::Split => Self::Split,
        }
    }
}

/// Flat kind of a granted ability for display and planning.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GrantedAbilityKind {
    Mana,
    Activated,
    Triggered,
}

/// CR 707.9b: display summary of a copy's exceptions over `copied_oracle_id`.
#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleCopyExceptions {
    /// CR 707.9b: the name it has in place of the copied one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// With `name`: the name it has in place of, which tells which face of the
    /// copied card it shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied_name: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_mana_cost: bool,
    /// The only colors it has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recolored: Vec<Color>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_colors: Vec<Color>,
    /// The only card types it has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_supertypes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_supertypes: Vec<String>,
    /// The only subtypes of their family it has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set_subtypes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_subtypes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_keywords: Vec<String>,
    /// CR 707.9a: the abilities written out for a token or a copy on the
    /// stack. A permanent that became a copy lists them as gained.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_abilities: Vec<String>,
}

impl VisibleCopyExceptions {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What `exceptions` change, in the order they apply; none for no
    /// exception.
    pub fn from_kir(exceptions: &[mtg_contracts::kir::CopyChange]) -> Option<Self> {
        use mtg_contracts::kir::{Change, ChangeOp, ColorsValue, CopyChange, SubtypesValue};
        let kinds = |kinds: &[mtg_contracts::CardKind]| {
            (kinds.iter())
                .map(|kind| card_kind_str(*kind).to_owned())
                .collect::<Vec<_>>()
        };
        let mut out = Self::default();
        for exception in exceptions {
            out.no_mana_cost |= matches!(exception, CopyChange::NoManaCost {});
            match exception.change() {
                Some(Change::Name { name }) => out.name = Some(name.clone()),
                Some(Change::AddSupertype { supertype }) => {
                    out.added_supertypes.push(supertype.word().to_owned())
                }
                Some(Change::RemoveSupertype { supertype }) => {
                    out.removed_supertypes.push(supertype.word().to_owned())
                }
                Some(Change::AddTypes { kinds: added }) => out.added_types.extend(kinds(added)),
                Some(Change::SetCardTypes { kinds: set }) => {
                    out.added_types.clear();
                    out.set_types = kinds(set);
                }
                Some(Change::Subtypes {
                    op,
                    subtypes: SubtypesValue::Listed { subtypes },
                    ..
                }) => match op {
                    ChangeOp::Set => &mut out.set_subtypes,
                    ChangeOp::Add => &mut out.added_subtypes,
                }
                .extend(subtypes.iter().cloned()),
                Some(Change::Colors {
                    op,
                    colors: ColorsValue::Listed { colors },
                }) => match op {
                    ChangeOp::Set => {
                        out.added_colors.clear();
                        out.recolored.clone_from(colors);
                    }
                    ChangeOp::Add => out.added_colors.extend(colors),
                },
                Some(Change::AddKeywords { keywords }) => {
                    out.added_keywords.extend(keywords.iter().map(keyword_text))
                }
                _ => {}
            }
        }
        (!exceptions.is_empty()).then_some(out)
    }
}

/// Flat display characteristics of a visible object.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleCharacteristics {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_types: Vec<String>,
    pub subtypes: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_creature_types: bool,
    pub basic: bool,
    pub legendary: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub snow: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_mana: Vec<ColorHybridSymbol>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_mana_cost: bool,
    pub mana_cost: ManaCost,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub mana_cost_x: u8,
    pub colors: Vec<Color>,
    pub power: Option<Quantity>,
    pub toughness: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loyalty: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub front_face_mana_value: Option<Quantity>,
}

impl VisibleCharacteristics {
    pub fn has_type(&self, kind: CardKind) -> bool {
        let s = card_kind_str(kind);
        self.kind == s || self.additional_types.iter().any(|t| t == s)
    }

    pub fn has_subtype(&self, subtype: &str) -> bool {
        (self.all_creature_types && mtg_contracts::kir::is_creature_subtype(subtype))
            || self.subtypes.iter().any(|s| s == subtype)
    }

    pub fn card_kind(&self) -> Option<CardKind> {
        parse_card_kind(&self.kind)
    }

    pub fn card_types(&self) -> Vec<CardKind> {
        let mut types = Vec::with_capacity(1 + self.additional_types.len());
        if let Some(k) = parse_card_kind(&self.kind) {
            types.push(k);
        }
        for s in &self.additional_types {
            if let Some(k) = parse_card_kind(s) {
                types.push(k);
            }
        }
        types
    }

    pub fn devotion_symbols(&self, colors: &[Color]) -> usize {
        let mask = Characteristics::devotion_color_mask(colors.iter().copied());
        self.mana_cost
            .colored
            .iter()
            .map(|color| 1 << *color as u8)
            .chain(self.hybrid_mana.iter().map(|symbol| {
                Characteristics::devotion_color_mask(
                    symbol.colors.iter().filter_map(|payment| payment.color()),
                )
            }))
            .filter(|pips| pips & mask != 0)
            .count()
    }

    pub fn printed_mana_value(&self) -> Quantity {
        if let Some(value) = &self.front_face_mana_value {
            return value.clone();
        }
        let mut value = self.mana_cost.total();
        for symbol in &self.hybrid_mana {
            value.add(&symbol.mana_value());
        }
        value
    }

    pub fn to_characteristics(&self) -> Characteristics {
        Characteristics {
            kind: parse_card_kind(&self.kind).unwrap_or(CardKind::Creature),
            additional_types: self
                .additional_types
                .iter()
                .filter_map(|s| parse_card_kind(s))
                .collect(),
            subtypes: self.subtypes.clone(),
            all_creature_types: self.all_creature_types,
            basic: self.basic,
            legendary: self.legendary,
            snow: self.snow,
            hybrid_mana: self.hybrid_mana.clone(),
            no_mana_cost: self.no_mana_cost,
            mana_cost: self.mana_cost.clone(),
            mana_cost_x: self.mana_cost_x,
            colors: self.colors.clone(),
            color_identity: vec![],
            power: self.power.clone(),
            toughness: self.toughness.clone(),
            loyalty: self.loyalty.clone(),
            front_face_mana_value: self.front_face_mana_value.clone(),
        }
    }
}

impl From<&Characteristics> for VisibleCharacteristics {
    fn from(c: &Characteristics) -> Self {
        Self {
            kind: card_kind_str(c.kind).to_owned(),
            additional_types: c
                .additional_types
                .iter()
                .map(|k| card_kind_str(*k).to_owned())
                .collect(),
            subtypes: c.subtypes.clone(),
            all_creature_types: c.all_creature_types,
            basic: c.basic,
            legendary: c.legendary,
            snow: c.snow,
            hybrid_mana: c.hybrid_mana.clone(),
            no_mana_cost: c.no_mana_cost,
            mana_cost: c.mana_cost.clone(),
            mana_cost_x: c.mana_cost_x,
            colors: c.colors.clone(),
            power: c.power.clone(),
            toughness: c.toughness.clone(),
            loyalty: c.loyalty.clone(),
            front_face_mana_value: c.front_face_mana_value.clone(),
        }
    }
}

impl From<Characteristics> for VisibleCharacteristics {
    fn from(c: Characteristics) -> Self {
        Self::from(&c)
    }
}

/// CR 106.4a-b: some mana of one kind. Pools are public. In a payment, mana
/// that nothing can tell apart is one entry, without `until` and `emptying`.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleMana {
    /// The same in every pool for the same kind: the color for mana that
    /// nothing sets apart.
    pub key: String,
    pub color: Color,
    pub amount: Quantity,
    /// CR 106.3: what its source was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<SourceMark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<VisibleManaRule>,
    #[serde(default, skip_serializing_if = "ManaUntil::is_step")]
    pub until: ManaUntil,
    /// CR 106.4, 500.5: it is lost as the current step ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub emptying: bool,
}

/// CR 106.6: what mana may be spent on, and what spending it does.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleManaRule {
    /// Opaque: equal for equal rules.
    pub key: String,
    /// Full display text for the mana pool chip.
    pub label: String,
    /// Short display text for spend controls ("for spells or abilities").
    pub short_label: String,
}

impl VisibleMana {
    /// The key of mana that nothing sets apart.
    pub fn plain_key(color: Color) -> String {
        format!("{color:?}")
    }

    pub fn fund(&self) -> Fund {
        Fund {
            color: self.color,
            from: self.marks.iter().copied().collect(),
            amount: self.amount.clone(),
        }
    }

    /// Mana that nothing sets apart.
    pub fn plain(color: Color, amount: Quantity) -> Self {
        Self {
            key: Self::plain_key(color),
            color,
            amount,
            marks: vec![],
            rule: None,
            until: ManaUntil::Step,
            emptying: false,
        }
    }
}

/// How much of one entry of `Shape::Pay.pool` is spent.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GroupSpend {
    /// Zero-based index into the pool.
    pub group: u32,
    pub amount: Quantity,
}

/// CR 601.2c, 700.2c: display-only target slot metadata on [`Reason::Targets`],
/// pairing each target slot with the announced mode it belongs to.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleTargetSpec {
    pub slot: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u8>,
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffectMarkIcon {
    Shield,
    Lock,
    Shift,
    Plus,
    Bolt,
    Play,
    More,
    Ban,
    Nolife,
    Close,
    Attack,
    Up,
    Down,
    Link,
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffectMarkTone {
    Good,
    Bad,
    Accent,
    Neutral,
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EffectMark {
    pub icon: EffectMarkIcon,
    pub tone: EffectMarkTone,
}

impl EffectMark {
    pub const fn new(icon: EffectMarkIcon, tone: EffectMarkTone) -> Self {
        Self { icon, tone }
    }
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VisibleEffectKind {
    Continuous,
    PlayerRule,
    UntapSkipNext,
    DelayedTrigger,
    PreventDamage,
    AdditionalLandPlays,
    Other,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisiblePlayerRule {
    pub does: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub every: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub solo_capital: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, bound(deserialize = "O: Deserialize<'de>"))]
#[schemars(rename = "VisibleUnmet")]
pub struct VisibleUnmet<O = ObjectHandle> {
    pub object: O,
    pub text: String,
}

pub fn card_kind_str(kind: CardKind) -> &'static str {
    match kind {
        CardKind::Land => "land",
        CardKind::Creature => "creature",
        CardKind::Instant => "instant",
        CardKind::Sorcery => "sorcery",
        CardKind::Enchantment => "enchantment",
        CardKind::Artifact => "artifact",
        CardKind::Planeswalker => "planeswalker",
        CardKind::Kindred => "kindred",
    }
}

pub fn parse_card_kind(s: &str) -> Option<CardKind> {
    match s {
        "land" => Some(CardKind::Land),
        "creature" => Some(CardKind::Creature),
        "instant" => Some(CardKind::Instant),
        "sorcery" => Some(CardKind::Sorcery),
        "enchantment" => Some(CardKind::Enchantment),
        "artifact" => Some(CardKind::Artifact),
        "planeswalker" => Some(CardKind::Planeswalker),
        "kindred" => Some(CardKind::Kindred),
        _ => None,
    }
}

/// Extract the serde string or internally-tagged discriminant of a KIR enum
/// without pulling `serde_json` or enumerating every future KIR variant.
fn serde_tag_string<T: Serialize>(value: &T) -> String {
    #[derive(Debug)]
    struct TagErr(String);
    impl std::fmt::Display for TagErr {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }
    impl std::error::Error for TagErr {}
    impl serde::ser::Error for TagErr {
        fn custom<D: std::fmt::Display>(msg: D) -> Self {
            Self(msg.to_string())
        }
    }
    struct MapSer(Option<String>);
    impl serde::ser::SerializeMap for MapSer {
        type Ok = String;
        type Error = TagErr;
        fn serialize_key<K: ?Sized + Serialize>(&mut self, _: &K) -> Result<(), TagErr> {
            Ok(())
        }
        fn serialize_value<V: ?Sized + Serialize>(&mut self, value: &V) -> Result<(), TagErr> {
            if self.0.is_none() {
                self.0 = value.serialize(TagSer).ok();
            }
            Ok(())
        }
        fn end(self) -> Result<String, TagErr> {
            self.0.ok_or_else(|| TagErr("missing tag".into()))
        }
    }
    impl serde::ser::SerializeStruct for MapSer {
        type Ok = String;
        type Error = TagErr;
        fn serialize_field<V: ?Sized + Serialize>(
            &mut self,
            _: &'static str,
            value: &V,
        ) -> Result<(), TagErr> {
            if self.0.is_none() {
                self.0 = value.serialize(TagSer).ok();
            }
            Ok(())
        }
        fn end(self) -> Result<String, TagErr> {
            self.0.ok_or_else(|| TagErr("missing tag".into()))
        }
    }
    impl serde::ser::SerializeStructVariant for MapSer {
        type Ok = String;
        type Error = TagErr;
        fn serialize_field<V: ?Sized + Serialize>(
            &mut self,
            _: &'static str,
            value: &V,
        ) -> Result<(), TagErr> {
            if self.0.is_none() {
                self.0 = value.serialize(TagSer).ok();
            }
            Ok(())
        }
        fn end(self) -> Result<String, TagErr> {
            self.0.ok_or_else(|| TagErr("missing tag".into()))
        }
    }
    struct TagSer;
    impl serde::Serializer for TagSer {
        type Ok = String;
        type Error = TagErr;
        type SerializeSeq = serde::ser::Impossible<String, TagErr>;
        type SerializeTuple = serde::ser::Impossible<String, TagErr>;
        type SerializeTupleStruct = serde::ser::Impossible<String, TagErr>;
        type SerializeTupleVariant = serde::ser::Impossible<String, TagErr>;
        type SerializeMap = MapSer;
        type SerializeStruct = MapSer;
        type SerializeStructVariant = MapSer;
        fn serialize_str(self, v: &str) -> Result<String, TagErr> {
            Ok(v.to_owned())
        }
        fn serialize_unit_variant(
            self,
            _: &'static str,
            _: u32,
            variant: &'static str,
        ) -> Result<String, TagErr> {
            Ok(variant.to_owned())
        }
        fn serialize_map(self, _: Option<usize>) -> Result<MapSer, TagErr> {
            Ok(MapSer(None))
        }
        fn serialize_struct(self, _: &'static str, _: usize) -> Result<MapSer, TagErr> {
            Ok(MapSer(None))
        }
        fn serialize_struct_variant(
            self,
            _: &'static str,
            _: u32,
            variant: &'static str,
            _: usize,
        ) -> Result<MapSer, TagErr> {
            Ok(MapSer(Some(variant.to_owned())))
        }
        fn serialize_bool(self, _: bool) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_i8(self, _: i8) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_i16(self, _: i16) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_i32(self, _: i32) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_i64(self, _: i64) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_u8(self, _: u8) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_u16(self, _: u16) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_u32(self, _: u32) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_u64(self, _: u64) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_f32(self, _: f32) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_f64(self, _: f64) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_char(self, _: char) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_bytes(self, _: &[u8]) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_none(self) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_some<V: ?Sized + Serialize>(self, v: &V) -> Result<String, TagErr> {
            v.serialize(self)
        }
        fn serialize_unit(self) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_unit_struct(self, _: &'static str) -> Result<String, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_newtype_struct<V: ?Sized + Serialize>(
            self,
            _: &'static str,
            v: &V,
        ) -> Result<String, TagErr> {
            v.serialize(self)
        }
        fn serialize_newtype_variant<V: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: u32,
            variant: &'static str,
            _: &V,
        ) -> Result<String, TagErr> {
            Ok(variant.to_owned())
        }
        fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_tuple_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleStruct, TagErr> {
            Err(TagErr("not str".into()))
        }
        fn serialize_tuple_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleVariant, TagErr> {
            Err(TagErr("not str".into()))
        }
    }
    value.serialize(TagSer).unwrap_or_default()
}

/// CR 702: a keyword's name as rules text prints it ("protection from red").
pub fn keyword_name(name: KeywordAbility) -> String {
    name.name().replace('_', " ")
}

/// CR 702: a keyword as rules text prints it, its number included.
pub fn keyword_text(keyword: &Keyword) -> String {
    (keyword.words()).unwrap_or_else(|| keyword_name(keyword.name))
}

/// One keyword an object has, and the words to show for it.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleKeyword {
    pub name: KeywordAbility,
    pub text: String,
}

impl VisibleKeyword {
    /// The keyword, unless its name says nothing of a permanent: how a card
    /// is cast or a deck is built.
    pub fn shown(keyword: &Keyword) -> Option<Self> {
        let facts = keyword.name.facts();
        (facts.whole || facts.given).then(|| Self {
            name: keyword.name,
            text: keyword_text(keyword),
        })
    }
}

/// Display name for a `PlayerCounterKind`.
pub fn player_counter_label(counter: mtg_contracts::kir::PlayerCounterKind) -> String {
    counter.name().into()
}

/// CR 508.1d, 509.1b: combat restriction key owned by the view crate.
#[mtg_de::via_value]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum VisibleCreatureRestrictionKind {
    CantAttack,
    CantBlock,
    CantBeBlocked,
    CantAttackOrBlock,
}

impl VisibleCreatureRestrictionKind {
    /// Stable bit index matching `CreatureRestriction as u32` for observation encoding.
    pub const fn bit(self) -> u32 {
        match self {
            Self::CantAttack => 0,
            Self::CantBlock => 1,
            Self::CantBeBlocked => 2,
            Self::CantAttackOrBlock => 3,
        }
    }
}

impl From<CreatureRestriction> for VisibleCreatureRestrictionKind {
    fn from(r: CreatureRestriction) -> Self {
        match r {
            CreatureRestriction::CantAttack => Self::CantAttack,
            CreatureRestriction::CantBlock => Self::CantBlock,
            CreatureRestriction::CantBeBlocked => Self::CantBeBlocked,
            CreatureRestriction::CantAttackOrBlock => Self::CantAttackOrBlock,
        }
    }
}

/// One combat restriction on a visible creature: a view-owned enum key plus its display label.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleCreatureRestriction {
    pub kind: VisibleCreatureRestrictionKind,
    pub label: String,
}

impl VisibleCreatureRestriction {
    pub fn from_kir(r: CreatureRestriction) -> Self {
        Self {
            kind: r.into(),
            label: creature_restriction_label(r),
        }
    }
}

/// Display string for a `CreatureRestriction` (matches `live-faces.ts` `RESTRICTION_WORDS`).
pub fn creature_restriction_label(r: CreatureRestriction) -> String {
    match r {
        CreatureRestriction::CantAttack => "Can't attack".into(),
        CreatureRestriction::CantBlock => "Can't block".into(),
        CreatureRestriction::CantBeBlocked => "Can't be blocked".into(),
        CreatureRestriction::CantAttackOrBlock => "Can't attack or block".into(),
    }
}

/// Display name for a `CardTypeName` (CR 205.2a: `"Artifact"`, `"Creature"`, ...).
pub fn card_type_name_label(kind: mtg_contracts::kir::CardTypeName) -> String {
    kind.name().to_owned()
}

/// Display text for a `ManaCost` (`"{1}{G}"`, matches `decisions/payment.ts` `costText`).
pub fn mana_cost_text(cost: &ManaCost) -> String {
    if cost.is_zero() {
        "{0}".into()
    } else {
        cost.symbols()
    }
}

pub fn color_code(color: Color) -> &'static str {
    match color {
        Color::W => "W",
        Color::U => "U",
        Color::B => "B",
        Color::R => "R",
        Color::G => "G",
        Color::C => "C",
    }
}

/// Display text for a `ManaChange` (`"−{2}"` or `"+{1}"`, matches `PaymentStrip.tsx`).
pub fn spell_cost_change_label(change: &mtg_contracts::kir::ManaChange) -> String {
    match change {
        mtg_contracts::kir::ManaChange::Reduce { mana, .. } => {
            format!("\u{2212}{}", mana_cost_text(mana))
        }
        mtg_contracts::kir::ManaChange::Increase { mana } => {
            format!("+{}", mana_cost_text(mana))
        }
    }
}

/// Display label for `BeginningStep` (matches `live-effects.ts` `stepName`).
pub fn beginning_step_label(step: mtg_contracts::BeginningStep) -> String {
    use mtg_contracts::BeginningStep as S;
    match step {
        S::Upkeep => "upkeep",
        S::Draw => "draw step",
        S::End => "end step",
        S::BeginningOfCombat => "beginning of combat",
        S::EndOfCombat => "end of combat",
        S::PrecombatMain => "precombat main phase",
        S::PostcombatMain => "postcombat main phase",
        S::SecondMain => "second main phase",
        S::Main => "main phase",
        S::Cleanup => "cleanup step",
    }
    .into()
}

/// Stable role key, stack display label, and trigger-order template for an
/// object in `role` of an event that was `act`.
pub fn event_object_role_display(
    role: mtg_contracts::kir::EventObjectRole,
    act: Option<mtg_contracts::kir::EventAct>,
) -> (String, String, Option<String>) {
    use mtg_contracts::kir::{EventAct as A, EventObjectRole as R};
    let (label, saw) = match (role, act) {
        (R::Chosen, _) => ("Chosen", None),
        (R::Other, Some(A::DealsDamage)) => ("Damaged", Some("saw damage to {}")),
        (R::Other, Some(A::Attached | A::Unattached)) => ("Attached to", None),
        (R::Other, Some(A::BlocksCreature | A::BecomesBlockedByCreature)) => {
            ("Fought or blocked", None)
        }
        (R::Other, _) => ("Ability source", None),
        // CR 400.7: what moved and the card it became are told alike.
        (_, Some(A::Enters | A::IsCreated)) => ("Entered", Some("saw {} enter")),
        (_, Some(A::Dies)) => ("Died", Some("saw {} die")),
        (_, Some(A::Leaves | A::LeavesWithoutDying)) => {
            ("Left the battlefield", Some("saw {} leave the battlefield"))
        }
        (R::ZoneChangeSuccessor, _) => ("Became", None),
        (_, Some(A::DealsDamage)) => ("Dealt damage", Some("saw {} deal damage")),
        (_, Some(A::IsDealtDamage)) => ("Damaged", Some("saw damage to {}")),
        (_, Some(A::Casts)) => ("Cast", Some("saw {} cast")),
        (_, Some(A::Attacks)) => ("Attacked", Some("saw {} attack")),
        (_, Some(A::Sacrifices)) => ("Sacrificed", Some("saw {} sacrificed")),
        (_, Some(A::TapsForMana)) => ("Tapped for mana", Some("saw {} tapped for mana")),
        (_, Some(A::TurnedFaceUp)) => ("Turned face up", Some("saw {} turned face up")),
        (_, Some(A::Transforms)) => ("Transformed", Some("saw {} transform")),
        (_, Some(A::Spared)) => ("Not destroyed", Some("kept {} from being destroyed")),
        (_, _) => ("Triggered by", None),
    };
    (
        serde_tag_string(&role),
        label.into(),
        saw.map(str::to_owned),
    )
}

/// Stable role key and display label for a player in `role` of an event that
/// was `act` (matches `live-stack.ts` `eventRole`).
pub fn event_player_role_display(
    role: mtg_contracts::kir::EventPlayerRole,
    act: Option<mtg_contracts::kir::EventAct>,
) -> (String, String) {
    use mtg_contracts::kir::{EventAct as A, EventPlayerRole as R};
    let label = match (role, act) {
        (R::ActivePlayer, _) => "Active player",
        (R::ControllerOfEventObject, _) => "Its controller",
        (R::Actor, Some(A::Casts | A::Copies | A::Expends)) => "Caster",
        (R::Actor, Some(A::Activates | A::TapsForMana)) => "Activating player",
        (R::Actor, Some(A::Draws)) => "Drawing player",
        (R::Actor, Some(A::Attacks | A::DeclaresAttack)) => "Attacking player",
        (R::Actor, Some(A::BecomesTarget)) => "Targeting player",
        (R::Actor, _) => "Player who did it",
        (R::Other, Some(A::DealsDamage | A::DamagePrevented)) => "Damaged player",
        (R::Other, Some(A::BecomesTarget)) => "Targeted player",
        (R::Other, _) => "Defending player",
    };
    (serde_tag_string(&role), label.into())
}
