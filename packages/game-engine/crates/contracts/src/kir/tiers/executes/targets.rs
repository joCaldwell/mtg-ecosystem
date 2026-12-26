use super::cell;
use crate::*;

/// CR 601.2d: a total known as the targets are announced, divided among one
/// target group of objects or any targets, which holds at most the total
/// (each target receives at least one), its shares read by exactly one damage
/// hit or counter part.
pub(super) fn validate_division(
    p: &SpellProgram,
    division: &kir::Division,
    context: Context,
    own: &[CastOption],
) -> Result<(), String> {
    let total = &division.total;
    let Some(target) = p.divided_group() else {
        return cell("division", "occurrence");
    };
    let bounded = match total.as_fixed() {
        Some(total) => {
            let total = total.to_u32().filter(|total| *total >= 1);
            (target.number.fixed())
                .is_some_and(|(_, most)| most > 0 && total.is_some_and(|total| most <= total))
        }
        None if total.is_announced_x() || total.known_at_announcement(context, own) => {
            target.number == TargetNumber::computed(total.clone(), true)
        }
        None => return cell("division", "total"),
    };
    if !bounded {
        return cell("division", "occurrence");
    }
    if !matches!(
        target.route(),
        Some(TargetRoute::Entity | TargetRoute::Object)
    ) {
        return cell("division", "route");
    }
    let share = kir::Amount::Var {
        of: kir::Ref::DividedShare { slot: target.slot },
    };
    let mut read = 0;
    for Instruction::Kernel { node, .. } in &p.instructions {
        kir::visit_verbs(node, &mut |verb| {
            read += match verb {
                kir::Verb::Damage { hits, .. } => {
                    hits.iter().filter(|hit| hit.amount == share).count()
                }
                kir::Verb::PutCounters { parts } => {
                    parts.iter().filter(|part| part.amount == share).count()
                }
                _ => 0,
            };
        });
    }
    if read != 1 {
        return cell("division", "shares");
    }
    Ok(())
}

pub(super) fn reject_unannounced_search_x(p: &SpellProgram) -> Result<(), String> {
    for Instruction::Kernel { node, .. } in &p.instructions {
        let reads_x = |node: &kir::Node, searched: u32| {
            node.any_along(kir::Edges::ALL, &mut |node| {
                matches!(node, kir::Node::Choose { domain: kir::ChoiceDomain::Objects { set, .. }, .. }
                    if (set.shown_cards()).is_some_and(|shown| shown.var == searched
                        && (shown.filter.computed_bounds()).any(kir::bound_reads_announced_x)))
            })
        };
        if node.any_along(kir::Edges::ALL, &mut |node| {
            matches!(node, kir::Node::Inspect { var, body, .. } if node.searches() && reads_x(body, *var))
        }) {
            return cell("search", "comparison_requires_announced_x");
        }
    }
    Ok(())
}

/// The targets of a trigger a resolution creates, whose text reads `event`
/// and, when `announced_x`, the X its payment chose. `modal` is the text of
/// one choice of its modes.
pub(in crate::kir) fn validate_resolution_targets(
    p: &SpellProgram,
    event: Option<&kir::EventPattern>,
    announced_x: bool,
    modal: bool,
    taken: &dyn Fn(&kir::Ref) -> bool,
) -> Result<(), String> {
    let site = kir::Announcing {
        context: Context::Triggered,
        own: &[],
        taken: Some(taken),
    };
    if p.targets.iter().any(|t| {
        t.number.is_x() && !(announced_x && t.number.is_optional())
            || t.number.each.is_some()
            || (t.number.computed_count())
                .is_some_and(|count| !t.number.is_optional() || !site.knows(count))
            || !t.picker.is_you()
            || t.stage != EvaluationStage::Announcement
            || !announced_x && t.has_announced_x_bound()
    }) {
        return cell("target", "resolution_trigger_announcement");
    }
    if !announced_x {
        reject_unannounced_search_x(p)?;
    }
    validate_program_targets(p, None, modal, event, kir::Links::default())
}

