//! "Take an extra turn after this one" (CR 500.7).
use super::*;

/// CR 500.7: a fixed number of extra turns directly after the current one.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    step_ast: &ast::EffectAddTurns,
) -> Result<Instruction, Failure> {
    let ast::EffectAddTurns {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        who,
        count,
        // The printed form has no other place for them.
        after: _,
    } = step_ast;
    if optional.is_some()
        || decided_by.is_some()
        || starting_with.is_some()
        || for_each.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
    {
        return Err(step("add-turns", "qualified"));
    }
    let count = fixed_count(count)
        .filter(|count| *count > 0)
        .ok_or_else(|| step("add-turns", "turn count"))?;
    let player = pilot_player(cx, who)?;
    Ok(cx.act(Verb::AddTurns { player, count }))
}
