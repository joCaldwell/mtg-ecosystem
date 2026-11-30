//! CR 601.2b–c, 602.2b, 603.3c, 700.2a–d, 608.2c: choose distinct printed
//! modes before announcing targets. Each choice runs its modes in their
//! printed order. Spells, activated and triggered abilities share one
//! declaration; each mode lowers through its block's ordinary lowerer.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::ModeCost;

fn unsupported_modal(detail: &str) -> Failure {
    unsupported("effects.steps", format!("verb:modal:{detail}"))
}

pub(super) fn declared(effects: &[ast::Sentence]) -> bool {
    effects.iter().any(|sentence| {
        sentence
            .steps
            .iter()
            .any(|step| matches!(step, ast::Effect::Modal(_)))
    })
}

/// CR 605.1a: an untargeted activated ability that could add mana is a mana
/// ability, which never uses the stack. A modal activation with a mode that
/// adds mana is outside the modal and mana tables alike.
pub(super) fn reject_mana_modes(effects: &[ast::Sentence]) -> Result<(), Failure> {
    let steps = effects.iter().flat_map(|sentence| {
        sentence.steps.iter().chain(
            sentence
                .otherwise
                .iter()
                .flat_map(|otherwise| &otherwise.steps),
        )
    });
    for step in steps {
        let mut adds_mana = false;
        step.visit_operands(|_, node| {
            adds_mana |= matches!(node, ast::AbilityNode::Effect(ast::Effect::AddMana(_)));
        });
        if adds_mana {
            return Err(unsupported_modal("mana_ability"));
        }
    }
    Ok(())
}

/// Where the printed "choose" phrase starts: a spell's whole first line, a
/// triggered ability's first line after its trigger condition (", choose")
/// or an activated ability's after its cost (": Choose").
#[derive(Clone, Copy)]
pub(super) enum Header {
    Spell,
    Triggered,
    Activated,
}

/// The printed declaration: its count, its labels and each option's effects,
/// with every option certified as exactly its printed bullet.
struct Printed<'a> {
    min: u32,
    max: u32,
    labels: Vec<String>,
    options: &'a [ast::ModalOption],
    repeat: bool,
}

fn printed<'a>(
    effects: &'a [ast::Sentence],
    text: &str,
    header: Header,
    site: &control::Site<'_>,
) -> Result<Printed<'a>, Failure> {
    let [sentence] = effects else {
        return Err(unsupported_modal("siblings"));
    };
    let ast::Sentence {
        condition: None,
        condition_kind: None,
        condition_position: None,
        steps,
        otherwise: None,
        bindings: None,
        after_conditional: None,
    } = sentence
    else {
        return Err(unsupported_modal("sentence"));
    };
    let [step] = steps.as_slice() else {
        return Err(unsupported_modal("siblings"));
    };
    let ast::Effect::Modal(step) = step else {
        return Err(unsupported_modal("declaration"));
    };
    let ast::EffectModal {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        count,
        options,
        allow_repeat,
        random: None,
        keyword: None,
        unchosen: None,
        conditional_count: None,
        distinct_target_players: None,
        chooser: None,
    } = step.as_ref()
    else {
        return Err(unsupported_modal("declaration"));
    };
    for option in options {
        let ast::ModalOption {
            effects: _,
            label: _,
            additional_cost: None,
            weight: None,
        } = option
        else {
            return Err(unsupported_modal("declaration"));
        };
    }
    let len = options.len();
    if !(2..=ModalSpell::MAX_MODES).contains(&len) {
        return Err(unsupported_modal("option_count"));
    }
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    // CR 603.3c, 602.2b: an ability's header precedes the same phrase.
    let phrase = match header {
        Header::Spell => Some(first),
        Header::Triggered => first
            .split_once(", choose ")
            .filter(|(condition, _)| !condition.is_empty())
            .map(|(_, rest)| rest),
        Header::Activated => first
            .split_once(": Choose ")
            .filter(|(cost, _)| !cost.is_empty())
            .map(|(_, rest)| rest),
    };
    let phrase = match (header, phrase) {
        (Header::Spell, Some(p)) => p.strip_prefix("Choose "),
        (_, p) => p,
    };
    let repeat = matches!(header, Header::Spell)
        && phrase == Some("three. You may choose the same mode more than once.");
    if allow_repeat.is_some() != repeat {
        return Err(unsupported_modal("printed_repeat"));
    }
    use ast::ModalCount as Count;
    let exactly = |exactly| Count::Exactly(Box::new(ast::ModalCountExactly { exactly }));
    let range = |min, max| Count::Min(Box::new(ast::ModalCountMin { min, max }));
    let at_least = |at_least| Count::AtLeast(Box::new(ast::ModalCountAtLeast { at_least }));
    let (expected, min, max) = match phrase {
        Some("one —") => (exactly(1), 1, 1),
        Some("up to one —") => (range(0, 1), 0, 1),
        Some("any number —") => (at_least(0), 0, len as u32),
        Some("two —") => (exactly(2), 2, 2),
        Some("three. You may choose the same mode more than once.") if repeat => (exactly(3), 3, 3),
        Some("one or both —") if len == 2 => (range(1, 2), 1, 2),
        Some("one or more —") => (at_least(1), 1, len as u32),
        _ => return Err(unsupported_modal("printed_count")),
    };
    if **count != expected {
        return Err(unsupported_modal("count_disagrees_with_print"));
    }
    let labels = lines
        .map(|line| line.strip_prefix("• ").filter(|label| !label.is_empty()))
        .collect::<Option<Vec<_>>>()
        .filter(|labels| labels.len() == len)
        .ok_or_else(|| unsupported_modal("printed_options"))?;
    let segments = site.resolution.segments(site.index)?;
    for (index, (bullet, option)) in labels.iter().zip(options).enumerate() {
        // CR 207.2c–d: ability words and flavor words have no rules meaning.
        // Check the archive label against the same certified printed bullet.
        if let Some(label) = &option.label
            && !bullet.split_once(" — ").is_some_and(|(prefix, body)| {
                prefix == label && !prefix.trim().is_empty() && !body.trim().is_empty()
            })
        {
            return Err(unsupported_modal("printed_option_label"));
        }
        let path = format!("/effects/0/steps/0/options/{index}");
        let mut covered = segments
            .iter()
            .filter(|(fields, ..)| fields.as_slice() == [path.as_str()]);
        if !covered
            .next()
            .is_some_and(|(_, start, end)| text.get(*start..*end) == Some(*bullet))
            || covered.next().is_some()
        {
            return Err(unsupported_modal("uncertified_option"));
        }
    }
    Ok(Printed {
        min,
        max,
        labels: labels.into_iter().map(str::to_owned).collect(),
        options,
        repeat,
    })
}

