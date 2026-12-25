use super::*;

/// CR 601.2c, 608.2b: what a target permanent must be, every term of it
/// rechecked at resolution.
/// "Another" (CR 109.2, 201.5) excludes the targeting source; admission
/// limits it to a permanent's ability with one target occurrence.
pub(crate) fn lower_target_filter(
    filter: &ast::ObjectFilter,
    reads: &TargetReads<'_>,
) -> Result<Pred, Failure> {
    // CR 115.4: an untyped "another target" is a damage recipient.
    // CR 109.2, 903.3d: an untyped "commander" is a permanent.
    if filter.types.iter().flatten().next().is_none()
        && filter.commander.is_none()
        && filter.cls.is_none()
        && filter.subtypes.is_none()
        && filter.all_of.is_none()
        && filter.any_of.is_none()
    {
        return Err(operand("target_filter", "untyped"));
    }
    described(filter, reads)
}

/// Every term a target permanent's description, or one alternative of it,
/// prints.
pub(super) fn described(
    filter: &ast::ObjectFilter,
    reads: &TargetReads<'_>,
) -> Result<Pred, Failure> {
    let &TargetReads {
        controller,
        context,
        announced,
        ..
    } = reads;
    const TERMS: [&str; 37] = [
        "implicit_comparison",
        "characteristic_relations",
        "blocking",
        "blocked_by",
        "attacking",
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
        "damage_history",
    ];
    if let Some(field) = present_fields(filter)
        .into_iter()
        .find(|field| !TERMS.contains(field) && !CHOSEN_TERMS.contains(field))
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
    let token = match &filter.cls {
        None | Some(ast::ObjectFilterCls::Permanent) => false,
        Some(ast::ObjectFilterCls::Token) => true,
        Some(other) => return Err(operand("target_filter", format!("cls:{}", variant(other)))),
    };
    // CR 205.2b: "artifact creature" requires both types, creature first.
    let mut kinds = listed(&filter.types, "types")?
        .iter()
        .map(|kind| card_kind(kind, "target_filter"))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(first) = kinds.iter().position(|k| *k == CardKind::Creature) {
        kinds.swap(0, first);
    }
    let mut atoms: Vec<_> = kinds.into_iter().map(|kind| Atom::Type { kind }).collect();
    let part = reads.part();
    if let Some(groups) = &filter.all_of {
        if groups.is_empty() {
            return Err(operand("target_filter", "all_of:group"));
        }
        for group in groups {
            atoms.extend(described(group, &part)?.0);
        }
    }
    if let Some(alternatives) = &filter.any_of {
        atoms.push(lower_target_alternatives(alternatives, &part)?);
    }
    for kind in listed(&filter.non_types, "non_types")? {
        atoms.push(Atom::NotType {
            kind: card_kind(kind, "target_filter")?,
        });
    }
    atoms.extend((filter.non_colors.iter().flatten()).map(|c| Atom::NotColor { color: color(c) }));
    // CR 109.5, 601.2c, 608.2b: the invocation's controller supplies "you"
    // both when announcing a target and when rechecking it.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    let controller = match (&filter.control, &filter.controlled_by) {
        (None, None) => None,
        (Some(ast::ObjectFilterControl::Opponent | ast::ObjectFilterControl::NotYou), None) => {
            Some(PlayerExpr::opponents(context))
        }
        (Some(ast::ObjectFilterControl::You), None) => Some(PlayerExpr::you(context)),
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
            Some(player.clone())
        }
        (Some(other), _) => {
            return Err(operand(
                "target_filter",
                format!("control:{}", variant(other)),
            ));
        }
    };
    for status in listed(&filter.status, "status")? {
        atoms.push(
            crate::compose::condition::status_atom(status)
                .ok_or_else(|| operand("target_filter", format!("status:{status}")))?,
        );
    }
    if let Some(defenders) = &filter.attacking {
        atoms.push(Atom::Attacking {
            defender: Some(attacked_player(defenders, &PlayerExpr::you(context))?),
        });
    }
    atoms.extend(target_properties(filter, announced, &reads.measured)?);
    atoms.extend(implied_comparison(filter, reads.than.as_ref())?);
    atoms.extend(shared_with_one(filter, &mut filter.clone())?);
    target_characteristic_atoms(filter, &mut atoms)?;
    atoms.extend(name_atoms(filter, "target_filter")?);
    lower_color_cardinality(filter, &mut atoms)?;
    lower_counter_constraints(filter, "target_filter", &mut atoms)?;
    atoms.extend(history_terms(filter, "target_filter")?);
    if token {
        atoms.push(Atom::Token);
    }
    let linked = !crate::references::in_quoted();
    atoms.extend(chosen_terms(filter, linked, "target_filter")?);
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
    atoms.extend(relations(filter, standing_object)?);
    atoms.extend(controller.map(|player| Atom::ControlledBy { player }));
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
    if atoms.is_empty() && !matches!(filter.cls, Some(ast::ObjectFilterCls::Permanent)) {
        return Err(operand("target_filter", "nothing_described"));
    }
    Ok(Pred(atoms))
}

