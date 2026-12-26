//! The instructions a replacement performs instead (CR 614.1a, 614.6).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::operands::{EventRoles, Scope as Reads};

/// The one plain sentence a replacement prints after "instead", as its steps.
pub(in crate::rules) fn plain_steps(sentences: &[ast::Sentence]) -> Option<&[ast::Effect]> {
    match sentences {
        [
            ast::Sentence {
                steps,
                condition: None,
                condition_kind: None,
                condition_position: None,
                otherwise: None,
                bindings: None,
                after_conditional: None,
            },
        ] => Some(steps),
        _ => None,
    }
}

/// `replacement` followed by `sentences`, lowered as a resolving ability's
/// are: they read the replaced event as a trigger reads its own (CR 608.2h).
/// `spell_source` when a resolving spell created it.
pub(in crate::rules) fn with_body(
    mut replacement: kir::Replacement,
    sentences: &[ast::Sentence],
    block: u32,
    vars: &crate::compose::vars::VarIds,
    spell_source: bool,
) -> Result<kir::Replacement, Failure> {
    let program = body_program(&replacement, block, vars, spell_source);
    let lower = |sentences: &[ast::Sentence]| Ok::<_, Failure>(body_node(program(sentences)?));
    replacement.then = Some(Box::new(match if_prevented(sentences) {
        Some(steps) => kir::Node::If {
            condition: Cond::Compare {
                left: kir::Amount::Var {
                    of: kir::Ref::EventAmount {
                        role: kir::EventAmountRole::Occurrence,
                    },
                },
                cmp: kir::Cmp::AtLeast,
                right: kir::Amount::fixed(1),
            },
            then: Box::new(lower(&steps)?),
            otherwise: None,
        },
        None => lower(sentences)?,
    }));
    Ok(replacement)
}

/// How the sentences `replacement` performs lower.
pub(super) fn body_program<'a>(
    replacement: &kir::Replacement,
    block: u32,
    vars: &'a crate::compose::vars::VarIds<'a>,
    spell_source: bool,
) -> impl Fn(&[ast::Sentence]) -> Result<SpellProgram, Failure> + 'a {
    let event = replacement
        .body_event()
        .map(|event| EventRoles::of(&event))
        .unwrap_or_default();
    move |sentences| {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        super::verbs::append_spell_effects(
            &mut program,
            sentences,
            block as usize,
            &mut BTreeMap::new(),
            Reads {
                event,
                spell_source,
                event_is_source: event.has_source_object(),
                ..Reads::default()
            },
            Context::Triggered,
            vars,
        )?;
        crate::compose::inspection::fold(&mut program.instructions, 0)?;
        // CR 601.2c, 614.6: a replacement effect announces nothing.
        if !program.targets.is_empty() {
            return Err(gap("replacement:body:target"));
        }
        Ok(program)
    }
}

/// The lowered instructions as one node.
pub(super) fn body_node(program: SpellProgram) -> kir::Node {
    let mut nodes: Vec<_> = program
        .instructions
        .into_iter()
        .map(|mtg_contracts::Instruction::Kernel { node, .. }| node)
        .collect();
    match nodes.len() {
        1 => nodes.remove(0),
        _ => kir::Node::Seq(nodes),
    }
}

/// CR 615.5, 615.12: the one sentence that begins "If damage is prevented
/// this way", without its condition.
fn if_prevented(
    sentences: &[ast::Sentence],
) -> Option<crate::references::Copied<Vec<ast::Sentence>>> {
    let [
        ast::Sentence {
            steps,
            condition: Some(condition),
            condition_kind: Some(ast::SentenceConditionKind::If),
            condition_position: None,
            otherwise: None,
            bindings: None,
            after_conditional: None,
        },
    ] = sentences
    else {
        return None;
    };
    matches!(&**condition, ast::Condition::DamagePrevented(prevented) if prevented.source.is_none())
        .then(|| later_steps(steps))
        .flatten()
}

/// The body made of the printed steps after the one that says where the
/// replaced object goes; None when there are none.
pub(super) fn later_steps(
    steps: &[ast::Effect],
) -> Option<crate::references::Copied<Vec<ast::Sentence>>> {
    if steps.is_empty() {
        return None;
    }
    let mut copy = crate::references::Copied::new(vec![ast::Sentence {
        steps: steps.to_vec(),
        condition: None,
        condition_kind: None,
        condition_position: None,
        otherwise: None,
        bindings: None,
        after_conditional: None,
    }]);
    for (index, step) in steps.iter().enumerate() {
        copy.register(step, |copy| &copy[0].steps[index]);
    }
    Some(copy)
}