/// Each legal set of distinct modes, its modes' targets and instructions in
/// printed order (CR 700.2d, 608.2c). The archive numbers occurrences
/// across all modes. Executable selections number only their chosen targets.
fn declaration(
    modes: Vec<SpellProgram>,
    declared: Printed<'_>,
    timing: SpellTiming,
    site: &control::Site<'_>,
    mode_cost: Option<ModeCost>,
    combine: impl Fn(&[usize], &Printed<'_>) -> Result<SpellProgram, Failure>,
) -> Result<ModalSpell, Failure> {
    let mut archive_targets = Vec::new();
    for mode in &modes {
        if mode.instructions.is_empty() {
            return Err(unsupported_modal("mode_shape"));
        }
        // The archive has one occurrence for a counted group (CR 115.3).
        let occurrences = if mode.target_group().is_some() {
            &mode.targets[..1]
        } else {
            &mode.targets
        };
        for target in occurrences {
            archive_targets.push(TargetSpec {
                slot: archive_targets.len() as u32,
                ..target.clone()
            });
        }
    }
    site.resolution
        .target_slots(site.index, site.typed, &archive_targets)?;
    let mut modal = ModalSpell {
        source_block: source_block(site.index)?,
        min: declared.min,
        max: declared.max,
        labels: declared.labels.clone(),
        repeat: declared.repeat,
        mode_cost,
        selections: BTreeMap::new(),
    };
    for (mask, indexes) in modal.announced_choices() {
        let chosen = || indexes.iter().map(|&index| &modes[index]);
        let selection =
            if declared.repeat || chosen().filter(|mode| !mode.targets.is_empty()).count() > 1 {
                if chosen().any(|mode| {
                    mode.optional_target
                        || mode.target_group().is_some()
                        || mode.variable_target_count().is_some()
                }) {
                    return Err(unsupported_modal("mixed_target_groups"));
                }
                combine(&indexes, &declared)?
            } else {
                let mut selection = SpellProgram::instructions(timing);
                for mode in chosen() {
                    selection.targets.extend_from_slice(&mode.targets);
                    selection.instructions.extend_from_slice(&mode.instructions);
                    selection.optional_target |= mode.optional_target;
                    selection.variable_target_count = selection
                        .variable_target_count
                        .or(mode.variable_target_count);
                }
                selection
            };
        modal.selections.insert(mask, selection);
    }
    Ok(modal)
}

/// CR 700.2, 700.2c: one chosen mode of a spell lowers against its own
/// text. In a selection that shares one program, the floor hides the
/// targets and instructions of the modes before it from its pronouns.
pub(super) fn append_mode(
    selection: &mut SpellProgram,
    option: &[ast::Sentence],
    block: usize,
) -> Result<(), Failure> {
    let floor = Floor {
        targets: selection.targets.len(),
        instructions: selection.instructions.len(),
    };
    direct_sentences(option)?;
    append_effects(
        selection,
        option,
        block,
        &mut BTreeMap::new(),
        Context::Spell,
        |typed| validate_damage_sources(typed, DamageSourceBinding::Spell),
        Scope {
            floor,
            ..PlayerBinding::Unbound.into()
        },
    )
}

pub(super) fn lower(
    effects: &[ast::Sentence],
    timing: SpellTiming,
    text: &str,
    site: &control::Site<'_>,
    mode_cost: Option<ModeCost>,
) -> Result<ModalSpell, Failure> {
    let declared = printed(effects, text, Header::Spell, site)?;
    let all = declared.options.len() as u32;
    match &mode_cost {
        Some(ModeCost::All { .. })
            if declared.repeat || declared.min != 1 || declared.max >= all =>
        {
            return Err(unsupported_modal("all_modes_cost_shape"));
        }
        Some(ModeCost::EachBeyondFirst { .. })
            if declared.repeat || declared.min != 1 || declared.max != all =>
        {
            return Err(unsupported_modal("extra_modes_cost_shape"));
        }
        _ => {}
    }
    let append =
        |mode: &mut SpellProgram, option: &[ast::Sentence]| append_mode(mode, option, site.index);
    let mut modes = Vec::with_capacity(declared.options.len());
    for option in declared.options {
        let mut mode = SpellProgram::instructions(timing);
        append(&mut mode, &option.effects)?;
        modes.push(mode);
    }
    declaration(
        modes,
        declared,
        timing,
        site,
        mode_cost,
        |indexes, declared| {
            let mut selection = SpellProgram::instructions(timing);
            for (ordinal, &index) in indexes.iter().enumerate() {
                let before = selection.targets.len();
                append(&mut selection, &declared.options[index].effects)?;
                if ordinal != 0 && indexes[ordinal - 1] == index {
                    for target in &mut selection.targets[before..] {
                        target.selection_id.push_str(&format!("#repeat-{ordinal}"));
                    }
                }
            }
            Ok(selection)
        },
    )
}

/// A modal activated or triggered ability. Every mode lowers as a complete
/// ability of the same block through `lower_mode`; the modes must agree on
/// everything but their programs (event, intervening condition, cost, zone
/// and restriction), which the returned base ability keeps with an empty
/// program of the same timing.
pub(super) fn lower_ability<A: Clone + PartialEq>(
    effects: &[ast::Sentence],
    text: &str,
    header: Header,
    site: &control::Site<'_>,
    mut lower_mode: impl FnMut(&[ast::Sentence]) -> Result<A, Failure>,
    program: impl Fn(&mut A) -> &mut SpellProgram,
) -> Result<(A, ModalSpell), Failure> {
    let declared = printed(effects, text, header, site)?;
    let mut base: Option<A> = None;
    let mut modes = Vec::with_capacity(declared.options.len());
    for option in declared.options {
        let mut ability = lower_mode(&option.effects)?;
        let mode = std::mem::replace(
            program(&mut ability),
            SpellProgram::instructions(SpellTiming::Instant),
        );
        *program(&mut ability) = SpellProgram::instructions(mode.timing);
        match &base {
            None => base = Some(ability),
            Some(first) if *first == ability => {}
            Some(_) => return Err(unsupported_modal("mode_dependent_ability")),
        }
        modes.push(mode);
    }
    let mut base = base.ok_or_else(|| unsupported_modal("option_count"))?;
    let timing = program(&mut base).timing;
    if modes.iter().any(|mode| {
        mode.timing != timing
            || mode.resolution != SpellResolution::Instructions
            || mode.functioning_zone != FunctioningZone::Stack
            || mode.optional_target
            || mode.additional_sacrifice.is_some()
            || !mode.optional_additional_costs.is_empty()
    }) {
        return Err(unsupported_modal("mode_program_shape"));
    }
    let modal = declaration(modes, declared, timing, site, None, |_, _| {
        Err(unsupported_modal("multiple_targets_in_ability_selection"))
    })?;
    Ok((base, modal))
}

#[cfg(test)]
#[path = "modal_tests.rs"]
mod tests;
