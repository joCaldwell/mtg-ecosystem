use super::*;

/// CR 601.2c, 608.2b: the permanent criteria of a target. `types` lists
/// alternatives, whereas `ObjectFilter.types` requires every type.
/// A printed conjunction keeps one type in the list and adds predicate
/// atoms for the rest (CR 205.2b). Every other term becomes a
/// predicate conjunct, rechecked with the rest at resolution (CR 608.2b).
/// "Another" (CR 109.2, 201.5) excludes the targeting source; admission
/// limits it to a permanent's ability with one target occurrence.
pub(crate) fn lower_target_filter(
    filter: &ast::ObjectFilter,
    reads: &TargetReads<'_>,
) -> Result<(TargetDomain, PermanentFilter), Failure> {
    let &TargetReads {
        controller,
        context,
        announced,
        ..
    } = reads;
    // Check a shared qualifier before projecting any field onto the permanent arm.
    cross_zone_arms(filter)?;
    const TERMS: [&str; 33] = [
        "attacking",
        "chosen_type",
        "commander",
        "other_than",
        "own",
        "zone",
        "cls",
        "name",
        "not_name",
        "types",
        "all_of",
        "any_of",
        "non_types",
        "supertypes",
        "non_supertypes",
        "subtypes",
        "non_subtypes",
        "colors",
        "non_colors",
        "colorless",
        "monocolored",
        "multicolored",
        "control",
        "controlled_by",
        "status",
        "non_token",
        "with_ability",
        "without_ability",
        "properties",
        "other",
        "counter_constraints",
        "combat_history",
        "zone_change_history",
    ];
    if let Some(field) = present_fields(filter)
        .into_iter()
        .find(|field| !TERMS.contains(field))
    {
        return Err(operand("target_filter", field));
    }
    if filter
        .zone
        .as_deref()
        .is_some_and(|zone| !battlefield(zone))
    {
        return Err(operand("target_filter", "zone"));
    }
    let mut atoms = vec![];
    let mut types = vec![];
    // CR 205.2b: "artifact creature" requires both types. The alternative
    // list keeps one of them (creature when printed) and the rest conjoin.
    let mut conjoined = vec![];
    if filter.types.is_some() {
        let printed = listed(&filter.types, "types")?;
        let mut kinds = printed
            .iter()
            .map(|kind| card_kind(kind, "target_filter"))
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(first) = kinds.iter().position(|k| *k == CardKind::Creature) {
            kinds.swap(0, first);
        }
        let mut kinds = kinds.into_iter();
        types.extend(kinds.next());
        conjoined.extend(kinds.map(|kind| Atom::Type { kind }));
    }
    if !conjoined.is_empty() && filter.all_of.is_some() {
        return Err(operand("target_filter", "types:conjunction"));
    }
    atoms.append(&mut conjoined);
    if let Some(all_of) = &filter.all_of {
        target_alternative_groups(all_of, &mut types, &mut atoms, 0, announced)?;
    }
    if let Some(alternatives) = &filter.any_of {
        lower_target_alternatives(alternatives, &mut types, &mut atoms, announced)?;
    }
    let token = match &filter.cls {
        None => false,
        Some(ast::ObjectFilterCls::Permanent) => false,
        Some(ast::ObjectFilterCls::Token) => true,
        Some(other) => return Err(operand("target_filter", format!("cls:{}", variant(other)))),
    };
    let non_types = filter
        .non_types
        .iter()
        .flatten()
        .map(|kind| card_kind(kind, "target_filter"))
        .collect::<Result<_, _>>()?;
    let non_colors = filter.non_colors.iter().flatten().map(color).collect();
    // CR 109.5, 601.2c, 608.2b: the invocation's controller supplies "you"
    // both when announcing a target and when rechecking it.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    let (domain, opponent, bound) = match (&filter.control, &filter.controlled_by) {
        (None, None) => (TargetDomain::BattlefieldPermanent, false, None),
        (Some(ast::ObjectFilterControl::Opponent | ast::ObjectFilterControl::NotYou), None) => {
            (TargetDomain::BattlefieldPermanent, true, None)
        }
        (Some(ast::ObjectFilterControl::You), None) => {
            (TargetDomain::ControlledBattlefieldPermanent, false, None)
        }
        // CR 603.3d, 608.2b: a player the trigger's event bound is frozen
        // with the binding, so announcement and the resolution recheck
        // read the same player. Other bound players stay refused.
        (Some(ast::ObjectFilterControl::ThatPlayer), None) | (None, Some(_)) => {
            let unbound = if filter.control.is_some() {
                "control:that_player"
            } else {
                "controlled_by"
            };
            let player = controller.ok_or_else(|| operand("target_filter", unbound))?;
            let kind = match player {
                PlayerExpr::Is { who } => variant(who),
                other => variant(other),
            };
            // CR 601.2c: a per-player pick's own player is admitted too.
            let pick = matches!(
                player,
                PlayerExpr::Is {
                    who: Ref::PickPlayer
                }
            );
            if !player.is_event_player() && !pick {
                return Err(operand("target_filter", format!("controller:{kind}")));
            }
            let bound = Atom::ControlledBy {
                player: player.clone(),
            };
            (TargetDomain::BattlefieldPermanent, false, Some(bound))
        }
        (Some(other), _) => {
            return Err(operand(
                "target_filter",
                format!("control:{}", variant(other)),
            ));
        }
    };
    let mut tapped = false;
    for status in listed(&filter.status, "status")? {
        match status_atom(status)? {
            Atom::Tapped => tapped = true,
            atom => atoms.push(atom),
        }
    }
    if let Some(defenders) = &filter.attacking {
        atoms.push(Atom::Attacking {
            defender: Some(attacked_player(defenders, &PlayerExpr::you(context))?),
        });
    }
    let mut properties = target_properties(filter, announced, &reads.measured)?;
    // Stat bounds keep their place at the front of the predicate.
    properties.append(&mut atoms);
    let mut atoms = properties;
    target_characteristic_atoms(filter, &mut atoms)?;
    atoms.extend(name_atoms(filter, "target_filter")?);
    lower_color_cardinality(filter, &mut atoms)?;
    lower_counter_constraints(filter, "target_filter", &mut atoms)?;
    if let Some(history) = &filter.combat_history {
        atoms.push(combat_history(history, "target_filter")?);
    }
    if let Some(history) = &filter.zone_change_history {
        atoms.push(zone_change_history(history, None, "target_filter")?);
    }
    if token {
        atoms.push(Atom::Token);
    }
    if let Some(chosen) = &filter.chosen_type {
        let linked = !crate::references::in_quoted();
        atoms.push(chosen_type_atom(chosen.kind.is_some(), false, linked)?);
    }
    // CR 108.3, 903.3d: ownership and the commander designation are each
    // independent of control. "Target commander" is any player's.
    match filter.own {
        None => {}
        Some(ast::ObjectFilterOwn::You) => atoms.push(Atom::OwnedBy {
            player: PlayerExpr::you(context),
        }),
        Some(ast::ObjectFilterOwn::NotYou) => atoms.push(Atom::OwnedBy {
            player: PlayerExpr::opponents(context),
        }),
        Some(owner) => {
            return Err(operand("target_filter", format!("own:{}", owner.as_str())));
        }
    }
    if filter.commander.is_some() {
        atoms.push(Atom::CommanderOf {
            player: PlayerExpr::EachPlayer,
        });
    }
    atoms.extend(bound);
    let other = match filter.other_than.as_deref() {
        None => excluded_object(filter)?,
        Some(_) if excludes_this(filter) => Some(kir::Ref::Source),
        // CR 303.4, 301.5: "other than enchanted creature".
        Some(ast::ObjectFilterOtherThan::ObjectRef(what))
            if crate::references::names_attached_host(what) =>
        {
            Some(kir::Ref::AttachedTo)
        }
        Some(_) => return Err(operand("target_filter", "other_than")),
    };
    atoms.extend(other.map(|object| Atom::IsNot { object }));
    // CR 115.4: an untyped "another target" is a damage recipient.
    // CR 109.2, 903.3d: an untyped "commander" is a permanent.
    if types.is_empty()
        && filter.commander.is_none()
        && filter.cls.is_none()
        && filter.subtypes.is_none()
        && filter.all_of.is_none()
        && filter.any_of.is_none()
    {
        return Err(operand("target_filter", "untyped"));
    }
    Ok((
        domain,
        PermanentFilter {
            power: None,
            predicate: (!atoms.is_empty()).then_some(Pred(atoms)),
            types,
            non_types,
            non_colors,
            opponent,
            tapped,
        },
    ))
}

