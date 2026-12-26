//! CR 601.2b–c, 602.2b, 603.3c, 700.2a–d, 608.2c: choose modes before
//! announcing targets. Each chosen occurrence runs in printed order.
//! Spells and abilities share one declaration. Each mode lowers through
//! its block's ordinary lowerer.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::{ConditionalModeCount, ModalCountCondition, ModeChooser, ModeCost, Unchosen};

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

/// Where the printed "choose" phrase starts: a spell's whole first line, a
/// triggered ability's first line after its trigger condition (", choose"),
/// an activated ability's after its cost (": Choose"), or a reflexive
/// trigger's own text ("When you do, choose").
#[derive(Clone, Copy)]
pub(super) enum Header {
    Spell,
    Triggered,
    Activated,
    Reflexive,
}

/// The printed declaration: its count, its labels and each option's effects,
/// with every option certified as exactly its printed bullet.
struct Printed<'a> {
    min: u32,
    max: u32,
    labels: Vec<String>,
    options: &'a [ast::ModalOption],
    /// The block that prints them.
    block: u32,
    repeat: bool,
    conditional_count: Option<ConditionalModeCount>,
    /// CR 107.3f: "choose up to that many", the times its cost was paid.
    up_to_x: bool,
    /// CR 601.2c, 115.3: "Each mode must target a different player."
    distinct_players: bool,
    chooser: ModeChooser,
    unchosen: Option<Unchosen>,
    /// CR 700.2h: what each mode costs.
    costs: Vec<ManaCost>,
}

/// The printed rule that every chosen mode targets a different player.
const DISTINCT_PLAYERS: &str = ". Each mode must target a different player.";

fn exactly(exactly: i64) -> ast::ModalCount {
    ast::ModalCount::Exactly(Box::new(ast::ModalCountExactly { exactly }))
}

fn range(min: i64, max: i64) -> ast::ModalCount {
    ast::ModalCount::Min(Box::new(ast::ModalCountMin { min, max }))
}

fn at_least(at_least: i64) -> ast::ModalCount {
    ast::ModalCount::AtLeast(Box::new(ast::ModalCountAtLeast { at_least }))
}

/// "Choose up to that many": as many as the cost before was paid.
fn that_many() -> ast::ModalCount {
    ast::ModalCount::Variable(Box::new(ast::ModalCountVariable {
        variable: ast::ModalCountVariableVariable::ThatMany,
        up_to: Some(ast::True),
    }))
}

/// CR 601.2b, 702.33d, 702.194b: "this spell was kicked" reads the caster's
/// announced intention to pay this spell's own kicker, and so with the other
/// keywords this names, each with its printed words.
fn this_spell_paid(condition: &ast::Condition) -> Option<(CastKeyword, &'static str)> {
    use ast::LinkedChoiceKeyword as Linked;
    let (what, keyword) = match condition {
        ast::Condition::Kicked(kicked) if kicked.kicker_cost.is_none() => {
            turn_facts::kicked_cost(kicked)?;
            (kicked.what.as_ref(), CastKeyword::Kicker)
        }
        ast::Condition::KeywordChoice(choice) => match choice.keyword {
            Linked::Bargain => (choice.what.as_deref()?, CastKeyword::Bargain),
            Linked::Teamwork => (choice.what.as_deref()?, CastKeyword::Teamwork),
            _ => return None,
        },
        _ => return None,
    };
    let words = match keyword {
        CastKeyword::Bargain => "this spell was bargained",
        CastKeyword::Teamwork => "this spell was cast using teamwork",
        _ => "this spell was kicked",
    };
    let this = matches!(what, ast::ObjectRef::This(source) if source.noun == "spell");
    this.then_some((keyword, words))
}

/// A paid cost changes the count with no printed permission ("choose both
/// instead"). The header below certifies its exact words.
pub(super) fn mandatory_alternate(condition: &ast::Condition) -> bool {
    super::costs::this_spell_cost_paid(condition) || this_spell_paid(condition).is_some()
}

