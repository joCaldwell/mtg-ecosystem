use super::*;

/// CR 301.5f, 303.4m: "equipped <noun>", "enchanted <noun>" and "fortified
/// land" in a permanent's ability name the object its source is attached
/// to. The block account proved the mention, including the source's
/// last-known host once its trigger event or a cost moved it (CR 113.7a,
/// 608.2h). A spell is attached to nothing. A creature requirement is
/// checked against the printed noun.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(in crate::rules) fn attached_host(
    cx: &StepCx<'_>,
    object: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<Option<Ref>, Failure> {
    let noun = match object {
        ast::ObjectRef::Variant29(host) => host.noun.as_str(),
        ast::ObjectRef::Fortified(_) => "land",
        _ => return Ok(None),
    };
    if cx.context == Context::Spell {
        return Err(operand("object", "attached:spell"));
    }
    if noun != "creature"
        && let Some(detail) = requirement.noncreature_rejection()
    {
        return Err(operand("object", format!("attached:{detail}")));
    }
    Ok(Some(Ref::AttachedTo))
}

/// An object an operand reads (its controller, owner, counters or a
/// characteristic). The source's last-known facts are kept; its host's are
/// not, so a host read rejects at `operand:object:variant29`.
pub(super) fn pilot_object(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    match object {
        // CR 201.5a: inside a quoted ability the card's name is the grantor.
        ast::ObjectRef::SelfObject(_) if crate::references::grantor(object) => {
            grantor_allowed()?;
            Ok(Ref::Grantor)
        }
        ast::ObjectRef::SelfObject(_) if crate::references::in_quoted() => {
            Err(operand("object", "quoted:self"))
        }
        ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_) => Ok(Ref::Source),
        ast::ObjectRef::Target(_) => Ok(Ref::Target {
            slot: printed_target(cx, object, TargetRequirement::Permanent)?,
        }),
        ast::ObjectRef::It(_)
        | ast::ObjectRef::That(_)
        | ast::ObjectRef::ReplacementEventObject(_)
        | ast::ObjectRef::PreventionEventObject(_) => referent::resolve(cx, object),
        // CR 601.2h, 602.2b: the one object the invocation's cost acted on,
        // a spell's additional cost or an ability's, as the account linked
        // it; the checker admits it only where the cost records exactly one
        // object.
        ast::ObjectRef::Related(_) if crate::references::names_cost(object) => Ok(Ref::Past {
            of: kir::Past::Cost,
            role: kir::StepRole::Objects,
            side: Some(kir::Side::Was),
        }),
        ast::ObjectRef::Related(_)
            if crate::references::object(object).and_then(|r| r.event_object_role())
                == Some(kir::EventObjectRole::Sacrificed) =>
        {
            referent::resolve(cx, object)
        }
        _ => Err(operand("object", variant(object))),
    }
}

