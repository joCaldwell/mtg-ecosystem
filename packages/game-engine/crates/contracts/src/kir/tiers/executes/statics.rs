use super::cell;
use crate::*;

/// Validates the face's own static abilities (including entry-choice uniqueness)
/// and any emblem statics it creates (CR 114.4).
pub(super) fn check_face_statics(d: &Definition) -> Result<(), String> {
    if d.static_abilities
        .iter()
        .filter(|a| {
            matches!(
                a.effect,
                kir::StaticEffect::PayLifeOrEnterTapped { .. }
                    | kir::StaticEffect::RevealOrEnterTapped { .. }
                    | kir::StaticEffect::GiveToEnter { .. }
                    | kir::StaticEffect::ChooseOnEntry { .. }
            )
        })
        .count()
        > 1
    {
        return cell("static", "multiple_entry_choices");
    }
    for a in &d.static_abilities {
        a.validate_static(d)?;
    }
    // CR 114.4: an emblem's static is checked as the same static of its
    // creator on the battlefield would be.
    for a in d.emblem_statics() {
        // CR 114.4: command-zone type changes and relative restrictions
        // have no card source. Their complete scopes are checked at grant.
        if matches!(&a.effect,
            kir::StaticEffect::Continuous(kir::Lasting { changes, .. }) if changes.iter().any(|c|matches!(c,kir::Change::AddSupertype {..})))
            || matches!(
                &a.effect,
                kir::StaticEffect::Rule {
                    rule: kir::StaticRule::Combat { .. },
                    ..
                }
            )
        {
            if !kir::emblem_static_supported(a) {
                return Err("unsupported emblem effect".into());
            }
            continue;
        }
        crate::StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: a.effect.clone(),
        }
        .validate_static(d)?;
    }
    Ok(())
}