/// CR 601.2b, 603.3c, 700.2a-b: "Choose one. If [condition], [count]
/// instead." The printed condition and count must each be the archived one.
fn conditional(
    alternate: &ast::EffectModalConditionalCount,
    phrase: Option<&str>,
    header: Header,
    len: usize,
    site: &control::Site<'_>,
) -> Result<ConditionalModeCount, Failure> {
    let (condition_text, choice_text) = phrase
        .and_then(|phrase| phrase.strip_prefix("one. If "))
        .and_then(|rest| rest.split_once(", "))
        .ok_or_else(|| unsupported_modal("conditional-count-header"))?;
    let clause = alternate.condition.as_ref();
    let condition = match (header, condition_text) {
        (Header::Spell, "this spell's additional cost was paid")
            if super::costs::this_spell_cost_paid(clause) =>
        {
            if !site.optional_sentence {
                return Err(unsupported_modal("conditional-count-cost"));
            }
            ModalCountCondition::ChosenOption {
                chosen_options: cast_options::own_sentence(),
            }
        }
        (Header::Spell, printed)
            if let Some((keyword, words)) = this_spell_paid(clause)
                && words == printed =>
        {
            ModalCountCondition::ChosenOption {
                chosen_options: cast_options::own(keyword),
            }
        }
        // A trigger's modes are chosen as it is put on the stack, so its
        // condition prints no time.
        (Header::Spell, "you control a commander as you cast this spell")
        | (Header::Triggered, "you control a commander")
            if matches!(clause, ast::Condition::Control(_)) =>
        {
            let reject = |_: &str| unsupported_modal("conditional-count-condition");
            ModalCountCondition::Board(condition::lower(
                &condition::Site {
                    you: PlayerExpr::you(site.context),
                    resolved: None,
                    event_pattern: None,
                    set: &|_, _| Err(reject("set")),
                    amount: None,
                    reject: &reject,
                    object: None,
                    asker: None,
                    leaf: None,
                    vars: site.vars,
                    defending: None,
                },
                "/effects/0/steps/0/conditionalCount/condition",
                clause,
            )?)
        }
        _ => return Err(unsupported_modal("conditional-count-condition")),
    };
    let (expected, min, max) = match choice_text {
        "choose both instead." if len == 2 => (exactly(2), 2, 2),
        "you may choose both instead." if len == 2 => (range(1, 2), 1, 2),
        "choose any number instead." => (at_least(0), 0, len as u32),
        _ => return Err(unsupported_modal("conditional-count-choice")),
    };
    if *alternate.count != expected {
        return Err(unsupported_modal("conditional-count-disagrees-with-print"));
    }
    Ok(ConditionalModeCount {
        condition,
        min,
        max,
    })
}

