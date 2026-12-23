use super::super::lasting::{Holder, Holders};
use super::*;

/// CR 613.6, 613.8: a static whose first layer is 4 may read card types in
/// its scope. The layer-4 resolver re-tests every static's recipients after
/// each other effect applies and orders by dependency; the set fixed there
/// is the one its later layers use.
pub(super) fn layer4_scope(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| {
        matches!(
            atom,
            Atom::Type { .. } | Atom::NotType { .. } | Atom::AnyType { .. }
        ) || predicate_in_layer(&Pred(vec![atom.clone()]), Layer::Type)
    })
}

// CR 613.8: only the Creature term can depend on a layer-4 change.
// The interpreter settles that term against resolving animation first.
pub(in crate::kir) fn only_stable_creature_filter(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| {
        matches!(
            atom,
            Atom::Type {
                kind: CardKind::Creature
            }
        ) || (predicate_in_layer(&Pred(vec![atom.clone()]), Layer::Type)
            && !matches!(
                atom,
                Atom::Subtype { .. } | Atom::NotSubtype { .. } | Atom::AnyOf { .. }
            ))
    })
}

/// CR 613.8: conditions on a layer-4 change read nothing any layer changes.
fn layer_free_condition(condition: &Cond) -> bool {
    match condition {
        Cond::Compare { left, right, .. } => [left, right]
            .iter()
            .all(|a| matches!(a, Amount::Fixed { .. } | Amount::Devotion { .. })),
        Cond::Among { player, players } => {
            *player == PlayerExpr::active() && player_is_bound(players)
        }
        // CR 726.3: a player's designation is not a layered characteristic.
        Cond::Designated { players, .. } => player_is_bound(players),
        Cond::Not { condition } => layer_free_condition(condition),
        Cond::All { conditions } => conditions.iter().all(layer_free_condition),
        _ => false,
    }
}

/// CR 613.1, 613.8a: a gate on a layer-4 effect that counts battlefield
/// permanents ("as long as you control five or more enchantments"). The
/// engine reads it against the in-progress layer-4 state, so an effect that
/// changes what it counts is a dependency. Its counts may read only what is
/// settled by layer 4: card types, subtypes, supertypes, token status and a
/// bound controller (layer 2). `Ok(false)` is not a gate; a count reading a
/// later layer (color, abilities, P/T) is rejected.
fn layer4_gate(condition: &Cond) -> Result<bool, String> {
    fn counted(atom: &Atom) -> bool {
        match atom {
            Atom::Type { .. }
            | Atom::NotType { .. }
            | Atom::AnyType { .. }
            | Atom::Subtype { .. }
            | Atom::NotSubtype { .. }
            | Atom::Legendary
            | Atom::NotLegendary
            | Atom::Basic
            | Atom::NotBasic
            | Atom::ManaCostX {}
            // CR 613.1a: a name is settled in layer 1.
            | Atom::Named { .. }
            | Atom::NotNamed { .. }
            | Atom::Token
            | Atom::NotToken => true,
            Atom::ControlledBy { player } => player_is_bound(player),
            _ => false,
        }
    }
    Ok(match condition {
        Cond::Compare { left, right, .. } => {
            let mut counts = false;
            for amount in [left, right] {
                match amount {
                    Amount::Fixed { .. } => {}
                    Amount::Count {
                        set:
                            SetExpr::Matching {
                                zone: ZoneExpr::Battlefield,
                                filter,
                            },
                    } => {
                        if !filter.0.iter().all(counted) {
                            return Err("cell:static:condition:higher_layer_read".into());
                        }
                        counts = true;
                    }
                    _ => return Ok(false),
                }
            }
            counts
        }
        Cond::Not { condition } => layer4_gate(condition)?,
        // At least one part counts; the others read nothing layered.
        Cond::All { conditions } => {
            let (mut all, mut counts) = (true, false);
            for c in conditions {
                let gate = layer4_gate(c)?;
                counts |= gate;
                all &= gate || layer_free_condition(c);
            }
            all && counts
        }
        _ => false,
    })
}

