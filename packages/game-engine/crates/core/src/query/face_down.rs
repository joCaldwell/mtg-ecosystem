//! CR 708.2a: the public definition every face-down spell or permanent starts
//! from. It is constant and never names the hidden card, so the rules and the
//! payment planner read the same one.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::{
    CardKind, Characteristics, Definition, FaceLayout, ManaCost, Quantity, SourceProvenance,
    SpellProgram, SpellTiming,
};
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// CR 708.2a, 702.37a: "a 2/2 face-down creature with no text, no name, no
/// subtypes, and no mana cost". These are its copiable values (CR 707.2); with
/// no mana cost or color indicator it is colorless (CR 105.2c, 202.2). As a
/// spell it is an ordinary creature spell (CR 702.37c, 708.4).
static FACE_DOWN: LazyLock<Definition> = LazyLock::new(|| Definition {
    layout: FaceLayout::Single,
    back_face: None,
    fused: None,
    room: None,
    source_labels: None,
    flashback: None,
    graveyard_costs: vec![],
    alternative_cost: None,
    alternative_spell: None,
    opening_hand_action: None,
    hand_exile: None,
    face_down: None,
    // CR 708.2a: no text, so no delve, convoke or improvise.
    delve: false,
    convoke: false,
    improvise: false,
    retrace: false,
    aftermath: false,
    rebound: None,
    escape: None,
    oracle_id: String::new(),
    name: String::new(),
    characteristics: Characteristics {
        kind: CardKind::Creature,
        additional_types: vec![],
        subtypes: vec![],
        all_creature_types: false,
        basic: false,
        legendary: false,
        snow: false,
        hybrid_mana: vec![],
        mana_cost: ManaCost {
            generic: Quantity::zero(),
            colored: vec![],
        },
        colors: vec![],
        color_identity: vec![],
        power: Some(Quantity::from(2)),
        toughness: Some(Quantity::from(2)),
        loyalty: None,
        mana_cost_x: 0,
        front_face_mana_value: None,
    },
    intrinsic_zone: None,
    spell: Some(SpellProgram::permanent(SpellTiming::MainPhase)),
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
});

/// CR 708.2a: default values for a face-down cast or manifest.
pub(crate) fn face_down_definition() -> &'static Definition {
    &FACE_DOWN
}
