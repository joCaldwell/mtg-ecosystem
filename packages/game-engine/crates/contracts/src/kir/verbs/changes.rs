use super::*;

/// CR 613.1: the layer a continuous change applies in.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    /// 613.1a copy effects.
    Copy,
    /// 613.1b control-changing effects.
    Control,
    /// 613.1c text-changing effects.
    Text,
    /// 613.1d type-changing effects.
    Type,
    /// 613.1e color-changing effects.
    Color,
    /// 613.1f ability-adding and ability-removing effects.
    Ability,
    /// 613.4b power/toughness-setting effects.
    PowerToughnessSet,
    /// 613.4c power/toughness modifications.
    PowerToughnessModify,
}

/// A quoted ability granted by a continuous or copy effect (CR 113.10, 613.1f, 707.9a).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "ability",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum GrantedAbility {
    /// CR 113.10a, 605.1a: a mana ability.
    Mana(crate::ManaAbility),
    /// CR 113.10a, 602.1: an activated ability that uses the stack.
    Activated(crate::ActivatedAbility),
    /// CR 113.10a, 603.1: a triggered ability whose source is the
    /// object that has it, in the ability's functioning zone.
    Triggered(crate::TriggeredAbility),
    /// CR 113.10a, 604.1: a static ability of the object that has it.
    Static(crate::StaticAbility),
}

/// CR 702.16a,g-k: each quality is an independent protection.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ProtectionFrom {
    Qualities(Vec<Pred>),
    Player(PlayerExpr),
    Everything,
    /// CR 608.2d, 607.2d: colors named when the effect applies.
    ChosenColors(Ref),
    OutsideCommanderIdentity,
}

/// CR 702.16n: an exception applies only to this grant and only at SBA time.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Keeps {
    Nothing,
    ThisAura,
    Auras,
}

impl ProtectionFrom {
    /// A projection for the keyword display and for losing a named keyword.
    pub fn keyword(quality: &Pred) -> Option<KeywordAbility> {
        match quality.0.as_slice() {
            [Atom::Color { color }] => {
                crate::fixed_color_protection::keyword_for_color(*color).copied()
            }
            _ => None,
        }
    }
    /// CR 702.16g: fixed colors are qualities just like card types.
    pub fn colors(colors: impl IntoIterator<Item = Color>) -> Self {
        Self::Qualities(
            colors
                .into_iter()
                .map(|color| Pred(vec![Atom::Color { color }]))
                .collect(),
        )
    }

