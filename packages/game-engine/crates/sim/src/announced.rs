//! The program a published stack entry announced.
use mtg_contracts::{Definition, ModalSpell, SpellProgram};
use mtg_core::VisibleStackEntry;

/// CR 601.2b, 700.2: `base` until modes are announced, then the selection for
/// exactly those modes. Repeated modes have their own selections, so the
/// ordered list identifies one and the union in `mode_mask` does not.
pub fn ability_program<'a>(
    entry: &VisibleStackEntry,
    base: &'a SpellProgram,
    modal: Option<&'a ModalSpell>,
) -> Option<&'a SpellProgram> {
    let Some(chosen) = &entry.chosen_modes else {
        return Some(base);
    };
    let modal = modal?;
    let chosen: Vec<_> = chosen.iter().copied().map(usize::from).collect();
    let (key, _) = modal
        .announced_choices()
        .into_iter()
        .find(|(_, modes)| *modes == chosen)?;
    modal.selections.get(&key)
}

/// CR 118.9, 601.2b: a spell's announced modes, or the program of the
/// alternative cost it is cast for.
pub fn spell_program<'a>(
    entry: &VisibleStackEntry,
    definition: &'a Definition,
) -> Option<&'a SpellProgram> {
    if entry.chosen_modes.is_none()
        && let Some((key, option)) = definition.alternative()
        && let Some(alternative) = option.program()
        && let name = option.wire_name(key)
        && entry
            .selected_additional_costs
            .iter()
            .flatten()
            .any(|chosen| chosen.id == name)
    {
        return Some(alternative);
    }
    ability_program(
        entry,
        definition.spell.as_ref()?,
        definition.modal_spell.as_ref(),
    )
}
