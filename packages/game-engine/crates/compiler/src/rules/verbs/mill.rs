//! "Mill" (CR 701.17).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn lower(cx: &mut StepCx<'_>, mill: &ast::EffectMill) -> Result<Instruction, Failure> {
    let ast::EffectMill {
        optional: _,
        decided_by: _,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        who,
        amount,
        repeat_while,
    } = mill;
    if starting_with.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
        || repeat_while.is_some()
    {
        return Err(step("mill", "qualified"));
    }
    let player = pilot_player(cx, who)?;
    let amount = match for_each {
        Some(filter) => pilot_each_filter(cx, filter, amount, Some(&player))?,
        None => cx.number(amount)?,
    };
    Ok(cx.act(Verb::Mill { player, amount }))
}
