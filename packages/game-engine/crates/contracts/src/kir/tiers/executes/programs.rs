use super::costs::{cost_conditions, spell_costs, ungated};
use super::targets::{
    domain, reject_unannounced_search_x, validate_division, validate_target_bindings,
};
use super::{ACTIVATED, SPELL, TRIGGERED, cell, name};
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
        false,
        false,
    )
}

fn validate_resolution_followups(p: &SpellProgram, context: Context) -> Result<(), String> {
    let followups: Vec<_> = p
        .instructions
        .iter()
        .enumerate()
        .filter_map(|(offset, i)| match i {
            Instruction::Kernel { node, source_block } => node
                .resolution_followup()
                .map(|(followup, program)| (offset, followup, program, *source_block)),
        })
        .collect();
    if let [(offset, node, body, source_block)] = followups.as_slice() {
        // CR 400.7, 603.7c: only a plain battlefield move may have
        // intervening continuous effects. Other captures stay adjacent.
        if let kir::Node::Delayed {
            capture_from: Some(producer),
            ..
        } = node
        {
            let producer = *producer as usize;
            let exiles = matches!(
                body.instructions.as_slice(),
                [Instruction::Kernel {
                    node: kir::Node::Do(kir::Verb::Move {
                        what: kir::SetExpr::Captured {},
                        to: kir::Destination::Exile { .. },
                    }),
                    ..
                }]
            );
            let returns = matches!(body.instructions.as_slice(),
                [Instruction::Kernel { node, .. }] if node.returns_captured_members());
            let admitted = p.instructions.get(producer..*offset).is_some_and(|range| {
                if !returns && Instruction::captures_battlefield_move(range, *source_block) {
                    return true;
                }
                let [instruction] = range else {
                    return false;
                };
                instruction.source_block() == *source_block
                    && (if returns {
                        instruction.battlefield_exile_set(&p.targets)
                    } else {
                        (instruction.is_entry_effect_move()
                            && context == Context::Activated
                            && exiles)
                            || instruction.controller_creation().is_some()
                    })
            });
            if !admitted {
                return cell("program", "delayed_capture_requires_preceding_move");
            }
        }
        if *offset + 1 != p.instructions.len()
            || body
                .instructions
                .iter()
                .any(|i| i.source_block() != *source_block)
        {
            return cell("program", "resolution_trigger_final_instruction_and_label");
        }
    } else if !followups.is_empty() {
        // CR 603.7a: several delayed triggers, each from its own printed
        // block, end the program; none captures a move or an event object.
        let first = p.instructions.len() - followups.len();
        let admitted =
            followups
                .iter()
                .enumerate()
                .all(|(index, (offset, node, body, source_block))| {
                    *offset == first + index
                        && matches!(
                            node,
                            kir::Node::Delayed {
                                capture_from: None,
                                capture_event_object: None,
                                ..
                            }
                        )
                        && body
                            .instructions
                            .iter()
                            .all(|i| i.source_block() == *source_block)
                });
        if !admitted {
            return cell("program", "multiple_resolution_triggers");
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
    exiles_graveyard_source: bool,
    chosen_counter_removal: bool,
    in_combat: bool,
    linked_type: bool,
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
    let bit = match context {
        Context::Spell => SPELL,
        Context::Activated => ACTIVATED,
        Context::Triggered => TRIGGERED,
    };
    if let Some(t) = p.targets.iter().find(|t| {
        domain(&t.domain).is_none_or(|(_, contexts)| contexts & bit == 0)
            || t.chooser != Chooser::Controller
            || t.stage != EvaluationStage::Announcement
    }) {
        return cell("target", format!("{}:{}", name(&t.domain), name(&context)));
    }
    // CR 107.3a, 107.3m: a trigger reading an earlier cast's X has
    // no announcement of its own for these comparisons.
    if !announced_x || context == Context::Triggered {
        if p.targets.iter().any(TargetSpec::has_announced_x_bound) {
            return cell("target", "comparison_requires_announced_x");
        }
        reject_unannounced_search_x(p)?;
    }
    // An X-sized target group needs an announced X. For an enters trigger
    // that X is the entering spell's (CR 107.3m), read from history when the
    // trigger is put on the stack; those trigger-time reads (core
    // `api/decision/build.rs`, `divided_counters.rs`) have no admitted
    // consumer yet.
    if matches!(p.variable_target_count(), Some(kir::VariableTargetCount::X)) && !announced_x {
        return cell("target", "variable_group_requires_announced_x");
    }
    // CR 601.2c, 603.3d: a computed count is read once, as the targets are
    // announced; it may read nothing that exists only later.
    if let Some(kir::VariableTargetCount::Computed { count }) = p.variable_target_count() {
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
        if p.minimum_target_count() > 0
            && !(context == Context::Spell && count.per_payment().is_some_and(|n| n.base > 0))
        {
            return cell("target", "exact_computed_count");
        }
    }
    if let Some(division) = &p.division {
        validate_division(p, division)?;
    }
    validate_target_bindings(p, Some(context), modal, event, linked_type)?;
    let env = kir::Env {
        cast_options: own,
        in_combat,
        linked_type,
        aura,
        granted: false,
        context,
        source_zone,
        targets: &p.targets,
        event,
        announced_x,
        divided: p.division.is_some(),
        single_cost_object,
        exiles_graveyard_source,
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
    validate_resolution_followups(p, context)?;
    let mut used = BTreeSet::new();
    for Instruction::Kernel { node, source_block } in &p.instructions {
        used.extend(
            kir::check(node, &env)
                .map_err(|error| error.at_source_block(*source_block))?
                .target_slots,
        );
    }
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
                    false,
                    false,
                )?;
            }
        }
    }
    Ok(())
}

