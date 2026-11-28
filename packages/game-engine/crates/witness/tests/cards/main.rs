mod ability_loss;
mod activation_costs;
mod actuals;
mod antecedents;
mod attachments;
mod card_movement;
mod changeling;
mod characteristic_pt;
mod continuous;
mod control;
mod costs;
mod counted_amounts;
mod counter_regeneration;
mod counters;
mod damage_triggers;
mod evaluated_moves;
mod evasion;
mod evasion_rules;
mod face_down;
mod grammar_batch_two;
mod keywords;
mod library;
mod modal_double_faced;
mod permanents_mana;
mod planeswalker;
mod removal_wipes;
mod replacement_prevention;
mod replacements;
mod resolution_moves;
mod sagas;
mod search_projection;
mod source_exclusion;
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
