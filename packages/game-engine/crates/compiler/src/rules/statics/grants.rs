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
            if crate::compose::keywords::parameters(&g.keyword) == ["from"] {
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
    crate::compose::keywords::alone(&g.keyword)
        .ok_or_else(|| gap(&format!("keyword:{}", g.keyword.keyword)))
}
