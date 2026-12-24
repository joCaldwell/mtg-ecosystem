use super::costs::{cost_conditions, spell_costs, ungated};
use super::targets::{reject_unannounced_search_x, validate_division, validate_program_targets};
use super::{cell, name};
use crate::*;

/// One ordinary instruction program of any context.
pub(in crate::kir::tiers) fn program(
    p: &SpellProgram,
    context: Context,
    source_zone: FunctioningZone,
    event: Option<&kir::EventPattern>,
    announced_x: bool,
) -> Result<(), String> {
    let in_combat = event.is_some_and(kir::EventPattern::only_in_combat);
    validate_program(
        &[],
        p,
        context,
        source_zone,
        event,
        announced_x,
        false,
        false,
        false,
        false,
        in_combat,
        kir::Links::default(),
        false,
    )
}

/// CR 603.7, 603.12: a created trigger's text belongs to the block that
/// prints it. A reflexive trigger ends the program; what the same words make
/// last ("If it would leave the battlefield, exile it instead") may follow it
/// (CR 603.7a).
fn validate_resolution_followups(p: &SpellProgram) -> Result<(), String> {
    for (offset, Instruction::Kernel { node, source_block }) in p.instructions.iter().enumerate() {
        let Some(followup) = node.resolution_followup() else {
            continue;
        };
        // CR 603.7c: "that turn" is the one the instruction just before added.
        if let kir::Node::Delayed { waits, .. } = followup
            && waits.turn == Some(kir::NamedTurn::That)
            && !(offset.checked_sub(1)).is_some_and(|before| p.instructions[before].adds_own_turn())
        {
            return cell("program", "delayed_trigger_names_no_added_turn");
        }
        let elsewhere = |i: &Instruction| i.source_block() != *source_block;
        let more = |i: &Instruction| {
            elsewhere(i) || !matches!(i.verb(), Some(kir::Verb::InstallReplacement { .. }))
        };
        let mut texts = followup.created_programs();
        if texts.any(|text| text.instructions.iter().any(elsewhere))
            || matches!(followup, kir::Node::Reflexive { .. })
                && p.instructions[offset + 1..].iter().any(more)
        {
            return cell("program", "resolution_trigger_final_instruction_and_label");
        }
    }
    Ok(())
}

