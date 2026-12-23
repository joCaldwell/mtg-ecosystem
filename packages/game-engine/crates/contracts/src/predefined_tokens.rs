//! Token recipes (CR 111.3–4) and the curated predefined-token table (CR
//! 111.10), one row per entry whose abilities existing KIR expresses.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::Amount;
use std::sync::LazyLock;

/// CR 111.10: the table key of a predefined token. KIR carries only the
/// [`TokenRecipe`]; this identity is derived from a whole recipe that equals
/// a row ([`PredefinedToken::of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PredefinedToken {
    Treasure,
    Gold,
    Food,
    Clue,
    Blood,
    Walker,
    Shard,
    Powerstone,
    Junk,
    Lander,
    Mutagen,
    Map,
    Vibranium,
    Heartwood,
    Incubator,
}

/// CR 111.3, 707.2: the ability lists of a token's text, in printed order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrintedAbilities {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mana_abilities: Vec<ManaAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activated: Vec<ActivatedAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggered: Vec<TriggeredAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub static_abilities: Vec<StaticAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<Keyword>,
}

impl PrintedAbilities {
    /// CR 111.4: a token's text of only keywords that are whole by name.
    pub fn of_keywords(keywords: impl IntoIterator<Item = KeywordAbility>) -> Self {
        Self {
            keywords: keywords.into_iter().map(Keyword::from).collect(),
            ..Self::default()
        }
    }

    /// Compare the full checked ability lists, including order, costs and output.
    pub fn matches(&self, definition: &Definition) -> bool {
        self.mana_abilities == definition.mana_abilities
            && self.activated == definition.activated
            && self.triggered == definition.triggered
            && self.static_abilities == definition.static_abilities
            && self.keywords == definition.keywords
            && definition.protection_qualities.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// CR 111.3–4, 111.10: the whole set of characteristics a token-creating
/// effect defines, its "text". A token has nothing the recipe leaves out.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TokenRecipe {
    /// CR 111.4: without a name, the token is named for its subtypes plus
    /// "Token".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub legendary: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub snow: bool,
    pub kind: CardKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_types: Vec<CardKind>,
    pub subtypes: Vec<String>,
    /// CR 702.73a: the token has changeling.
    #[serde(default, skip_serializing_if = "is_false")]
    pub all_creature_types: bool,
    pub colors: Vec<Color>,
    /// CR 608.2h: "X/X ... where X is ..." is read once, as the token is
    /// created; the created token's recipe holds the fixed result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<Amount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toughness: Option<Amount>,
    #[serde(default, skip_serializing_if = "PrintedAbilities::is_empty")]
    pub abilities: PrintedAbilities,
    /// The printed text of the quoted abilities, for display only: absent
    /// when the compiler could not tell which quote an ability came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<SourceLabels>,
    /// CR 111.10i, 712.2: the back face of a transforming double-faced token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<Box<TokenRecipe>>,
}

impl TokenRecipe {
    /// A colorless, abilityless token of `kind` with `subtypes`.
    fn of(kind: CardKind, subtypes: &[&str]) -> Self {
        Self {
            name: None,
            legendary: false,
            snow: false,
            kind,
            additional_types: vec![],
            subtypes: subtypes.iter().map(|s| (*s).into()).collect(),
            all_creature_types: false,
            colors: vec![],
            power: None,
            toughness: None,
            abilities: PrintedAbilities::default(),
            labels: None,
            back: None,
        }
    }

    /// An abilityless creature token with these colours, subtypes, power
    /// and toughness.
    pub fn creature(
        colors: Vec<Color>,
        subtypes: Vec<String>,
        power: Quantity,
        toughness: Quantity,
    ) -> Self {
        Self {
            subtypes,
            colors,
            power: Some(Amount::fixed(power)),
            toughness: Some(Amount::fixed(toughness)),
            ..Self::of(CardKind::Creature, &[])
        }
    }

    /// CR 608.2h: whether the power and toughness are fixed numbers, as a
    /// created token's are once determined.
    pub fn evaluated(&self) -> bool {
        [&self.power, &self.toughness]
            .into_iter()
            .flatten()
            .all(|stat| stat.as_fixed().is_some())
    }