    pub fn grant(self) -> Change {
        Change::Protection {
            from: self,
            keeps: Keeps::Nothing,
        }
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    /// Layer 7c: a signed modification. A resolving effect reads each
    /// amount once, as it begins (CR 608.2h, 611.2d); a negative delta is
    /// `Times { factor: -1 }`.
    PowerToughness {
        power: Amount,
        toughness: Amount,
    },
    /// Layer 7c (CR 701.10a-c, 701.11): each recipient's power and toughness
    /// that many times over, as they are when the effect begins. 1 leaves
    /// one alone.
    MultiplyPowerToughness {
        power: u8,
        toughness: u8,
    },
    /// Layer 7b (CR 613.4b): a setter can leave either characteristic alone.
    SetPowerToughness {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        power: Option<Amount>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        toughness: Option<Amount>,
    },
    /// Layer 7d (CR 613.4d): the recipient's power and toughness trade
    /// values, after every 7a-7c effect and counter.
    SwitchPowerToughness,
    /// Layer 6. Never a fixed-colour protection keyword: those are
    /// [`Change::Protection`]. The abilities that come with a keyword
    /// are [`Change::GrantAbility`]s of the same effect (CR 613.7).
    AddKeywords {
        keywords: Vec<Keyword>,
    },
    /// CR 702.16: layer 6, on any permanent.
    Protection {
        from: ProtectionFrom,
        keeps: Keeps,
    },
    /// Layer 6 (CR 113.10b): every instance of each listed keyword the
    /// recipient has when the change applies.
    RemoveKeywords {
        keywords: Vec<KeywordAbility>,
    },
    /// Layer 6 (CR 113.10, 613.1f): every ability the recipient has when the
    /// change applies, including intrinsic land mana abilities (CR 305.6).
    /// What the same effect grants after it in the list survives ("loses all
    /// other abilities").
    RemoveAllAbilities,
    /// Layer 6 (CR 613.1f): the recipient can't have the listed keywords,
    /// whenever they would be granted.
    ForbidKeywords {
        keywords: Vec<KeywordAbility>,
    },
    /// Layer 6 (CR 113.10, 113.10a, 613.1f): a quoted ability the
    /// recipients have. It belongs to the object that has it: that object
    /// pays its costs and "you" is whoever activates it (CR 109.5).
    GrantAbility {
        ability: GrantedAbility,
    },
    /// Layer 6 (CR 607.2a, 613.1f): every activated ability, mana abilities
    /// included (CR 605.1a), of the cards in `of`, read as the change
    /// applies. The set names public objects or cards in linked exile. Each
    /// ability belongs to the object that has it, as a quoted one does.
    AbilitiesOf {
        of: SetExpr,
    },
    /// Layer 5 (CR 105.3, 613.1e): `Set` makes the recipient's colors
    /// exactly `colors`; `Add` adds them to its other colors.
    Colors {
        op: ChangeOp,
        colors: ColorsValue,
    },
    /// Layer 4.
    AddTypes {
        kinds: Vec<CardKind>,
    },
    /// CR 205.4b, 613.1d: independent of card types and subtypes.
    AddSupertype {
        supertype: Supertype,
    },
    RemoveSupertype {
        supertype: Supertype,
    },
    /// Layer 4 (CR 205.1a-b, 205.3d): add subtypes of one family, keeping
    /// the existing ones, or replace every subtype of that family. Only a
    /// recipient of the family's card type has subtypes of it. Replacing
    /// every land subtype with basic land types (CR 305.7) also removes the
    /// abilities the land's rules text generates and grants each new type's
    /// intrinsic mana ability (CR 305.6); granted abilities, other card
    /// types and supertypes stay.
    Subtypes {
        op: ChangeOp,
        family: SubtypeFamily,
        subtypes: SubtypesValue,
    },
    /// Layer 4 (CR 205.1a): the new card types replace the existing ones,
    /// and subtypes no remaining card type correlates with are removed.
    /// Supertypes are kept (CR 205.4b).
    SetCardTypes {
        kinds: Vec<CardKind>,
    },
    /// Layer 4 (CR 205.1a): remove card types with their correlated subtypes.
    RemoveCardTypes {
        kinds: Vec<CardKind>,
    },
    /// Layer 4 (CR 205.3m): the recipient is every creature type.
    AllCreatureTypes,
    /// Layer 2.
    Controller {
        player: PlayerExpr,
    },
    /// Layer 1 (CR 613.2a, 707.2): the recipient's copiable values become
    /// those `of` has as the effect begins, and stay fixed while it lasts
    /// (CR 707.2b, 611.2c), with `exceptions` (CR 707.9). The change list
    /// holds nothing else.
    Copy {
        of: Ref,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exceptions: Vec<CopyException>,
    },
}

/// CR 707.9: what a copy effect changes in the values it copies; the
/// exception is part of the copiable values (CR 707.9a).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "exception", rename_all = "snake_case", deny_unknown_fields)]
pub enum CopyException {
    /// CR 707.9a: "except it has this ability": the copy also has the
    /// printed activated ability that made it.
    ThisAbility {},
    /// CR 707.9a: a quoted ability added as the copy enters.
    Ability { ability: Box<GrantedAbility> },
    /// CR 707.9b, 707.9d: the copy also has the card types in `add` ("in
    /// addition to its other types", so a type-defining ability is still
    /// copied) and lacks the supertypes in `remove_supertypes`.
    Types {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        add: Vec<CardKind>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        remove_supertypes: Vec<Supertype>,
    },
    /// CR 707.9a: the copy also has these keyword abilities.
    Keywords { keywords: Vec<Keyword> },
    /// CR 707.9b, 205.3d: the copy also has these subtypes "in addition
    /// to its other types"; each joins only an object of its correlated
    /// card type, so a type-defining ability is still copied (CR 707.9d).
    Subtypes {
        add: Vec<String>,
        /// CR 205.1a, 707.9d: `add`, all creature types, replaces every
        /// creature type of the original, one its defining ability gave
        /// included.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        set_creature_types: bool,
    },
    /// CR 707.9b, 707.9d: the copy's base power and toughness are these
    /// constants, and a characteristic-defining ability of the original
    /// that defines them is not copied.
    BasePowerToughness {
        power: Quantity,
        toughness: Quantity,
    },
    /// CR 707.9b, 105.1: the copy is exactly these colors; a color the
    /// original's characteristic-defining ability set is not copied
    /// (CR 707.9d).
    Colors { colors: Vec<Color> },
    /// CR 707.9b, 202.3a: the copy has no mana cost, so its mana value
    /// is 0.
    NoManaCost {},
}

impl CopyException {
    /// Whether this exception changes characteristics (CR 707.9b) that a
    /// copy of these values keeps, with each list nonempty and each
    /// keyword one the engine applies; `ThisAbility` is resolved by its
    /// executor.
    pub fn valid_change(&self) -> bool {
        match self {
            Self::ThisAbility {} | Self::Ability { .. } => false,
            Self::Types {
                add,
                remove_supertypes,
            } => {
                (!add.is_empty() || !remove_supertypes.is_empty())
                    && add
                        .iter()
                        .all(|kind| !matches!(kind, CardKind::Instant | CardKind::Sorcery))
            }
            Self::Keywords { keywords } => super::super::lasting::given_keywords(keywords),
            Self::Subtypes {
                add,
                set_creature_types,
            } => {
                !add.is_empty()
                    && add.iter().enumerate().all(|(i, subtype)| {
                        crate::kir::subtype_card_type(subtype)
                            .is_some_and(|kind| !set_creature_types || kind == CardKind::Creature)
                            && !add[..i].contains(subtype)
                    })
            }
            Self::BasePowerToughness { power, toughness } => {
                !power.is_negative() && !toughness.is_negative()
            }
            Self::Colors { colors } => {
                !colors.is_empty()
                    && colors
                        .iter()
                        .enumerate()
                        .all(|(i, color)| *color != Color::C && !colors[..i].contains(color))
            }
            Self::NoManaCost {} => true,
        }
    }

