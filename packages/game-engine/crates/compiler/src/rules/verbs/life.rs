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
    let player = cx.doer(who)?;
    let amount = match (for_each, amount.as_ref()) {
        (Some(filter), amount) => pilot_each_filter(cx, filter, amount, Some(&player))?,
        (None, amount) => cx.number_of(amount, Some(&player))?,
    };
    Ok(cx.act(action(gain, player, amount)))
}

/// CR 119.5, 701.10d: double the signed total, proposing the difference.
pub(super) fn double(cx: &mut StepCx<'_>, who: &ast::PlayerRef) -> Result<Instruction, Failure> {
    let player = cx.doer(who)?;
    if !player.names_one() {
        return Err(operand("player", "individual_life_total"));
    }
    let amount = Amount::Times {
        factor: Quantity::from(2),
        of: Box::new(Amount::LifeOf {
            player: player.clone(),
        }),
    };
    Ok(cx.act(Verb::SetLife { player, amount }))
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
    let player = cx.doer(who)?;
    let amount = cx.number_of(amount, Some(&player))?;
    Ok(cx.act(Verb::SetLife { player, amount }))
}

/// CR 701.12g: a life total is exchanged with one power or toughness.
pub(super) fn lower_exchange(
    cx: &mut StepCx<'_>,
    name: &str,
    exchange: &ast::EffectExchangeValues,
) -> Result<Instruction, Failure> {
    use ast::ExchangeValueVariant1Value as Attribute;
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
    let player = cx.doer(&life.of)?;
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