/// Scopes for type replacement and ability removal. The interpreter orders
/// layer-4 effects by dependency (CR 613.8), so a filter may read card types
/// and the noun of an Aura or Equipment; a filtered scope reaching other
/// permanents reads only what entering permanents show before any layer
/// (CR 614.12): card types, supertypes, token status and control.
fn replacement_scope_valid(scope: &Scope, d: &crate::Definition, changes: &[Change]) -> bool {
    fn entry_stable(filter: &Pred) -> bool {
        filter.0.iter().all(|atom| match atom {
            Atom::Type { .. }
            | Atom::NotType { .. }
            | Atom::Legendary
            | Atom::NotLegendary
            | Atom::Basic
            | Atom::NotBasic
            | Atom::ManaCostX {}
            // CR 614.12: a name is a copiable value an entering
            // permanent shows, like its card types.
            | Atom::Named { .. }
            | Atom::NotNamed { .. }
            | Atom::Token
            | Atom::NotToken => true,
            Atom::ControlledBy { player } => player_is_bound(player),
            Atom::IsNot { object } => *object == Ref::Source,
            _ => false,
        })
    }
    if let Some(rest) = scope.attachment() {
        return host_bound(scope, d)
            && rest.len() <= 1
            && rest.iter().all(|a| matches!(a, Atom::Type { .. }));
    }
    match scope {
        Scope::Source => !changes.iter().any(|c| removes(c, Layer::Ability)),
        // CR 305.7: Blood Moon's "nonbasic lands"; a removal reads layer 5.
        // An entering permanent's controller is not yet bound (CR 614.12),
        // so a scope that removes its abilities reads no control.
        Scope::Matching { filter, .. } => {
            entry_stable(filter)
                && (!changes.iter().any(|c| {
                    matches!(
                        c,
                        Change::RemoveAllAbilities
                            | Change::Subtypes {
                                op: ChangeOp::Set,
                                family: SubtypeFamily::Land,
                                ..
                            }
                    )
                }) || !filter
                    .0
                    .iter()
                    .any(|a| matches!(a, Atom::ControlledBy { .. })))
                && changes.iter().all(|c| {
                    c.layer() != Layer::Type
                        || (matches!(
                            c,
                            Change::Subtypes {
                                op: ChangeOp::Set,
                                family: SubtypeFamily::Land,
                                ..
                            }
                        ) && filter.0.iter().all(|a| {
                            matches!(
                                a,
                                Atom::Type {
                                    kind: CardKind::Land
                                } | Atom::Basic
                                    | Atom::NotBasic
                                    | Atom::ManaCostX {}
                                    | Atom::ControlledBy { .. }
                            )
                        }))
                })
        }
    }
}

/// CR 113.10, 205.1a: whether a change takes types or abilities away.
fn removes(change: &Change, in_layer: Layer) -> bool {
    change.takes_away() && change.layer() == in_layer
}

