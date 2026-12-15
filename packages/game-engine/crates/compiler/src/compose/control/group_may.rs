//! CR 101.4, 608.2d, 608.2f: "each player/each opponent may [act]".
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Each live member of the group answers yes or no in APNAP order; the
//! members who said yes then act together, once (`ChoiceBy::Each` over a
//! `ChoiceDomain::Players` of the one member, bound as the accepted set).
use super::*;
use serde_json::Value;

/// The printed group that decides a resolving "may", if it is one.
pub(super) fn chooser(site: &Site<'_>, path: &str) -> Option<PlayerExpr> {
    match crate::resolution::AbilityPaths::operands(site.typed).player(path)? {
        ast::PlayerRef::EachPlayer(_) => Some(PlayerExpr::EachPlayer),
        ast::PlayerRef::EachOpponent(_) => Some(PlayerExpr::opponents(site.context)),
        _ => None,
    }
}

/// `body`, whose steps each act as `group`, performed by the members who
/// accept. Every acting-player slot (`player`, `controller`) that names the
/// group names the accepting members instead; any other read of the group
/// in `body` (a count, a comparison) is not the acting member and rejects.
pub(super) fn lower(vars: &VarIds, group: PlayerExpr, body: Node) -> Result<Node, Failure> {
    let steps = match &body {
        Node::Seq(steps) => steps.as_slice(),
        step => std::slice::from_ref(step),
    };
    if !steps.iter().all(|step| matches!(step, Node::Do(_))) {
        return reject("optional_group_shape");
    }
    let mut value = serde_json::to_value(&body).map_err(|e| invalid("compose.control", e.to_string()))?;
    // Ids above every id the lowered body binds or reads.
    let guard = vars.bind();
    let base = guard.id().max(highest_id(&value).map_or(0, |id| id + 1));
    let (member, accepted, filter) = (base, base + 1, base + 2);
    let bound = |id| PlayerExpr::Is {
        who: Ref::BoundVar { id },
    };
    let acting = PlayerExpr::Where {
        players: Box::new(group.clone()),
        var: filter,
        condition: Box::new(Cond::Among {
            player: bound(filter),
            players: bound(accepted),
        }),
    };
    let group_value =
        serde_json::to_value(&group).map_err(|e| invalid("compose.control", e.to_string()))?;
    let acting_value =
        serde_json::to_value(&acting).map_err(|e| invalid("compose.control", e.to_string()))?;
    let reads = occurrences(&value, &group_value);
    if reads == 0 || replace_actors(&mut value, &group_value, &acting_value) != reads {
        return reject("optional_group_member_read");
    }
    let body: Node =
        serde_json::from_value(value).map_err(|e| invalid("compose.control", e.to_string()))?;
    Ok(Node::Choose {
        var: accepted,
        chooser: kir::ChoiceBy::Each {
            member,
            players: group,
            decider: None,
        },
        domain: kir::ChoiceDomain::Players {
            players: bound(member),
            minimum: kir::Amount::fixed(0),
            maximum: kir::Amount::fixed(1),
        },
        body: Box::new(body),
    })
}

/// The greatest bound-variable id `value` binds (`var`, `member`) or reads
/// (`BoundVar { id }`).
fn highest_id(value: &Value) -> Option<u32> {
    match value {
        Value::Object(map) => map
            .iter()
            .filter_map(|(key, value)| match (key.as_str(), value) {
                ("var" | "member" | "id", Value::Number(n)) => {
                    n.as_u64().and_then(|n| u32::try_from(n).ok())
                }
                (_, value) => highest_id(value),
            })
            .max(),
        Value::Array(items) => items.iter().filter_map(highest_id).max(),
        _ => None,
    }
}

/// Replace each `player` or `controller` field equal to `group` with
/// `acting`; how many were replaced.
fn replace_actors(value: &mut Value, group: &Value, acting: &Value) -> usize {
    match value {
        Value::Object(map) => map
            .iter_mut()
            .map(|(key, field)| {
                if matches!(key.as_str(), "player" | "controller") && field == group {
                    *field = acting.clone();
                    1
                } else {
                    replace_actors(field, group, acting)
                }
            })
            .sum(),
        Value::Array(items) => items.iter_mut().map(|item| replace_actors(item, group, acting)).sum(),
        _ => 0,
    }
}

/// How many subtrees of `value` equal `needle`.
fn occurrences(value: &Value, needle: &Value) -> usize {
    if value == needle {
        return 1;
    }
    match value {
        Value::Object(map) => map.values().map(|field| occurrences(field, needle)).sum(),
        Value::Array(items) => items.iter().map(|item| occurrences(item, needle)).sum(),
        _ => 0,
    }
}