/// The object an amount measures (CR 608.2h): the one object an earlier
/// step or the cost left in a public zone, or any object operand.
pub(super) fn measured_object(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Ref, Failure> {
    match named::measured(cx, object)? {
        Some(measured) => Ok(measured),
        None => pilot_object(cx, object),
    }
}

/// CR 608.2h: the printed filter's comparisons with a number the step
/// reads as it is performed; `copy` (a clone of `printed`) loses them.
/// Amounts lower from `printed`, whose nodes the referent account knows.
pub(super) fn measured_properties(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectFilter,
    copy: &mut ast::ObjectFilter,
    relative_player: Option<&PlayerExpr>,
) -> Result<Vec<Atom>, Failure> {
    // CR 608.2h: a sentence's bound X ("where X is ...") is measured here,
    // read once through `bound_x`; an unbound X stays the announced X.
    let bound = cx.x.is_some();
    let measured = |property: &ast::PropertyConstraint| match &*property.comparison.value {
        ast::Amount::Fixed(_) => false,
        ast::Amount::X(_) => bound,
        _ => true,
    };
    if let Some(properties) = copy.properties.as_mut() {
        properties.retain(|property| !measured(property));
        if properties.is_empty() {
            copy.properties = None;
        }
    }
    printed
        .properties
        .iter()
        .flatten()
        .filter(|property| measured(property))
        .map(|property| {
            // CR 208.1: "with toughness greater than its power" compares each
            // candidate with itself, which no atom reads yet.
            if let ast::Amount::Attribute(value) = &*property.comparison.value
                && matches!(*value.of, ast::ObjectRef::It(_))
            {
                return Err(operand("filter", "candidate_attribute"));
            }
            let value = pilot_amount_relative(cx, &property.comparison.value, relative_player)?;
            crate::operands::measured_property(property, value)
        })
        .collect()
}

/// CR 608.2c,h: resolve the player on the printed occurrence before
/// copying the remaining terms. Target and board filters audit it separately.
pub(super) fn printed_controller(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectFilter,
    relative: Option<&PlayerExpr>,
) -> Result<Option<PlayerExpr>, Failure> {
    let Some(who) = printed.controlled_by.as_deref() else {
        return (printed.control == Some(ast::ObjectFilterControl::ThatPlayer))
            .then(|| referent::filter_controller(cx, printed))
            .transpose();
    };
    if printed.control.is_some() {
        return Err(operand("filter", "controlled_by"));
    }
    if let (ast::PlayerRef::They(_), Some(subject)) = (who, relative) {
        return Ok(Some(subject.clone()));
    }
    pilot_player(cx, who).map(Some)
}

/// Both printed forms require the block account's exact player.
pub(super) fn names_controller(filter: &ast::ObjectFilter) -> bool {
    filter.controlled_by.is_some() || filter.control == Some(ast::ObjectFilterControl::ThatPlayer)
}

/// CR 608.2h: a board query without its own relative subject may name
/// only an announced player, an event player, a chosen opponent or the enclosing pick's player.
/// Relative actions keep their own member and group bindings.
pub(super) fn named_board_filter(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectFilter,
) -> Result<Pred, Failure> {
    let filter = pilot_filter_relative(cx, printed, None)?;
    for atom in &filter.0 {
        if let Atom::ControlledBy { player } = atom
            && !player.is_target()
            && !player.is_event_player()
            && !matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } } if cx.pick_player == Some(*id) || cx.vars.chosen_opponent(*id))
        {
            return Err(operand("filter", "controlled_by"));
        }
    }
    Ok(filter)
}

pub(super) fn pilot_filter_relative(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectFilter,
    relative_player: Option<&PlayerExpr>,
) -> Result<Pred, Failure> {
    let controller = printed_controller(cx, printed, relative_player)?;
    let greatest = crate::operands::greatest_among(printed)?;
    let mut filter = match &greatest {
        Some(greatest) => {
            greatest.check_population()?;
            greatest.rest.clone()
        }
        None => printed.clone(),
    };
    if controller.is_some() {
        filter.control = None;
        filter.controlled_by = None;
    }
    let relation = shared_value(printed, &mut filter, |what| {
        let object = referent::resolve(cx, what)?;
        Ok(SetExpr::One { object })
    })?;
    let excluded = referent::excluded_other(cx, printed, &mut filter)?;
    let other = match filter.other.take() {
        Some(false) => return Err(operand("filter", "other:false")),
        Some(true) => true,
        None => false,
    };
    // CR 400.7: "that entered this turn" is the candidate's own entry.
    let entered = filter
        .zone_change_history
        .take()
        .map(|clause| crate::operands::zone_change_history(&clause, None, "filter"))
        .transpose()?;
    let measured = match greatest {
        Some(greatest) => {
            let property = greatest.property;
            let value = pilot_amount_relative(cx, &property.comparison.value, relative_player)?;
            vec![crate::operands::measured_property(property, value)?]
        }
        None => measured_properties(cx, printed, &mut filter, relative_player)?,
    };
    let mut result = lower_filter(&filter, cx.context)?;
    result.0.extend(relation);
    result.0.extend(entered);
    result.0.extend(measured);
    if let Some(player) = controller {
        result.0.push(Atom::ControlledBy { player });
    }
    if other {
        result.0.push(Atom::IsNot {
            object: Ref::Source,
        });
    }
    result
        .0
        .extend(excluded.map(|object| Atom::IsNot { object }));
    Ok(result)
}

