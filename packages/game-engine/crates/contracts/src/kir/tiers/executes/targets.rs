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

impl SpellProgram {
    /// CR 115.3, 700.2c: independent slots with different routes use
    /// the entity frame. Stack picks retain their own identity column.
    pub fn uses_mixed_entity_targets(&self) -> bool {
        self.targets
            .windows(2)
            .any(|pair| pair[0].route() != pair[1].route())
            && self.targets.iter().all(|t| {
                matches!(
                    t.route(),
                    Some(Route::Player | Route::Entity | Route::Object | Route::Stack)
                )
            })
    }

    /// CR 601.2c: a dense announcement must identify the chosen specs
    /// uniquely. Counted groups have their own ordered prefix proof.
    pub fn omitted_target(&self, count: usize) -> Result<Option<usize>, String> {
        let mut optional = self
            .targets
            .iter()
            .enumerate()
            .filter(|(_, t)| t.announcement.optional);
        let first = optional.next().map(|(i, _)| i);
        if optional.next().is_some() {
            return cell("target", "ambiguous_independent_omissions");
        }
        match self.targets.len().checked_sub(count) {
            Some(0) => Ok(None),
            Some(1) if first.is_some() => Ok(first),
            _ => cell("target", "independent_occurrence_count"),
        }
    }

    pub(super) fn independent_routes(&self, modal_spell: bool) -> bool {
        if self
            .targets
            .iter()
            .all(|t| t.route() == Some(Route::Object))
        {
            return true;
        }
        self.variable_target_count().is_none()
            && self.targets.iter().all(|t| {
                (t.announcement.distinct_from.is_empty() || !modal_spell)
                    && !t.selection_id.contains('/')
                    && if modal_spell {
                        !t.announcement.optional
                            && matches!(
                                t.route(),
                                Some(Route::Player | Route::Entity | Route::Object | Route::Stack)
                            )
                    } else {
                        t.domain.is_player()
                            || t.domain.is_battlefield_permanent()
                            || t.route() == Some(Route::Entity)
                            || (t.route() == Some(Route::Stack) && !t.announcement.optional)
                    }
            })
            && (modal_spell || self.uses_mixed_entity_targets())
    }
}

/// CR 601.2d: a fixed total of at least one divided among the sole target
/// occurrence of objects or any targets, its slots at most the total (each
/// target receives at least one), each slot's share read by exactly one
/// damage hit to, or counter part on, that slot.
pub(super) fn validate_division(p: &SpellProgram, division: &kir::Division) -> Result<(), String> {
    let total = match &division.total {
        kir::Amount::Fixed { value } => value.to_u32().filter(|total| *total >= 1),
        _ => None,
    };
    let Some(total) = total else {
        return cell("division", "total");
    };
    let slots = p.targets.len();
    if p.variable_target_count().is_some()
        || slots == 0
        || (slots > 1 && p.target_group() != Some(slots))
        || slots as u32 > total
        || p.minimum_target_count() > slots
    {
        return cell("division", "occurrence");
    }
    if !matches!(p.targets[0].route(), Some(Route::Entity | Route::Object)) {
        return cell("division", "route");
    }
    let mut read = vec![0u32; slots];
    for Instruction::Kernel { node, .. } in &p.instructions {
        kir::visit_verbs(node, &mut |verb| {
            if let kir::Verb::Damage { hits, .. } = verb {
                for hit in hits {
                    if let kir::Amount::Var {
                        of: kir::Ref::DividedShare { slot },
                    } = hit.amount
                        && let Some(count) = read.get_mut(slot as usize)
                    {
                        *count += 1;
                    }
                }
            }
            if let kir::Verb::PutCounters { parts } = verb {
                for part in parts {
                    if let kir::Amount::Var {
                        of: kir::Ref::DividedShare { slot },
                    } = part.amount
                        && let Some(count) = read.get_mut(slot as usize)
                    {
                        *count += 1;
                    }
                }
            }
        });
    }
    if read.iter().any(|count| *count != 1) {
        return cell("division", "shares");
    }
    Ok(())
}