/// CR 115.6, 601.2c: a printed number, "any number of", "one or more", X or
/// a number the text defines, exactly or as the most; or one pick, or up
/// to one, for each player, limited to what that player controls or owns.
fn validate_number(target: &TargetSpec) -> Result<(), String> {
    let number = &target.number;
    if let Some(players) = &number.each {
        if !(matches!(players, kir::PlayerExpr::EachPlayer) || players.is_opponents_of_you()) {
            return cell("target", "per_player_set");
        }
        let pick = target.pick_atom();
        let one = |least| *number == TargetNumber::one_for_each(players.clone(), least);
        if !(one(0) || one(1)) || !target.things.iter().all(|kind| kind.is.0.contains(&pick)) {
            return cell("target", "per_player_pick_unbound");
        }
        return Ok(());
    }
    let valid = match (&number.max, number.min.as_fixed()) {
        (None, Some(min)) => *min == Quantity::zero() || *min == Quantity::from(1),
        (Some(max), _) if max.as_fixed().is_some() => number
            .fixed()
            .is_some_and(|(least, most)| least <= most && most > 0),
        (Some(_), Some(min)) => min.is_zero(),
        (Some(max), None) => *max == number.min,
        (None, None) => false,
    };
    if !valid {
        return cell("target", "number");
    }
    Ok(())
}

/// CR 601.2c, 608.2b: a condition on the whole of a group of objects. A total
/// is summed over every pick of the announcement, so its group is the only one
/// and may be left empty.
fn validate_together(p: &SpellProgram, target: &TargetSpec) -> Result<(), String> {
    let Some(together) = &target.together else {
        return Ok(());
    };
    let battlefield = target.permanent().is_some();
    let graveyard = target.graveyard().is_some();
    let objects = target.number.each.is_none() && (battlefield || graveyard);
    let valid = match together {
        _ if !objects => false,
        Together::Same {
            by,
            with: Some(player),
        } => {
            ((*by == Compared::Owner && graveyard)
                || (*by == Compared::Controller && battlefield && *player < target.slot))
                && (p.targets.get(*player as usize)).is_some_and(|spec| {
                    spec.is_player() && spec.number.is_one() && spec.mode == target.mode
                })
        }
        Together::Same { by, with: None } | Together::Different { by } => match by {
            Compared::Owner => graveyard,
            Compared::Controller => battlefield,
            Compared::LandType => false,
            Compared::Name
            | Compared::CardType
            | Compared::PermanentType
            | Compared::CreatureType
            | Compared::Power
            | Compared::ManaValue => true,
        },
        Together::TotalAtMost { amount, .. } => {
            p.targets.len() == 1
                && target.number.is_optional()
                && (amount.as_fixed().is_some() || amount.is_announced_x())
        }
        // Only a cost asks for a least total.
        Together::TotalAtLeast { .. } | Together::Each { .. } => false,
    };
    if !valid {
        return cell("target", "together:condition");
    }
    Ok(())
}

/// CR 115.6, 608.2b: a group that may be left empty, or keep only some of its
/// picks, stops no other work of the instructions that read it. Each pick of a
/// group is read.
fn validate_absent_targets(p: &SpellProgram) -> Result<(), String> {
    let mut used = BTreeSet::new();
    for Instruction::Kernel { node, .. } in &p.instructions {
        for target in kir::target_uses(node) {
            let Some(spec) = p.targets.get(target.slot as usize) else {
                return cell("target", "unbound_occurrence");
            };
            used.insert(target);
            if (spec.number.is_optional() || spec.number.is_several())
                && kir::target_need(node, target).is_none()
            {
                return cell("target", "unproved_partial_resolution");
            }
        }
    }
    let unread = |spec: &TargetSpec| {
        let named = |member| {
            used.contains(&kir::TargetUse {
                slot: spec.slot,
                member,
            })
        };
        !named(None)
            && spec
                .number
                .fixed()
                .is_none_or(|(_, most)| !(0..most).all(|member| named(Some(member))))
    };
    if p.targets
        .iter()
        .any(|spec| spec.number.is_several() && unread(spec))
    {
        return cell("target", "unread_member");
    }
    Ok(())
}

/// CR 109.2, 601.2c, 608.2b: each kind is another place, and the site that
/// announces it reads everything its description asks.
fn validate_things(
    t: &TargetSpec,
    event: Option<&kir::EventPattern>,
    links: kir::Links,
) -> Result<(), String> {
    use kir::Place;
    if t.route().is_none() {
        return cell("target", "places");
    }
    let repeats = |one: &Place, other: &Place| match (one, other) {
        (Place::Stack { holds }, Place::Stack { holds: other }) => holds.overlaps(other),
        _ => std::mem::discriminant(one) == std::mem::discriminant(other),
    };
    if (t.things.iter().enumerate()).any(|(i, kind)| {
        t.things[..i]
            .iter()
            .any(|earlier| repeats(&earlier.place, &kind.place))
    }) {
        return cell("target", "repeated_place");
    }
    let site = kir::TargetSite {
        event,
        per_player: t.names_pick_player(),
        links,
    };
    t.things
        .iter()
        .try_for_each(|kind| site.admits(kind))
        .map_err(|error| format!("target description: {error}"))
}

