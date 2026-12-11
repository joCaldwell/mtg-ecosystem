//! "Gets an emblem with ..." (CR 114.1-114.4).
use super::*;
use crate::rules::statics::QuotedAbility;
use mtg_contracts::FunctioningZone;

/// CR 114.1, 114.4: the denoted player gets an emblem whose abilities are
/// the quoted ones, functioning from the command zone. Each ability is a
/// quoted triggered or static ability, lowered at the block's site
/// (`compose::resolving_quoted`); any other ability is refused by name.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    step_ast: &ast::EffectGetEmblem,
) -> Result<Instruction, Failure> {
    let player = pilot_player(cx, &step_ast.who)?;
    let (mut triggered, mut statics) = (vec![], vec![]);
    for ability in &step_ast.abilities {
        let ast::GainedAbility::Quoted(quote) = ability else {
            return Err(step("get-emblem", "ability:unquoted"));
        };
        match crate::compose::resolving_quoted(&quote.ability)? {
            QuotedAbility::Triggered(mut a) => {
                a.functioning_zone = FunctioningZone::Command;
                triggered.push(a);
            }
            QuotedAbility::Static(lowered) => {
                statics.extend(lowered.into_iter().map(|mut a| {
                    a.functioning_zone = FunctioningZone::Command;
                    a
                }));
            }
            QuotedAbility::Activated(_) | QuotedAbility::Mana(_) => {
                return Err(step("get-emblem", "ability:activated"));
            }
        }
    }
    Ok(cx.act(Verb::CreateEmblem {
        player,
        triggered,
        statics,
    }))
}
