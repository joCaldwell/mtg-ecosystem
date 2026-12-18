//! Printed hand limits and keyword grants (CR 402.2, 702).
use super::*;

pub(in crate::rules) fn hand_size(
    x: &ast::PlayerRuleMaximumHandSize,
) -> Result<HandSizeChange, Failure> {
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
    Ok(change)
}

/// CR 702.11c, 702.16j, 702.18a. Only a resolving grant reads this scope.
pub(in crate::rules) fn player_grant(
    grant: &ast::GainedAbility,
) -> Result<KeywordAbility, Failure> {
    if let ast::GainedAbility::Keyword(g) = grant {
        if g.cost_definition.is_some() || g.protection_attachment_exception.is_some() {
            return Err(gap("player-abilities:qualified"));
        }
        if g.keyword.keyword == "protection"
            && matches!(
                g.keyword.from.as_deref(),
                Some([ast::ProtectionScope::Everything(_)])
            )
        {
            let mut bare = (*g.keyword).clone();
            bare.from = None;
            if bare_keyword(&bare, "protection") {
                return Ok(KeywordAbility::ProtectionFromEverything);
            }
        }
    }
    match keyword(grant)? {
        k @ (KeywordAbility::Hexproof | KeywordAbility::Shroud) => Ok(k),
        other => Err(gap(&format!("player-abilities:{other:?}"))),
    }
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
    if keyword == "decayed" {
        return Err(crate::operands::operand("granted_keyword", keyword));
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