    /// CR 707.9d: whether this exception sets the copy's power and
    /// toughness, so the original's defining ability for them is not
    /// copied.
    pub fn sets_power_toughness(&self) -> bool {
        matches!(self, Self::BasePowerToughness { .. })
    }

    /// CR 707.9d: whether `effect` is a characteristic-defining ability
    /// for a value this exception sets, so a copy does not have it.
    pub fn replaces(&self, effect: &StaticEffect) -> bool {
        match effect {
            StaticEffect::DefinePowerToughness { .. } => self.sets_power_toughness(),
            StaticEffect::Continuous(lasting) => {
                matches!(self, Self::Colors { .. })
                    && lasting.defines()
                    && (lasting.changes.iter()).any(|c| matches!(c, Change::Colors { .. }))
            }
            _ => false,
        }
    }
}

/// CR 205.4a: a supertype an effect adds or removes.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Supertype {
    Legendary,
    Basic,
    Snow,
}

impl Supertype {
    const ALL: [Self; 3] = [Self::Legendary, Self::Basic, Self::Snow];

    pub fn word(self) -> &'static str {
        match self {
            Self::Legendary => "legendary",
            Self::Basic => "basic",
            Self::Snow => "snow",
        }
    }

    pub fn named(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.word() == word)
    }

    /// CR 205.4: whether an object with these characteristics has it.
    pub fn of(self, c: &crate::Characteristics) -> bool {
        match self {
            Self::Legendary => c.legendary,
            Self::Basic => c.basic,
            Self::Snow => c.snow,
        }
    }
}

/// CR 205.3: the subtypes a [`Change::Subtypes`] sets or adds.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum SubtypesValue {
    /// The printed subtypes.
    Listed { subtypes: Vec<String> },
    /// CR 607.2d, 608.2d: the creature or basic land type the answer `of`
    /// names. A resolving effect saves it as listed when it begins
    /// (CR 608.2h); a static ability reads what its source keeps, and with no
    /// answer the change does nothing.
    Chosen { of: Ref },
}

impl SubtypesValue {
    pub fn list<S: Into<String>>(subtypes: impl IntoIterator<Item = S>) -> Self {
        Self::Listed {
            subtypes: subtypes.into_iter().map(Into::into).collect(),
        }
    }

    /// The printed subtypes; `None` for a chosen one.
    pub fn listed(&self) -> Option<&[String]> {
        match self {
            Self::Listed { subtypes } => Some(subtypes),
            Self::Chosen { .. } => None,
        }
    }
}