/// CR 205.2b, 608.2b: the `allOf` groups of a target filter. One group of
/// single card types gives the type alternatives; every other group of
/// alternatives is one `AnyOf` conjunct. Battle cards are not admitted
/// (`Atom::permanent_card`), so beside an admitted type a battle
/// alternative names no object (CR 115.1, 310); a damage recipient that
/// names a battle rejects in `bind_printed_target` instead.
fn target_alternative_groups(
    groups: &[ast::ObjectFilter],
    types: &mut Vec<CardKind>,
    atoms: &mut Vec<Atom>,
    depth: usize,
    announced: bool,
) -> Result<(), Failure> {
    if groups.is_empty() || depth > 2 {
        return Err(operand("target_filter", "all_of:group"));
    }
    for group in groups {
        match (
            only_field(group),
            group.any_of.as_deref(),
            group.all_of.as_deref(),
        ) {
            (Some("all_of"), _, Some(inner)) => {
                target_alternative_groups(inner, types, atoms, depth + 1, announced)?
            }
            (Some("any_of"), Some(alternatives), _) => {
                lower_target_alternatives(alternatives, types, atoms, announced)?
            }
            _ => return Err(operand("target_filter", "all_of:group")),
        }
    }
    Ok(())
}

fn lower_target_alternatives(
    alternatives: &[ast::ObjectFilter],
    types: &mut Vec<CardKind>,
    atoms: &mut Vec<Atom>,
    announced: bool,
) -> Result<(), Failure> {
    if alternatives.len() < 2 {
        return Err(operand("target_filter", "any_of:arity"));
    }
    fn single_type(a: &ast::ObjectFilter) -> Option<&str> {
        match (only_field(a), a.types.as_deref()) {
            (Some("types"), Some([kind])) => Some(kind.as_str()),
            _ => None,
        }
    }
    if alternatives.iter().all(|a| single_type(a).is_some()) {
        if !types.is_empty() {
            return Err(operand("target_filter", "all_of:mixed"));
        }
        let mut kinds = vec![];
        for kind in alternatives.iter().filter_map(single_type) {
            match kind {
                "battle" => {}
                kind => kinds.push(card_kind(kind, "target_filter")?),
            }
        }
        if kinds.is_empty() {
            return Err(operand("target_filter", "all_of:unadmitted_types"));
        }
        *types = kinds;
    } else {
        atoms.push(Atom::AnyOf {
            alternatives: alternatives
                .iter()
                .map(|filter| target_alternative(filter, announced))
                .collect::<Result<_, _>>()?,
        });
    }
    Ok(())
}

