use super::{ANY, cell};
use crate::*;

/// How the runtime announces a target, which decides the payment path of an
/// activated ability (CR 601.2c, 602.2b).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Object,
    Entity,
    Player,
    Stack,
    StackOrBattlefield,
}

/// The target row: each domain's announcement route and the contexts whose
/// announcement, resolution recheck and recovery all support it
/// (CR 115.1, 603.3d, 608.2b).
pub(super) fn domain(domain: &TargetDomain) -> Option<(Route, u8)> {
    Some(match domain {
        TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent => {
            (Route::Object, ANY)
        }
        TargetDomain::AnyDamageTarget => (Route::Entity, ANY),
        TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer => (Route::Player, ANY),
        TargetDomain::GraveyardCard { .. }
        | TargetDomain::OwnGraveyardCreatureCard
        | TargetDomain::OwnGraveyardCard => (Route::Object, ANY),
        TargetDomain::Stack { .. } => (Route::Stack, ANY),
        TargetDomain::StackOrBattlefield => (Route::StackOrBattlefield, ANY),
        TargetDomain::PlayerOrPlaneswalker => (Route::Entity, ANY),
        TargetDomain::PlayerGraveyardCards { .. } => return None,
    })
}

impl TargetSpec {
    /// Announcement column before combining independent occurrences (CR 601.2c).
    pub fn route(&self) -> Option<Route> {
        domain(&self.domain).map(|(route, _)| route)
    }
}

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
        None if total.is_announced_x() || total.announcement_readable(context, own) => {
            target.number == TargetNumber::computed(total.clone(), true)
        }
        None => return cell("division", "total"),
    };
    if !bounded {
        return cell("division", "occurrence");
    }
    if !matches!(target.route(), Some(Route::Entity | Route::Object)) {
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
        if node.any_verb(&mut |verb| match verb {
            kir::Verb::Search { search, .. } => search
                .filter
                .computed_bounds()
                .any(kir::bound_reads_announced_x),
            _ => false,
        }) {
            return cell("search", "comparison_requires_announced_x");
        }
    }
    Ok(())
}

pub(in crate::kir) fn validate_resolution_targets(p: &SpellProgram) -> Result<(), String> {
    if p.targets.iter().any(|t| {
        t.number.is_x()
            || t.number.each.is_some()
            || t.number.computed_count().is_some()
            || t.chooser != Chooser::Controller
            || t.stage != EvaluationStage::Announcement
            || t.has_announced_x_bound()
    }) {
        return cell("target", "resolution_trigger_announcement");
    }
    reject_unannounced_search_x(p)?;
    validate_program_targets(p, None, false, None, false)
}

