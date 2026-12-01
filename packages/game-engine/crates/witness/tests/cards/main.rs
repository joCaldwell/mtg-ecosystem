mod ability_loss;
mod activation_costs;
mod actuals;
mod antecedents;
mod attachments;
mod attack_costs;
mod card_movement;
mod changeling;
mod characteristic_pt;
mod continuous;
mod control;
mod costs;
mod counted_amounts;
mod counted_results;
mod counter_regeneration;
mod counters;
mod damage_sources;
mod damage_triggers;
mod entry_color_mana;
mod evaluated_moves;
mod evasion;
mod evasion_rules;
mod face_down;
mod grammar_batch_two;
mod history_operand;
mod impulse_draw;
mod keywords;
mod library;
mod library_exile_until;
mod mana_spent;
mod modal_double_faced;
mod per_player;
mod permanents_mana;
mod planeswalker;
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
mod split;
mod subtype_pump;
mod target_operands;
mod token_creation;
mod transform_adventure;
mod triggers;
mod verb_operands;
mod ward;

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

/// A frozen R5 card the block account declines rejects whole, located at
/// `account` with the declined shape, and never lowers through another path.
#[track_caller]
fn account_rejects(raw: &str, reason: &str) {
    account_rejects_in(mtg_witness::R5_MANIFEST, raw, reason);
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