pub(super) fn validate_program(
    own: &[CastOption],
    p: &SpellProgram,
    context: Context,
    source_zone: FunctioningZone,
    event: Option<&kir::EventPattern>,
    announced_x: bool,
    modal: bool,
    single_cost_object: bool,
    exiles_source: bool,
    chosen_counter_removal: bool,
    in_combat: bool,
    links: kir::Links,
    aura: bool,
) -> Result<(), String> {
    if p.functioning_zone != FunctioningZone::Stack
        || p.resolution != SpellResolution::Instructions
        // CR 608.2: a spell with only casting keywords resolves doing nothing.
        || p.instructions.is_empty() && !(context == Context::Spell && !modal && p.targets.is_empty())
        // CR 602.5d: only an activated ability may carry sorcery timing.
        || (context == Context::Triggered && p.timing != SpellTiming::Instant)
    {
        return cell("program", "extra_costs_or_resolution");
    }
    // CR 702.33d: a "kicked" condition reads a cost this spell declares.
    let mut paid = vec![];
    let announced: BTreeSet<u32> = p
        .instructions
        .iter()
        .flat_map(|Instruction::Kernel { node, .. }| kir::target_slots(&ungated(node)))
        .collect();
    for Instruction::Kernel { node, .. } in &p.instructions {
        cost_conditions(node, &announced, &mut paid)?;
    }
    // CR 702.33d: a triggered program reads its card's costs; `triggered` checks those.
    if context != Context::Triggered
        && paid
            .iter()
            .any(|paid| context == Context::Activated || modal || !names_extras(own, paid))
    {
        return cell("program", "undeclared_cost_condition");
    }
    if let Some(t) = p
        .targets
        .iter()
        .find(|t| t.chooser != Chooser::Controller || t.stage != EvaluationStage::Announcement)
    {
        return cell(
            "target",
            format!("{}:announcement:{}", t.slot, name(&context)),
        );
    }
    // CR 107.3a, 107.3m: a trigger reading an earlier cast's X has
    // no announcement of its own for these comparisons.
    if !announced_x || context == Context::Triggered {
        let bound = |target: &TargetSpec| {
            target.has_announced_x_bound()
                || matches!(&target.together, Some(Together::TotalAtMost { amount, .. })
                    if amount.is_announced_x() && !announced_x)
        };
        if p.targets.iter().any(bound) {
            return cell("target", "comparison_requires_announced_x");
        }
        reject_unannounced_search_x(p)?;
    }
    // An X-sized target group needs an announced X. For an enters trigger
    // that X is the entering spell's (CR 107.3m), read from history when the
    // trigger is put on the stack; those trigger-time reads (core
    // `api/decision/build.rs`, `divided_counters.rs`) have no admitted
    // consumer yet.
    if p.targets.iter().any(|t| t.number.is_x()) && !announced_x {
        return cell("target", "variable_group_requires_announced_x");
    }
    // CR 601.2c, 603.3d: a computed count is read once, as the targets are
    // announced; it may read nothing that exists only later.
    for target in &p.targets {
        let Some(count) = target.number.computed_count() else {
            continue;
        };
        let own = if modal && context == Context::Spell {
            &[]
        } else {
            own
        };
        if !count.announcement_readable(context, own) {
            return cell("target", "computed_count_reads_resolution");
        }
        // An exact count is checked against the payments the spell keeps, so
        // it reads nothing else, and it is never zero (CR 115.6).
        if !target.number.is_optional()
            && !(context == Context::Spell && count.per_payment().is_some_and(|n| n.base > 0))
        {
            return cell("target", "exact_computed_count");
        }
    }
    if let Some(division) = &p.division {
        validate_division(p, division, context, own)?;
    }
    validate_program_targets(p, Some(context), modal, event, links)?;
    let env = kir::Env {
        cast_options: own,
        given: None,
        in_combat,
        links,
        aura,
        granted: false,
        context,
        source_zone,
        targets: &p.targets,
        event,
        announced_x,
        divided: p.division.is_some(),
        single_cost_object,
        exiles_source,
        chosen_counter_removal,
    };
    // CR 608.2c, n: the resolving spell's own shuffle or exile completes
    // the invocation when its source leaves the stack.
    if p.instructions
        .iter()
        .enumerate()
        .any(|(index, instruction)| {
            context == Context::Spell
                && instruction
                    .verb()
                    .and_then(kir::Verb::spell_departure)
                    .is_some()
                && (index + 1 != p.instructions.len()
                    || p.resolution != SpellResolution::Instructions)
        })
    {
        return cell("program", "resolving_spell_departure_must_be_final");
    }
    validate_resolution_followups(p)?;
    let mut used = BTreeSet::new();
    let mut names = kir::Names::default();
    for (index, Instruction::Kernel { node, source_block }) in p.instructions.iter().enumerate() {
        let last = index + 1 == p.instructions.len();
        used.extend(
            kir::check_next(node, &env, &mut names, last)
                .map_err(|error| error.at_source_block(*source_block))?
                .target_slots,
        );
    }
    // CR 601.2c: a player only another target's description names is announced.
    used.extend(
        (p.targets.iter())
            .filter_map(|target| target.owned_by())
            .filter_map(|player| player.target_slot()),
    );
    if used.len() != p.targets.len() {
        return Err("unused target occurrence".into());
    }
    Ok(())
}

pub(super) fn check_spell_programs(
    d: &Definition,
    chosen_graveyard_cost: bool,
) -> Result<(), String> {
    if matches!(
        d.characteristics.kind,
        CardKind::Instant | CardKind::Sorcery
    ) {
        if let Some(modal) = &d.modal_spell {
            modal_shape(
                d.spell.as_ref().ok_or("missing spell program")?,
                modal,
                Context::Spell,
            )?;
            modal_costs(d, modal)?;
            modal_links(d, modal)?;
            for &mask in modal.selections.keys() {
                if modal
                    .selected_cost_terms(mask, false)?
                    .iter()
                    .any(|term| term.chosen_object().is_some())
                    && chosen_graveyard_cost
                {
                    return cell("modal", "combined_object_cost");
                }
            }
        }
        if d.modal_spell.is_none() && !spell_costs(d) {
            return cell("program", "extra_costs_or_resolution");
        }
        for variant in d.spell_programs() {
            if d.modal_spell.as_ref().and_then(|m| m.selections.get(&0)) != Some(variant) {
                validate_program(
                    &d.cast_options,
                    variant,
                    Context::Spell,
                    FunctioningZone::Stack,
                    None,
                    d.cost_announces_x(),
                    d.modal_spell.is_some(),
                    super::super::spell_cost_object(d),
                    false,
                    false,
                    false,
                    kir::Links::default(),
                    false,
                )?;
            }
        }
    }
    Ok(())
}

