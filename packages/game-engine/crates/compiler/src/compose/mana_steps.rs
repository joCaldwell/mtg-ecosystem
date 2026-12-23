//! CR 605.1a, 605.3b, 608.2c: an ability that adds mana and then does more.
//! Its steps lower as those of any activated ability do, on a copy whose mana
//! is one {C}; the lowered steps say whether it is a mana ability, and what
//! follows the mana is the rest of that program.
use super::*;

/// How an ability that adds mana and needs no target works.
pub(super) enum Block {
    /// Its sentences up to the mana, and what follows it.
    Mana(crate::references::Copied<Vec<ast::Sentence>>, SpellProgram),
    /// The mana is all it does.
    Plain,
    /// It moves a card to or from a library, so it uses the stack.
    Stack(ActivatedAbility),
}

fn reject(why: &str) -> Failure {
    unsupported("mana.activation", why)
}

pub(super) fn split(
    effects: &[ast::Sentence],
    lower: &dyn Fn(&[ast::Sentence]) -> Result<ActivatedAbility, Failure>,
) -> Result<Block, Failure> {
    let adds = |step: &ast::Effect| matches!(step, ast::Effect::AddMana(_));
    let first = (effects.iter().enumerate())
        .find_map(|(at, sentence)| Some((at, sentence.steps.iter().position(adds)?)));
    let count =
        |sentences: &[ast::Sentence]| sentences.iter().map(|s| s.steps.len()).sum::<usize>();
    let steps = count(effects);
    let Some((sentence, step)) = first else {
        return stack(lower(effects)?);
    };
    let before = count(&effects[..sentence]) + step;
    let chose = matches!(effects[0].steps.first(), Some(ast::Effect::Color(_)));
    if steps == before + 1 && (before == 0 || before == 1 && chose) {
        return Ok(Block::Plain);
    }
    if before > 0 {
        return stack(lower(effects)?);
    }
    let mut colorless = effects.to_vec();
    let ast::Effect::AddMana(added) = &mut colorless[sentence].steps[step] else {
        unreachable!("found above");
    };
    *added.mana = ast::ManaProduction::Fixed(Box::new(ast::ManaProductionFixed {
        symbols: vec!["C".into()],
    }));
    (added.for_each, added.restriction) = (None, None);
    (added.riders, added.kept_until) = (None, None);
    // CR 107.3: "where X is" on a sentence that only adds is the mana's own.
    if colorless[sentence].steps.len() == 1 {
        colorless[sentence].bindings = None;
    }
    let colorless = crate::references::copied_sentences(effects, colorless);
    let mut program = lower(&colorless)?.program;
    match kir::immediate_mana_program(&program) {
        Some(true) => {}
        Some(false) => return Ok(Block::Stack(lower(effects)?)),
        None => return Err(reject("unjudged mana step")),
    }
    let only_c = |node: &kir::Node| {
        matches!(node, kir::Node::Do(Verb::AddMana { production, .. })
            if matches!(production, ManaProduction::Fixed { symbols } if symbols == &[Color::C]))
    };
    if program.instructions.is_empty() {
        return Err(reject("unsupported mana control"));
    }
    let Instruction::Kernel { node, .. } = program.instructions.remove(0);
    if !only_c(&node) || program.instructions.is_empty() {
        return Err(reject("unsupported mana control"));
    }
    // A step that reads another names it by its place in the whole ability.
    let reads_step = serde_json::to_value(&program.instructions).map_or(true, |v| names_step(&v));
    if reads_step {
        return Err(reject("a step after the mana reads another"));
    }
    let mut adding = effects[..=sentence].to_vec();
    adding[sentence].steps.truncate(step + 1);
    let adding = crate::references::copied_sentences(effects, adding);
    let then = SpellProgram {
        instructions: program.instructions,
        ..SpellProgram::instructions(SpellTiming::Instant)
    };
    Ok(Block::Mana(adding, then))
}

fn stack(ability: ActivatedAbility) -> Result<Block, Failure> {
    if kir::immediate_mana_program(&ability.program) == Some(false) {
        Ok(Block::Stack(ability))
    } else {
        Err(reject("mana after another step"))
    }
}

fn names_step(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields.iter().any(|(key, value)| match key.as_str() {
            "step" | "capture_from" => value.is_number(),
            _ => names_step(value),
        }),
        serde_json::Value::Array(rows) => rows.iter().any(names_step),
        _ => false,
    }
}
