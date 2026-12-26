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
    /// Layer 6 (CR 702.1c, 608.2h): every instance of `keyword`, each with
    /// its own quality, that the objects in `among` have as the effect
    /// begins. What a resolution finds is saved as [`Change::AddKeywords`].
    KeywordsAmong {
        keyword: KeywordAbility,
        among: SetExpr,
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
        exceptions: Vec<CopyChange>,
    },
    /// Layer 1 only (CR 707.9b, 201.2): a copy's name, instead of the copied
    /// names. It is written in the text, never read from an object.
    Name {
        name: String,
    },
}

/// CR 707.9: what a copy effect changes in the values it copies, in the order
/// it applies; the change is part of the copiable values (CR 707.9a). Every
/// kind of copy has this one list: a permanent that enters as a copy or
/// becomes one, a token and a copy on the stack.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "copy", rename_all = "snake_case", deny_unknown_fields)]
pub enum CopyChange {
    /// CR 707.9a-d: a [`Change`] whose values are all written in the text
    /// ([`Self::copiable`]).
    Fixed { change: Change },
    /// CR 707.9a: a quoted ability, or one a keyword stands for, and the text
    /// it is printed as.
    Ability {
        ability: Box<GrantedAbility>,
        text: String,
    },
    /// CR 707.9a: "except it has this ability": the copy also has the
    /// printed ability that made it.
    ThisAbility {},
    /// CR 707.9b, 202.3a: the copy has no mana cost, so its mana value is 0.
    NoManaCost {},
}

impl From<Change> for CopyChange {
    fn from(change: Change) -> Self {
        Self::Fixed { change }
    }
}

impl CopyChange {
    /// CR 707.9b: a base power and toughness of these constants.
    pub fn base(power: Quantity, toughness: Quantity) -> Self {
        Self::from(Change::SetPowerToughness {
            power: Some(Amount::Fixed { value: power }),
            toughness: Some(Amount::Fixed { value: toughness }),
        })
    }

    /// CR 707.9b, 205.3d: subtypes of one family, added or in place of the
    /// others of that family.
    pub fn subtypes<S: Into<String>>(
        op: ChangeOp,
        family: SubtypeFamily,
        subtypes: impl IntoIterator<Item = S>,
    ) -> Self {
        Self::from(Change::Subtypes {
            op,
            family,
            subtypes: SubtypesValue::list(subtypes),
        })
    }

    /// CR 707.9b: a copy of exactly these colors.
    pub fn colors(colors: Vec<Color>) -> Self {
        Self::from(Change::Colors {
            op: ChangeOp::Set,
            colors: ColorsValue::Listed { colors },
        })
    }

    /// The characteristic it changes, if it is a [`Change`].
    pub fn change(&self) -> Option<&Change> {
        match self {
            Self::Fixed { change } => Some(change),
            _ => None,
        }
    }

    /// The ability it writes out, and its text.
    pub fn ability(&self) -> Option<(&GrantedAbility, &str)> {
        match self {
            Self::Ability { ability, text } => Some((ability, text)),
            _ => None,
        }
    }

