//! "Gain life", "lose life", "life total becomes" and exchanges of a life
//! total with a creature's power or toughness (CR 119, 701.12).
use super::*;

/// CR 107.1b, 119.3, 608.2h: read the quantity and apply simultaneous life changes.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    life: &ast::EffectVariant98,
) -> Result<Instruction, Failure> {
    let ast::EffectVariant98 {
        optional: _,
        decided_by: _,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        effect,
        who,
        amount,
    } = life;
    if starting_with.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
    {
        return Err(step(effect.as_str(), "qualified"));
    }
    let gain = *effect == ast::ReplacementEventVariant4Event::GainLife;
    let player = pilot_player(cx, who)?;
    let amount = match (for_each, amount.as_ref()) {
        (Some(filter), amount) => pilot_each_filter(cx, filter, amount, Some(&player))?,
        (None, ast::Amount::Variant(quantity)) => {
            let ast::AmountVariant::LifeChange(change) = quantity.as_ref() else {
                return Err(operand("amount", variant(quantity)));
            };
            return linked_change(cx, gain, player, change);
        }
        (None, amount) => cx.number_of(amount, Some(&player))?,
    };
    Ok(cx.act(action(gain, player, amount)))
}

/// CR 119.5: a life total becomes a number.
pub(super) fn lower_set(
    cx: &mut StepCx<'_>,
    name: &str,
    set: &ast::EffectSetLifeTotal,
) -> Result<Instruction, Failure> {
    let ast::EffectSetLifeTotal {
        optional: _,
        decided_by: _,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        who,
        amount,
    } = set
    else {
        return Err(step(name, "qualified"));
    };
    let player = pilot_player(cx, who)?;
    let amount = cx.number_of(amount, Some(&player))?;
    Ok(cx.act(Verb::SetLife { player, amount }))
}

/// CR 701.12g: a life total is exchanged with one power or toughness.
pub(super) fn lower_exchange(
    cx: &mut StepCx<'_>,
    name: &str,
    exchange: &ast::EffectExchangeValues,
) -> Result<Instruction, Failure> {
    use ast::ConditionStrictAttributeExtremumAttribute as Attribute;
    let ast::EffectExchangeValues {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        a,
        b,
    } = exchange
    else {
        return Err(step(name, "qualified"));
    };
    let (ast::ExchangeValue::LifeTotal(life), ast::ExchangeValue::Variant1(stat)) =
        (a.as_ref(), b.as_ref())
    else {
        return Err(step(name, "values"));
    };
    let player = pilot_player(cx, &life.of)?;
    let object = pilot_object(cx, &stat.of)?;
    Ok(cx.act(Verb::ExchangeLife {
        player,
        object,
        stat: match stat.value {
            Attribute::Power => kir::Stat::Power,
            Attribute::Toughness => kir::Stat::Toughness,
        },
    }))
}

fn action(gain: bool, player: PlayerExpr, amount: Amount) -> Verb {
    if gain {
        Verb::GainLife { player, amount }
    } else {
        Verb::LoseLife { player, amount }
    }
}

// R5 prints the polarity and "this way" but supplies no explicit reference
// edge. Only the immediately preceding unguarded life action of that
// polarity in the same block, and in the same chosen mode (CR 700.2),
// supplies this projection.
fn linked_change(
    cx: &mut StepCx<'_>,
    gain: bool,
    player: PlayerExpr,
    change: &ast::AmountVariantLifeChange,
) -> Result<Instruction, Failure> {
    use ast::{AmountVariantLifeChangeScope::ThisWay, PlayerFilterLifeChangeChange as Change};
    let producer = cx
        .program
        .instructions
        .get(cx.floor.instructions..)
        .and_then(<[Instruction]>::last)
        .filter(|previous| previous.source_block() == cx.source_block);
    if change.scope != ThisWay
        || change.who.is_some()
        || !matches!(
            (change.change, producer.and_then(Instruction::verb)),
            (Change::Lost, Some(Verb::LoseLife { .. }))
                | (Change::Gained, Some(Verb::GainLife { .. }))
        )
    {
        return Err(operand("amount", "no dominating life-change projection"));
    }
    let id = card_result::keep(cx, cx.program.instructions.len() - 1);
    let amount = Amount::Var {
        of: kir::Ref::kept(id, kir::StepRole::Amount),
    };
    Ok(cx.act(action(gain, player, amount)))
}
