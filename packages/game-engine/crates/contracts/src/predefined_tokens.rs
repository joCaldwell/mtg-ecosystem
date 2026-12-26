//! Token recipes (CR 111.3–4) and the curated predefined-token table (CR
//! 111.10), one row per entry whose abilities existing KIR expresses.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{Amount, Cost, CostTerm, Things};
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
    Cursed,
    Monster,
    Royal,
    Sorcerer,
    Virtuous,
    Wicked,
    YoungHero,
    /// CR 701.71a: not a CR 111.10 entry, but as whole a definition.
    Jace,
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
    /// CR 306.5b, 701.71a: a planeswalker token's printed loyalty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loyalty: Option<Quantity>,
    /// CR 303.4a, 702.5a: what an Aura token can enchant. Its creation says
    /// what it is attached to (CR 303.4i).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enchant: Option<kir::Pred>,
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
            loyalty: None,
            enchant: None,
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
            loyalty,
            enchant,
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
            && *loyalty == created.loyalty
            && *enchant == created.enchant
            && *abilities == created.abilities
            && *back == created.back
    }

    fn with(mut self, abilities: PrintedAbilities) -> Self {
        self.abilities = abilities;
        self
    }

    fn enchant_restriction(&self) -> Option<TargetSpec> {
        let host = self.enchant.clone()?;
        Some(TargetSpec::enchant(kir::TargetKind::permanent(host)))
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
            loyalty: self.loyalty.clone(),
            mana_cost_x: 0,
            no_mana_cost: true,
            front_face_mana_value: None,
        }
    }

    /// CR 111.3–4, 707.2: a recipe token's copiable values are its recipe
    /// alone. Nothing of the creator's card is kept, face up or face down
    /// (CR 708.2a, 708.5). Runtime origin evidence lives on the token
    /// identity, outside these values.
    pub fn definition(&self, oracle_id: String) -> Definition {
        let mut definition = token_definition(oracle_id, self.token_name(), self.characteristics());
        definition.spell = self
            .enchant_restriction()
            .map(|host| SpellProgram::permanent(SpellTiming::MainPhase).with_targets([host]));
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
    /// - A noncreature type's rules subtypes the engine runs; an Aura is an
    ///   enchantment that says what it can enchant (CR 303.4a);
    ///   distinct, alphabetic subtypes, at least one unless named.
    /// - A planeswalker, and nothing else, has a loyalty (CR 209.1).
    /// - Distinct real colors (CR 105.1); distinct keywords that work on the
    ///   battlefield; statics as `statics_reviewed` admits.
    /// - A back face with fixed characteristics and no ability.
    pub fn validate(&self) -> Result<(), String> {
        let creature = self.is_creature();
        // CR 110.4, 205.2, 308.1. Keep the creature primary. Kindred
        // requires another type, and cannot describe a creature.
        let mut kinds = std::collections::BTreeSet::new();
        let types_ok = std::iter::once(&self.kind)
            .chain(&self.additional_types)
            .all(|&kind| {
                matches!(
                    kind,
                    CardKind::Land
                        | CardKind::Creature
                        | CardKind::Artifact
                        | CardKind::Enchantment
                        | CardKind::Planeswalker
                        | CardKind::Kindred
                ) && kinds.insert(kind)
            })
            && (!creature || self.kind == CardKind::Creature)
            && self.kind != CardKind::Kindred
            && (!kinds.contains(&CardKind::Kindred)
                || kinds
                    .iter()
                    .copied()
                    .filter(|k| *k != CardKind::Kindred)
                    .all(CardKind::accepts_kindred));
        let keywords = &self.abilities.keywords;
        // CR 208.3, 301.7a: a Vehicle has a power and toughness too.
        let aura = self.subtypes.iter().any(|s| s == "Aura");
        let sized = creature || self.subtypes.iter().any(|s| s == "Vehicle");
        if !types_ok
            || self.subtypes.iter().any(|s| s.trim().is_empty())
            || sized != (self.power.is_some() && self.toughness.is_some())
            || self.power.is_some() != self.toughness.is_some()
            || [&self.power, &self.toughness]
                .into_iter()
                .flatten()
                .any(|stat| stat.as_fixed().is_some_and(Quantity::is_negative))
            || kinds.contains(&CardKind::Planeswalker) != self.loyalty.is_some()
            || (self.loyalty.as_ref()).is_some_and(Quantity::is_negative)
            || self
                .name
                .as_deref()
                .is_some_and(|name| name.trim().is_empty())
            || aura != self.enchant.is_some()
            || aura && self.kind != CardKind::Enchantment
            || self
                .enchant_restriction()
                .is_some_and(|host| !host.is_enchant_restriction())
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
/// expresses, citing its rule.
static ROWS: LazyLock<Vec<Row>> = LazyLock::new(|| {
    use CardKind::{Artifact, Creature, Enchantment, Planeswalker};
    use PredefinedToken as P;
    // A row's abilities are its last lines; a line before them is a keyword.
    let row = |kind, recipe: TokenRecipe, lines: &[&str]| {
        let abilities = &recipe.abilities;
        let last = lines.len().saturating_sub(1) as u32;
        let labels = (!lines.is_empty()).then(|| SourceLabels {
            text: lines.join("\n"),
            blocks: lines.iter().map(|line| (*line).into()).collect(),
            activated: (0..abilities.activated.len() as u32)
                .rev()
                .map(|after| last - after)
                .collect(),
            triggered: vec![last; abilities.triggered.len()],
            mana: vec![last; abilities.mana_abilities.len()],
            statics: vec![0; abilities.static_abilities.len()],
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
                [CostTerm::Tap, sacrifice()],
                ManaProduction::any_color(),
                None,
            )),
            &["{T}, Sacrifice this token: Add one mana of any color."],
        ),
        // CR 111.10b.
        row(
            P::Food,
            TokenRecipe::of(Artifact, &["Food"]).with(activated(
                2,
                [CostTerm::Tap, sacrifice()],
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
                ManaProduction::any_color(),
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
                2,
                [sacrifice()],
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
                2,
                [sacrifice()],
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
                1,
                [
                    CostTerm::Tap,
                    CostTerm::Things(Things::new(kir::Act::Discard, kir::Pred(vec![]), 1)),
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
                    0,
                    [CostTerm::Tap, sacrifice()],
                    SpellTiming::MainPhase,
                    vec![],
                    vec![
                        Instruction::Kernel {
                            node: kir::Node::Do(Verb::ExileLibraryTop {
                                player: you(),
                                amount: Amount::fixed(1),
                                until: None,
                            })
                            .keep(0),
                            source_block: 0,
                        },
                        Instruction::act(
                            Verb::Permit {
                                permit: kir::Permit::new(
                                    kir::SetExpr::Past {
                                        of: kir::Past::Step { id: 0 },
                                        reached: Some(kir::ZoneExpr::Exile),
                                        filter: kir::Pred(vec![]),
                                    },
                                    you(),
                                    kir::PlayAction::Play,
                                ),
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
            TokenRecipe::of(Artifact, &["Lander"]).with(PrintedAbilities {
                activated: vec![activated_ability(
                    2,
                    [CostTerm::Tap, sacrifice()],
                    SpellTiming::Instant,
                    vec![],
                    vec![
                        Instruction::Kernel {
                            node: kir::Search::library(
                                you(),
                                kir::Pred(vec![
                                    kir::Atom::Type {
                                        kind: CardKind::Land,
                                    },
                                    kir::Atom::BASIC,
                                ]),
                            )
                            .put(
                                [0, 1, 2],
                                kir::Destination::Battlefield {
                                    controller: you(),
                                    tapped: true,
                                    counters: vec![],
                                    attacking: None,
                                    face: kir::EntryFace::Front,
                                    attached: None,
                                    changes: vec![],
                                },
                            ),
                            source_block: 0,
                        },
                        Instruction::act(Verb::shuffle(you()), 0),
                    ],
                )],
                ..PrintedAbilities::default()
            }),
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
                    2,
                    [],
                    SpellTiming::Instant,
                    vec![],
                    [Verb::ChangeFace {
                        to: kir::FaceTurn::Other,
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
                    1,
                    [CostTerm::Tap, sacrifice()],
                    SpellTiming::MainPhase,
                    vec![TargetSpec::new(
                        0,
                        "line:0:0",
                        vec![kir::TargetKind::permanent(kir::Pred(vec![
                            kir::Atom::Type { kind: Creature },
                            kir::Atom::ControlledBy {
                                player: kir::PlayerExpr::you(kir::Context::Activated),
                            },
                        ]))],
                    )],
                    vec![Instruction::Kernel {
                        node: kir::Node::explore(0, 1, kir::Ref::target(0)),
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
                1,
                [CostTerm::Tap, sacrifice()],
                SpellTiming::MainPhase,
                vec![TargetSpec::new(
                    0,
                    "line:0:0",
                    vec![kir::TargetKind::permanent(kir::Pred::creatures())],
                )],
                [Verb::PutCounters {
                    parts: vec![kir::CounterPart {
                        on: kir::SetExpr::One {
                            object: kir::Ref::target(0),
                        },
                        counter: kir::CounterPick::Named(kir::CounterKind::PlusOnePlusOne),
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
                    [CostTerm::Tap],
                    ManaProduction::one_of([Color::R, Color::G], kir::Amount::fixed(1)),
                    None,
                ))
            },
            &["{T}: Add {R} or {G}."],
        ),
        // CR 111.10j.
        row(
            P::Cursed,
            role(
                "Cursed",
                vec![kir::Change::SetPowerToughness {
                    power: Some(Amount::fixed(1)),
                    toughness: Some(Amount::fixed(1)),
                }],
            ),
            &["Enchanted creature has base power and toughness 1/1."],
        ),
        // CR 111.10k.
        row(
            P::Monster,
            role(
                "Monster",
                vec![
                    gets(Amount::fixed(1)),
                    kir::Change::AddKeywords {
                        keywords: vec![KeywordAbility::Trample.into()],
                    },
                ],
            ),
            &["Enchanted creature gets +1/+1 and has trample."],
        ),
        // CR 111.10m.
        row(
            P::Royal,
            role(
                "Royal",
                vec![
                    gets(Amount::fixed(1)),
                    kir::Change::AddKeywords {
                        keywords: vec![KeywordAbility::Ward.into()],
                    },
                    has(TriggeredAbility::ward(
                        Cost::of(Some(mana_cost(1).into()), vec![]).into(),
                        0,
                    )),
                ],
            ),
            &["Enchanted creature gets +1/+1 and has ward {1}."],
        ),
        // CR 111.10n.
        row(
            P::Sorcerer,
            role(
                "Sorcerer",
                vec![
                    gets(Amount::fixed(1)),
                    has(when(
                        attacks(),
                        None,
                        Verb::PartitionLibraryTop {
                            player: PlayerExpr::you(Context::Triggered),
                            amount: Amount::fixed(1),
                            destination: kir::LibraryPartitionDestination::Bottom,
                        },
                    )),
                ],
            ),
            &["Enchanted creature gets +1/+1 and has “Whenever this creature attacks, scry 1.”"],
        ),
        // CR 111.10p.
        row(
            P::Virtuous,
            role(
                "Virtuous",
                vec![gets(Amount::Count {
                    set: kir::SetExpr::Matching {
                        zone: kir::ZoneExpr::Battlefield,
                        filter: kir::Pred(vec![
                            kir::Atom::Type { kind: Enchantment },
                            kir::Atom::ControlledBy {
                                player: PlayerExpr::Is {
                                    who: kir::Ref::Controller {
                                        role: kir::ControllerRole::StaticController,
                                    },
                                },
                            },
                        ]),
                    },
                })],
            ),
            &["Enchanted creature gets +1/+1 for each enchantment you control."],
        ),
        // CR 111.10q.
        row(
            P::Wicked,
            {
                let mut wicked = role("Wicked", vec![gets(Amount::fixed(1))]);
                wicked.abilities.triggered = vec![when(
                    kir::EventPattern::self_dies(),
                    None,
                    Verb::LoseLife {
                        player: PlayerExpr::opponents(Context::Triggered),
                        amount: Amount::fixed(1),
                    },
                )];
                wicked
            },
            &[
                "Enchanted creature gets +1/+1.",
                "When this token is put into a graveyard from the battlefield, each opponent loses 1 life.",
            ],
        ),
        // CR 111.10r.
        row(
            P::YoungHero,
            role(
                "Young Hero",
                vec![has(when(
                    attacks(),
                    Some(kir::Cond::Satisfies {
                        object: kir::Ref::Source,
                        filter: kir::Pred(vec![kir::Atom::Toughness {
                            cmp: kir::Cmp::AtMost,
                            value: Amount::fixed(3),
                            base: false,
                        }]),
                    }),
                    Verb::PutCounters {
                        parts: vec![kir::CounterPart {
                            on: kir::SetExpr::source(),
                            counter: kir::CounterPick::Named(kir::CounterKind::PlusOnePlusOne),
                            amount: Amount::fixed(1),
                        }],
                    },
                ))],
            ),
            &[
                "Enchanted creature has “Whenever this creature attacks, if its toughness is 3 or less, put a +1/+1 counter on it.”",
            ],
        ),
        // CR 701.71a. CR 606.3: a loyalty ability has a sorcery's timing.
        row(
            P::Jace,
            TokenRecipe {
                colors: vec![Color::U],
                loyalty: Some(Quantity::zero()),
                ..TokenRecipe::of(Planeswalker, &["Jace"]).with(PrintedAbilities {
                    activated: vec![
                        minus(
                            1,
                            Verb::PartitionLibraryTop {
                                player: you(),
                                amount: Amount::fixed(1),
                                destination: kir::LibraryPartitionDestination::Graveyard,
                            },
                        ),
                        minus(3, draw_one()),
                    ],
                    ..PrintedAbilities::default()
                })
            },
            &["−1: Surveil 1.", "−3: Draw a card."],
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
        deck_limit: None,
        prototype: None,
        layout: FaceLayout::Single,
        back_face: None,
        fused: None,
        room: None,
        source_labels: None,
        cast_options: vec![],
        only_from_graveyard: false,
        cast_restriction: None,
        face_down: None,
        delve: false,
        payment_link: None,
        spend_only: None,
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

/// A permanent of one card type with no text, name or cost.
pub(crate) fn bare_definition(
    kind: CardKind,
    subtype: Option<&str>,
    size: Option<Quantity>,
) -> Definition {
    let characteristics = Characteristics {
        kind,
        additional_types: vec![],
        subtypes: subtype.map(str::to_owned).into_iter().collect(),
        all_creature_types: false,
        basic: false,
        legendary: false,
        snow: false,
        hybrid_mana: vec![],
        no_mana_cost: true,
        mana_cost: mana_cost(0),
        mana_cost_x: 0,
        colors: vec![],
        color_identity: vec![],
        power: size.clone(),
        toughness: size,
        loyalty: None,
        front_face_mana_value: None,
    };
    token_definition(String::new(), String::new(), characteristics)
}

/// CR 111.10j-r: a colorless Aura Role that enchants a creature, which has
/// `changes` while it does.
fn role(name: &str, changes: Vec<kir::Change>) -> TokenRecipe {
    let creatures = kir::Pred::creatures();
    TokenRecipe {
        name: Some(name.into()),
        enchant: Some(creatures.clone()),
        ..TokenRecipe::of(CardKind::Enchantment, &["Aura", "Role"]).with(PrintedAbilities {
            static_abilities: vec![StaticAbility {
                functioning_zone: FunctioningZone::Battlefield,
                effect: StaticEffect::Continuous(kir::Lasting {
                    hold: kir::Open {
                        scope: kir::Scope::attached(creatures),
                        condition: None,
                    },
                    changes,
                }),
            }],
            ..PrintedAbilities::default()
        })
    }
}

/// "Gets +N/+N."
fn gets(each: Amount) -> kir::Change {
    kir::Change::PowerToughness {
        power: each.clone(),
        toughness: each,
    }
}

/// "Has '[ability]'."
fn has(ability: TriggeredAbility) -> kir::Change {
    kir::Change::GrantAbility {
        ability: kir::GrantedAbility::Triggered(ability),
    }
}

fn attacks() -> kir::EventPattern {
    kir::EventPattern::Attacks {
        attacker: kir::Pred::source(),
        defender: None,
    }
}

/// "When [pattern], if [so], [verb]."
fn when(pattern: kir::EventPattern, so: Option<kir::Cond>, verb: Verb) -> TriggeredAbility {
    TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::Event {
            pattern,
            intervening_if: so,
            match_if: None,
            once_each_turn: false,
            action_once_each_turn: false,
            turn: None,
        },
        program: SpellProgram::instructions(SpellTiming::Instant)
            .with_instructions([Instruction::act(verb, 0)]),
    }
}

fn mana_cost(generic: u32) -> ManaCost {
    ManaCost::new(i64::from(generic), vec![])
}

fn sacrifice() -> CostTerm {
    CostTerm::The {
        act: kir::Act::Sacrifice,
        what: kir::Ref::Source,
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
            price: Cost::of(None, terms.into()).into(),
            production,
            spend_restriction,
            ..ManaAbility::intrinsic(Color::C)
        }],
        ..PrintedAbilities::default()
    }
}

/// CR 106.6, 111.10h: "{T}: Add {C}. This mana can't be spent to cast a
/// nonartifact spell."
fn powerstone_mana() -> PrintedAbilities {
    let nonartifact = kir::Pred(vec![kir::Atom::isnt(kir::Atom::Type {
        kind: CardKind::Artifact,
    })]);
    let forbid = vec![ManaPurchase::spell(nonartifact)];
    mana(
        [CostTerm::Tap],
        ManaProduction::fixed([Color::C]),
        Some(ManaUnitRule::forbidding(forbid, None)),
    )
}

fn activated(
    generic: u32,
    terms: impl Into<Vec<CostTerm>>,
    timing: SpellTiming,
    targets: Vec<TargetSpec>,
    verbs: impl IntoIterator<Item = Verb>,
) -> PrintedAbilities {
    let instructions = verbs.into_iter().map(|verb| Instruction::act(verb, 0));
    PrintedAbilities {
        activated: vec![activated_ability(
            generic,
            terms,
            timing,
            targets,
            instructions.collect(),
        )],
        ..PrintedAbilities::default()
    }
}

/// CR 606.3-4: a loyalty ability that removes `n` counters.
fn minus(n: i64, verb: Verb) -> ActivatedAbility {
    ActivatedAbility {
        price: CostTerm::Loyalty {
            up: false,
            n: kir::CostN::of(n),
        }
        .into(),
        ..activated_ability(
            0,
            [],
            SpellTiming::MainPhase,
            vec![],
            vec![Instruction::act(verb, 0)],
        )
    }
}

fn activated_ability(
    generic: u32,
    terms: impl Into<Vec<CostTerm>>,
    timing: SpellTiming,
    targets: Vec<TargetSpec>,
    instructions: Vec<Instruction>,
) -> ActivatedAbility {
    let mut program = SpellProgram::instructions(timing).with_instructions(instructions);
    program.targets = targets;
    let mana = (generic > 0).then(|| mana_cost(generic));
    ActivatedAbility {
        keyword: None,
        name: None,
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Battlefield,
        restriction: None,
        price: Cost::of(mana.map(Into::into), terms.into()).into(),
        program,
    }
}