/// CR 205.2b, 608.2b: a target that is any one of `alternatives`. Battle
/// cards are not admitted (`Atom::permanent_card`), so beside an admitted
/// type a battle alternative names no object (CR 115.1, 310); a damage
/// recipient that names a battle rejects in `bind_printed_target` instead.
fn lower_target_alternatives(
    alternatives: &[ast::ObjectFilter],
    reads: &TargetReads<'_>,
) -> Result<Atom, Failure> {
    if alternatives.len() < 2 {
        return Err(operand("target_filter", "any_of:arity"));
    }
    let battle = |a: &&ast::ObjectFilter| {
        only_field(a) == Some("types")
            && matches!(a.types.as_deref(), Some([kind]) if kind == "battle")
    };
    let admitted = (alternatives.iter())
        .filter(|a| !battle(a))
        .map(|a| described(a, reads))
        .collect::<Result<Vec<_>, _>>()?;
    if admitted.is_empty() {
        return Err(operand("target_filter", "any_of:unadmitted_types"));
    }
    Ok(one_of(admitted))
}

/// What any one of `alternatives` is: "artifact or creature" is one term of
/// types.
pub(super) fn one_of(alternatives: Vec<Pred>) -> Atom {
    let kinds = (alternatives.iter())
        .map(|one| match one.0.as_slice() {
            [Atom::Type { kind }] => Some(*kind),
            _ => None,
        })
        .collect::<Option<Vec<_>>>();
    match kinds {
        Some(kinds) if kinds.len() == 1 => Atom::Type { kind: kinds[0] },
        Some(kinds) => Atom::AnyType { kinds },
        None => Atom::AnyOf { alternatives },
    }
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
            filter_property(property, announced, !crate::references::in_quoted()).or_else(|_| {
                source_stat(&property.comparison.value)
                    .or_else(|| measured.get(index).cloned().flatten())
                    .ok_or_else(|| operand("target_filter", "properties"))
                    .and_then(|value| measured_property(property, value))
            })
        })
        .collect()
}

/// CR 400.7, 608.2i: what the thing described did, or had done to it. `name`
/// is the operand that reports a refusal.
pub(super) fn history_terms(filter: &ast::ObjectFilter, name: &str) -> Result<Vec<Atom>, Failure> {
    let mut terms = vec![];
    if let Some(history) = &filter.combat_history {
        terms.push(combat_history(history, name)?);
    }
    if let Some(history) = &filter.zone_change_history {
        terms.push(zone_change_history(history, None, name)?);
    }
    if let Some(history) = &filter.damage_history {
        let term = crate::compose::dealt_or_received(history);
        terms.push(term.ok_or_else(|| operand(name, "damage_history"))?);
    }
    Ok(terms)
}