pub(super) fn validate_program_targets(
    p: &SpellProgram,
    context: Option<Context>,
    modal: bool,
    event: Option<&kir::EventPattern>,
    links: kir::Links,
) -> Result<(), String> {
    if !modal && p.targets.iter().any(|target| target.mode.is_some()) {
        return cell("target", "mode_outside_modal_selection");
    }
    p.targets.iter().try_for_each(validate_number)?;
    p.targets
        .iter()
        .try_for_each(|target| validate_together(p, target))?;
    validate_absent_targets(p)?;
    // CR 109.2, 201.5: "another" excludes the ability's own source; one that
    // names an earlier target is that slot's `distinct_from`.
    if p.targets
        .iter()
        .any(|t| (t.things.iter()).any(|kind| kir::excludes_source(&kind.is)))
        && context == Some(Context::Spell)
    {
        return cell("target", "another_requires_one_ability_occurrence");
    }
    let mut ids = BTreeSet::new();
    for (index, target) in p.targets.iter().enumerate() {
        if usize::try_from(target.slot).ok() != Some(index)
            || target.selection_id.is_empty()
            || !ids.insert(&target.selection_id)
        {
            return Err("unbound, duplicate, or noncontiguous target occurrence".into());
        }
    }
    // CR 115.3, 601.2c: "another target" names distinct objects; "each
    // mode must target a different player" names distinct players. A
    // distinct pair shares one object or player route, or compares the
    // recipients of "any other target" with it (CR 115.4).
    for target in &p.targets {
        let entity = |route| {
            matches!(
                route,
                Some(TargetRoute::Object | TargetRoute::Player | TargetRoute::Entity)
            )
        };
        let route = target.route();
        if target
            .distinct_from
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
            || target.distinct_from.iter().any(|slot| {
                *slot >= target.slot || !entity(route) || {
                    let earlier = p.targets[*slot as usize].route();
                    earlier != route
                        && !(entity(earlier)
                            && [earlier, route].contains(&Some(TargetRoute::Entity)))
                }
            })
        {
            return cell("target", "distinct_from_requires_earlier_same_route_slots");
        }
    }
    for t in &p.targets {
        validate_things(t, event, links)?;
        validate_picker(p, t, event, links)?;
    }
    Ok(())
}

/// CR 601.2c, 603.3d: the targets one player picks are one question, so what
/// ties groups together stays inside it. Another player, or chance, picks a
/// printed number.
fn validate_picker(
    p: &SpellProgram,
    target: &TargetSpec,
    event: Option<&kir::EventPattern>,
    links: kir::Links,
) -> Result<(), String> {
    let tied = (target.distinct_from.iter().copied()).chain(target.related_player());
    for other in tied {
        let between = other.min(target.slot)..=other.max(target.slot);
        if (between.into_iter())
            .any(|slot| (p.targets.get(slot as usize)).is_none_or(|t| t.picker != target.picker))
        {
            return cell("target", "picker:linked");
        }
    }
    if target.picker.is_you() {
        return Ok(());
    }
    let divided = (p.divided_group()).is_some_and(|group| group.slot == target.slot);
    if divided || target.number.fixed().is_none() {
        return cell("target", "picker:number");
    }
    match &target.picker {
        Picker::You | Picker::Opponent => Ok(()),
        Picker::Player { who } => {
            let site = kir::TargetSite {
                event,
                per_player: false,
                links,
            };
            if site.names_one(who) {
                Ok(())
            } else {
                cell("target", "picker:player")
            }
        }
        // CR 115.3, 601.2c: independent draws cannot enforce a relation
        // between groups. Even a legal first draw could leave none for a later one.
        Picker::Chance if !target.distinct_from.is_empty() => cell("target", "chance:linked"),
        Picker::Chance if target.number.is_one() && target.together.is_none() => Ok(()),
        Picker::Chance => cell("target", "chance:number"),
    }
}

/// CR 303.4a: the Aura's one announced target encodes the enchant predicate.
pub(super) fn enchant_target(targets: &[TargetSpec]) -> bool {
    let [t] = targets else { return false };
    if t.slot != 0
        || t.selection_id.is_empty()
        || t.stage != EvaluationStage::Announcement
        || !t.picker.is_you()
        || t.mode.is_some()
    {
        return false;
    }
    t.is_enchant_restriction()
}