    /// CR 107.1b, 608.2h: this recipe with the power and toughness its
    /// creation determined, each never below zero.
    pub fn with_stats(&self, power: Quantity, toughness: Quantity) -> Self {
        let fixed = |q: Quantity| Some(Amount::fixed(q.max(Quantity::zero())));
        Self {
            power: self.power.as_ref().and(fixed(power)),
            toughness: self.toughness.as_ref().and(fixed(toughness)),
            ..self.clone()
        }
    }

    /// CR 111.3, 608.2h: whether `created` is a token's recipe this recipe
    /// made. Every field is equal, except that a power or toughness this
    /// recipe computes is the non-negative number the creation determined;
    /// a fixed one stays equal.
    pub fn made(&self, created: &Self) -> bool {
        self.labels == created.labels && self.made_unlabelled(created)
    }

    /// [`Self::made`], whatever text either recipe displays.
    fn made_unlabelled(&self, created: &Self) -> bool {
        let Self {
            name,
            legendary,
            snow,
            kind,
            additional_types,
            subtypes,
            all_creature_types,
            colors,
            power,
            toughness,
            abilities,
            labels: _,
            back,
        } = self;
        let stat = |printed: &Option<Amount>, saved: &Option<Amount>| match (printed, saved) {
            (Some(printed), Some(saved)) if printed.as_fixed().is_none() => {
                saved.as_fixed().is_some_and(|q| !q.is_negative())
            }
            _ => printed == saved,
        };
        *name == created.name
            && *legendary == created.legendary
            && *snow == created.snow
            && *kind == created.kind
            && *additional_types == created.additional_types
            && *subtypes == created.subtypes
            && *all_creature_types == created.all_creature_types
            && *colors == created.colors
            && stat(power, &created.power)
            && stat(toughness, &created.toughness)
            && *abilities == created.abilities
            && *back == created.back
    }

    fn with(mut self, abilities: PrintedAbilities) -> Self {
        self.abilities = abilities;
        self
    }

    pub fn is_creature(&self) -> bool {
        self.kind == CardKind::Creature || self.additional_types.contains(&CardKind::Creature)
    }

    /// CR 111.4: the named token's name, or its subtypes plus "Token".
    pub fn token_name(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| format!("{} Token", self.subtypes.join(" ")))
    }

    pub fn characteristics(&self) -> Characteristics {
        Characteristics {
            kind: self.kind,
            hybrid_mana: vec![],
            additional_types: self.additional_types.clone(),
            subtypes: self.subtypes.clone(),
            all_creature_types: self.all_creature_types,
            basic: false,
            legendary: self.legendary,
            snow: self.snow,
            mana_cost: mana_cost(0),
            colors: self.colors.clone(),
            color_identity: self.colors.clone(),
            power: self.power.as_ref().and_then(Amount::as_fixed).cloned(),
            toughness: self.toughness.as_ref().and_then(Amount::as_fixed).cloned(),
            loyalty: None,
            mana_cost_x: 0,
            front_face_mana_value: None,
        }
    }

    /// CR 111.3–4, 707.2: a recipe token's copiable values are its recipe
    /// alone. Nothing of the creator's card is kept, face up or face down
    /// (CR 708.2a, 708.5). Runtime origin evidence lives on the token
    /// identity, outside these values.
    pub fn definition(&self, oracle_id: String) -> Definition {
        let mut definition = token_definition(oracle_id, self.token_name(), self.characteristics());
        let abilities = self.abilities.clone();
        definition.mana_abilities = abilities.mana_abilities;
        definition.activated = abilities.activated;
        definition.triggered = abilities.triggered;
        definition.static_abilities = abilities.static_abilities;
        definition.keywords = abilities.keywords;
        // CR 111.10: a predefined token's text is its rule's.
        definition.source_labels = self
            .labels
            .as_ref()
            .or_else(|| PredefinedToken::row(self)?.labels.as_ref())
            .cloned();
        // CR 202.3b, 712.6d: no token face has a mana cost.
        if let Some(back) = &self.back {
            let mut back = back.definition(definition.oracle_id.clone());
            back.characteristics.front_face_mana_value = Some(Quantity::zero());
            definition.layout = FaceLayout::Transforming;
            definition.back_face = Some(Box::new(back));
        }
        definition
    }