fn erase_member_slot(reference: &mut kir::Ref) {
    if let kir::Ref::Target { slot } = reference {
        *slot = 0;
    }
}

/// A count over the changing board has no per-member shape (CR 608.2h).
fn normalize_group_amount(amount: &mut kir::Amount) -> bool {
    use kir::{Amount, PlayerExpr};
    match amount {
        Amount::Count { .. }
        | Amount::Greatest { .. }
        | Amount::Least { .. }
        | Amount::Devotion { .. }
        | Amount::SpellTargets { .. } => return false,
        // These amounts have no evaluator in a standalone group leaf.
        Amount::CountPlayers { .. }
        | Amount::History { .. }
        | Amount::Total { .. }
        | Amount::Distinct { .. }
        | Amount::UpkeepsInControl { .. }
        | Amount::Votes { .. }
        | Amount::Share { .. }
        | Amount::CommanderIdentityColors { .. }
        | Amount::SignedStatOf { .. } => return false,
        Amount::Times { of, .. } | Amount::Fraction { of, .. } => {
            return normalize_group_amount(of);
        }
        Amount::Sum { terms } => return terms.iter_mut().all(normalize_group_amount),
        Amount::Difference {
            minuend,
            subtrahend,
        } => {
            return normalize_group_amount(minuend) && normalize_group_amount(subtrahend);
        }
        Amount::Var { of: object }
        | Amount::StatOf { object, .. }
        | Amount::CountersOn { object, .. }
        | Amount::BlockersOf { object, .. } => erase_member_slot(object),
        Amount::LifeOf { player } | Amount::PlayerCounters { player, .. } => match player {
            PlayerExpr::Is { who }
            | PlayerExpr::ControllerOf { object: who }
            | PlayerExpr::OwnerOf { object: who } => erase_member_slot(who),
            PlayerExpr::OpponentsOf { .. }
            | PlayerExpr::EachPlayer
            | PlayerExpr::Union { .. }
            | PlayerExpr::Where { .. } => return false,
        },
        Amount::CostPayments { .. } | Amount::Mutations {} | Amount::Fixed { .. } => {}
    }
    true
}