/// `root` is the archive path of the one sentence `effects`.
fn printed<'a>(
    effects: &'a [ast::Sentence],
    root: &str,
    line: &SourceLine,
    header: Header,
    site: &control::Site<'_>,
) -> Result<Printed<'a>, Failure> {
    let text = line.text.as_str();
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
        random,
        keyword,
        unchosen,
        conditional_count,
        distinct_target_players,
        chooser,
    } = step.as_ref()
    else {
        return Err(unsupported_modal("declaration"));
    };
    if conditional_count.is_some() && matches!(header, Header::Activated | Header::Reflexive) {
        return Err(unsupported_modal("conditional-count-context"));
    }
    let chooser = match (random, chooser.as_deref()) {
        (None, None) => ModeChooser::You,
        (Some(_), None) => ModeChooser::Random,
        (None, Some(ast::PlayerRef::AnOpponent(_))) => ModeChooser::Opponent,
        _ => return Err(unsupported_modal("chooser")),
    };
    let mut costs = vec![];
    for option in options {
        let ast::ModalOption {
            effects: _,
            label: _,
            additional_cost,
            weight: None,
        } = option
        else {
            return Err(unsupported_modal("declaration"));
        };
        // CR 702.172a, 702.183a: spree and tiered price every mode.
        match (additional_cost.as_deref(), keyword) {
            (None, None) => {}
            (Some([ast::Cost::Mana(cost)]), Some(_)) => costs.push(costs::of_mode(cost)?),
            _ => return Err(unsupported_modal("mode_cost")),
        }
    }
    let len = options.len();
    if !(2..=ModalSpell::MAX_MODES).contains(&len) {
        return Err(unsupported_modal("option_count"));
    }
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    // CR 702.172b: the plus signs mean what bullets do.
    let (printed_choice, bullet) = match keyword {
        None => (first, "• "),
        Some(ast::EffectModalKeyword::Spree) if first == "Spree" => ("Choose one or more —", "+ "),
        Some(ast::EffectModalKeyword::Tiered) if first == "Tiered" => ("Choose one —", "• "),
        Some(_) => return Err(unsupported_modal("printed_keyword")),
    };
    // CR 603.3c, 602.2b: an ability's header precedes the same phrase.
    let phrase = match header {
        Header::Spell => Some(printed_choice),
        Header::Triggered => first
            .split_once(", choose ")
            .filter(|(condition, _)| !condition.is_empty())
            .map(|(_, rest)| rest),
        Header::Activated => first
            .split_once(": Choose ")
            .filter(|(cost, _)| !cost.is_empty())
            .map(|(_, rest)| rest),
        Header::Reflexive => [
            "When you do, choose ",
            "When you pay this cost one or more times, choose ",
        ]
        .into_iter()
        .find_map(|event| first.rsplit_once(event))
        .map(|(_, rest)| rest),
    };
    let phrase = match (header, phrase) {
        (Header::Spell, Some(p)) => p.strip_prefix(match chooser {
            ModeChooser::Opponent => "An opponent chooses ",
            _ => "Choose ",
        }),
        (_, p) => p,
    };
    // Where the declaration's own "choose" starts, after a trigger condition.
    let choice = phrase.and_then(|p| first.len().checked_sub(p.len() + "choose ".len()));
    // CR 601.2c: the distinct-player sentence ends the count phrase that
    // otherwise ends at the bullets' dash.
    let distinct_players = distinct_target_players.is_some();
    let distinct_phrase = match (distinct_players, phrase) {
        (true, Some(p)) => Some(
            p.strip_suffix(DISTINCT_PLAYERS)
                .map(|count| format!("{count} —"))
                .ok_or_else(|| unsupported_modal("printed_distinct_players"))?,
        ),
        _ => None,
    };
    let phrase = distinct_phrase.as_deref().or(phrase);
    let phrase = match (chooser, unchosen.as_deref()) {
        (ModeChooser::Random, None) => match phrase {
            Some("one at random —") => Some("one —"),
            _ => return Err(unsupported_modal("printed_random")),
        },
        (_, None) => phrase,
        (ModeChooser::You, Some(unchosen)) => {
            let turn = unchosen.period == ast::EffectModalUnchosenPeriod::Turn;
            let out = match turn {
                true => "one that hasn't been chosen this turn",
                false => "one that hasn't been chosen",
            };
            match phrase.and_then(|phrase| phrase.strip_prefix(out)) {
                Some(" —" | ".") => Some("one —"),
                _ => return Err(unsupported_modal("printed_unchosen")),
            }
        }
        _ => return Err(unsupported_modal("chooser")),
    };
    let repeat = matches!(header, Header::Spell)
        && phrase == Some("three. You may choose the same mode more than once.");
    if allow_repeat.is_some() != repeat {
        return Err(unsupported_modal("printed_repeat"));
    }
    let alternate = conditional_count
        .as_deref()
        .map(|alternate| conditional(alternate, phrase, header, len, site))
        .transpose()?;
    let (expected, min, max) = match phrase {
        _ if alternate.is_some() => (exactly(1), 1, 1),
        Some("one —") => (exactly(1), 1, 1),
        // CR 602.5: the ability's own restriction, printed before the modes.
        Some("one. Activate only as a sorcery.") if matches!(header, Header::Activated) => {
            (exactly(1), 1, 1)
        }
        Some("up to one —") => (range(0, 1), 0, 1),
        Some("any number —") => (at_least(0), 0, len as u32),
        Some("two —") => (exactly(2), 2, 2),
        Some("three. You may choose the same mode more than once.") if repeat => (exactly(3), 3, 3),
        Some("one or both —") if len == 2 => (range(1, 2), 1, 2),
        Some("one or more —") => (at_least(1), 1, len as u32),
        Some("up to that many —") if matches!(header, Header::Reflexive) => {
            (that_many(), 0, len as u32)
        }
        _ => return Err(unsupported_modal("printed_count")),
    };
    if **count != expected {
        return Err(unsupported_modal("count_disagrees_with_print"));
    }
    let labels = lines
        .map(|line| line.strip_prefix(bullet).filter(|label| !label.is_empty()))
        .collect::<Option<Vec<_>>>()
        .filter(|labels| labels.len() == len)
        .ok_or_else(|| unsupported_modal("printed_options"))?;
    let segments = site.resolution.segments(site.index)?;
    if (alternate.is_some() || repeat)
        && !segments.iter().any(|(fields, start, end)| {
            fields.as_slice() == [root] && Some(*start) == choice && *end == first.len()
        })
    {
        return Err(unsupported_modal(if repeat {
            "printed_repeat"
        } else {
            "conditional-count-header"
        }));
    }
    // The account certifies the distinct-player sentence as the
    // declaration's own.
    if distinct_players
        && !segments.iter().any(|(fields, start, end)| {
            fields.as_slice() == [root]
                && *end == first.len()
                && *start + DISTINCT_PLAYERS.len() < first.len()
        })
    {
        return Err(unsupported_modal("printed_distinct_players"));
    }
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
        let body = (option.label.as_ref())
            .and_then(|_| bullet.split_once(" — "))
            .map_or(*bullet, |(_, body)| body);
        if (costs.get(index)).is_some_and(|(_, printed)| !body.starts_with(printed)) {
            return Err(unsupported_modal("mode_cost"));
        }
        let path = format!("{root}/steps/0/options/{index}");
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
        // CR 201.5c: each label as printed; every label is a slice of `text`.
        labels: labels
            .into_iter()
            .map(|label| {
                let at = (label.as_ptr() as usize).checked_sub(text.as_ptr() as usize)?;
                line.printed(
                    at..at
                        .checked_add(label.len())
                        .filter(|&end| end <= text.len())?,
                )
            })
            .collect::<Option<_>>()
            .ok_or_else(|| unsupported_modal("printed_label"))?,
        options,
        block: source_block(site.index)?,
        repeat,
        conditional_count: alternate,
        up_to_x: phrase == Some("up to that many —"),
        distinct_players,
        chooser,
        unchosen: unchosen.as_deref().map(|unchosen| Unchosen {
            link: crate::operands::next_link(),
            this_turn: unchosen.period == ast::EffectModalUnchosenPeriod::Turn,
        }),
        costs: costs.into_iter().map(|(cost, _)| cost).collect(),
    })
}