    /// The reviewed recipe shapes. The checker audits the mana, activated
    /// and triggered abilities as printed ones (`kir::check` tokens).
    /// - Types: a creature, alone or also an artifact or an enchantment, or
    ///   a lone artifact or enchantment; only a creature has P/T (CR 208.1).
    /// - A noncreature type's rules subtypes the engine runs (no Aura);
    ///   distinct, alphabetic subtypes, at least one unless named.
    /// - Distinct real colors (CR 105.1); distinct keywords that work on the
    ///   battlefield; statics as `statics_reviewed` admits.
    /// - A back face with fixed characteristics and no ability.
    pub fn validate(&self) -> Result<(), String> {
        let creature = self.is_creature();
        let types_ok = match self.kind {
            CardKind::Creature => matches!(
                self.additional_types.as_slice(),
                [] | [CardKind::Artifact] | [CardKind::Enchantment]
            ),
            CardKind::Artifact | CardKind::Enchantment => self.additional_types.is_empty(),
            _ => false,
        };
        let keywords = &self.abilities.keywords;
        // CR 208.3, 301.7a: a Vehicle has a power and toughness too.
        let sized = creature || self.subtypes.iter().any(|s| s == "Vehicle");
        if !types_ok
            || sized != (self.power.is_some() && self.toughness.is_some())
            || self.power.is_some() != self.toughness.is_some()
            || [&self.power, &self.toughness]
                .into_iter()
                .flatten()
                .any(|stat| stat.as_fixed().is_some_and(Quantity::is_negative))
            || self
                .name
                .as_deref()
                .is_some_and(|name| name.trim().is_empty())
            || !self.statics_reviewed()
            || self.back.as_ref().is_some_and(|back| {
                back.back.is_some()
                    || !back.evaluated()
                    || !back.abilities.is_empty()
                    || back.validate().is_err()
            })
            || self.labels.as_ref().is_some_and(|labels| {
                !kir::tiers::labels_fit(&self.definition(String::new()), labels)
            })
            || ((!creature || !self.additional_types.is_empty())
                && self.subtypes.iter().any(|s| {
                    unsupported_rules_subtype(s)
                        || s == "Aura"
                        || s == "Equipment" && self.subtypes != ["Equipment"]
                }))
            || !keywords
                .iter()
                .all(|k| k.name.facts().given || k.name.is_color_protection())
            || !keywords_fit(keywords)
            || self.colors.contains(&Color::C)
            || self.colors.iter().collect::<BTreeSet<_>>().len() != self.colors.len()
            || (self.subtypes.is_empty() && self.name.is_none())
            || self
                .subtypes
                .iter()
                .any(|s| s.is_empty() || !s.chars().all(|c| c.is_ascii_alphabetic() || c == '-'))
            || self.subtypes.iter().collect::<BTreeSet<_>>().len() != self.subtypes.len()
        {
            return Err("unsupported token characteristics".into());
        }
        Ok(())
    }

    /// CR 111.4, 604.3a: battlefield continuous effects and rules, and at
    /// most one characteristic-defining power and toughness, which
    /// functions in every zone. The checker validates each as a printed
    /// static (`kir::check` tokens). It can have counters of its own as it
    /// enters.
    fn statics_reviewed(&self) -> bool {
        let mut defining = 0;
        self.abilities.static_abilities.iter().all(|ability| {
            match (ability.functioning_zone, &ability.effect) {
                (
                    FunctioningZone::Battlefield,
                    StaticEffect::Continuous(_)
                    | StaticEffect::Rule { .. }
                    | StaticEffect::GiveToEnter { each: Some(_), .. }
                    | StaticEffect::EntersWithCounters {
                        affects: kir::Scope::Source,
                        ..
                    },
                ) => true,
                (FunctioningZone::Any, StaticEffect::DefinePowerToughness { .. }) => {
                    defining += 1;
                    defining == 1
                }
                _ => false,
            }
        })
    }
}

struct Row {
    kind: PredefinedToken,
    recipe: TokenRecipe,
    /// The rule's own words for the abilities, one block per line.
    labels: Option<SourceLabels>,
}