/// CR 607.2i, 702.33d: `paid` names optional costs the spell's caster may
/// announce, of a card with these cast options.
fn names_extras(own: &[CastOption], paid: &PaidOptions) -> bool {
    matches!(paid, PaidOptions::Own(keys) if !keys.is_empty()
    && keys.iter().all(|key| key.of(own).is_some_and(|option| !option.required())))
}

/// CR 601.2b, 700.2a: a modal spell takes additional costs only as one
/// optional cost that sets how many modes its caster chooses.
fn modal_costs(d: &Definition, modal: &ModalSpell) -> Result<(), String> {
    let extras: Vec<_> = d
        .keyed_cast_options()
        .filter(|(_, option)| option.announced_extra() || option.required())
        .collect();
    let Some((range, keys)) =
        modal
            .conditional_count
            .as_ref()
            .and_then(|range| match &range.condition {
                ModalCountCondition::ChosenOption { chosen_options } => {
                    Some((range, chosen_options))
                }
                ModalCountCondition::Board(_) => None,
            })
    else {
        return if extras.is_empty() {
            Ok(())
        } else {
            cell("modal", "announcement_shape")
        };
    };
    let valid = matches!(extras.as_slice(), [(key, option)]
    if keys.as_slice() == [*key]
        && option.optional()
        && if option.keyword == Some(CastKeyword::Kicker) {
            // This engine offers the kicker before the modes, so paying
            // it must keep every choice that made the spell castable.
            range.min <= modal.min && range.max >= modal.max
        } else {
            (modal.min, modal.max) == (1, 1)
                && (range.min, range.max) == (2, 2)
                && modal.labels.len() == 2
                && matches!(option.terms.as_slice(), [term]
                    if term.chosen_counter_placement().is_some())
        });
    if !valid || !spell_costs(d) {
        return cell("modal", "conditional-count-cost");
    }
    Ok(())
}

/// CR 607.2d: the modes a permanent keeps are under a link of their own.
pub(super) fn modal_links(d: &Definition, modal: &ModalSpell) -> Result<(), String> {
    let Some(unchosen) = &modal.unchosen else {
        return Ok(());
    };
    let modes = (d.activated.iter().filter_map(|a| a.modal.as_ref()))
        .chain(d.triggered.iter().filter_map(|a| a.modal.as_ref()))
        .filter_map(|modal| Some(modal.unchosen.as_ref()?.link));
    let links = modes.chain(d.kept_choices().map(|(link, ..)| link));
    match links.filter(|link| *link == unchosen.link).count() {
        1 => Ok(()),
        _ => cell("modal", "unchosen_link"),
    }
}

/// CR 608.2b: whether an instruction of a selection with several targets
/// resolves correctly while any of them is illegal. An action that loses its
/// target does nothing, and the other steps of a sequence still act (CR
/// 608.2c).
fn survives_lost_target(node: &kir::Node, ability: bool) -> bool {
    let action = |node: &kir::Node| {
        let slots = kir::target_slots(node);
        // A single action can read multiple targets when it needs all of
        // them (both fighters, or a damage source and its recipient). Only
        // spells admit general joint actions; a trigger retains its existing
        // two-fighter limit (CR 701.14b).
        let joint = !ability || matches!(node.verb(), Some(kir::Verb::Fight { .. }));
        slots.is_empty()
            || node.verb().is_some()
                && (slots.len() == 1
                    || joint
                        && kir::target_uses(node)
                            .into_iter()
                            .all(|target| kir::requires_target(node, target)))
    };
    match node.unnamed() {
        kir::Node::Seq(steps) => steps.iter().all(action),
        // CR 118.12a: a payment can be skipped only for a single required
        // target.
        kir::Node::UnlessPays { node: acted, .. } => {
            let slots = kir::target_slots(node);
            slots.is_empty()
                || acted.verb().is_some()
                    && slots.len() == 1
                    && kir::target_uses(node)
                        .into_iter()
                        .all(|target| kir::needs_target(node, target))
        }
        node => action(node),
    }
}