/// [`selections`] of the block at `site`. The archive numbers target
/// occurrences across all modes.
fn declaration(
    modes: Vec<SpellProgram>,
    declared: Printed<'_>,
    timing: SpellTiming,
    site: &control::Site<'_>,
    mode_cost: Option<ModeCost>,
    combine: impl Fn(&[usize]) -> Result<SpellProgram, Failure>,
) -> Result<ModalSpell, Failure> {
    // CR 601.2c, 115.3: each chosen mode names one targeted player, so a
    // selection's slots follow its modes.
    if declared.distinct_players
        && (declared.repeat
            || modes
                .iter()
                .any(|mode| !matches!(mode.targets.as_slice(), [target] if target.is_player())))
    {
        return Err(unsupported_modal("distinct_players_mode_target"));
    }
    let mut archive_targets = Vec::new();
    for mode in &modes {
        if mode.instructions.is_empty() {
            return Err(unsupported_modal("mode_shape"));
        }
        for target in &mode.targets {
            archive_targets.push(TargetSpec {
                slot: archive_targets.len() as u32,
                ..target.clone()
            });
        }
    }
    site.resolution
        .target_slots(site.index, site.typed, &archive_targets)?;
    selections(&modes, &declared, timing, mode_cost, combine)
}

/// Each legal set of distinct modes, its modes' targets and instructions in
/// printed order (CR 700.2d, 608.2c). Executable selections number only
/// their chosen targets.
fn selections(
    modes: &[SpellProgram],
    declared: &Printed<'_>,
    timing: SpellTiming,
    mode_cost: Option<ModeCost>,
    combine: impl Fn(&[usize]) -> Result<SpellProgram, Failure>,
) -> Result<ModalSpell, Failure> {
    let mut modal = ModalSpell {
        source_block: declared.block,
        min: declared.min,
        max: declared.max,
        labels: declared.labels.clone(),
        repeat: declared.repeat,
        mode_cost,
        conditional_count: declared.conditional_count.clone(),
        up_to_x: declared.up_to_x,
        chooser: declared.chooser,
        unchosen: declared.unchosen,
        selections: BTreeMap::new(),
    };
    for (mask, indexes) in modal.announced_choices() {
        let chosen = || indexes.iter().map(|&index| &modes[index]);
        let mut selection = if declared.repeat
            || chosen().filter(|mode| !mode.targets.is_empty()).count() > 1
        {
            // CR 601.2c: a per-player group is announced alone.
            if chosen()
                .flat_map(|mode| &mode.targets)
                .any(|target| target.number.each.is_some())
            {
                return Err(unsupported_modal("per_player_targets"));
            }
            combine(&indexes)?
        } else {
            let mut selection = SpellProgram::instructions(timing);
            for mode in chosen() {
                // CR 601.2c: a per-player occurrence is not combined with modes.
                if mode
                    .targets
                    .iter()
                    .any(|target| target.number.each.is_some())
                {
                    return Err(unsupported_modal("per_player_targets"));
                }
                selection.targets.extend_from_slice(&mode.targets);
                selection.instructions.extend_from_slice(&mode.instructions);
                // CR 601.2d: the one targeted mode keeps its division.
                selection.division = selection.division.take().or_else(|| mode.division.clone());
            }
            selection
        };
        if declared.distinct_players {
            for target in &mut selection.targets {
                target.distinct_from = (0..target.slot).collect();
            }
        }
        // CR 601.2c, 700.2c-d: a selection's slots follow its modes, each
        // mode owning as many as it has alone, a repeated mode each time.
        let positions: Vec<_> = indexes
            .iter()
            .zip(0u8..)
            .flat_map(|(&index, position)| {
                std::iter::repeat_n(position, modes[index].targets.len())
            })
            .collect();
        if positions.len() != selection.targets.len() {
            return Err(unsupported_modal("mode_target_count"));
        }
        for (target, position) in selection.targets.iter_mut().zip(positions) {
            target.mode = Some(position);
        }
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
    vars: &VarIds,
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
        Scope {
            floor,
            ..Scope::default()
        },
        vars,
    )
}

