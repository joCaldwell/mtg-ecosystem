//! Printed battlefield statics in the permitted object view.
use super::*;
use mtg_contracts::kir::{Atom, Cmp, Cond, Lasting, Open, Pred, Ref, StaticEffect};

/// CR 614.12c, 711.2, 717.2–3. The compiler's compose/class::gate stores either
/// the gate itself or All(gate, printed condition). Only the gate decides
/// whether this line belongs to the permanent.
fn level_gate<'a>(effect: &'a StaticEffect, preceding: &[String]) -> Option<&'a Cond> {
    let (StaticEffect::Continuous(Lasting {
        hold: Open { condition, .. },
        ..
    })
    | StaticEffect::Rule { condition, .. }) = effect
    else {
        return None;
    };
    let condition = condition.as_ref()?;
    let first = match condition {
        Cond::All { conditions } => conditions.first()?,
        _ => condition,
    };
    if matches!(first, Cond::ChoseWord { .. }) {
        return Some(first);
    }
    // Only Class bars produce this predicate on a static. The bar itself
    // labels an activation, while the static labels the body line.
    if let Cond::Satisfies {
        object: Ref::Source,
        filter: Pred(atoms),
    } = first
        && matches!(
            atoms.as_slice(),
            [Atom::Marked {
                name: MarkName::Level,
                is: Some(MarkIs::Number {
                    cmp: Cmp::AtLeast,
                    ..
                }),
            }]
        )
    {
        return Some(first);
    }
    // compose/class::split validates the heading and scopes every following
    // block until the next one. A bounded gate is itself an All, nested only
    // when the body also had a condition. Never infer a band from counters alone.
    let heading = preceding.iter().rev().find(|s| s.starts_with("LEVEL "))?;
    if heading.ends_with('+') || matches!(first, Cond::All { .. }) {
        Some(first)
    } else {
        Some(condition)
    }
}

/// One row per printed line that can still apply after entry (CR 604.1, 614.12).
pub(super) fn project(
    txn: &RulesTxn,
    object: &Object,
    definition: &Definition,
) -> Result<Vec<mtg_view::VisibleStatic>, String> {
    let Some(labels) = definition.source_labels.as_ref() else {
        return Ok(vec![]);
    };
    let mut rows = Vec::new();
    let mut seen = Vec::new();
    for (index, ability) in definition.static_abilities.iter().enumerate() {
        if ability.functioning_zone != FunctioningZone::Battlefield
            || ability.effect.replaces_only_own_entry()
        {
            continue;
        }
        let Some(&block) = labels.statics.get(index) else {
            continue;
        };
        let Some(text) = labels.blocks.get(block as usize) else {
            continue;
        };
        // A level symbol's box, keywords and grants already have their own projections.
        if seen.contains(&block) || text.starts_with("LEVEL ") {
            continue;
        }
        seen.push(block);
        if let Some(gate) = level_gate(&ability.effect, &labels.blocks[..block as usize])
            && !txn.static_condition(object, gate, effects::ReadAt::Now)?
        {
            continue;
        }
        rows.push(mtg_view::VisibleStatic {
            index: index as u32,
            text: text.clone(),
        });
    }
    Ok(rows)
}
