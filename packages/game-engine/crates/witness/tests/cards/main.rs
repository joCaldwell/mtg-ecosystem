mod ability_loss;
mod activation_costs;
mod actuals;
mod antecedents;
mod attachments;
mod attack_costs;
mod card_movement;
mod changeling;
mod characteristic_pt;
mod combat_history;
mod committed_event_roles;
mod continuous;
mod control;
mod costs;
mod counted_amounts;
mod counted_results;
mod counter_regeneration;
mod counters;
mod created_capture;
mod damage_sources;
mod damage_triggers;
mod entry_color_mana;
mod entry_x;
mod evaluated_moves;
mod evasion;
mod evasion_rules;
mod face_down;
mod grammar_batch_two;
mod granted_activated;
mod granted_triggered;
mod history_operand;
mod impulse_draw;
mod keywords;
mod library;
mod library_exile_until;
mod mana_production;
mod mana_spent;
mod modal_double_faced;
mod moved_conditions;
mod moved_reads;
mod noncreature_counters;
mod per_player;
mod permanents_mana;
mod planeswalker;
mod player_condition_bindings;
mod player_counts;
mod r7_event_cut;
mod r7_grammar_batch_two;
mod ref_salience;
mod removal_wipes;
mod replacement_prevention;
mod replacements;
mod resolution_cast;
mod resolution_moves;
mod reveal_until;
mod sagas;
mod search_projection;
mod source_exclusion;
mod source_host;
mod source_pronouns;
mod split;
mod step_results;
mod subtype_pump;
mod target_operands;
mod token_controllers;
mod token_creation;
mod transform_adventure;
mod triggers;
mod verb_operands;
mod ward;

/// Build a checked private two-face fixture from already lowered faces.
/// The composite source and provenance belong only to the runtime test.
fn pair_faces(
    layout: mtg_contracts::FaceLayout,
    mut front: mtg_contracts::Definition,
    mut back: mtg_contracts::Definition,
) -> mtg_contracts::Definition {
    use mtg_contracts::{FaceLayout, sha256};
    use serde_json::{Value, json};

    let mut source: Value = serde_json::from_str(&front.provenance.source_json).unwrap();
    let back_source: Value = serde_json::from_str(&back.provenance.source_json).unwrap();
    let printed_back = if back_source["card_faces"].is_array() {
        back_source["card_faces"][1].clone()
    } else {
        back_source
    };
    let identity: std::collections::BTreeSet<_> = front
        .characteristics
        .color_identity
        .iter()
        .chain(&back.characteristics.color_identity)
        .copied()
        .collect();
    let identity: Vec<_> = identity.into_iter().collect();
    source["card_faces"] = json!([source.clone(), printed_back]);
    source["layout"] = json!(match layout {
        FaceLayout::ModalDoubleFaced => "modal_dfc",
        FaceLayout::Transforming => "transform",
        _ => panic!("unsupported synthetic face layout"),
    });
    source["name"] = json!(format!("{} // {}", front.name, back.name));
    source["color_identity"] = json!(identity);

    front.layout = layout;
    front.characteristics.color_identity.clone_from(&identity);
    back.characteristics.color_identity = identity;
    if layout == FaceLayout::Transforming {
        back.characteristics.front_face_mana_value =
            Some(front.characteristics.printed_mana_value());
    }
    back.oracle_id.clone_from(&front.oracle_id);
    front.provenance.source_json = source.to_string();
    front.provenance.source_sha256 = sha256(front.provenance.source_json.as_bytes());
    front.provenance.ast_sha256 = sha256(
        format!(
            "[{},{}]",
            front.provenance.abilities_json, back.provenance.abilities_json
        )
        .as_bytes(),
    );
    let back_abilities = std::mem::take(&mut back.provenance.abilities_json);
    back.provenance.clone_from(&front.provenance);
    back.provenance.abilities_json = back_abilities;
    front.back_face = Some(Box::new(back));
    front.capabilities = front.requirements();
    front.validate().unwrap();
    front
}

fn has_verb(
    definition: &mtg_contracts::Definition,
    mut predicate: impl FnMut(&mtg_contracts::kir::Verb) -> bool,
) -> bool {
    definition
        .spell_programs()
        .chain(
            definition
                .activated
                .iter()
                .flat_map(mtg_contracts::ActivatedAbility::programs),
        )
        .chain(
            definition
                .triggered
                .iter()
                .flat_map(mtg_contracts::TriggeredAbility::programs),
        )
        .flat_map(|program| &program.instructions)
        .any(|mtg_contracts::Instruction::Kernel { node, .. }| {
            let mut found = false;
            mtg_contracts::kir::visit_verbs(node, &mut |verb| found |= predicate(verb));
            found
        })
}

/// A frozen card the block account declines rejects whole, located at
/// `account` with the declined shape, and never lowers through another path.
#[track_caller]
fn account_rejects(raw: &str, reason: &str) {
    account_rejects_in(mtg_witness::CURRENT_MANIFEST, raw, reason);
}

/// [`account_rejects`] for a record compiled under `manifest`, such as an
/// R6 cut's copy of the card.
#[track_caller]
fn account_rejects_in(manifest: &str, raw: &str, reason: &str) {
    let result = mtg_witness::compile(manifest, raw);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { path, reason: actual }
            if path == "account" && actual == reason),
        "expected account rejection {reason}, got {result:?}"
    );
}

/// A whole-card rejection located at `path` with exactly `reason`, for a
/// shape the block account admits and its lowerer declines.
#[track_caller]
fn rejects_at(manifest: &str, raw: &str, path: &str, reason: &str) {
    let result = mtg_witness::compile(manifest, raw);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { path: actual_path, reason: actual }
            if actual_path == path && actual == reason),
        "expected {path} rejection {reason}, got {result:?}"
    );
}