/// CR 115.6, 601.2c: a printed number, "any number of", "one or more", X or
/// a number the text defines, exactly or as the most; or one optional pick for
/// each player, limited to what that player controls or owns.
fn validate_number(target: &TargetSpec) -> Result<(), String> {
    let number = &target.number;
    if let Some(players) = &number.each {
        if !(matches!(players, kir::PlayerExpr::EachPlayer) || players.is_opponents_of_you()) {
            return cell("target", "per_player_set");
        }
        let pick = target.domain.pick_atom();
        if *number != TargetNumber::one_for_each(players.clone())
            || !target
                .filter
                .as_ref()
                .and_then(|filter| filter.predicate.as_ref())
                .is_some_and(|predicate| predicate.0.contains(&pick))
        {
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

/// CR 601.2c, 608.2b: a condition on the whole of a group of objects that may
/// be left empty, so its choices never run out. A total is summed over every
/// pick of the announcement, so its group is the only one.
fn validate_together(p: &SpellProgram, target: &TargetSpec) -> Result<(), String> {
    let Some(together) = &target.together else {
        return Ok(());
    };
    let battlefield = target.domain.is_battlefield_permanent();
    if !target.number.is_optional()
        || target.number.each.is_some()
        || !(battlefield || target.domain.is_graveyard())
    {
        return cell("target", "together:group");
    }
    let valid = match together {
        Together::Same { by } | Together::Different { by } => match by {
            Compared::Owner => target.domain.is_graveyard(),
            Compared::Controller => battlefield,
            Compared::Name | Compared::Power | Compared::ManaValue => true,
        },
        Together::TotalAtMost { amount, .. } => {
            p.targets.len() == 1 && (amount.as_fixed().is_some() || amount.is_announced_x())
        }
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
                && !p.survives_without(node, target)
            {
                return cell("target", "absent_target_stops_independent_work");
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

fn validate_target_domain_and_filter(
    t: &TargetSpec,
    event: Option<&kir::EventPattern>,
    linked_type: bool,
) -> Result<(), String> {
    if let TargetDomain::Stack {
        classes,
        predicate,
        target_count,
    } = &t.domain
    {
        use crate::StackTargetClass::Spell;
        if classes.is_empty()
            || target_count.is_some_and(|count| count != 1)
            || classes.windows(2).any(|pair| pair[0] >= pair[1])
            || predicate.as_ref().is_some_and(|pred| {
                // CR 109.5: an ability is read only for who controls it.
                (!classes.contains(&Spell)
                    && pred.0.iter().any(|atom| {
                        !matches!(atom, kir::Atom::ControlledBy { player } if player.is_you())
                    }))
                    || pred.0.is_empty()
                    || pred.0.iter().any(|atom| match atom {
                        kir::Atom::ControlledBy { player } => !player.is_you(),
                        atom => !kir::cast_spell_filter_admitted(&kir::Pred(vec![atom.clone()])),
                    })
            })
        {
            return cell("program", "stack_target_classes_or_predicate");
        }
    }
    if let Some(f) = &t.filter {
        if !matches!(
            t.domain,
            TargetDomain::BattlefieldPermanent
                | TargetDomain::StackOrBattlefield
                | TargetDomain::ControlledBattlefieldPermanent
                | TargetDomain::GraveyardCard { .. }
                | TargetDomain::OwnGraveyardCard
                | TargetDomain::OwnGraveyardCreatureCard
        ) || (matches!(
            t.domain,
            TargetDomain::GraveyardCard { .. }
                | TargetDomain::OwnGraveyardCard
                | TargetDomain::OwnGraveyardCreatureCard
        ) && ((f.types.is_empty() && f.predicate.is_none())
            || !f.non_types.is_empty()
            || !f.non_colors.is_empty()
            || f.opponent
            || f.power.is_some()
            || f.tapped))
            || (matches!(t.domain, TargetDomain::OwnGraveyardCreatureCard)
                && (!f.types.is_empty() || f.predicate.is_none()))
            || f.predicate.as_ref().is_some_and(|predicate| {
                f.power.is_some()
                    || kir::audit_target_predicate(
                        predicate,
                        matches!(
                            t.domain,
                            TargetDomain::GraveyardCard { .. }
                                | TargetDomain::OwnGraveyardCard
                                | TargetDomain::OwnGraveyardCreatureCard
                        ),
                        kir::TargetSite {
                            event,
                            per_player: t.number.each.is_some(),
                            linked_type,
                        },
                    )
                    .is_err()
            })
            || f.types
                .iter()
                .enumerate()
                .any(|(i, k)| f.types[..i].contains(k))
            || f.non_types
                .iter()
                .enumerate()
                .any(|(i, k)| f.non_types[..i].contains(k))
            || f.non_colors.contains(&Color::C)
            || f.non_colors
                .iter()
                .enumerate()
                .any(|(i, k)| f.non_colors[..i].contains(k))
            || (t.domain == TargetDomain::ControlledBattlefieldPermanent && f.opponent)
            || (matches!(
                t.domain,
                TargetDomain::BattlefieldPermanent
                    | TargetDomain::StackOrBattlefield
                    | TargetDomain::ControlledBattlefieldPermanent
            ) && f
                .types
                .iter()
                .chain(&f.non_types)
                .any(|k| matches!(k, CardKind::Instant | CardKind::Sorcery)))
        {
            return Err("unsupported permanent/spell target filter".into());
        }
    } else if matches!(
        t.domain,
        TargetDomain::BattlefieldPermanent
            | TargetDomain::ControlledBattlefieldPermanent
            | TargetDomain::StackOrBattlefield
    ) {
        return Err("permanent target requires explicit filter".into());
    }
    Ok(())
}

pub(super) fn validate_program_targets(
    p: &SpellProgram,
    context: Option<Context>,
    modal: bool,
    event: Option<&kir::EventPattern>,
    linked_type: bool,
) -> Result<(), String> {
    if p.targets
        .iter()
        .any(|target| target.domain == TargetDomain::StackOrBattlefield)
        && (modal && context == Some(Context::Spell)
            || p.targets.len() != 1
            || !p.targets[0].number.is_one()
            || !p.targets[0].distinct_from.is_empty())
    {
        return cell("target", "cross_zone_requires_one_required_slot");
    }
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
    if p.targets.iter().any(|t| {
        t.filter
            .as_ref()
            .and_then(|f| f.predicate.as_ref())
            .is_some_and(kir::excludes_source)
    }) && context == Some(Context::Spell)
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
        let entity = |route| matches!(route, Some(Route::Object | Route::Player | Route::Entity));
        let route = target.route();
        if target
            .distinct_from
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
            || target.distinct_from.iter().any(|slot| {
                *slot >= target.slot || !entity(route) || {
                    let earlier = p.targets[*slot as usize].route();
                    earlier != route
                        && !(entity(earlier) && [earlier, route].contains(&Some(Route::Entity)))
                }
            })
        {
            return cell("target", "distinct_from_requires_earlier_same_route_slots");
        }
    }
    for t in &p.targets {
        validate_target_domain_and_filter(t, event, linked_type)?;
    }
    Ok(())
}

/// CR 303.4a: the Aura's one announced target encodes the enchant predicate.
pub(super) fn enchant_target(targets: &[TargetSpec]) -> bool {
    let [t] = targets else { return false };
    if t.slot != 0
        || t.selection_id.is_empty()
        || t.stage != EvaluationStage::Announcement
        || t.chooser != Chooser::Controller
        || t.mode.is_some()
    {
        return false;
    }
    t.is_enchant_restriction()
}
