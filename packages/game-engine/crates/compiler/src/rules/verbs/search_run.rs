//! CR 107.3c, 608.2c/h, 701.23a: a sentence break after a search's
//! X definition does not separate the found cards from their movement.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// Lower one run, retaining original operand addresses for the account.
/// Return the number of steps to advance in the current sentence.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    sentence: &ast::Sentence,
    at: usize,
    sentences: &mut std::iter::Peekable<std::slice::Iter<'_, ast::Sentence>>,
) -> Result<usize, Failure> {
    let local = &sentence.steps[at + 1..];
    let defined = sentence.bindings.as_ref().is_some_and(|b| !b.is_empty());
    // An unbound search can already stand alone before its continuation.
    // Only a search reading its own definition may follow earlier steps.
    let eligible = !defined || cx.x.is_some() && !sentence.steps[..at].iter().any(reads_x);
    let continuation = sentences.peek().filter(|next| {
        matches!(local, [] | [ast::Effect::Reveal(_)])
            && eligible
            && next.condition.is_none()
            && next.condition_kind.is_none()
            && next.condition_position.is_none()
            && next.otherwise.is_none()
            && next.after_conditional.is_none()
            && next.bindings.as_ref().is_none_or(Vec::is_empty)
            && matches!(
                next.steps.first(),
                Some(
                    ast::Effect::Reveal(_)
                        | ast::Effect::MoveZone(_)
                        | ast::Effect::Simultaneous(_)
                )
            )
    });
    let next = continuation.map_or(&[][..], |next| next.steps.as_slice());
    let tail: Vec<_> = local.iter().chain(next).collect();
    let joined = continuation.is_some();
    let (instructions, used) = library::search(cx, &sentence.steps[at], &tail, joined && defined)?;
    if joined {
        if next.iter().any(reads_x) {
            return Err(unsupported("bindings", "unconsumed count binding"));
        }
        if used != tail.len() {
            return Err(step("search", "following_steps"));
        }
        sentences.next();
    }
    cx.program.instructions.extend(instructions);
    Ok(if joined { 1 + local.len() } else { 1 + used })
}
