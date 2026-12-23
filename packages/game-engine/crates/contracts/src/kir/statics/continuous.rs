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
fn only_stable_creature_filter(filter: &Pred) -> bool {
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

/// CR 205.1a, 305.7: a layer-4 change that replaces or removes types.
fn type_replacement(change: &Change) -> bool {
    matches!(
        change,
        Change::SetCardTypes { .. }
            | Change::RemoveCardTypes { .. }
            | Change::Subtypes {
                op: ChangeOp::Set,
                ..
            }
    )
}

/// CR 113.10, 613.1f: a layer-6 change that removes or forbids abilities.
fn ability_removal(change: &Change) -> bool {
    matches!(
        change,
        Change::RemoveAllAbilities { .. }
            | Change::RemoveKeywords { .. }
            | Change::ForbidKeywords { .. }
    )
}

fn distinct<T: PartialEq>(items: &[T]) -> bool {
    !items.is_empty()
        && items
            .iter()
            .enumerate()
            .all(|(i, item)| !items[..i].contains(item))
}

/// CR 205.1a: the permanent card types an effect can set, in canonical
/// order. Instants and sorceries keep their type and are not admitted.
fn replacement_kinds(kinds: &[CardKind]) -> bool {
    distinct(kinds)
        && kinds.windows(2).all(|k| k[0] < k[1])
        && kinds.iter().all(|k| {
            matches!(
                k,
                CardKind::Land | CardKind::Creature | CardKind::Artifact | CardKind::Enchantment
            )
        })
}

/// CR 113.10b: removable keywords. Flash never functions on the battlefield
/// and printed protection from everything is read from the card.
fn removable_keywords(keywords: &[KeywordAbility]) -> bool {
    distinct(keywords)
        && keywords.iter().all(|k| {
            !matches!(
                k,
                KeywordAbility::Flash
                    | KeywordAbility::ProtectionFromEverything
                    | KeywordAbility::Decayed
                    | KeywordAbility::Flanking
            )
        })
}

fn filter_requires(scope: &Scope, kind: CardKind) -> bool {
    scope
        .filter()
        .is_some_and(|f| f.0.contains(&Atom::Type { kind }))
}

/// CR 613.8: conditions on a layer-4 change read nothing any layer changes.
fn layer_free_condition(condition: &Cond) -> bool {
    match condition {
        Cond::Compare { left, right, .. } => [left, right].iter().all(|a| match a {
            Amount::Fixed { .. } | Amount::Devotion { .. } => true,
            // CR 122.1, 607.2i: the source's own counters and what was
            // paid for it are no characteristics.
            Amount::CountersOn { object, .. } => *object == Ref::Source,
            Amount::History { query } => query.paid_options().is_some(),
            _ => false,
        }),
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
        Scope::Source => !changes.iter().any(ability_removal),
        // CR 305.7: Blood Moon's "nonbasic lands"; a removal reads layer 5.
        // An entering permanent's controller is not yet bound (CR 614.12),
        // so a scope that removes its abilities reads no control.
        Scope::Matching { filter, .. } => {
            entry_stable(filter)
                && (!changes.iter().any(|c| {
                    matches!(
                        c,
                        Change::RemoveAllAbilities { .. }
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

/// CR 208.3a, 308.2: a subtype grant or modifier can include kindred
/// permanents. Power and toughness apply only while they are creatures.
fn creature_type_scope(scope: &Scope, d: &crate::Definition) -> bool {
    match scope {
        Scope::Source => d.characteristics.can_have_creature_types(),
        Scope::Matching { .. } => scope.filter().is_some_and(|f| f.creature_filter(true)),
    }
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
    // CR 303.4, 613.1b: "You control enchanted …" is an Aura's
    // whole layer-2 effect. Its recipient is whatever the Aura
    // is attached to (CR 303.4m); the type noun repeats the
    // enchant restriction, which the CR 303.4c/704.5m
    // state-based action enforces, not a filter. "You" is the Aura's
    // controller as layer 2 orders it (CR 613.8a). A control
    // change with a later-layer part or a condition is rejected.
    if first_layer == Layer::Control {
        return match (changes, affects.attachment(), condition) {
            ([Change::Controller { player }], Some(filter), None)
                if on_battlefield
                    && *player == PlayerExpr::static_controller()
                    && definition.becomes_aura()
                    && filter.iter().all(|atom| matches!(atom, Atom::Type { .. })) =>
            {
                Ok(())
            }
            _ => invalid("continuous-change"),
        };
    }
    let replaces = changes.iter().any(type_replacement);
    let removes = changes.iter().any(ability_removal);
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
    if condition.is_some_and(|c| {
        c.any_cond(&mut |c| {
            matches!(c, Cond::Compare { left: Amount::History { query }, .. }
                if query.paid_options().is_some_and(|paid| !definition.declares_paid(paid)))
        })
    }) {
        return invalid("undeclared_cost_condition");
    }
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
        && graveyard_grant(affects, changes, condition);
    if !(on_battlefield || from_graveyard)
        || !scope_ok
        || condition.is_some_and(|c| !condition_ok(c))
    {
        return invalid("continuous-scope");
    }
    // CR 109.2a-b, 611.3a: a scope reaching spells or cards off the
    // battlefield is admitted for layer-4 and layer-5 changes the
    // off-battlefield readers apply (no Land: land play reads printed
    // types). They
    // are idempotent, so an object matched by two members of one
    // printed group is changed once (CR 613.1d).
    if affects.zone().is_some_and(|zone| !zone.is_battlefield())
        && !(matches!(
            affects.zone(),
            Some(ZoneExpr::Stack | ZoneExpr::NotBattlefield)
        ) && condition.is_none()
            && affects.member().is_none()
            && affects.attachment().is_none()
            && changes.iter().all(|change| {
                matches!(
                    change,
                    Change::AddTypes { kinds } if !kinds.contains(&CardKind::Land)
                ) || matches!(
                    change,
                    Change::AllCreatureTypes
                        | Change::Colors { .. }
                        | Change::Subtypes {
                            op: ChangeOp::Add,
                            ..
                        }
                )
            }))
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
    for change in changes {
        if !continuous_change_supported(change, affects, changes, condition, definition, replaces) {
            return invalid("continuous-change");
        }
    }
    Ok(())
}

fn member_read(affects: &Scope, amount: &Amount) -> bool {
    affects.member().is_some_and(|id| {
        *amount
            == Amount::StatOf {
                object: Ref::BoundVar { id },
                stat: Stat::ManaValue,
            }
    })
}

fn modifier_member(affects: &Scope, amount: &Amount) -> bool {
    member_read(affects, amount)
        || matches!(pt_operand(amount),
            Amount::CountersOn { object: Ref::BoundVar { id }, counter: Some(kind) }
            if Some(*id) == affects.member() && *kind != CounterKind::Loyalty)
}

fn continuous_change_supported(
    change: &Change,
    affects: &Scope,
    changes: &[Change],
    condition: Option<&Cond>,
    definition: &crate::Definition,
    replaces: bool,
) -> bool {
    let kind = definition.characteristics.kind;
    // CR 208.3, 613.6: an effect that makes its recipients
    // creatures in layer 4 sets both base P/T in 7b, for the
    // same recipients.
    let animates = changes
        .iter()
        .any(|c| matches!(c, Change::AddTypes { kinds } if kinds.contains(&CardKind::Creature)));
    let sets_base = changes.iter().any(|c| {
        matches!(
            c,
            Change::SetPowerToughness {
                power: Some(_),
                toughness: Some(_)
            }
        )
    });
    match change {
        // CR 613.4c, 613.8a: live opponents and counters
        // on objects are independent of layer-7 results.
        Change::PowerToughness { power, toughness } => {
            creature_type_scope(affects, definition)
                && [power, toughness].into_iter().all(|n| {
                    n.as_fixed().is_some() || pt_modifier_amount(n) || modifier_member(affects, n)
                })
        }
        Change::SetPowerToughness {
            power: Some(power),
            toughness: Some(toughness),
        } => {
            (creature_type_scope(affects, definition) || animates)
                && [power, toughness]
                    .into_iter()
                    .all(|n| n.as_fixed().is_some() || member_read(affects, n))
        }
        Change::SetPowerToughness { .. } => false,
        // CR 702.16a, 903.4f: live protection is read in layer 6.
        Change::ColorProtection {
            colors: ColorsValue::OutsideCommanderIdentity {},
        } => creature_type_scope(affects, definition),
        Change::ColorProtection {
            colors: ColorsValue::Listed { colors },
        } => colors_within(colors, 1, 5) && creature_type_scope(affects, definition),
        Change::ColorProtection { .. } => false,
        Change::QualityProtection { qualities } => {
            Pred::valid_protection(qualities) && creature_type_scope(affects, definition)
        }
        Change::AddKeywords { keywords } => {
            !keywords.is_empty()
                && keywords.iter().all(|k| {
                    match k {
                        _ if k.is_color_protection() => false,
                        // CR 702.11, 702.12, 702.18: these work on
                        // noncreature permanents as well.
                        KeywordAbility::Ascend
                        | KeywordAbility::Hexproof
                        | KeywordAbility::Indestructible
                        | KeywordAbility::Shroud => true,
                        KeywordAbility::Flash
                        | KeywordAbility::ProtectionFromEverything
                        | KeywordAbility::Decayed
                        | KeywordAbility::Flanking => false,
                        _ => creature_type_scope(affects, definition),
                    }
                })
        }
        Change::GrantAbility {
            ability: GrantedAbility::Mana(ability),
        } => granted_mana_supported(affects, condition, ability),
        Change::GrantAbility {
            ability: GrantedAbility::Activated(ability),
        } => granted_activated_supported(affects, ability),
        Change::GrantAbility {
            ability: GrantedAbility::Triggered(ability),
        } => granted_triggered_supported(condition, ability),
        Change::AbilitiesOf { of } => {
            condition.is_none() && borrowed_abilities_supported(affects, of, definition)
        }
        Change::Controller { .. } | Change::Copy { .. } | Change::SwitchPowerToughness => false,
        Change::RemoveKeywords { keywords } | Change::ForbidKeywords { keywords } => {
            removable_keywords(keywords) && creature_type_scope(affects, definition)
        }
        Change::RemoveAllAbilities { except_own_grants } => {
            let grants = changes
                .iter()
                .any(|c| c.grants_unquoted() || c.grants_ability());
            *except_own_grants == grants
        }
        Change::SetCardTypes { kinds } => {
            let creature = kinds.contains(&CardKind::Creature);
            replacement_kinds(kinds)
                && !affects.is_set()
                && (!creature
                    || filter_requires(affects, CardKind::Creature)
                    || changes
                        .iter()
                        .any(|c| matches!(c, Change::SetPowerToughness { .. })))
        }
        Change::RemoveCardTypes { kinds } => {
            *kinds == [CardKind::Creature]
                && *affects == Scope::Source
                && kind == CardKind::Creature
                && changes.len() == 1
        }
        Change::Subtypes {
            op: ChangeOp::Set,
            family: SubtypeFamily::Creature,
            subtypes,
        } => {
            distinct(subtypes)
                && subtypes.iter().all(|s| is_creature_subtype(s))
                && !affects.is_set()
                && (creature_type_scope(affects, definition)
                    || changes.iter().any(|c| {
                        matches!(c, Change::SetCardTypes { kinds }
                            if kinds.contains(&CardKind::Creature))
                    }))
        }
        Change::Subtypes {
            op: ChangeOp::Set,
            family: SubtypeFamily::Land,
            subtypes,
        } => {
            distinct(subtypes)
                && subtypes.iter().all(|s| super::super::is_basic_land_type(s))
                && (filter_requires(affects, CardKind::Land)
                    || changes.iter().any(|c| {
                        matches!(c, Change::SetCardTypes { kinds }
                            if kinds.contains(&CardKind::Land))
                    }))
        }
        Change::Colors { colors, .. } => match colors {
            ColorsValue::Listed { colors } => colors.iter().all(|color| *color != Color::C),
            // CR 607.2d, 613.8a: the source's linked entry
            // color, which no layer changes.
            ColorsValue::SourceChosen {} => entry_choice(definition, true),
            ColorsValue::Chosen { .. } | ColorsValue::OutsideCommanderIdentity {} => false,
        },
        Change::Subtypes {
            op: ChangeOp::Add,
            family: SubtypeFamily::Creature,
            subtypes,
        } => {
            !replaces
                && creature_type_scope(affects, definition)
                && affects
                    .filter()
                    .is_none_or(|f| only_stable_creature_filter(&f))
                && !subtypes.is_empty()
                && subtypes.iter().all(|s| is_creature_subtype(s))
                && changes.iter().filter(|c| c.layer() == Layer::Type).count() == 1
        }
        // CR 205.1b, 205.3d, 305.6: "in addition to its other
        // land types" on lands; a basic land type brings its
        // intrinsic mana ability.
        Change::Subtypes {
            op: ChangeOp::Add,
            family: SubtypeFamily::Land,
            subtypes,
        } => {
            !replaces
                && distinct(subtypes)
                && !subtypes.is_empty()
                && subtypes.iter().all(|s| is_land_subtype(s))
                && filter_requires(affects, CardKind::Land)
        }
        // CR 205.1b: a static adds card types, keeping every
        // other type; a creature gets its base P/T from the
        // same effect.
        Change::AddSupertype { .. } => false,
        Change::AddTypes { kinds } => {
            !replaces
                && !kinds.is_empty()
                && kinds.iter().all(|k| match k {
                    CardKind::Artifact | CardKind::Enchantment => true,
                    CardKind::Creature => sets_base,
                    _ => false,
                })
        }
        // CR 205.3d, 205.3m: every creature type counts only
        // while the recipient is a creature, so the change
        // needs no type filter and its scope reads nothing a
        // layer-4 effect changes beyond the card types the
        // layer-4 resolver re-tests (CR 613.8a), as for
        // `AddTypes`.
        Change::AllCreatureTypes => {
            !replaces
                && changes.len() == 1
                && match affects {
                    Scope::Source => kind == CardKind::Creature,
                    Scope::Matching { .. } => affects.attachment().is_none_or(<[Atom]>::is_empty),
                }
        }
    }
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