/// Compare independent leaves after erasing the member slot from their typed
/// operands. `group_leaf_slot` proves all target reads name that same member.
fn group_leaf_shape(node: &kir::Node, member: u32) -> Option<Verb> {
    use kir::{Change, CombatScope, DamageTo, Destination, Ref, SetExpr};
    if node.group_leaf_slot() != Some(member) {
        return None;
    }
    let mut verb = node.verb()?.clone();
    let recipient = match &mut verb {
        Verb::Damage { hits, .. } => {
            let [kir::DamageHit { to, amount }] = hits.as_mut_slice() else {
                return None;
            };
            let [DamageTo::Ref { who }] = to.as_mut_slice() else {
                return None;
            };
            if !normalize_group_amount(amount) {
                return None;
            }
            who
        }
        Verb::SetCombatRules {
            affects:
                CombatScope::Target {
                    target: SetExpr::One { object: target },
                },
            ..
        }
        | Verb::InstallRule {
            rule:
                kir::InstallableRule::Activation(kir::ActivationProhibition {
                    affects: target, ..
                }),
            ..
        } => target,
        Verb::PutCounters { parts } => match parts.as_mut_slice() {
            [
                kir::CounterPart {
                    on: SetExpr::One { object },
                    amount,
                    ..
                },
            ] => {
                if !normalize_group_amount(amount) {
                    return None;
                }
                object
            }
            _ => return None,
        },
        Verb::Continuous(kir::Lasting {
            hold:
                kir::Fixed {
                    what: SetExpr::One { object },
                    until: kir::Until::EndOfTurn,
                },
            changes,
        }) => {
            let independent = match changes.as_mut_slice() {
                [Change::PowerToughness { power, toughness }] => {
                    normalize_group_amount(power) && normalize_group_amount(toughness)
                }
                [Change::SwitchPowerToughness] => true,
                [change] if change.grants_unquoted() => true,
                _ => false,
            };
            if !independent {
                return None;
            }
            object
        }
        Verb::Move {
            what: SetExpr::One { object },
            to: Destination::OwnerHand | Destination::Exile { .. },
        } => object,
        _ => return None,
    };
    *recipient = Ref::Target { slot: 0 };
    Some(verb)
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

/// The targets of a trigger a resolution creates, whose text reads `event`
/// and, when `announced_x`, the X its payment chose. `modal` is the text of
/// one choice of its modes.
pub(in crate::kir) fn validate_resolution_targets(
    p: &SpellProgram,
    event: Option<&kir::EventPattern>,
    announced_x: bool,
    modal: bool,
) -> Result<(), String> {
    if matches!(
        p.variable_target_count(),
        Some(
            kir::VariableTargetCount::X
                | kir::VariableTargetCount::PerPlayer { .. }
                | kir::VariableTargetCount::Computed { .. }
        )
    ) || p.targets.iter().any(|t| {
        t.chooser != Chooser::Controller
            || t.stage != EvaluationStage::Announcement
            || !announced_x && t.has_announced_x_bound()
    }) {
        return cell("target", "resolution_trigger_announcement");
    }
    if !announced_x {
        reject_unannounced_search_x(p)?;
    }
    validate_target_bindings(p, None, modal, event, false)
}

/// One verb consumes the occurrence as a set. Later steps can read its
/// result. A resolution payment can guard the batch when it reads no targets.
fn batch_group_node(node: &kir::Node, count: usize) -> bool {
    match node.unnamed() {
        kir::Node::Do(verb) => verb.batches_targets(count),
        // CR 608.2b: the condition cannot read an absent target. Its
        // body must consume the same whole occurrence as an unguarded batch.
        kir::Node::If {
            condition,
            then,
            otherwise: None,
        } if kir::target_free_condition(condition) => batch_group_node(then, count),
        kir::Node::Optional {
            chooser,
            up_to: false,
            node,
        } if chooser.is_you() => {
            matches!(node.verb(), Some(verb @ kir::Verb::Destroy { .. }) if verb.batches_targets(count))
        }
        kir::Node::Seq(steps) => {
            kir::Node::sole_target_reader(steps).is_some_and(|step| batch_group_node(step, count))
        }
        kir::Node::IfPays {
            payer,
            payment:
                kir::ResolutionCost::Object {
                    cost:
                        ObjectCost::Chosen(ChosenObjectCost {
                            action: ChosenCostAction::Sacrifice,
                            ..
                        }),
                },
            node: body,
            ..
        } if payer.is_you() => batch_group_node(body, count),
        _ => false,
    }
}

fn validate_variable_targets(p: &SpellProgram) -> Result<(), String> {
    let mut targeted = p
        .instructions
        .iter()
        .filter_map(|Instruction::Kernel { node, .. }| {
            (!kir::target_slots(node).is_empty()).then_some(node)
        });
    let first = targeted.next();
    let followup = targeted.next();
    if p.targets.len() != 1
        || !first.is_some_and(|node| p.whole_target_set(node))
        || followup.is_some_and(|node| {
            !(matches!(p.variable_target_count(), Some(kir::VariableTargetCount::X))
                && matches!(node, kir::Node::If { .. })
                && batch_group_node(node, 1))
        })
        || targeted.next().is_some()
    {
        return cell("target", "variable_count_requires_one_batch_occurrence");
    }
    // CR 601.2c: one optional pick per player of an admitted set, each
    // limited to the permanents its player controls or the cards in its
    // player's graveyard.
    if let Some(players) = p.per_player_targets() {
        let spec = &p.targets[0];
        let pick = spec.domain.pick_atom();
        if !(matches!(players, kir::PlayerExpr::EachPlayer)
            || matches!(players, kir::PlayerExpr::OpponentsOf { player } if player.is_you()))
        {
            return cell("target", "per_player_set");
        }
        if !spec.announcement.optional
            || !spec
                .filter
                .as_ref()
                .and_then(|filter| filter.predicate.as_ref())
                .is_some_and(|predicate| predicate.0.contains(&pick))
        {
            return cell("target", "per_player_pick_unbound");
        }
    }
    Ok(())
}

/// CR 115.3, 601.2c, 608.2b: one counted occurrence. Battlefield
/// removal and tap status change every legal member in one
/// simultaneous event (CR 603.6a, 603.10a look-back sees the whole
/// group). Order-free actions are one independent leaf per member, so
/// an unchosen or illegal member skips exactly its own leaves: P/T
/// and keyword changes, counters, combat restrictions, a spell's own
/// damage, and moving a card from its owner's graveyard to hand or
/// exile.
fn validate_counted_target_group(
    p: &SpellProgram,
    count: usize,
    context: Option<Context>,
) -> Result<(), String> {
    let targeted: Vec<&kir::Node> = p
        .instructions
        .iter()
        .filter_map(|Instruction::Kernel { node, .. }| {
            (!kir::target_slots(node).is_empty()).then_some(node)
        })
        .collect();
    let battlefield = matches!(
        p.targets[0].domain,
        TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
    );
    let graveyard = matches!(
        p.targets[0].domain,
        TargetDomain::GraveyardCard { .. }
            | TargetDomain::OwnGraveyardCard
            | TargetDomain::OwnGraveyardCreatureCard
    );
    // CR 608.2f, 603.2c: counters on each legal member are one
    // simultaneous placement over the whole group.
    let placement = |node: &kir::Node| {
        battlefield
            && matches!(node.verb(),
                Some(verb @ kir::Verb::PutCounters { .. })
                    if matches!(verb.sole_counter_part(),
                        Some(kir::CounterPart { on: kir::SetExpr::Targets { slots }, .. })
                            if slots.iter().copied().eq(0..count as u32)))
    };
    // CR 400.7, 608.2b-c: whole-group instructions in turn ("tap them and
    // put a stun counter on each of them", "get +2/+2 and gain flying",
    // "deal 1 damage to each; they can't block").
    // Every one before the last keeps each member the same object, so
    // each acts on the legal members still there.
    let keeps = |node: &kir::Node| {
        matches!(
            node.verb(),
            Some(
                kir::Verb::Tap { .. }
                    | kir::Verb::Untap { .. }
                    | kir::Verb::PutCounters { .. }
                    | kir::Verb::Damage { .. }
                    | kir::Verb::Continuous(_)
                    | kir::Verb::SetCombatRules { .. }
            )
        )
    };
    // CR 120.3: damage dealt to several any-target members is one
    // event over the legal members.
    let any_target = p.targets[0].domain == TargetDomain::AnyDamageTarget;
    let whole = |node: &kir::Node| {
        (battlefield || graveyard) && (2..=7).contains(&count) && batch_group_node(node, count)
            || placement(node)
            || any_target
                && (2..=7).contains(&count)
                && matches!(node.verb(), Some(verb @ kir::Verb::Damage { .. })
                    if verb.batches_targets(count))
    };
    let batch = targeted.split_last().is_some_and(|(_, before)| {
        before.iter().all(|node| keeps(node)) && targeted.iter().all(|node| whole(node))
    });
    // Leaves come in runs of `count`: member `k` of a run reads slot `k`
    // and the run's leaves are one action up to that slot, so a leaf that
    // reads only some members cannot silently skip the rest.
    let order_free = |node: &kir::Node| match node.verb() {
        // CR 701.35a: each detained member's activation ban is its own
        // rule change, so the run installs no ordering between members.
        Some(
            kir::Verb::PutCounters { .. }
            | kir::Verb::SetCombatRules { .. }
            | kir::Verb::InstallRule {
                rule: kir::InstallableRule::Activation(_),
                ..
            },
        ) => battlefield,
        Some(verb) if verb.temporary_modification().is_some() => battlefield,
        Some(kir::Verb::Damage { .. }) => battlefield && context == Some(Context::Spell),
        Some(kir::Verb::Move {
            to: kir::Destination::OwnerHand | kir::Destination::Exile { .. },
            ..
        }) => graveyard,
        _ => false,
    };
    let leaves = !targeted.is_empty()
        && targeted.len().is_multiple_of(count)
        && targeted.chunks(count).all(|run| {
            let Some(shape) = group_leaf_shape(run[0], 0) else {
                return false;
            };
            order_free(run[0])
                && run
                    .iter()
                    .enumerate()
                    .skip(1)
                    .all(|(k, node)| group_leaf_shape(node, k as u32).as_ref() == Some(&shape))
        });
    if !(batch || leaves) {
        return cell("target", "group_requires_batch_or_order_free_leaves");
    }
    Ok(())
}

fn validate_optional_target(p: &SpellProgram) -> Result<(), String> {
    // CR 601.2c: omitting one object must still identify every
    // following occurrence in the dense announcement.
    let optional = p
        .omitted_target(p.minimum_target_count())?
        .ok_or("missing optional target")?;
    if !p.targets[optional + 1..]
        .iter()
        .all(|t| t.domain.is_player())
        || p.targets[optional].route() != Some(Route::Object)
    {
        return cell("target", "up_to_requires_independent_object_slot");
    }
    // CR 608.2b: resolution skips an entire instruction, except
    // batches and counter parts that handle absent members themselves.
    let slot = optional as u32;
    for Instruction::Kernel { node, .. } in &p.instructions {
        if kir::target_slots(node).contains(&slot)
            && !p.whole_target_set(node)
            && !node.places_without_target(slot)
            && !kir::requires_target(node, slot)
        {
            return cell("target", "up_to_would_skip_independent_work");
        }
    }
    Ok(())
}

fn validate_target_domain_and_filter(
    p: &SpellProgram,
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
                            per_player: p.per_player_targets().is_some(),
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

pub(super) fn validate_target_bindings(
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
            || p.target_group().is_some()
            || p.variable_target_count().is_some()
            || p.has_optional_targets()
            || !p.targets[0].announcement.distinct_from.is_empty())
    {
        return cell("target", "cross_zone_requires_one_required_slot");
    }
    if !modal && p.targets.iter().any(|target| target.mode.is_some()) {
        return cell("target", "mode_outside_modal_selection");
    }
    // CR 115.1d, 601.2c, 608.2b: zero targets is a legal announcement.
    if p.targets.iter().any(|t| t.selection_id.contains('/')) && p.target_group().is_none() {
        return cell("target", "group_identity_outside_one_group");
    }
    if p.variable_target_count().is_some() {
        validate_variable_targets(p)?;
    } else if let Some(count) = p.target_group() {
        validate_counted_target_group(p, count, context)?;
    } else if p.has_optional_targets() {
        validate_optional_target(p)?;
    }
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
        let announcement = &target.announcement;
        let entity = |route| matches!(route, Some(Route::Object | Route::Player | Route::Entity));
        let route = target.route();
        if announcement
            .distinct_from
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
            || announcement.distinct_from.iter().any(|slot| {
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
    if !p.independent_routes(modal && context == Some(Context::Spell))
        && p.targets
            .windows(2)
            .any(|pair| pair[0].domain != pair[1].domain || pair[0].filter != pair[1].filter)
    {
        return Err("mixed target domains or filters are unsupported".into());
    }
    for t in &p.targets {
        validate_target_domain_and_filter(p, t, event, linked_type)?;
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