pub(super) fn validate_continuous(
    functioning_zone: crate::FunctioningZone,
    affects: &Scope,
    changes: &[Change],
    condition: Option<&Cond>,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> Result<(), String> {
    let invalid = |reason| Err(format!("cell:static:{reason}"));
    if counts_all_counter_kinds(None, condition) {
        return invalid("all-kinds-counter-count");
    }
    let Some(first_layer) = changes.iter().map(Change::layer).min() else {
        return invalid("empty-continuous");
    };
    let to = Holders::of_static(functioning_zone, affects, condition, definition);
    let admitted = changes.iter().all(|change| change.admitted(changes, &to));
    // CR 303.4m, 613.1b: "You control enchanted …" reaches whatever the Aura
    // is attached to: the type noun repeats the enchant restriction, which
    // the CR 303.4c/704.5m state-based action enforces, not a filter.
    if first_layer == Layer::Control {
        let aura = on_battlefield
            && (definition.characteristics.subtypes.iter()).any(|s| s == "Aura")
            && affects
                .attachment()
                .is_some_and(|f| f.iter().all(|a| matches!(a, Atom::Type { .. })));
        return if aura && admitted {
            Ok(())
        } else {
            invalid("continuous-change")
        };
    }
    let replaces = changes.iter().any(|c| removes(c, Layer::Type));
    let removes = changes.iter().any(|c| removes(c, Layer::Ability));
    let scope_ok = if replaces || removes {
        replacement_scope_valid(affects, definition, changes)
    } else {
        scope_valid(
            affects,
            definition,
            if changes.iter().any(|change| {
                matches!(
                    change,
                    Change::Subtypes {
                        op: ChangeOp::Add,
                        family: SubtypeFamily::Creature,
                        ..
                    }
                )
            }) && affects
                .filter()
                .is_some_and(|f| only_stable_creature_filter(&f))
            {
                Layer::Color
            } else {
                first_layer
            },
        )
    };
    // CR 613.8: a layer-4 condition may read only what no layer
    // changes (devotion reads mana costs and control), or count
    // permanents by what layer 4 itself settles (`layer4_gate`).
    let gate = match condition {
        Some(c) if first_layer == Layer::Type && !removes => layer4_gate(c)?,
        _ => false,
    };
    let condition_ok = |c: &Cond| {
        condition_supported(c)
            && if first_layer <= Layer::Type {
                gate || replaces && !removes && *affects == Scope::Source && layer_free_condition(c)
            } else {
                !removes
            }
    };
    let from_graveyard = functioning_zone == crate::FunctioningZone::Graveyard
        && graveyard_grant(affects, condition);
    if !(on_battlefield || from_graveyard)
        || !scope_ok
        || condition.is_some_and(|c| !condition_ok(c))
    {
        return invalid("continuous-scope");
    }
    // CR 109.2a-b, 611.3a: a scope reaching spells or cards off the
    // battlefield. Its changes are idempotent, so an object matched by two
    // members of one printed group is changed once (CR 613.1d).
    if to.holder == Holder::Elsewhere
        && !(matches!(
            affects.zone(),
            Some(ZoneExpr::Stack | ZoneExpr::NotBattlefield)
        ) && condition.is_none()
            && affects.member().is_none())
    {
        return invalid("continuous-zone");
    }
    // CR 611.3a, 613.1: "its mana value" reads each recipient as
    // the change applies to it. Mana value is copiable (CR 202.3,
    // 707.2, 708.2): only layer 1 changes it, and a layer-7 read
    // sees the result of every layer-1 effect (CR 613.8a), so it
    // depends on no other effect. Only additive modifications may
    // also read counters on the recipient (CR 122.1, 613.4c).
    if affects.member().is_some()
        && !changes.iter().any(|change| match change {
            Change::PowerToughness { power, toughness } => {
                modifier_member(affects, power) || modifier_member(affects, toughness)
            }
            Change::SetPowerToughness { power, toughness } => [power, toughness]
                .into_iter()
                .flatten()
                .any(|n| member_read(affects, n)),
            _ => false,
        })
    {
        return invalid("member-unread");
    }
    if !admitted {
        return invalid("continuous-change");
    }
    Ok(())
}

pub(in crate::kir) fn member_read(affects: &Scope, amount: &Amount) -> bool {
    affects.member().is_some_and(|id| {
        *amount
            == Amount::StatOf {
                object: Ref::BoundVar { id },
                stat: Stat::ManaValue,
            }
    })
}

pub(in crate::kir) fn modifier_member(affects: &Scope, amount: &Amount) -> bool {
    member_read(affects, amount)
        || matches!(pt_operand(amount),
            Amount::CountersOn { object: Ref::BoundVar { id }, counter: Some(kind) }
            if Some(*id) == affects.member() && *kind != CounterKind::Loyalty)
}

pub(super) fn validate_define_power_toughness(
    functioning_zone: crate::FunctioningZone,
    power: &Option<Amount>,
    toughness: &Option<Amount>,
    definition: &crate::Definition,
) -> Result<(), String> {
    let c = &definition.characteristics;
    let defines = |amount: &Option<Amount>, printed: &Option<Quantity>| {
        amount
            .as_ref()
            .is_none_or(|amount| printed.is_some() && cda_amount(amount))
    };
    // Each stat has at most one definition, possibly printed on
    // separate lines.
    let definitions = |power_stat: bool| {
        definition
            .static_abilities
            .iter()
            .filter(|a| match &a.effect {
                StaticEffect::DefinePowerToughness { power, toughness } => {
                    if power_stat { power } else { toughness }.is_some()
                }
                _ => false,
            })
            .count()
    };
    if functioning_zone == crate::FunctioningZone::Any
        && c.has_type(CardKind::Creature)
        && (power.is_some() || toughness.is_some())
        && defines(power, &c.power)
        && defines(toughness, &c.toughness)
        && definitions(true) <= 1
        && definitions(false) <= 1
    {
        Ok(())
    } else {
        Err("cell:static:characteristic-power-toughness".into())
    }
}
