//! Printed battlefield statics in the permitted object view.
use super::*;
use mtg_contracts::kir::{Atom, Cond, Lasting, Open, Pred, Ref, StaticEffect};

/// The heading of a level or station symbol, which its own abilities follow.
fn symbol(text: &str) -> bool {
    let from = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    text.starts_with("LEVEL ") || text.strip_suffix('+').is_some_and(from)
}

/// CR 614.12c, 702.169, 702.178, 711.2, 717.2-3, 722.2: the gate of a static
/// whose line belongs to the permanent only while it holds. The compiler's
/// `compose/gated.rs` stores the gate itself or All(gate, printed condition).
fn line_gate<'a>(effect: &'a StaticEffect, preceding: &[String]) -> Option<&'a Cond> {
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
    // Only a gate asks these of a static.
    let own = match first {
        Cond::ChoseWord { .. } => true,
        Cond::Marked { name, .. } => *name == MarkName::Speed,
        Cond::Satisfies {
            object: Ref::Source,
            filter: Pred(atoms),
        } => matches!(
            atoms.as_slice(),
            [Atom::Marked {
                name: MarkName::Level | MarkName::Solved,
                ..
            }]
        ),
        _ => false,
    };
    if own {
        return Some(first);
    }
    // A symbol scopes every following block until the next one. A bounded gate
    // is itself an All, nested only when the body also had a condition. Never
    // infer a symbol from counters alone.
    let heading = preceding.iter().rev().find(|s| symbol(s))?;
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
        // A symbol's box, keywords and grants already have their own projections.
        if seen.contains(&block) || symbol(text) {
            continue;
        }
        seen.push(block);
        if let Some(gate) = line_gate(&ability.effect, &labels.blocks[..block as usize])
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