impl Row {
    /// The archived spelling: the row's name, else its one subtype (CR
    /// 111.4, 111.10).
    fn spelling(&self) -> &str {
        self.recipe
            .name
            .as_deref()
            .unwrap_or(self.recipe.subtypes[0].as_str())
    }
}

/// CR 111.10: one row per entry whose whole definition existing KIR
/// expresses, citing its rule. Refused by name in the compiler: the Roles (111.10j-r, Auras that attach
/// as they're created).
static ROWS: LazyLock<Vec<Row>> = LazyLock::new(|| {
    use CardKind::{Artifact, Creature, Enchantment};
    use PredefinedToken as P;
    // Each row's one ability is its last line; a line before it is a keyword.
    let row = |kind, recipe: TokenRecipe, lines: &[&str]| {
        let abilities = &recipe.abilities;
        let last = lines.len().saturating_sub(1) as u32;
        let labels = (!lines.is_empty()).then(|| SourceLabels {
            text: lines.join("\n"),
            blocks: lines.iter().map(|line| (*line).into()).collect(),
            activated: vec![last; abilities.activated.len()],
            mana: vec![last; abilities.mana_abilities.len()],
            ..SourceLabels::default()
        });
        Row {
            kind,
            recipe,
            labels,
        }
    };
    vec![
        // CR 111.10a.
        row(
            P::Treasure,
            TokenRecipe::of(Artifact, &["Treasure"]).with(mana(
                [CostTerm::TapSource, sacrifice()],
                ManaProduction::AnyColor,
                None,
            )),
            &["{T}, Sacrifice this token: Add one mana of any color."],
        ),
        // CR 111.10b.
        row(
            P::Food,
            TokenRecipe::of(Artifact, &["Food"]).with(activated(
                [generic(2), CostTerm::TapSource, sacrifice()],
                SpellTiming::Instant,
                vec![],
                [Verb::GainLife {
                    player: you(),
                    amount: Amount::fixed(3),
                }],
            )),
            &["{2}, {T}, Sacrifice this token: You gain 3 life."],
        ),
        // CR 111.10c.
        row(
            P::Gold,
            TokenRecipe::of(Artifact, &["Gold"]).with(mana(
                [sacrifice()],
                ManaProduction::AnyColor,
                None,
            )),
            &["Sacrifice this token: Add one mana of any color."],
        ),
        // CR 111.10d: a 2/2 black Zombie creature token named Walker.
        row(
            P::Walker,
            TokenRecipe {
                name: Some("Walker".into()),
                colors: vec![Color::B],
                power: Some(Amount::fixed(2)),
                toughness: Some(Amount::fixed(2)),
                ..TokenRecipe::of(Creature, &["Zombie"])
            },
            &[],
        ),
        // CR 111.10e.
        // CR 701.22a: scry 1 is the library-top partition to the bottom.
        row(
            P::Shard,
            TokenRecipe::of(Enchantment, &["Shard"]).with(activated(
                [generic(2), sacrifice()],
                SpellTiming::Instant,
                vec![],
                [
                    Verb::PartitionLibraryTop {
                        player: you(),
                        amount: Amount::fixed(1),
                        destination: kir::LibraryPartitionDestination::Bottom,
                    },
                    draw_one(),
                ],
            )),
            &["{2}, Sacrifice this token: Scry 1, then draw a card."],
        ),
        // CR 111.10f.
        row(
            P::Clue,
            TokenRecipe::of(Artifact, &["Clue"]).with(activated(
                [generic(2), sacrifice()],
                SpellTiming::Instant,
                vec![],
                [draw_one()],
            )),
            &["{2}, Sacrifice this token: Draw a card."],
        ),
        // CR 111.10g.
        row(
            P::Blood,
            TokenRecipe::of(Artifact, &["Blood"]).with(activated(
                [
                    generic(1),
                    CostTerm::TapSource,
                    CostTerm::Object {
                        cost: ObjectCost::Chosen(ChosenObjectCost {
                            action: ChosenCostAction::Discard,
                            filter: kir::Pred(vec![]),
                            count: CostQuantity::fixed(1),
                            random: false,
                            minimum_power: None,
                            another: false,
                        }),
                    },
                    sacrifice(),
                ],
                SpellTiming::Instant,
                vec![],
                [draw_one()],
            )),
            &["{1}, {T}, Discard a card, Sacrifice this token: Draw a card."],
        ),
        // CR 111.10h.
        row(
            P::Powerstone,
            TokenRecipe::of(Artifact, &["Powerstone"]).with(powerstone_mana()),
            &["{T}: Add {C}. This mana can’t be spent to cast a nonartifact spell."],
        ),
        // CR 111.10t.
        row(
            P::Junk,
            TokenRecipe::of(Artifact, &["Junk"]).with(PrintedAbilities {
                activated: vec![activated_ability(
                    [CostTerm::TapSource, sacrifice()],
                    SpellTiming::MainPhase,
                    vec![],
                    vec![
                        Instruction::Kernel {
                            node: kir::Node::Do(Verb::ExileLibraryTop {
                                player: you(),
                                amount: Amount::fixed(1),
                                until: None,
                                linked: false,
                            })
                            .keep(0),
                            source_block: 0,
                        },
                        Instruction::act(
                            Verb::GrantPlay {
                                what: kir::SetExpr::Past {
                                    of: kir::Past::Kept { id: 0 },
                                    reached: Some(kir::ZoneExpr::Exile),
                                    filter: kir::Pred(vec![]),
                                },
                                action: kir::PlayAction::Play,
                                holder: kir::PlayHolder::You,
                                cost: None,
                                spend: None,
                                until: kir::Until::EndOfTurn,
                            },
                            0,
                        ),
                    ],
                )],
                ..PrintedAbilities::default()
            }),
            &[
                "{T}, Sacrifice this token: Exile the top card of your library. You may play that card this turn. Activate only as a sorcery.",
            ],
        ),
        // CR 111.10u.
        row(
            P::Lander,
            TokenRecipe::of(Artifact, &["Lander"]).with(activated(
                [generic(2), CostTerm::TapSource, sacrifice()],
                SpellTiming::Instant,
                vec![],
                [
                    Verb::Search {
                        player: you(),
                        search: kir::SearchSpec {
                            filter: kir::Pred(vec![
                                kir::Atom::Type {
                                    kind: CardKind::Land,
                                },
                                kir::Atom::Basic,
                            ]),
                            maximum: Amount::fixed(1),
                            to: kir::Destination::Battlefield {
                                controller: you(),
                                tapped: true,
                                counters: vec![],
                                attacking: None,
                                face: kir::EntryFace::Front,
                            },
                            group: None,
                            reveal: false,
                            from: kir::SelectionZone::Library,
                            optional: false,
                        },
                    },
                    Verb::Shuffle { player: you() },
                ],
            )),
            &[
                "{2}, {T}, Sacrifice this token: Search your library for a basic land card, put it onto the battlefield tapped, then shuffle.",
            ],
        ),
        // CR 111.10i.
        row(
            P::Incubator,
            TokenRecipe {
                back: Some(Box::new(TokenRecipe {
                    additional_types: vec![Artifact],
                    ..TokenRecipe::creature(
                        vec![],
                        vec!["Phyrexian".into()],
                        Quantity::zero(),
                        Quantity::zero(),
                    )
                })),
                ..TokenRecipe::of(Artifact, &["Incubator"]).with(activated(
                    [generic(2)],
                    SpellTiming::Instant,
                    vec![],
                    [Verb::ChangeFace {
                        what: kir::SetExpr::One {
                            object: kir::Ref::Source,
                        },
                    }],
                ))
            },
            &["{2}: Transform this token."],
        ),
        // CR 111.10s.
        row(
            P::Map,
            TokenRecipe::of(Artifact, &["Map"]).with(PrintedAbilities {
                activated: vec![activated_ability(
                    [generic(1), CostTerm::TapSource, sacrifice()],
                    SpellTiming::MainPhase,
                    vec![
                        TargetSpec::new(
                            0,
                            "line:0:0",
                            TargetDomain::ControlledBattlefieldPermanent,
                        )
                        .with_filter(PermanentFilter::any().with_types([Creature])),
                    ],
                    vec![Instruction::Kernel {
                        node: kir::Node::explore(0, 1, kir::Ref::Target { slot: 0 }),
                        source_block: 0,
                    }],
                )],
                ..PrintedAbilities::default()
            }),
            &[
                "{1}, {T}, Sacrifice this token: Target creature you control explores. Activate only as a sorcery.",
            ],
        ),
        // CR 111.10v.
        row(
            P::Mutagen,
            TokenRecipe::of(Artifact, &["Mutagen"]).with(activated(
                [generic(1), CostTerm::TapSource, sacrifice()],
                SpellTiming::MainPhase,
                vec![
                    TargetSpec::new(0, "line:0:0", TargetDomain::BattlefieldPermanent).with_filter(
                        PermanentFilter {
                            types: vec![CardKind::Creature],
                            non_types: vec![],
                            non_colors: vec![],
                            opponent: false,
                            tapped: false,
                            power: None,
                            predicate: None,
                        },
                    ),
                ],
                [Verb::PutCounters {
                    parts: vec![kir::CounterPart {
                        on: kir::SetExpr::One {
                            object: kir::Ref::Target { slot: 0 },
                        },
                        counter: kir::CounterKind::PlusOnePlusOne,
                        amount: Amount::fixed(1),
                    }],
                }],
            )),
            &[
                "{1}, {T}, Sacrifice this token: Put a +1/+1 counter on target creature. Activate only as a sorcery.",
            ],
        ),
        // CR 111.10w.
        row(
            P::Vibranium,
            TokenRecipe::of(Artifact, &["Vibranium"]).with(PrintedAbilities {
                keywords: vec![KeywordAbility::Indestructible.into()],
                ..powerstone_mana()
            }),
            &[
                "Indestructible",
                "{T}: Add {C}. This mana can’t be spent to cast a nonartifact spell.",
            ],
        ),
        // CR 111.10x: red and green.
        row(
            P::Heartwood,
            TokenRecipe {
                colors: vec![Color::R, Color::G],
                ..TokenRecipe::of(Artifact, &["Heartwood"]).with(mana(
                    [CostTerm::TapSource],
                    ManaProduction::Choose {
                        colors: vec![Color::R, Color::G],
                        amount: Box::new(kir::Amount::fixed(1)),
                        source_chosen: false,
                    },
                    None,
                ))
            },
            &["{T}: Add {R} or {G}."],
        ),
    ]
});

