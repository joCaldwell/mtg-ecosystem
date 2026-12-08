//! "Wins the game" and "loses the game" (CR 104.2b, 104.3e).
use super::*;
use mtg_contracts::kir::PlayerResult;

/// CR 104.2b, 104.3e: the denoted player wins or loses the game.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    step_ast: &ast::EffectVariant104,
) -> Result<Instruction, Failure> {
    let ast::EffectVariant104 {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        effect,
        who,
    } = step_ast;
    if optional.is_some()
        || decided_by.is_some()
        || starting_with.is_some()
        || for_each.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
    {
        return Err(step(effect.as_str(), "qualified"));
    }
    let result = match effect {
        ast::EffectVariant104Effect::WinGame => PlayerResult::Wins,
        ast::EffectVariant104Effect::LoseGame => PlayerResult::Loses,
    };
    let player = pilot_player(cx, who)?;
    Ok(cx.act(Verb::GameResult { player, result }))
}
