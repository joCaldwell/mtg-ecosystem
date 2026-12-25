//! Printed battlefield statics in the permitted object view.
use super::*;
use mtg_contracts::kir::{
    Atom, Cmp, Cond, Lasting, Layer, Open, Pred, Ref, Scope, StaticEffect, Unseen,
};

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
            [Atom::ClassLevel {
                cmp: Cmp::AtLeast,
                ..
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

/// One printed line, before it is known who looks at it.
#[derive(Clone)]
pub(super) struct StaticRow {
    /// `holds` is the game's own answer.
    row: mtg_view::VisibleStatic,
    unseen: Unseen,
}

/// CR 611.3a: the "as long as" of a static ability, beside the `gate` that
/// decides whether its line is there. An entry's condition is of what enters.
fn conditions<'a>(effect: &'a StaticEffect, gate: Option<&Cond>) -> &'a [Cond] {
    let (StaticEffect::Continuous(Lasting {
        hold: Open { condition, .. },
        ..
    })
    | StaticEffect::Rule { condition, .. }) = effect
    else {
        return &[];
    };
    match (condition, gate) {
        (None, _) => &[],
        (Some(condition), None) => std::slice::from_ref(condition),
        (Some(condition), Some(gate)) if std::ptr::eq(condition, gate) => &[],
        (Some(Cond::All { conditions }), Some(_)) => &conditions[1..],
        (Some(_), Some(_)) => &[],
    }
}

/// CR 611.3a, 613.6: whether `effect` of `object` applies as far as its
/// condition goes, read when the effect itself reads it.
fn applies(
    txn: &RulesTxn,
    object: &Object,
    index: u32,
    effect: &StaticEffect,
) -> Result<bool, String> {
    let lasting = match effect {
        StaticEffect::Rule { condition, .. } => return txn.rule_holds(object, condition.as_ref()),
        StaticEffect::Continuous(lasting) => lasting,
        _ => return Ok(true),
    };
    let Open { scope, condition } = &lasting.hold;
    let at = match ability_layers::first_layer(&lasting.changes) {
        // CR 613.8: read amid the type changes. With nothing for it to
        // change, those that it waited for are done.
        Some(Layer::Type) => {
            let key = ability_layers::StaticKey {
                source: ability_layers::StaticSource::Object(object.id),
                index,
            };
            if txn.global_types()?.applied(key) {
                return Ok(true);
            }
            if *scope == Scope::Source {
                return Ok(false);
            }
            effects::ReadAt::Now
        }
        Some(first) => effects::ReadAt::Below(first),
        None => effects::ReadAt::Now,
    };
    txn.condition_holds(object, condition.as_ref(), at)
}

/// Whether what `object`'s rows say can change with anything in the game.
pub(super) fn conditional(txn: &RulesTxn, object: &Object) -> bool {
    object.present_on_battlefield()
        && object.face_down.is_none()
        && txn.copiable_definition(object.id).is_ok_and(|definition| {
            definition.static_abilities.iter().any(|ability| {
                ability.functioning_zone == FunctioningZone::Battlefield
                    && !conditions(&ability.effect, None).is_empty()
            })
        })
}

/// One row per printed line that can still apply after entry (CR 604.1, 614.12).
pub(super) fn project(
    txn: &RulesTxn,
    object: &Object,
    definition: &Definition,
) -> Result<Vec<StaticRow>, String> {
    let Some(labels) = definition.source_labels.as_ref() else {
        return Ok(vec![]);
    };
    let mut rows: Vec<StaticRow> = Vec::new();
    // Each line met, with its row, if it has one, and its conditions.
    let mut seen: Vec<(u32, Option<usize>, &[Cond])> = Vec::new();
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
        if text.starts_with("LEVEL ") {
            continue;
        }
        let gate = level_gate(&ability.effect, &labels.blocks[..block as usize]);
        let asked = conditions(&ability.effect, gate);
        // A read that fails says nothing; the ability itself still does.
        let holds = || {
            let read = (!asked.is_empty())
                .then(|| applies(txn, object, index as u32, &ability.effect).ok());
            read.flatten()
        };
        if let Some((_, row, first)) = seen.iter().find(|(line, ..)| *line == block) {
            // Several abilities of one line have an answer only together.
            if let Some(row) = row.map(|row| &mut rows[row].row)
                && row.holds.is_some()
                && (*first != asked || row.holds != holds())
            {
                row.holds = None;
            }
            continue;
        }
        let shown = match gate {
            Some(gate) => txn.static_condition(object, gate, effects::ReadAt::Now)?,
            None => true,
        };
        seen.push((block, shown.then_some(rows.len()), asked));
        if shown {
            let unseen = asked.iter().map(Cond::unseen);
            rows.push(StaticRow {
                row: mtg_view::VisibleStatic {
                    index: index as u32,
                    text: text.clone(),
                    holds: holds(),
                },
                unseen: unseen.fold(Unseen::default(), Unseen::and),
            });
        }
    }
    Ok(rows)
}

/// The rows as `viewer` sees them. An answer that could tell something hidden
/// from them is left out, whichever it is.
pub(super) fn visible(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
    rows: &[StaticRow],
) -> Vec<mtg_view::VisibleStatic> {
    // CR 607.2d: a secret choice of its own, which a condition may read.
    let secret = txn.kept(object).hides_from(viewer);
    let shown = |StaticRow { row, unseen }: &StaticRow| {
        let hidden = row.holds.is_some()
            && (secret
                || unseen.hidden_cards
                || unseen.face_down && visibility::any_face_down_unseen(txn, viewer));
        let holds = row.holds.filter(|_| !hidden);
        mtg_view::VisibleStatic {
            holds,
            ..row.clone()
        }
    };
    rows.iter().map(shown).collect()
}