impl PredefinedToken {
    /// The exact spelling of a predefined token in the typed source record.
    pub fn from_name(spelling: &str) -> Option<Self> {
        ROWS.iter()
            .find(|row| row.spelling() == spelling)
            .map(|row| row.kind)
    }

    /// CR 111.10: the row's whole recipe.
    pub fn recipe(self) -> &'static TokenRecipe {
        &ROWS
            .iter()
            .find(|row| row.kind == self)
            .expect("every predefined token kind has a row")
            .recipe
    }

    pub fn printed_abilities(self) -> &'static PrintedAbilities {
        &self.recipe().abilities
    }

    /// CR 111.10: the predefined token a whole recipe is: name, types,
    /// subtypes, colors, P/T and every ability equal a row, whatever text it
    /// displays. A recipe its effect modified or added to is none.
    pub fn of(recipe: &TokenRecipe) -> Option<Self> {
        Self::row(recipe).map(|row| row.kind)
    }

    /// CR 111.3, 111.10, 707.2: identify a recipe by its copiable
    /// values, independent of the token's identity and display labels.
    pub fn of_definition(definition: &Definition) -> Option<Self> {
        ROWS.iter()
            .find(|row| {
                row.recipe.abilities.matches(definition)
                    && row.recipe.token_name() == definition.name
                    && row.recipe.characteristics() == definition.characteristics
            })
            .map(|row| row.kind)
    }

    fn row(recipe: &TokenRecipe) -> Option<&'static Row> {
        ROWS.iter().find(|row| row.recipe.made_unlabelled(recipe))
    }
}