pub(super) fn pilot_board_set(
    cx: &mut StepCx<'_>,
    set: &ast::ObjectRef,
    relative_player: Option<&PlayerExpr>,
) -> Result<SetExpr, Failure> {
    if let Some(set) =
        crate::operands::picked_rest(set, false).or_else(|| crate::operands::chosen_objects(set))
    {
        return Ok(set);
    }
    if let Some(placed) = crate::operands::counters_put_set(set) {
        return placed;
    }
    if let Some(set) = referent::named_group(cx, set)? {
        return Ok(set);
    }
    let filter = match set {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        _ => return Err(operand("set", variant(set))),
    };
    Ok(SetExpr::battlefield(pilot_filter_relative(
        cx,
        filter,
        relative_player,
    )?))
}

/// CR 404.1, 608.2h: the matching cards in the named public graveyard(s).
/// Returns no set for an operand without an explicit graveyard.
pub(super) fn graveyard_set(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    let filter = match what {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        _ => return Ok(None),
    };
    graveyard_filter(cx, filter, None)
}

pub(super) fn graveyard_filter(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    mover: Option<PlayerExpr>,
) -> Result<Option<SetExpr>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let Some(zone) = filter
        .zone
        .as_deref()
        .filter(|zone| zone.zone == ast::Zone::Graveyard)
    else {
        return Ok(None);
    };
    if zone.depth.is_some() || zone.position.is_some() {
        return Err(operand("set", "graveyard_position"));
    }
    let zone = match zone.owner.as_deref() {
        // CR 404.1: each player's own graveyard, which the caller proved
        // ([`referent::each_graveyard`]), is every graveyard.
        Some(Owner::Their) if mover == Some(PlayerExpr::EachPlayer) => kir::ZoneExpr::Graveyards,
        Some(Owner::Their | Owner::ThatPlayer) if let Some(of) = mover => {
            kir::ZoneExpr::Graveyard { of }
        }
        Some(Owner::Your) => kir::ZoneExpr::Graveyard {
            of: PlayerExpr::you(cx.context),
        },
        Some(Owner::AllPlayers | Owner::Any | Owner::EachPlayer) => kir::ZoneExpr::Graveyards,
        Some(Owner::PlayerRef(player))
            if matches!(
                &**player,
                ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_)
            ) =>
        {
            kir::ZoneExpr::Graveyard {
                of: pilot_player(cx, player)?,
            }
        }
        _ => return Err(operand("set", "graveyard_owner")),
    };
    let mut filter = filter.clone();
    let printed = filter.zone.take();
    // CR 400.7, 700.4: "put there from the battlefield this turn".
    let departed = filter
        .zone_change_history
        .take()
        .map(|clause| crate::operands::zone_change_history(&clause, printed.as_deref(), "filter"))
        .transpose()?;
    let mut filter = lower_card_filter(&filter)?;
    filter.0.extend(departed);
    Ok(Some(SetExpr::Matching { zone, filter }))
}

pub(super) fn pilot_measure_filter(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    subject: Option<&PlayerExpr>,
) -> Result<Pred, Failure> {
    // "Each player ... they control" needs a separate read per member,
    // whereas this operand is one shared quantity (CR 608.2c,h).
    if subject.is_some_and(PlayerExpr::is_group)
        && matches!(
            filter.controlled_by.as_deref(),
            Some(ast::PlayerRef::They(_))
        )
    {
        return Err(operand("filter", "per_player_controller"));
    }
    // A step's "you" is second person. Its third-person count filter
    // can refer to an event player and cannot inherit that local "you".
    pilot_filter_relative(cx, filter, subject.filter(|player| !player.is_you()))
}
