//! Canonical operands for simultaneous set actions (CR 608.2c, 700.1).
use super::*;

fn distinct_parts(parts: &[SetExpr]) -> Result<(), KirError> {
    if parts.len() < 2
        || parts
            .iter()
            .any(|part| matches!(part, SetExpr::Union { .. }))
        || parts
            .iter()
            .enumerate()
            .any(|(i, part)| parts[..i].contains(part))
    {
        return kind("union parts");
    }
    Ok(())
}

/// CR 608.2c, 700.1: a union holds two or more distinct, non-union parts
/// that no simpler set denotes: announced parts are one `Targets` part and
/// filters of one zone are one `Matching` part with `AnyOf`.
pub(in crate::kir) fn union_shape(parts: &[SetExpr]) -> Result<(), KirError> {
    distinct_parts(parts)?;

    let announced = parts.iter().filter(|part| {
        matches!(
            part,
            SetExpr::Targets { .. }
                | SetExpr::One {
                    object: Ref::Target { member: None, .. }
                }
        )
    });
    if announced.count() > 1 {
        return kind("announced union parts are one target set");
    }
    let zones: Vec<_> = parts
        .iter()
        .filter_map(|part| match part {
            // Status filters that bind different players are evaluated apart.
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } if filter.needs_controller_binding() => None,
            SetExpr::Matching { zone, .. } => Some(zone),
            _ => None,
        })
        .collect();
    // Two graveyards may be one player's, and a card counts once.
    let wide = |zone: &ZoneExpr| matches!(zone, ZoneExpr::Anywhere | ZoneExpr::NotBattlefield);
    let overlap = |a: &ZoneExpr, b: &ZoneExpr| {
        let graveyards = [a, b]
            .iter()
            .all(|zone| matches!(zone, ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. }));
        wide(a) || wide(b) || graveyards || std::mem::discriminant(a) == std::mem::discriminant(b)
    };
    if (zones.iter().enumerate()).any(|(i, zone)| zones[..i].iter().any(|one| overlap(one, zone))) {
        return kind("one zone's union filters are one matching set");
    }
    Ok(())
}
