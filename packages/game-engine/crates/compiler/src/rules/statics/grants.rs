//! Printed hand limits and keyword grants (CR 402.2, 702).
use super::*;

pub(super) fn hand_size(x: &ast::PlayerRuleMaximumHandSize) -> Result<StaticAbility, Failure> {
    use ast::PlayerRuleMaximumHandSizeChange as C;
    let change = match &*x.change {
        C::None(_) => HandSizeChange::Unlimited,
        C::Set(x) => HandSizeChange::Set {
            size: fixed_nonnegative(&x.value)?,
        },
        C::Amount(x) => {
            let amount = fixed_nonnegative(&x.amount)?;
            let delta = match x.operation {
                ast::CostModificationChangeDirection::Increase => amount,
                ast::CostModificationChangeDirection::Reduce => negative(&amount),
            };
            HandSizeChange::Adjust { delta }
        }
    };
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::MaximumHandSize {
            player: player(&x.who)?,
            change,
        },
        None,
    ))
}

pub(super) fn keyword(grant: &ast::GainedAbility) -> Result<KeywordAbility, Failure> {
    let ast::GainedAbility::Keyword(g) = grant else {
        return Err(gap(&format!("modifier:grant:{}", variant(grant))));
    };
    let ast::KeywordInstance {
        keyword,
        cost,
        cost_modifications,
        restriction,
        amount,
        bindings,
        variable_constraints,
        from,
        filter,
        materials,
        companion,
        paired_with,
        enchant_player,
        prototype,
        additional_costs,
        gift,
    } = &*g.keyword;
    if cost.is_some()
        || cost_modifications.is_some()
        || restriction.is_some()
        || amount.is_some()
        || bindings.is_some()
        || variable_constraints.is_some()
        || from.is_some()
        || (filter.is_some() && keyword != "landwalk")
        || materials.is_some()
        || companion.is_some()
        || paired_with.is_some()
        || enchant_player.is_some()
        || prototype.is_some()
        || additional_costs.is_some()
        || gift.is_some()
    {
        return Err(gap("modifier:parameterized-keyword"));
    }
    if keyword == "landwalk" {
        return filter
            .as_deref()
            .and_then(crate::compose::keywords::basic_landwalk)
            .ok_or_else(|| gap("modifier:landwalk:quality"));
    }
    KeywordAbility::deserialize(
        serde::de::value::StrDeserializer::<serde::de::value::Error>::new(keyword),
    )
    .map_err(|_| gap(&format!("keyword:{keyword}")))
}