/// CR 105.3, 105.4: the colors a [`Change::Colors`] sets or adds.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum ColorsValue {
    /// The printed colors.
    Listed { colors: Vec<Color> },
    /// CR 607.2d, 608.2d: the colors the answer `of` names. A resolving
    /// effect saves them for as long as it lasts (CR 608.2h); a static ability
    /// reads what its source keeps, and with no answer it sets nothing.
    Chosen { of: Ref },
}

impl ColorsValue {
    /// The printed colors; `None` for a dynamic value.
    pub fn listed(&self) -> Option<&[Color]> {
        match self {
            Self::Listed { colors } => Some(colors),
            Self::Chosen { .. } => None,
        }
    }
}

impl Change {
    /// Whether every amount this change reads is fixed: a count or X is
    /// read as the effect begins (CR 608.2h, 611.2d).
    pub fn fixed_amounts(&self) -> bool {
        self.amounts()
            .iter()
            .all(|amount| amount.as_fixed().is_some())
    }

    /// The power and toughness amounts this change reads.
    pub fn amounts(&self) -> Vec<&Amount> {
        match self {
            Self::PowerToughness { power, toughness } => vec![power, toughness],
            Self::SetPowerToughness { power, toughness } => power.iter().chain(toughness).collect(),
            _ => vec![],
        }
    }

    /// CR 613.1f: unquoted grants precede any quoted abilities.
    pub fn grants_unquoted(&self) -> bool {
        matches!(self, Self::AddKeywords { .. } | Self::Protection { .. })
    }

    /// CR 113.10a, 607.2a: whether this gives an ability other than a
    /// keyword, quoted or borrowed.
    pub fn grants_ability(&self) -> bool {
        matches!(self, Self::GrantAbility { .. } | Self::AbilitiesOf { .. })
    }

    /// Grants representable by KeywordAbility only.
    pub fn grants_keywords(&self) -> bool {
        match self {
            Self::AddKeywords { .. } => true,
            Self::Protection { from, .. } => match from {
                ProtectionFrom::Player(_) => false,
                ProtectionFrom::Qualities(q) => {
                    q.iter().all(|q| ProtectionFrom::keyword(q).is_some())
                }
                _ => true,
            },
            _ => false,
        }
    }

    /// The keywords this grant can give: a chosen colour may be any of the
    /// five (CR 105.1).
    pub fn possible_keywords(&self) -> Vec<KeywordAbility> {
        use crate::fixed_color_protection::KEYWORDS;
        match self {
            Self::AddKeywords { keywords } => keywords.iter().map(|k| k.name).collect(),
            Self::Protection { from, .. } => match from {
                ProtectionFrom::Qualities(q) => {
                    q.iter().filter_map(ProtectionFrom::keyword).collect()
                }
                ProtectionFrom::Everything => vec![KeywordAbility::ProtectionFromEverything],
                ProtectionFrom::Player(_) => vec![],
                _ => KEYWORDS.to_vec(),
            },
            _ => Vec::new(),
        }
    }

    /// The one layer this change belongs to (CR 613.1, 613.4). A switch is
    /// in layer 7d, which applies straight after 7c's changes.
    pub fn layer(&self) -> Layer {
        match self {
            Self::PowerToughness { .. }
            | Self::MultiplyPowerToughness { .. }
            | Self::SwitchPowerToughness => Layer::PowerToughnessModify,
            Self::SetPowerToughness { .. } => Layer::PowerToughnessSet,
            Self::AddKeywords { .. }
            | Self::Protection { .. }
            | Self::RemoveKeywords { .. }
            | Self::RemoveAllAbilities
            | Self::ForbidKeywords { .. }
            | Self::GrantAbility { .. }
            | Self::AbilitiesOf { .. } => Layer::Ability,
            Self::Colors { .. } => Layer::Color,
            Self::AddSupertype { .. }
            | Self::RemoveSupertype { .. }
            | Self::AddTypes { .. }
            | Self::Subtypes { .. }
            | Self::AllCreatureTypes
            | Self::SetCardTypes { .. }
            | Self::RemoveCardTypes { .. } => Layer::Type,
            Self::Controller { .. } => Layer::Control,
            Self::Copy { .. } => Layer::Copy,
        }
    }
}

/// Whether a change adds to or replaces a recipient's subtypes of one family
/// or its colors (CR 105.3, 205.1b).
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeOp {
    Add,
    Set,
}

/// The card type a subtype correlates with (CR 205.3d, 205.3g-m).
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SubtypeFamily {
    Creature,
    Land,
    Artifact,
}