/// A single-faced token with only the given characteristics: no printed
/// source, spell, alternative cost or ability.
fn token_definition(
    oracle_id: String,
    name: String,
    characteristics: Characteristics,
) -> Definition {
    Definition {
        layout: FaceLayout::Single,
        back_face: None,
        fused: None,
        room: None,
        source_labels: None,
        cast_options: vec![],
        only_from_graveyard: false,
        cast_restriction: None,
        face_down: None,
        rebound: None,
        delve: false,
        convoke: false,
        improvise: false,
        opening_hand_action: None,
        hand_exile: None,
        oracle_id,
        name,
        characteristics,
        intrinsic_zone: None,
        spell: None,
        modal_spell: None,
        activated: vec![],
        mana_abilities: vec![],
        triggered: vec![],
        static_abilities: vec![],
        keywords: vec![],
        protection_qualities: vec![],
        capabilities: BTreeSet::new(),
        provenance: SourceProvenance {
            printing_id: String::new(),
            source_index: 0,
            source_sha256: String::new(),
            ast_sha256: String::new(),
            archive_manifest_sha256: String::new(),
            parser_sha256: String::new(),
            source_json: String::new(),
            abilities_json: String::new(),
        },
    }
}

fn mana_cost(generic: u32) -> ManaCost {
    ManaCost {
        generic: i64::from(generic).into(),
        colored: vec![],
    }
}