/// CR 400.7, 603.6a, 700.4: the candidate's own move this turn. An entry
/// onto the battlefield, from anywhere, reads a battlefield candidate; a
/// move to a graveyard reads only a graveyard set, whose printed zone is
/// `graveyard`. One lowering for targets and sets;
/// `name` is the operand that reports a refusal.
pub(crate) fn zone_change_history(
    history: &ast::ObjectFilterZoneChangeHistory,
    graveyard: Option<&ast::ZoneRef>,
    name: &str,
) -> Result<Atom, Failure> {
    use ast::ObjectFilterZoneChangeHistoryEvent as Event;
    let ast::ObjectFilterZoneChangeHistory {
        event,
        from,
        to,
        controller_at_move,
        during: ast::LitThisTurn::ThisTurn,
        negated,
    } = history;
    let unsupported = |why: &str| operand(name, format!("zone_change_history:{why}"));
    match (event, graveyard) {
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
        }
        // The candidate sits in its owner's graveyard (CR 404.1), so a
        // printed destination owner must be the set's own.
        (Event::Dies | Event::PutIntoZone, Some(set)) => {
            let (from, _) = crate::compose::burial(history)
                .filter(|(_, owner)| owner.is_none() || *owner == set.owner.as_deref())
                .ok_or_else(|| unsupported("route"))?;
            if controller_at_move.is_some() {
                return Err(unsupported("controller_at_move"));
            }
            return Ok(Atom::history(kir::HistoryQuery {
                aggregate: kir::HistoryAggregate::Exists {},
                ..kir::HistoryQuery::count(
                    kir::HistoryWindow::Turn,
                    kir::HistoryEvent::EnterGraveyard {
                        from,
                        card: Pred::default(),
                        candidate: true,
                    },
                    kir::HistoryPlayer::Any,
                )
            }));
        }
        (Event::Enters, Some(_)) => return Err(unsupported("route")),
        (Event::Dies | Event::PutIntoZone, None) => return Err(unsupported("departure")),
    }
    if controller_at_move.is_some() {
        return Err(unsupported("controller_at_move"));
    }
    // "that didn't enter this turn": the same read finds no entry.
    Ok(Atom::entered_this_turn(negated.is_none()))
}

/// CR 509.1g–h, 601.2c, 608.2b: read the committed pair in either role;
/// with no counterpart, CR 400.7, 508.1, 509.1: whether the candidate itself
/// attacked or blocked this turn. One lowering for a target and a set;
/// `name` is the operand that reports a refusal.
fn combat_history(history: &ast::ObjectFilterCombatHistory, name: &str) -> Result<Atom, Failure> {
    use ast::{
        ObjectFilterCombatHistory as History, PlayerFilterDamageHistoryWindowDuringDuring as During,
    };
    use kir::{
        HistoryAggregate, HistoryCombatRole, HistoryEvent, HistoryPlayer, HistoryQuery,
        HistoryWindow,
    };

    let unsupported = |why: &str| operand(name, format!("combat_history:{why}"));
    let mut never = false;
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
            never = negated.is_some();
            (HistoryCombatRole::Attacker, *during, None)
        }
    };
    let window = match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::ThisCombat if counterpart.is_some() => HistoryWindow::Combat,
        During::ThisCombat => return Err(unsupported("this_combat")),
    };
    let declared = |counterpart| {
        let query = HistoryQuery {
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
        };
        match never {
            false => Atom::history(query),
            // "That didn't attack this turn".
            true => Atom::History {
                query: Box::new(query),
                cmp: Cmp::Exactly,
                value: 0.into(),
            },
        }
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

/// Supertype, subtype, color, token and keyword terms, each one conjunct
/// (CR 105, 111.1, 205.3-4, 702).
fn target_characteristic_atoms(
    filter: &ast::ObjectFilter,
    atoms: &mut Vec<Atom>,
) -> Result<(), Failure> {
    for (list, field, has) in [
        (&filter.supertypes, "supertypes", true),
        (&filter.non_supertypes, "non_supertypes", false),
    ] {
        for name in listed(list, field)? {
            let supertype = kir::Supertype::named(name)
                .ok_or_else(|| operand("target_filter", format!("{field}:{name}")))?;
            atoms.push(if has {
                Atom::Supertype { supertype }
            } else {
                Atom::NotSupertype { supertype }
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
