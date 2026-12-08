//! Checked predefined artifact tokens (CR 111.4, 111.10a–c,f,g).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use kir::Amount;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PredefinedToken {
    Treasure,
    Gold,
    Food,
    Clue,
    Blood,
}

struct Recipe {
    kind: PredefinedToken,
    subtype: &'static str,
    abilities: PrintedAbilities,
}

#[derive(Default)]
pub struct PrintedAbilities {
    pub mana_abilities: Vec<ManaAbility>,
    pub activated: Vec<ActivatedAbility>,
    pub triggered: Vec<TriggeredAbility>,
    pub static_abilities: Vec<StaticAbility>,
    pub keywords: Vec<KeywordAbility>,
}

impl PrintedAbilities {
    /// Compare the full checked ability lists, including order, costs and output.
    pub fn matches(&self, definition: &Definition) -> bool {
        self.mana_abilities == definition.mana_abilities
            && self.activated == definition.activated
            && self.triggered == definition.triggered
            && self.static_abilities == definition.static_abilities
            && self.keywords == definition.keywords
    }
}

// The archived spelling is the artifact subtype. CR 111.4 adds " Token"
// to that subtype for the name because these token effects specify no name.
static RECIPES: LazyLock<[Recipe; 5]> = LazyLock::new(|| {
    [
        Recipe {
            kind: PredefinedToken::Treasure,
            subtype: "Treasure",
            abilities: mana([CostTerm::TapSource, sacrifice()]),
        },
        Recipe {
            kind: PredefinedToken::Gold,
            subtype: "Gold",
            abilities: mana([sacrifice()]),
        },
        Recipe {
            kind: PredefinedToken::Food,
            subtype: "Food",
            abilities: activated(
                [generic(2), CostTerm::TapSource, sacrifice()],
                Verb::GainLife {
                    player: PlayerExpr::you(Context::Activated),
                    amount: Amount::fixed(3),
                },
            ),
        },
        Recipe {
            kind: PredefinedToken::Clue,
            subtype: "Clue",
            abilities: draw([generic(2), sacrifice()]),
        },
        Recipe {
            kind: PredefinedToken::Blood,
            subtype: "Blood",
            abilities: draw([
                generic(1),
                CostTerm::TapSource,
                CostTerm::Object {
                    cost: ObjectCost::Chosen(ChosenObjectCost {
                        action: ChosenCostAction::Discard,
                        filter: kir::Pred(vec![]),
                        count: 1,
                        minimum_power: None,
                        another: false,
                    }),
                },
                sacrifice(),
            ]),
        },
    ]
});

impl PredefinedToken {
    /// The exact spelling of a predefined token in the typed source record.
    pub fn from_name(spelling: &str) -> Option<Self> {
        RECIPES
            .iter()
            .find(|recipe| recipe.subtype == spelling)
            .map(|recipe| recipe.kind)
    }

    pub fn name(self) -> &'static str {
        self.recipe().subtype
    }

    pub fn printed_abilities(self) -> &'static PrintedAbilities {
        &self.recipe().abilities
    }

    fn recipe(self) -> &'static Recipe {
        RECIPES
            .iter()
            .find(|recipe| recipe.kind == self)
            .expect("every predefined token kind has a definition")
    }

    /// CR 111.3–4, 111.10, 707.2: a token has its own copiable values.
    /// Runtime origin evidence lives on the token identity, outside these values.
    pub fn definition(self, oracle_id: String) -> Definition {
        let recipe = self.recipe();
        let abilities = self.printed_abilities();
        let mut definition = token_definition(
            oracle_id,
            format!("{} Token", recipe.subtype),
            Characteristics {
                kind: CardKind::Artifact,
                additional_types: vec![],
                subtypes: vec![recipe.subtype.into()],
                all_creature_types: false,
                basic: false,
                legendary: false,
                snow: false,
                hybrid_mana: vec![],
                mana_cost: mana_cost(0),
                colors: vec![],
                color_identity: vec![],
                power: None,
                toughness: None,
                loyalty: None,
                front_face_mana_value: None,
            },
        );
        definition.activated = abilities.activated.clone();
        definition.mana_abilities = abilities.mana_abilities.clone();
        definition.triggered = abilities.triggered.clone();
        definition.static_abilities = abilities.static_abilities.clone();
        definition.keywords = abilities.keywords.clone();
        definition
    }
}

impl CreatureToken {
    /// CR 111.3–4: the effect that creates a token defines its characteristics,
    /// so a recipe token's copiable values are its recipe alone. Nothing of the
    /// creator's card is kept, face up or face down (CR 708.2a, 708.5).
    pub fn definition(&self, oracle_id: String) -> Definition {
        let mut definition = token_definition(
            oracle_id,
            format!("{} Token", self.subtypes.join(" ")),
            self.characteristics(),
        );
        definition.keywords = self.keywords.clone();
        definition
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
        source_labels: None,
        x_mana_cost: false,
        flashback: None,
        graveyard_costs: vec![],
        face_down: None,
        retrace: false,
        escape: None,
        delve: false,
        convoke: false,
        improvise: false,
        alternative_cost: None,
        alternative_spell: None,
        opening_hand_action: None,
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

fn generic(amount: u32) -> CostTerm {
    CostTerm::Mana {
        cost: mana_cost(amount),
    }
}

fn sacrifice() -> CostTerm {
    CostTerm::Object {
        cost: ObjectCost::Source {
            action: ChosenCostAction::Sacrifice,
        },
    }
}

fn mana(terms: impl Into<Vec<CostTerm>>) -> PrintedAbilities {
    PrintedAbilities {
        mana_abilities: vec![ManaAbility {
            costs: ActivationCost(terms.into()),
            hybrid_mana: vec![],
            production: ManaProduction::AnyColor,
            spend_restriction: None,
            riders: vec![],
            source_block: 0,
            restriction: None,
            condition: None,
        }],
        ..PrintedAbilities::default()
    }
}

fn draw(terms: impl Into<Vec<CostTerm>>) -> PrintedAbilities {
    activated(
        terms,
        Verb::Draw {
            player: PlayerExpr::you(Context::Activated),
            amount: Amount::fixed(1),
        },
    )
}

fn activated(terms: impl Into<Vec<CostTerm>>, verb: Verb) -> PrintedAbilities {
    PrintedAbilities {
        activated: vec![ActivatedAbility {
            x_mana_cost: false,
            hybrid_mana: vec![],
            modal: None,
            cost_changes: vec![],
            functioning_zone: FunctioningZone::Battlefield,
            restriction: None,
            cost: ActivationCost(terms.into()),
            program: SpellProgram::instructions(SpellTiming::Instant)
                .with_instructions([Instruction::act(verb, 0)]),
        }],
        ..PrintedAbilities::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predefined_mana_template_requires_full_ability_equality() {
        let kind = PredefinedToken::Treasure;
        let abilities = kind.printed_abilities();
        let original = kind.definition("token:test".into());
        assert!(abilities.matches(&original));
        let mut changed = original.clone();
        changed.mana_abilities[0].costs.0.remove(0);
        assert!(!abilities.matches(&changed));
        let mut changed = original.clone();
        changed.mana_abilities[0].production = ManaProduction::Fixed {
            symbols: vec![Color::C],
        };
        assert!(!abilities.matches(&changed));
        let mut changed = original.clone();
        changed
            .mana_abilities
            .push(original.mana_abilities[0].clone());
        assert!(!abilities.matches(&changed));
        let mut changed = original;
        changed.activated = PredefinedToken::Clue.printed_abilities().activated.clone();
        assert!(!abilities.matches(&changed));
    }
}
