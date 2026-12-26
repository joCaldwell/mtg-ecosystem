use super::super::lasting::{Holder, Holders};
use super::*;

/// CR 613.8, 614.12: what an effect that takes types or abilities away
/// reaches. It also reaches a permanent that is about to enter, so it asks
/// only what such a permanent shows.
fn removal_scope(scope: &Scope, d: &crate::Definition, changes: &[Change]) -> bool {
    if let Some(rest) = scope.attachment() {
        return host_bound(scope, d)
            && rest.len() <= 1
            && rest.iter().all(|a| matches!(a, Atom::Type { .. }));
    }
    let Scope::Matching { filter, .. } = scope else {
        return !changes.iter().any(|c| removes(c, Layer::Ability));
    };
    // CR 305.7: Blood Moon's "nonbasic lands"; a removal reads layer 5.
    // An entering permanent's controller is not yet bound (CR 614.12),
    // so a scope that removes its abilities reads no control.
    let silences = changes.iter().any(|c| {
        matches!(
            c,
            Change::RemoveAllAbilities
                | Change::Subtypes {
                    op: ChangeOp::Set,
                    family: SubtypeFamily::Land,
                    ..
                }
        )
    });
    let site = Site {
        entering: true,
        ..Site::permanents(Moment::InLayer4)
    };
    scope_answered(scope, d, site)
        && !(silences && (filter.0.iter()).any(|a| matches!(a, Atom::ControlledBy { .. })))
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
            && definition.becomes_aura()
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
    if functioning_zone == crate::FunctioningZone::Exile {
        return if admitted
            && affects == &Scope::encoded_host()
            && condition.is_none()
            && matches!(
                definition.characteristics.kind,
                CardKind::Instant | CardKind::Sorcery
            )
            && matches!(
                changes,
                [Change::GrantAbility {
                    ability: GrantedAbility::Triggered(_)
                }]
            ) {
            Ok(())
        } else {
            invalid("exile-grant")
        };
    }
    let scope_ok = if matches!(affects,Scope::Matching {zone:ZoneExpr::Battlefield,filter,member:None}
        if matches!(filter.0.as_slice(),[Atom::Type {kind:CardKind::Creature}, Atom::Related {kind:crate::kir::LinkKind::Paired,ends:crate::kir::Ends::Both,source:Some(Ref::Source)}]))
    {
        on_battlefield && first_layer >= Layer::Ability && !removes
    } else if replaces || removes {
        removal_scope(affects, definition, changes)
    } else {
        // CR 613.8b: quotes given by keyword wait for every other ability
        // change, and change no keyword themselves.
        let quotes =
            |c: &Change| c.layer() != Layer::Ability || matches!(c, Change::GrantAbility { .. });
        let moment = match first_layer {
            Layer::Ability if changes.iter().all(quotes) => Moment::AfterAbilities,
            first => Moment::of_effect(first),
        };
        scope_told(affects, definition, moment)
    };
    if condition.is_some_and(|c| {
        c.any_cond(&mut |c| {
            matches!(c, Cond::Compare { left: Amount::History { query }, .. }
                if query.paid_options().is_some_and(|paid| !definition.declares_paid(paid)))
        })
    }) {
        return invalid("undeclared_cost_condition");
    }
    // CR 613.6, 613.8: read as the first layer begins; in layer 4, again
    // after each other effect, so what it counts makes the effect wait.
    let condition_ok =
        |c: &Cond| !removes && condition_supported(c, Moment::of_effect(first_layer));
    let from_graveyard = functioning_zone == crate::FunctioningZone::Graveyard
        && reached_from_graveyard(affects, condition);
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
                [power, toughness].into_iter().any(|amount| {
                    amount.any_ask(|ask| {
                    matches!(ask, Ask::Thing { object: Ref::BoundVar { id }, .. }
                            if Some(*id) == affects.member())
                        || matches!(ask, Ask::Things { set: SetExpr::Matching { filter, .. }, .. }
                        if filter.any_object(&|object| {
                            matches!(object, Ref::BoundVar { id } if Some(*id) == affects.member())
                        }))
                })
                })
            }
            Change::SetPowerToughness { power, toughness } => [power, toughness]
                .into_iter()
                .flatten()
                .any(|n| member_mana_value(affects, n)),
            _ => false,
        })
    {
        return invalid("member-unread");
    }
    if !admitted {
        // A quote says what it can't be given for.
        for change in changes {
            if let Change::GrantAbility { ability } = change {
                super::super::given::given(ability, &to)?;
            }
        }
        return invalid("continuous-change");
    }
    Ok(())
}

pub(super) fn validate_define_power_toughness(
    functioning_zone: crate::FunctioningZone,
    power: &Option<Amount>,
    toughness: &Option<Amount>,
    definition: &crate::Definition,
) -> Result<(), String> {
    let c = &definition.characteristics;
    let defines = |amount: &Option<Amount>, printed: &Option<Quantity>| {
        amount.as_ref().is_none_or(|amount| {
            printed.is_some() && Counting::defining(Some(definition)).supplies(amount)
        })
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

/// CR 113.6b, 611.3, 613.1f: the owner binds "you". Only read
/// battlefield facts settled before the ability layer.
fn reached_from_graveyard(affects: &Scope, condition: Option<&Cond>) -> bool {
    fn guard(c: &Cond) -> bool {
        match c {
            Cond::All { conditions } => !conditions.is_empty() && conditions.iter().all(guard),
            Cond::Exists {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
            } => Site::permanents(Moment::Below(Layer::Color)).answers(filter),
            _ => false,
        }
    }
    matches!(affects, Scope::Matching { zone: ZoneExpr::Battlefield, member: None, filter }
        if Site::permanents(Moment::Below(Layer::Ability)).answers(filter)
            && filter.0.contains(&Atom::ControlledBy { player: PlayerExpr::static_controller() }))
        && condition.is_none_or(guard)
        // CR 702.178b: a max speed ability of the card there.
        || *affects == Scope::Source && matches!(condition, Some(Cond::CompletedDungeon{..} | Cond::Marked { .. }))
}