/// CR 601.2c, 608.2b: the same comparison applies at choice and
/// resolution, including inside an alternative.
/// `measured` holds the caller's reading of each comparison, by position.
pub(super) fn target_properties(
    filter: &ast::ObjectFilter,
    announced: bool,
    measured: &[Option<Amount>],
) -> Result<Vec<Atom>, Failure> {
    listed(&filter.properties, "properties")?
        .iter()
        .enumerate()
        .map(|(index, property)| {
            filter_property(property, announced).or_else(|_| {
                source_stat(&property.comparison.value)
                    .or_else(|| measured.get(index).cloned().flatten())
                    .ok_or_else(|| operand("target_filter", "properties"))
                    .and_then(|value| measured_property(property, value))
            })
        })
        .collect()
}

/// One alternative inside a target filter, with its own characteristic
/// comparisons and status terms (CR 105, 205, 506.4, 509.1g).
fn target_alternative(filter: &ast::ObjectFilter, announced: bool) -> Result<Pred, Failure> {
    if let Some(field) = present_fields(filter).into_iter().find(|field| {
        !matches!(
            *field,
            "types"
                | "non_types"
                | "status"
                | "colors"
                | "subtypes"
                | "supertypes"
                | "with_ability"
                | "without_ability"
                | "combat_history"
                | "properties"
        )
    }) {
        return Err(operand("target_filter", format!("any_of:{field}")));
    }
    let mut atoms = vec![];
    for kind in listed(&filter.types, "types")? {
        atoms.push(Atom::Type {
            kind: card_kind(kind, "target_filter")?,
        });
    }
    for kind in listed(&filter.non_types, "non_types")? {
        atoms.push(Atom::NotType {
            kind: card_kind(kind, "target_filter")?,
        });
    }
    for status in listed(&filter.status, "status")? {
        atoms.push(status_atom(status)?);
    }
    atoms.extend(target_properties(filter, announced, &[])?);
    target_characteristic_atoms(filter, &mut atoms)?;
    if let Some(history) = &filter.combat_history {
        atoms.push(combat_history(history, "target_filter")?);
    }
    if atoms.is_empty() {
        return Err(operand("target_filter", "any_of:alternative"));
    }
    Ok(Pred(atoms))
}

