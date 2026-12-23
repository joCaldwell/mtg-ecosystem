//! Rooms (CR 709.5): split permanents with a shared type line. Each half's
//! name, mana cost and rules text exist on the battlefield only while that
//! half is unlocked, so the card compiles two more battlefield values beside
//! its halves: neither half unlocked, and both. The both state is the right
//! half lowered again after the left half's abilities, so every ability and
//! label index numbers once.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 709.5, 113.7a: once-each-turn tracking keys on the values an ability
/// came from, and an unlock changes them, so a Room half with a per-turn
/// trigger, activation, mana ability or permission is refused by name.
pub(super) fn admitted(halves: [&Definition; 2]) -> Result<(), Failure> {
    for half in halves {
        let triggers = half.triggered.iter().any(|ability| {
            ability.condition.once_each_turn() || ability.condition.action_once_each_turn()
        });
        let activations = half.activated.iter().any(|ability| {
            ability
                .restriction
                .as_ref()
                .is_some_and(|r| r.once_each_turn || r.times_each_turn.is_some())
        }) || (half.mana_abilities.iter())
            .any(|ability| ability.restriction.is_some());
        let permissions = half.static_abilities.iter().any(|ability| {
            matches!(&ability.effect, StaticEffect::Rule { rule, .. } if rule.per_turn_uses())
        });
        if triggers || activations || permissions {
            return Err(unsupported("room", "room:per-turn-allowance"));
        }
    }
    Ok(())
}

/// The left half's abilities and labels the right half's both-state
/// lowering continues (CR 709.4c: left before right).
pub(super) fn start(
    left: &Definition,
    definition: &mut Definition,
    labels: &mut SourceLabels,
) -> Result<(), Failure> {
    let Some(printed) = left.source_labels.as_ref() else {
        return Err(invalid("room", "half without source labels"));
    };
    definition
        .activated
        .splice(0..0, left.activated.iter().cloned());
    definition
        .mana_abilities
        .splice(0..0, left.mana_abilities.iter().cloned());
    definition
        .triggered
        .splice(0..0, left.triggered.iter().cloned());
    definition
        .static_abilities
        .splice(0..0, left.static_abilities.iter().cloned());
    definition
        .keywords
        .splice(0..0, left.keywords.iter().cloned());
    definition
        .protection_qualities
        .splice(0..0, left.protection_qualities.iter().cloned());
    labels.text = format!("{}\n{}", printed.text, labels.text);
    labels.blocks.splice(0..0, printed.blocks.iter().cloned());
    labels
        .activated
        .splice(0..0, printed.activated.iter().copied());
    labels.mana.splice(0..0, printed.mana.iter().copied());
    labels
        .triggered
        .splice(0..0, printed.triggered.iter().copied());
    labels.statics.splice(0..0, printed.statics.iter().copied());
    Ok(())
}

/// CR 709.4, 709.5: the locked and both-unlocked battlefield values. Locked
/// keeps only the shared type line: no name, mana cost or rules text, so it
/// is colourless with mana value 0 (CR 105.2c, 202.3a); a nameless
/// definition has an empty name, as a face-down one does.
pub(super) fn states(root: &Definition, mut both: Definition) -> RoomStates {
    let back = root.back_face.as_deref().map_or("", |b| b.name.as_str());
    both.name = format!("{} // {back}", root.name);
    both.characteristics = root.card_characteristics().into_owned();
    both.provenance = SourceProvenance {
        source_json: String::new(),
        abilities_json: String::new(),
        ..root.provenance.clone()
    };
    both.capabilities = both.requirements();
    let shared = &root.characteristics;
    let mut locked = Definition {
        layout: FaceLayout::Single,
        back_face: None,
        fused: None,
        room: None,
        source_labels: Some(SourceLabels::default()),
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
        oracle_id: root.oracle_id.clone(),
        name: String::new(),
        characteristics: Characteristics {
            hybrid_mana: vec![],
            mana_cost: ManaCost {
                generic: Quantity::zero(),
                colored: vec![],
            },
            mana_cost_x: 0,
            colors: vec![],
            front_face_mana_value: None,
            ..shared.clone()
        },
        intrinsic_zone: None,
        modal_spell: None,
        spell: Some(SpellProgram::permanent(SpellTiming::MainPhase)),
        activated: vec![],
        mana_abilities: vec![],
        triggered: vec![],
        static_abilities: vec![],
        keywords: vec![],
        protection_qualities: vec![],
        capabilities: BTreeSet::new(),
        provenance: both.provenance.clone(),
    };
    locked.capabilities = locked.requirements();
    RoomStates {
        locked,
        unlocked: both,
    }
}
