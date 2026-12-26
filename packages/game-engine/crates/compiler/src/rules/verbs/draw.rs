//! "Draw" (CR 121).
use super::*;

/// CR 121.1–121.2c: a count read once and applied one card at a time in APNAP order.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(cx: &mut StepCx<'_>, draw: &ast::EffectDraw) -> Result<Instruction, Failure> {
    let ast::EffectDraw {
        optional: _,
        decided_by: _,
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
    let node = cx.acting(who, None, |cx, player| {
        // CR 107.1c, 608.2d: "draw up to N": the chooser names a count
        // from zero to the fixed N.
        let (amount, up_to) = match (amount.as_ref(), for_each) {
            (ast::Amount::Chosen(chosen), None) => {
                match (chosen.minimum, chosen.maximum.as_deref()) {
                    (0, Some(maximum @ ast::Amount::Fixed(_))) => {
                        (cx.number_of(maximum, Some(&player))?, true)
                    }
                    _ => return Err(operand("amount", "chosen")),
                }
            }
            (_, Some(filter)) => (pilot_each_filter(cx, filter, amount, Some(&player))?, false),
            (_, None) => (cx.number_of(amount, Some(&player))?, false),
        };
        let drawn = kir::Node::Do(Verb::Draw {
            player: player.clone(),
            amount,
        });
        Ok(match up_to {
            true => kir::Node::Optional {
                chooser: player,
                up_to,
                node: Box::new(drawn),
            },
            false => drawn,
        })
    })?;
    Ok(cx.act_node(node))
}