pub(super) fn lower(
    effects: &[ast::Sentence],
    timing: SpellTiming,
    line: &SourceLine,
    site: &control::Site<'_>,
    mode_cost: Option<ModeCost>,
) -> Result<ModalSpell, Failure> {
    let declared = printed(effects, "/effects/0", line, Header::Spell, site)?;
    let mode_cost = match (mode_cost, declared.costs.is_empty()) {
        (cost, true) => cost,
        (None, false) => Some(ModeCost::PerMode {
            costs: declared.costs.clone(),
        }),
        (Some(_), false) => return Err(unsupported_modal("mode_cost")),
    };
    if declared.conditional_count.is_some() && mode_cost.is_some() {
        return Err(unsupported_modal("conditional-count-mode-cost"));
    }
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
    // CR 608.2c-d, 118.12a: a mode lowers as a spell's sentences do, peeled
    // at its certified bullet; a choice or payment covers only its own
    // occurrence, whose target names its payer (CR 700.2d).
    let options = declared.options;
    let append = |mode: &mut SpellProgram, index: usize| {
        let peeled = control::peel_at(
            &options[index].effects,
            &format!("/effects/0/steps/0/options/{index}"),
        )?;
        let base = lower_controlled(
            mode,
            &mut BTreeMap::new(),
            &peeled,
            site,
            |mode, _, sentences| append_mode(mode, sentences, site.index, site.vars),
        )?;
        control::admitted(
            &peeled,
            &mode.instructions,
            base,
            &control_env(Context::Spell, FunctioningZone::Stack, &mode.targets, None),
        )
    };
    // CR 608.2c: the chosen modes are one program, so each mode's names
    // differ from the others'.
    let _names = site.vars.names.scope();
    let mut modes = Vec::with_capacity(options.len());
    for index in 0..options.len() {
        let mut mode = SpellProgram::instructions(timing);
        append(&mut mode, index)?;
        site.vars.names.reserve(names::nodes(&mode.instructions));
        modes.push(mode);
    }
    declaration(modes, declared, timing, site, mode_cost, |indexes| {
        let mut selection = SpellProgram::instructions(timing);
        for (ordinal, &index) in indexes.iter().enumerate() {
            let before = selection.targets.len();
            append(&mut selection, index)?;
            if ordinal != 0 && indexes[ordinal - 1] == index {
                for target in &mut selection.targets[before..] {
                    target.selection_id.push_str(&format!("#repeat-{ordinal}"));
                }
            }
        }
        Ok(selection)
    })
}