/// CR 400.7, 603.6a, 700.4: the candidate's own move this turn. An entry
/// onto the battlefield, from anywhere, reads a battlefield candidate; a
/// move from the battlefield to a graveyard reads only a graveyard set,
/// whose printed zone is `graveyard`. One lowering for targets and sets;
/// `name` is the operand that reports a refusal.
pub(crate) fn zone_change_history(
    history: &ast::ObjectFilterZoneChangeHistory,
    graveyard: Option<&ast::ZoneRef>,
    name: &str,
) -> Result<Atom, Failure> {
    use ast::ObjectFilterZoneChangeHistoryEvent as Event;
    use kir::{
        HistoryAggregate, HistoryEvent, HistoryPlayer, HistoryQuery, HistoryWindow, HistoryZone,
    };
    let ast::ObjectFilterZoneChangeHistory {
        event,
        from,
        to,
        controller_at_move,
        during: ast::LitThisTurn::ThisTurn,
        negated,
    } = history;
    let unsupported = |why: &str| operand(name, format!("zone_change_history:{why}"));
    let route = match (event, graveyard) {
        (Event::Enters, None) => {
            if from.is_some()
                || to.as_deref().is_some_and(|zone| {
                    zone.zone != ast::Zone::Battlefield
                        || zone.position.is_some()
                        || zone.depth.is_some()
                        || zone.owner.is_some()
                })
            {
                return Err(unsupported("route"));
            }
            (HistoryZone::Any, HistoryZone::Battlefield)
        }
        // The candidate sits in its owner's graveyard (CR 404.1), so a
        // printed destination owner must be the set's own.
        (Event::Dies | Event::PutIntoZone, Some(set)) => {
            if !crate::compose::departure(history, set.owner.as_deref()) {
                return Err(unsupported("route"));
            }
            (HistoryZone::Battlefield, HistoryZone::Graveyard)
        }
        (Event::Enters, Some(_)) => return Err(unsupported("route")),
        (Event::Dies | Event::PutIntoZone, None) => return Err(unsupported("departure")),
    };
    if controller_at_move.is_some() {
        return Err(unsupported("controller_at_move"));
    }
    // "that didn't enter this turn": the same read finds no entry.
    let (cmp, value) = match negated {
        None => (kir::Cmp::AtLeast, 1),
        Some(_) => (kir::Cmp::Exactly, 0),
    };
    Ok(Atom::History {
        query: Box::new(HistoryQuery {
            window: HistoryWindow::Turn,
            event: HistoryEvent::Move {
                from: route.0,
                to: route.1,
                object: Pred::default(),
                candidate: true,
            },
            player: HistoryPlayer::Any,
            aggregate: HistoryAggregate::Exists {},
        }),
        cmp,
        value: Quantity::from(value),
    })
}

/// CR 509.1g–h, 601.2c, 608.2b: read the committed pair in either role;
/// with no counterpart, CR 400.7, 508.1, 509.1: whether the candidate itself
/// attacked or blocked this turn. One lowering for a target and a set;
/// `name` is the operand that reports a refusal.
pub(super) fn combat_history(
    history: &ast::ObjectFilterCombatHistory,
    name: &str,
) -> Result<Atom, Failure> {
    use ast::{
        ObjectFilterCombatHistory as History, PlayerFilterDamageHistoryWindowDuringDuring as During,
    };
    use kir::{
        HistoryAggregate, HistoryCombatRole, HistoryEvent, HistoryPlayer, HistoryQuery,
        HistoryWindow,
    };

    let unsupported = |why: &str| operand(name, format!("combat_history:{why}"));
    let (role, during, counterpart) = match history {
        History::Blocked(clause) => {
            let ast::ObjectFilterCombatHistoryBlocked { during, attacker } = clause.as_ref();
            (HistoryCombatRole::Blocker, *during, attacker.as_deref())
        }
        History::WasBlocked(clause) => {
            let ast::ObjectFilterCombatHistoryWasBlocked { during, blocker } = clause.as_ref();
            // A "was blocked" with no blocker reads the block, not a
            // declaration of the candidate.
            let Some(blocker) = blocker.as_deref() else {
                return Err(unsupported("unproved_block_relation"));
            };
            (HistoryCombatRole::Attacker, *during, Some(blocker))
        }
        History::Attacked(clause) => {
            let ast::ObjectFilterCombatHistoryAttacked { during, negated } = clause.as_ref();
            if negated.is_some() {
                return Err(unsupported("negated"));
            }
            (HistoryCombatRole::Attacker, *during, None)
        }
    };
    let window = match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::ThisCombat if counterpart.is_some() => HistoryWindow::Combat,
        During::ThisCombat => return Err(unsupported("this_combat")),
    };
    let declared = |counterpart| Atom::History {
        query: Box::new(HistoryQuery {
            window,
            event: HistoryEvent::CombatDeclaration {
                role,
                participant: Pred::default(),
                counterpart,
                defender: None,
                candidate: true,
            },
            player: HistoryPlayer::Any,
            aggregate: HistoryAggregate::Exists {},
        }),
        cmp: kir::Cmp::AtLeast,
        value: Quantity::from(1),
    };
    let Some(counterpart) = counterpart else {
        return Ok(declared(None));
    };
    let ast::ObjectRef::Filter(counterpart) = counterpart else {
        return Err(unsupported("unproved_block_relation"));
    };
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to,
        group_constraints,
        random,
    } = counterpart.as_ref();
    if fixed_count(count) != Some(1)
        || up_to.is_some()
        || group_constraints.is_some()
        || random.is_some()
    {
        return Err(unsupported("unproved_block_relation"));
    }
    Ok(declared(Some(lower_card_filter(filter)?)))
}