/// CR 700.2a–d: a selection announces the targets of its chosen modes.
/// Fixed spell selections can also announce independent player and permanent
/// slots; a trigger's selection announces its modes' slots as a trigger's
/// program does (CR 603.3c-d), and an activation's at most one.
pub(in crate::kir) fn modal_shape(
    base: &SpellProgram,
    modal: &ModalSpell,
    context: Context,
) -> Result<(), String> {
    let ability = context != Context::Spell;
    let count = modal.labels.len();
    if let Some(range) = &modal.conditional_count {
        if context == Context::Activated {
            return cell("modal", "conditional-count-context");
        }
        if modal.repeat
            || modal.mode_cost.is_some()
            || range.min > range.max
            || range.max as usize > count
            || (range.min, range.max) == (modal.min, modal.max)
        {
            return cell("modal", "conditional-count-shape");
        }
        match &range.condition {
            ModalCountCondition::Board(condition) => {
                kir::check_cond(kir::CondSite::SpellAnnouncement, condition)
                    .map_err(|error| format!("cell:modal:conditional-count-condition:{error}"))?;
            }
            // CR 607.2i: only a spell declares the option (`modal_costs`).
            ModalCountCondition::ChosenOption { .. } if context == Context::Spell => {}
            ModalCountCondition::ChosenOption { .. } => {
                return cell("modal", "conditional-count-cost");
            }
        }
    }
    let choices = modal.announced_choices();
    if !(2..=ModalSpell::MAX_MODES).contains(&count)
        || modal.labels.iter().any(|label| label.trim().is_empty())
        || modal.max == 0
        || modal.min > modal.max
        || (!modal.repeat && modal.max as usize > count)
        || (modal.repeat && ability)
        || choices.is_empty()
        || !modal.selections.keys().eq(choices.keys())
        || base.functioning_zone != FunctioningZone::Stack
        || base.resolution != SpellResolution::Instructions
        || !base.targets.is_empty()
        || !base.instructions.is_empty()
    {
        return cell("modal", "announcement_shape");
    }
    // Modes used up or chosen by another: one plain count.
    let plain = !modal.repeat
        && !modal.up_to_x
        && modal.conditional_count.is_none()
        && modal.mode_cost.is_none();
    if (modal.unchosen.is_some() && !(ability && plain && (modal.min, modal.max) == (1, 1)))
        || (modal.chooser != ModeChooser::You && !plain)
    {
        return cell("modal", "announcement_shape");
    }
    if let Some(crate::ModeCost::PerMode { costs }) = &modal.mode_cost {
        if ability || modal.repeat || modal.min != 1 || costs.len() != count {
            return cell("modal", "mode_cost_shape");
        }
        for cost in costs {
            crate::ModeCost::validate_terms(&[CostTerm::Mana { cost: cost.clone() }])?;
        }
    } else if let Some(cost) = &modal.mode_cost {
        let terms = match cost {
            crate::ModeCost::All { terms } if (modal.max as usize) < count => terms,
            crate::ModeCost::EachBeyondFirst { terms } if modal.max as usize == count => terms,
            _ => return cell("modal", "mode_cost_shape"),
        };
        if ability || modal.repeat || modal.min != 1 {
            return cell("modal", "mode_cost_shape");
        }
        crate::ModeCost::validate_terms(terms)?;
    }
    for (&mask, variant) in &modal.selections {
        if mask == 0 {
            if variant != base {
                return cell("modal", "zero_selection_shape");
            }
            continue;
        }
        if variant.instructions.is_empty()
            || variant.timing != base.timing
            || variant
                .instructions
                .iter()
                .any(|i| i.source_block() != modal.source_block)
            || (variant.targets.len() > 1 && context == Context::Activated)
            || (variant.targets.len() > 1
                && variant.instructions.iter().any(|instruction| {
                    let Instruction::Kernel { node, .. } = instruction;
                    // CR 608.2b: an action still acts on the targets that
                    // are left.
                    let survives = kir::target_uses(node)
                        .into_iter()
                        .all(|target| variant.survives_without(node, target));
                    !survives && !survives_lost_target(node, ability)
                }))
        {
            return cell("modal", "selection_shape");
        }
        // CR 700.2c-d: every slot names one of the announced modes.
        let modes = choices.get(&mask).map_or(0, Vec::len);
        if variant
            .targets
            .iter()
            .any(|target| target.mode.is_none_or(|mode| usize::from(mode) >= modes))
        {
            return cell("modal", "target_mode");
        }
    }
    Ok(())
}