    /// Whether this changes characteristics (CR 707.9b) that a copy of these
    /// values keeps: nothing in it is still to be read or resolved, each list
    /// is nonempty and each keyword is one the engine applies. Saved values
    /// have no other change.
    pub fn copiable(&self) -> bool {
        fn distinct<T: PartialEq>(items: &[T]) -> bool {
            (items.iter().enumerate()).all(|(i, item)| !items[..i].contains(item))
        }
        let constant = |stat: &Option<Amount>| {
            (stat.as_ref())
                .and_then(Amount::as_fixed)
                .is_some_and(|value| !value.is_negative())
        };
        let change = match self {
            Self::NoManaCost {} => return true,
            Self::Ability { .. } | Self::ThisAbility {} => return false,
            Self::Fixed { change } => change,
        };
        match change {
            Change::Name { name } => !name.is_empty(),
            Change::AddSupertype { .. }
            | Change::RemoveSupertype { .. }
            | Change::AllCreatureTypes => true,
            Change::AddTypes { kinds } | Change::SetCardTypes { kinds } => {
                !kinds.is_empty()
                    && distinct(kinds)
                    && !(kinds.iter()).any(|k| matches!(k, CardKind::Instant | CardKind::Sorcery))
            }
            Change::Subtypes {
                family,
                subtypes: SubtypesValue::Listed { subtypes },
                ..
            } => {
                !subtypes.is_empty()
                    && distinct(subtypes)
                    && (subtypes.iter())
                        .all(|s| crate::kir::subtype_card_type(s) == Some(family.card_type()))
            }
            Change::Colors {
                op,
                colors: ColorsValue::Listed { colors },
            } => {
                (*op == ChangeOp::Set || !colors.is_empty())
                    && distinct(colors)
                    && !colors.contains(&Color::C)
            }
            Change::SetPowerToughness { power, toughness } => {
                constant(power) && constant(toughness)
            }
            // CR 702.73a: changeling comes with every creature type.
            Change::AddKeywords { keywords } => match keywords.as_slice() {
                [one] if one.name == KeywordAbility::Changeling => true,
                keywords => super::super::lasting::given_keywords(keywords),
            },
            _ => false,
        }
    }

    /// CR 707.9a-d: whether an instruction or a static ability can have this
    /// in its list. `this` says whether "this ability" names a printed
    /// ability there.
    pub fn admitted(&self, this: bool) -> Result<(), String> {
        use crate::kir::{given::given, lasting};
        let refused = |why: &str| Err(why.to_owned());
        match self {
            Self::ThisAbility {} if this => Ok(()),
            Self::ThisAbility {} => refused("this-ability"),
            Self::Ability { text, .. } if text.is_empty() => refused("text"),
            Self::Ability { ability, .. } => match &**ability {
                GrantedAbility::Mana(_) => refused("mana"),
                GrantedAbility::Static(_) => refused("static"),
                ability => given(
                    ability,
                    &lasting::Holders::resolved(lasting::Holder::Captured),
                ),
            },
            change if change.copiable() => Ok(()),
            _ => refused("change"),
        }
    }

    /// CR 707.9d: whether this sets the copy's power and toughness, so the
    /// original's defining ability for them is not copied.
    pub fn sets_power_toughness(&self) -> bool {
        matches!(self.change(), Some(Change::SetPowerToughness { .. }))
    }

    /// CR 707.9d: whether `effect` is a characteristic-defining ability
    /// for a value this sets, so a copy does not have it. Adding to a value
    /// keeps the ability that defines the rest of it.
    pub fn replaces(&self, effect: &StaticEffect) -> bool {
        match effect {
            StaticEffect::DefinePowerToughness { .. } => self.sets_power_toughness(),
            StaticEffect::Continuous(lasting) => {
                let sets = |change| {
                    matches!(
                        change,
                        &Change::Colors {
                            op: ChangeOp::Set,
                            ..
                        }
                    )
                };
                self.change().is_some_and(sets)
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
        matches!(
            self,
            Self::AddKeywords { .. } | Self::KeywordsAmong { .. } | Self::Protection { .. }
        )
    }

    /// CR 113.10a, 607.2a: whether this gives an ability other than a
    /// keyword, quoted or borrowed.
    pub fn grants_ability(&self) -> bool {
        matches!(self, Self::GrantAbility { .. } | Self::AbilitiesOf { .. })
    }

    /// Grants representable by KeywordAbility only.
    pub fn grants_keywords(&self) -> bool {
        match self {
            Self::AddKeywords { .. } | Self::KeywordsAmong { .. } => true,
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
            // CR 702.11d.
            Self::KeywordsAmong { .. } => {
                vec![KeywordAbility::Hexproof, KeywordAbility::HexproofFrom]
            }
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
            | Self::KeywordsAmong { .. }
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
            Self::Copy { .. } | Self::Name { .. } => Layer::Copy,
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

impl SubtypeFamily {
    /// CR 205.3d: the card type its subtypes belong to.
    pub fn card_type(self) -> CardKind {
        match self {
            Self::Creature => CardKind::Creature,
            Self::Land => CardKind::Land,
            Self::Artifact => CardKind::Artifact,
        }
    }
}
