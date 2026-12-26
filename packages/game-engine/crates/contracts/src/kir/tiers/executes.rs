//! The `Executes` tier of the surfaces outside resolving instructions: card shells,
//! keywords, target announcement, activation costs, trigger events, statics
//! and mana abilities. A surface executes when the runtime has its executor in
//! this context; one that does not is rejected under `cell:<surface>:<detail>`.
//! A row is the complete decision for its surface; no row inspects sibling
//! abilities, printed text, card names or profiles. Resolving operands are checked by
//! [`kir::check`].
//!
//! CR 113.1-113.3: a card's abilities are independent objects of four kinds.
//! CR 602.1-602.2: an activated ability is its cost, targets and effect.
//! CR 603.1-603.3: a triggered ability is its event, condition and effect.
//! CR 608.2: a resolving spell or ability follows its instructions in order.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::*;

mod activated;
mod costs;
mod keywords;
mod mana;
mod programs;
mod shells;
mod statics;
mod targets;
pub(in crate::kir) mod triggers;

pub(in crate::kir) use activated::given_activation;
pub(in crate::kir) use costs::{alternative_mana, given_cost_admitted, given_terms};
pub(in crate::kir) use keywords::opens_graveyard;
pub(in crate::kir) use programs::modal_shape;
pub(super) use programs::program;
pub(crate) use shells::{labels_fit, validate, validate_detached};
pub(in crate::kir) use targets::validate_resolution_targets;
pub(in crate::kir) use triggers::given_trigger;

/// The snake-case name of a variant, for a cell code.
fn name<T: std::fmt::Debug>(value: &T) -> String {
    let debug = format!("{value:?}");
    let mut out = String::new();
    for (i, c) in debug
        .chars()
        .take_while(|c| c.is_alphanumeric())
        .enumerate()
    {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// A surface with no executor here: `cell:<surface>:<detail>`.
fn cell<T>(surface: &str, detail: impl AsRef<str>) -> Result<T, String> {
    Err(format!("cell:{surface}:{}", detail.as_ref()))
}

// CR 301.5c, 303.4: a source attaching itself needs an attachment
// type. Only Equipment can have a choice among multiplied hosts.
fn attachment_source(d: &Definition, program: &SpellProgram) -> Result<(), String> {
    let c = &d.characteristics;
    if !c.has_subtype("Equipment")
        && program
            .instructions
            .iter()
            .any(|Instruction::Kernel { node, .. }| {
                node.any_verb(&mut |verb| {
                    matches!(verb,
            kir::Verb::Attach { what: kir::SetExpr::One { object: kir::Ref::Source }, to }
                if !c.is_aura() || matches!(to, kir::Ref::BoundVar { .. }))
                })
            })
    {
        return cell("attachment", "source");
    }
    Ok(())
}

/// The surface rows alone: card shell, keywords, statics, mana abilities,
/// activated and triggered abilities and the spell program. The public tier
/// queries run these, so a definition whose surface no runtime executes
/// earns no tier, regardless of its capability and execution reviews.
pub(crate) fn surfaces(d: &Definition) -> Result<(), String> {
    let (linked_exiles, linked_reads) = triggers::count_linked_exile(d)?;
    // CR 610.3: an exile until the source leaves needs no reader.
    let until = || {
        let programs = d.face_programs().into_iter();
        let mut nodes = (programs.flat_map(|program| &program.instructions))
            .map(|crate::Instruction::Kernel { node, .. }| node);
        nodes.any(|node| node.any_verb(&mut kir::Verb::exiles_for_source))
    };
    shells::check_saga_shell(d)?;
    if (linked_exiles == 0) != (linked_reads == 0) && !(linked_reads > 0 && until()) {
        return cell("trigger", "linked_exile_pair");
    }
    shells::check_opening_hand(d)?;
    shells::check_characteristics(d)?;
    keywords::check_printed_keywords(d)?;
    shells::check_card_kind_shell(d)?;
    let chosen_graveyard_cost = keywords::check_cast_keywords(d)?;
    keywords::check_alternative_costs(d)?;
    if let Some(restriction) = &d.cast_restriction
        && (d.spell.is_none() || !restriction.admitted())
    {
        return cell("spell", "cast_restriction");
    }
    keywords::check_echo_triggers(d)?;
    programs::check_spell_programs(d, chosen_graveyard_cost)?;
    statics::check_face_statics(d)?;
    ability_surfaces(d)?;
    triggers::check_granted_triggered(d)?;
    Ok(())
}

/// CR 602.2, 603.1, 605.3: the decision and resolution surfaces of a face's
/// own mana, activated and triggered abilities.
pub(super) fn ability_surfaces(d: &Definition) -> Result<(), String> {
    mana::check_printed_mana(d)?;
    u32::try_from(d.activated.len()).map_err(|_| "activated ability index limit")?;
    for a in &d.activated {
        activated::activated(d, a)?;
    }
    u32::try_from(d.triggered.len()).map_err(|_| "trigger ability index limit")?;
    for a in &d.triggered {
        triggers::triggered(d, a)?;
    }
    mana::mana_spent_triggers(d)?;
    Ok(())
}
