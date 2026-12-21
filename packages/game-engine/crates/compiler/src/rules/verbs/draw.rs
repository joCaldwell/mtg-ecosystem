//! "Draw" (CR 121).
use super::*;

/// CR 121.1–121.2c: a count read once and applied one card at a time in APNAP order.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(cx: &mut StepCx<'_>, draw: &ast::EffectDraw) -> Result<Instruction, Failure> {
    let ast::EffectDraw {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        who,
        amount,
    } = draw;
    if starting_with.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
    {
        return Err(step("draw", "qualified"));
    }
    if optional.is_none() && decided_by.is_some() {
        return Err(step("draw", "qualified"));
    }
    let player = pilot_player(cx, who)?;
    // CR 107.1c, 608.2d: "may draw up to N": the chooser names a count
    // from zero to the fixed N.
    let (amount, up_to) = match (amount.as_ref(), for_each) {
        (ast::Amount::Chosen(chosen), None) => match (chosen.minimum, chosen.maximum.as_deref()) {
            (0, Some(maximum @ ast::Amount::Fixed(_))) if optional.is_some() => {
                (pilot_amount_relative(cx, maximum, Some(&player))?, true)
            }
            _ => return Err(operand("amount", "chosen")),
        },
        (_, Some(filter)) => (pilot_each_filter(cx, filter, amount, Some(&player))?, false),
        (_, None) => (pilot_amount_relative(cx, amount, Some(&player))?, false),
    };
    let chooser = match decided_by.as_deref().unwrap_or(who) {
        ast::PlayerRef::You(_) => PlayerExpr::you(cx.context),
        named if named == who.as_ref() => player.clone(),
        _ => return Err(unsupported("compose.control", "optional_chooser")),
    };
    if optional.is_none() {
        return Ok(cx.act(Verb::Draw { player, amount }));
    }
    let own_draw = chooser == player;
    let node = crate::compose::control::with_decider(cx.vars, chooser, |chooser| {
        let player = if own_draw { chooser.clone() } else { player };
        kir::Node::Optional {
            chooser,
            up_to,
            node: Box::new(kir::Node::Do(Verb::Draw { player, amount })),
        }
    });
    Ok(Instruction::Kernel {
        node,
        source_block: cx.source_block,
    })
}