/// Appends a later chosen mode's sentences to a selection, against the base ability.
pub(crate) type AppendMode<'a, A> =
    dyn Fn(&A, &mut SpellProgram, &[ast::Sentence]) -> Result<(), Failure> + 'a;

/// A modal activated or triggered ability. Every mode lowers as a complete
/// ability of the same block through `lower_mode`; the modes must agree on
/// everything but their programs (event, intervening condition, cost, zone
/// and restriction), which the returned base ability keeps with an empty
/// program of the same timing. A selection of several targeted modes starts
/// from its first mode's program; `append_mode` appends each later mode
/// against the base ability, above the modes before it (CR 700.2, 608.2c).
pub(super) fn lower_ability<A: Clone + PartialEq>(
    effects: &[ast::Sentence],
    line: &SourceLine,
    header: Header,
    site: &control::Site<'_>,
    lower_mode: impl Fn(&control::Peeled<'_>) -> Result<A, Failure>,
    append_mode: Option<&AppendMode<'_, A>>,
    program: impl Fn(&mut A) -> &mut SpellProgram,
) -> Result<(A, ModalSpell), Failure> {
    let declared = printed(effects, "/effects/0", line, header, site)?;
    let _names = site.vars.names.scope();
    let mut base: Option<A> = None;
    let mut modes = Vec::with_capacity(declared.options.len());
    let peel = |index: usize| {
        control::peel_at(
            &declared.options[index].effects,
            &format!("/effects/0/steps/0/options/{index}"),
        )
    };
    for index in 0..declared.options.len() {
        let mut ability = lower_mode(&peel(index)?)?;
        let mode = std::mem::replace(
            program(&mut ability),
            SpellProgram::instructions(SpellTiming::Instant),
        );
        *program(&mut ability) = SpellProgram::instructions(mode.timing);
        site.vars.names.reserve(names::nodes(&mode.instructions));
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
            || (declared.max > 1 && leaves_number_open(mode))
    }) {
        return Err(unsupported_modal("mode_program_shape"));
    }
    refuse_created_triggers(&modes)?;
    let firsts = modes.clone();
    let modal = declaration(modes, declared, timing, site, None, |indexes| {
        let (Some(append_mode), [first, rest @ ..]) = (append_mode, indexes) else {
            return Err(unsupported_modal("multiple_targets_in_ability_selection"));
        };
        let mut selection = firsts[*first].clone();
        for &index in rest {
            let peeled = peel(index)?;
            let slots = &mut BTreeMap::new();
            lower_controlled(
                &mut selection,
                slots,
                &peeled,
                site,
                |mode, _, sentences| append_mode(&base, mode, sentences),
            )?;
        }
        Ok(selection)
    })?;
    Ok((base, modal))
}

/// CR 603.7c: a delayed or reflexive trigger an ability's mode creates
/// finds its creating program again by the ability alone, which names no
/// mode yet; refused until that address carries the chosen modes.
fn refuse_created_triggers(modes: &[SpellProgram]) -> Result<(), Failure> {
    if modes.iter().any(|mode| {
        mode.instructions
            .iter()
            .any(|Instruction::Kernel { node, .. }| {
                node.any_node(&mut |node| {
                    matches!(
                        node,
                        kir::Node::Delayed { .. } | kir::Node::Reflexive { .. }
                    )
                })
            })
    }) {
        return Err(unsupported_modal("ability_mode_resolution_trigger"));
    }
    Ok(())
}

/// The modes a reflexive trigger of one block offers, as its line prints
/// them (CR 603.12, 700.2b).
#[derive(Debug)]
pub(crate) struct ReflexiveModes {
    min: u32,
    max: u32,
    labels: Vec<String>,
    up_to_x: bool,
}