/// CR 607.2i, 702.33d: `paid` names additional costs the spell's caster may
/// announce, of a card with these cast options.
fn names_extras(own: &[CastOption], paid: &PaidOptions) -> bool {
    matches!(paid, PaidOptions::Own(keys) if !keys.is_empty()
    && keys.iter().all(|CastOptionKey::Printed(index)| {
        own.get(usize::from(*index)).is_some_and(CastOption::optional)
    }))
}

/// CR 601.2b, 700.2a: a modal spell takes additional costs only as one
/// optional cost that sets how many modes its caster chooses.
fn modal_costs(d: &Definition, modal: &ModalSpell) -> Result<(), String> {
    let extras: Vec<_> = d
        .keyed_cast_options()
        .filter(|(_, option)| option.optional() || option.required())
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
        let joint = !ability || matches!(node, kir::Node::Do(kir::Verb::Fight { .. }));
        slots.is_empty()
            || matches!(node, kir::Node::Do(_))
                && (slots.len() == 1
                    || joint && slots.iter().all(|&slot| kir::requires_target(node, slot)))
    };
    match node {
        kir::Node::Seq(steps) => steps.iter().all(action),
        // CR 118.12a: a payment can be skipped only for a single required
        // target.
        kir::Node::UnlessPays { node: acted, .. } => {
            let slots = kir::target_slots(node);
            slots.is_empty()
                || matches!(**acted, kir::Node::Do(_))
                    && slots.len() == 1
                    && slots.iter().all(|&slot| kir::needs_target(node, slot))
        }
        node => action(node),
    }
}

/// CR 700.2a–d: a selection announces the targets of its chosen modes.
/// Fixed spell selections can also announce independent player and permanent
/// slots; a trigger's selection announces its modes' slots as a trigger's
/// program does (CR 603.3c-d), and an activation's at most one.
pub(super) fn modal_shape(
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
        || base.variable_target_count().is_some()
        || !base.instructions.is_empty()
    {
        return cell("modal", "announcement_shape");
    }
    if let Some(cost) = &modal.mode_cost {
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
            || (variant.targets.len() > 1
                && match context {
                    // CR 115.3: one counted group is one occurrence.
                    Context::Spell => {
                        variant.target_group().is_none() && !variant.independent_routes(true)
                    }
                    Context::Triggered => false,
                    Context::Activated => true,
                })
            || (variant.targets.len() > 1
                && variant.target_group().is_none()
                && variant.instructions.iter().any(|instruction| {
                    let Instruction::Kernel { node, .. } = instruction;
                    // CR 608.2b: one action over every target as a set
                    // still acts on the legal ones.
                    let whole = !ability && variant.whole_target_set(node);
                    !whole && !survives_lost_target(node, ability)
                }))
            || (ability && variant.has_optional_targets())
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
