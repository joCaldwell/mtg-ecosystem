//! Functional artifact templates use the normal paid activation machinery.
//! CR 111.10a–c,f, 602.2 and 605.3.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::PredefinedToken;
use mtg_contracts::kir::{Amount, Context, PlayerExpr, Verb};

pub(super) fn definition(source: &Definition, id: CardId, kind: PredefinedToken) -> Definition {
    let mut d = source.clone();
    d.back_face = None;
    d.layout = FaceLayout::Single;
    d.oracle_id = format!("token:{}", id.0);
    d.name = format!("{} Token", kind.name());
    d.characteristics = Characteristics {
        kind: CardKind::Artifact,
        hybrid_mana: vec![],
        additional_types: vec![],
        subtypes: vec![kind.name().into()],
        all_creature_types: false,
        basic: false,
        legendary: false,
        snow: false,
        mana_cost: ManaCost {
            generic: Quantity::zero(),
            colored: vec![],
        },
        colors: vec![],
        color_identity: vec![],
        power: None,
        toughness: None,
        loyalty: None,
        front_face_mana_value: None,
    };
    d.intrinsic_zone = None;
    d.spell = None;
    d.alternative_spell = None;
    d.modal_spell = None;
    d.activated.clear();
    d.mana_abilities.clear();
    d.triggered.clear();
    d.static_abilities.clear();
    d.keywords.clear();
    d.capabilities.clear();
    d.source_labels = None;
    d.x_mana_cost = false;
    d.flashback = None;
    d.graveyard_costs.clear();
    d.retrace = false;
    d.escape = None;
    let mana_token = matches!(kind, PredefinedToken::Treasure | PredefinedToken::Gold);
    let mut terms = vec![];
    if !mana_token {
        terms.push(CostTerm::Mana {
            cost: ManaCost {
                generic: 2.into(),
                colored: vec![],
            },
        });
    }
    if matches!(kind, PredefinedToken::Treasure | PredefinedToken::Food) {
        terms.push(CostTerm::TapSource);
    }
    terms.push(CostTerm::Object {
        cost: ObjectCost::Source {
            action: ChosenCostAction::Sacrifice,
        },
    });
    let costs = ActivationCost(terms);
    if mana_token {
        d.mana_abilities.push(ManaAbility {
            costs,
            hybrid_mana: vec![],
            production: ManaProduction::AnyColor,
            spend_restriction: None,
            riders: vec![],
            source_block: 0,
            restriction: None,
            condition: None,
        });
    } else {
        let instruction = match kind {
            PredefinedToken::Clue => Instruction::act(
                mtg_contracts::kir::Verb::Draw {
                    player: PlayerExpr::you(Context::Activated),
                    amount: mtg_contracts::kir::Amount::fixed(1),
                },
                0,
            ),
            PredefinedToken::Food => Instruction::act(
                Verb::GainLife {
                    player: PlayerExpr::you(Context::Activated),
                    amount: Amount::fixed(3),
                },
                0,
            ),
            PredefinedToken::Treasure | PredefinedToken::Gold => unreachable!(),
        };
        d.activated.push(ActivatedAbility {
            x_mana_cost: false,
            hybrid_mana: vec![],
            modal: None,
            cost_changes: vec![],
            functioning_zone: FunctioningZone::Battlefield,
            restriction: None,
            cost: costs,
            program: SpellProgram {
                timing: SpellTiming::Instant,
                functioning_zone: FunctioningZone::Stack,
                resolution: SpellResolution::Instructions,
                optional_additional_costs: vec![],
                additional_costs: vec![],
                variable_target_count: None,
                targets: vec![],
                instructions: vec![instruction],
            },
        });
    }
    d
}

/// Whether the recipe at `origin` in `p` creates a predefined `kind` token.
pub(super) fn creates(
    p: &SpellProgram,
    origin: Option<&super::tokens::TokenOrigin>,
    kind: PredefinedToken,
) -> bool {
    matches!(
        origin.and_then(|origin| super::tokens::origin_recipe(p, origin)),
        Some(mtg_contracts::kir::TokenSpec::Predefined { kind: k }) if *k == kind
    )
}

pub(super) fn can_create(
    source: &Definition,
    origin: Option<&super::tokens::TokenOrigin>,
    kind: PredefinedToken,
) -> bool {
    let program = |p: &SpellProgram| creates(p, origin, kind);
    // CR 111.10: a resolving spell may be the creating recipe as well.
    source
        .triggered
        .iter()
        .flat_map(|a| a.programs())
        .any(program)
        || source
            .activated
            .iter()
            .flat_map(|a| a.programs())
            .any(program)
        || source.spell_programs().any(program)
}