/// Certify the modes of the one reflexive trigger among `effects`, the block
/// at `site`, for the step that lowers it.
pub(super) fn certify_reflexive(
    effects: &[ast::Sentence],
    line: &SourceLine,
    site: &control::Site<'_>,
) -> Result<(), Failure> {
    let steps = effects.iter().enumerate().flat_map(|(at, sentence)| {
        let steps = sentence.steps.iter().enumerate();
        steps.map(move |(step, effect)| (format!("/effects/{at}/steps/{step}"), effect))
    });
    let mut modal = steps.filter_map(|(path, effect)| match effect {
        ast::Effect::CreateReflexiveTrigger(trigger) if declared(&trigger.effects) => {
            Some((path, trigger))
        }
        _ => None,
    });
    let Some((path, trigger)) = modal.next() else {
        return Ok(());
    };
    if modal.next().is_some() {
        return Err(unsupported_modal("siblings"));
    }
    let root = format!("{path}/effects/0");
    let declared = printed(&trigger.effects, &root, line, Header::Reflexive, site)?;
    if declared.chooser != ModeChooser::You || declared.unchosen.is_some() {
        return Err(unsupported_modal("chooser"));
    }
    let Printed {
        min,
        max,
        labels,
        up_to_x,
        ..
    } = declared;
    let modes = ReflexiveModes {
        min,
        max,
        labels,
        up_to_x,
    };
    *site.vars.reflexive_modes.borrow_mut() = Some(modes);
    Ok(())
}

/// Whether a target group of the mode may have fewer picks than it prints.
fn leaves_number_open(mode: &SpellProgram) -> bool {
    let mut numbers = (mode.targets.iter()).filter_map(|target| target.number.fixed());
    numbers.any(|(least, most)| least < most)
}

/// The text of a modal reflexive trigger in `block`: each mode lowers on its
/// own through `lower_mode`, which gets the instructions of the modes before
/// it and the text it follows, and all must take the same of their creator.
pub(super) fn reflexive<T: PartialEq>(
    effects: &[ast::Sentence],
    block: u32,
    vars: &VarIds,
    lower_mode: impl Fn(
        &[ast::Sentence],
        &[Instruction],
        &SpellProgram,
    ) -> Result<(SpellProgram, T), Failure>,
) -> Result<(ModalSpell, T), Failure> {
    let printed = vars.reflexive_modes.borrow_mut().take();
    let (Some(printed), [sentence]) = (printed, effects) else {
        return Err(unsupported_modal("unlowered"));
    };
    let [ast::Effect::Modal(step)] = sentence.steps.as_slice() else {
        return Err(unsupported_modal("unlowered"));
    };
    let mut modes: Vec<SpellProgram> = vec![];
    let mut taken: Option<T> = None;
    let base = SpellProgram::instructions(SpellTiming::Instant);
    for option in &step.options {
        direct_sentences(&option.effects)?;
        let before: Vec<_> = (modes.iter())
            .flat_map(|mode| mode.instructions.iter().cloned())
            .collect();
        let (mode, takes) = lower_mode(&option.effects, &before, &base)?;
        if taken.as_ref().is_some_and(|first| *first != takes) {
            return Err(unsupported_modal("mode_dependent_ability"));
        }
        taken = Some(takes);
        if leaves_number_open(&mode) {
            return Err(unsupported_modal("mode_program_shape"));
        }
        modes.push(mode);
    }
    refuse_created_triggers(&modes)?;
    let taken = taken.ok_or_else(|| unsupported_modal("option_count"))?;
    let declared = Printed {
        min: printed.min,
        max: printed.max,
        labels: printed.labels,
        options: &step.options,
        block,
        repeat: false,
        conditional_count: None,
        up_to_x: printed.up_to_x,
        distinct_players: false,
        chooser: ModeChooser::You,
        unchosen: None,
        costs: vec![],
    };
    let modal = selections(&modes, &declared, SpellTiming::Instant, None, |indexes| {
        let mut selection = base.clone();
        for &index in indexes {
            let takes;
            (selection, takes) = lower_mode(&step.options[index].effects, &[], &selection)?;
            if takes != taken {
                return Err(unsupported_modal("mode_dependent_ability"));
            }
        }
        Ok(selection)
    })?;
    Ok((modal, taken))
}
