use super::cell;
use crate::*;

/// Validates the face's own static abilities (including entry-choice uniqueness).
pub(super) fn check_face_statics(d: &Definition) -> Result<(), String> {
    let given = (d.static_abilities.iter())
        .filter(|a| {
            matches!(
                a.effect,
                kir::StaticEffect::PayLifeOrEnterTapped { .. }
                    | kir::StaticEffect::RevealOrEnterTapped { .. }
                    | kir::StaticEffect::GiveToEnter { .. }
            )
        })
        .count();
    if given + usize::from(d.entry_choices().next().is_some()) > 1 {
        return cell("static", "multiple_entry_choices");
    }
    for a in &d.static_abilities {
        a.validate_static(d)?;
    }
    Ok(())
}