fn generic<A>(amount: u32) -> CostTerm<ManaCost, A> {
    CostTerm::Mana {
        cost: mana_cost(amount),
    }
}

fn sacrifice<A>() -> CostTerm<ManaCost, A> {
    CostTerm::Object {
        cost: ObjectCost::Source {
            action: ChosenCostAction::Sacrifice,
        },
    }
}

fn you() -> PlayerExpr {
    PlayerExpr::you(Context::Activated)
}

fn draw_one() -> Verb {
    Verb::Draw {
        player: you(),
        amount: Amount::fixed(1),
    }
}

fn mana(
    terms: impl Into<Vec<CostTerm>>,
    production: ManaProduction,
    spend_restriction: Option<ManaUnitRule>,
) -> PrintedAbilities {
    PrintedAbilities {
        mana_abilities: vec![ManaAbility {
            costs: ActivationCost(terms.into()),
            hybrid_mana: vec![],
            production,
            spend_restriction,
            riders: vec![],
            source_block: 0,
            restriction: None,
            condition: None,
        }],
        ..PrintedAbilities::default()
    }
}

/// CR 106.6, 111.10h: "{T}: Add {C}. This mana can't be spent to cast a
/// nonartifact spell": it pays for an artifact spell, any activation and
/// any payment while resolving.
fn powerstone_mana() -> PrintedAbilities {
    mana(
        [CostTerm::TapSource],
        ManaProduction::Fixed {
            symbols: vec![Color::C],
        },
        Some(ManaUnitRule::new(
            vec![
                ManaSpendPermit::Spell {
                    filter: kir::Pred(vec![kir::Atom::Type {
                        kind: CardKind::Artifact,
                    }]),
                },
                ManaSpendPermit::Activation {
                    source: kir::Pred::default(),
                    battlefield: false,
                },
                ManaSpendPermit::Resolution {},
            ],
            None,
        )),
    )
}

fn activated(
    terms: impl Into<Vec<CostTerm<ManaCost, Amount>>>,
    timing: SpellTiming,
    targets: Vec<TargetSpec>,
    verbs: impl IntoIterator<Item = Verb>,
) -> PrintedAbilities {
    let instructions = verbs.into_iter().map(|verb| Instruction::act(verb, 0));
    PrintedAbilities {
        activated: vec![activated_ability(
            terms,
            timing,
            targets,
            instructions.collect(),
        )],
        ..PrintedAbilities::default()
    }
}

fn activated_ability(
    terms: impl Into<Vec<CostTerm<ManaCost, Amount>>>,
    timing: SpellTiming,
    targets: Vec<TargetSpec>,
    instructions: Vec<Instruction>,
) -> ActivatedAbility {
    let mut program = SpellProgram::instructions(timing).with_instructions(instructions);
    program.targets = targets;
    ActivatedAbility {
        keyword: None,
        name: None,
        x_mana: 0,
        tap_generic: false,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Battlefield,
        restriction: None,
        cost: ActivationCost(terms.into()),
        program,
    }
}