/// CR 110.5, 506.4, 509.1g: a permanent's current status term.
fn status_atom(status: &str) -> Result<Atom, Failure> {
    Ok(match status {
        "tapped" => Atom::Tapped,
        "untapped" => Atom::Untapped,
        "face-up" => Atom::FaceUp,
        "face-down" => Atom::FaceDown,
        "attacking" => Atom::Attacking { defender: None },
        "blocking" => Atom::Blocking,
        "unblocked" => Atom::Unblocked,
        "modified" => Atom::Modified,
        "goaded" => Atom::Designated {
            designation: kir::ObjectDesignation::Goaded,
        },
        "monstrous" => Atom::Designated {
            designation: kir::ObjectDesignation::Monstrous,
        },
        other => return Err(operand("target_filter", format!("status:{other}"))),
    })
}

/// Supertype, subtype, color, token and keyword terms, each one conjunct
/// (CR 105, 111.1, 205.3-4, 702).
fn target_characteristic_atoms(
    filter: &ast::ObjectFilter,
    atoms: &mut Vec<Atom>,
) -> Result<(), Failure> {
    for (list, field, legendary, basic) in [
        (
            &filter.supertypes,
            "supertypes",
            Atom::Legendary,
            Atom::Basic,
        ),
        (
            &filter.non_supertypes,
            "non_supertypes",
            Atom::NotLegendary,
            Atom::NotBasic,
        ),
    ] {
        for supertype in listed(list, field)? {
            atoms.push(match supertype.as_str() {
                "legendary" => legendary.clone(),
                "basic" => basic.clone(),
                other => return Err(operand("target_filter", format!("{field}:{other}"))),
            });
        }
    }
    for (list, field, has) in [
        (&filter.subtypes, "subtypes", true),
        (&filter.non_subtypes, "non_subtypes", false),
    ] {
        for subtype in listed(list, field)? {
            if subtype.is_empty()
                || (mtg_contracts::unsupported_rules_subtype(subtype) && subtype != "Saga")
            {
                return Err(operand("target_filter", format!("{field}:{subtype}")));
            }
            let subtype = subtype.clone();
            atoms.push(if has {
                Atom::Subtype { subtype }
            } else {
                Atom::NotSubtype { subtype }
            });
        }
    }
    for c in listed(&filter.colors, "colors")? {
        atoms.push(Atom::Color { color: color(c) });
    }
    match filter.non_token {
        None => {}
        Some(true) => atoms.push(Atom::NotToken),
        Some(false) => return Err(operand("target_filter", "non_token:false")),
    }
    for (list, field, has) in [
        (&filter.with_ability, "with_ability", true),
        (&filter.without_ability, "without_ability", false),
    ] {
        for ability in listed(list, field)? {
            let name = match ability.as_str() {
                "first-strike" => "first strike",
                "double-strike" => "double strike",
                other => other,
            };
            let keyword = spelled::<KeywordAbility>(name)
                .filter(|keyword| kir::target_filter_keyword(*keyword))
                .ok_or_else(|| operand("target_filter", format!("{field}:{ability}")))?;
            atoms.push(if has {
                Atom::Keyword { keyword }
            } else {
                Atom::NotKeyword { keyword }
            });
        }
    }
    Ok(())
}
