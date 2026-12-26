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

/// CR 702.11c, 702.16, 702.18a: players receive the same protection as permanents.
pub(in crate::rules) fn player_grants(
    player: PlayerExpr,
    abilities: &[ast::GainedAbility],
    mut protection_of: impl FnMut(&[ast::ProtectionScope]) -> Result<Vec<Change>, Failure>,
) -> Result<Rule, Failure> {
    let mut keywords = vec![];
    let mut protection = None;
    for grant in abilities {
        if let ast::GainedAbility::Keyword(g) = grant {
            if g.cost_definition.is_some() || g.protection_attachment_exception.is_some() {
                return Err(gap("player-abilities:qualified"));
            }
            if g.keyword.keyword == "protection"
                && crate::compose::keywords::parameters(&g.keyword) == ["from"]
                && let Some(from) = g.keyword.from.as_deref()
            {
                let mut changes = protection_of(from)?;
                let Some(Change::Protection { from, .. }) = changes.pop() else {
                    return Err(gap("player-abilities:protection"));
                };
                if !changes.is_empty() || protection.replace(from).is_some() {
                    return Err(gap("player-abilities:multiple-protections"));
                }
                continue;
            }
        }
        match keyword(grant)? {
            k @ (KeywordAbility::Hexproof | KeywordAbility::Shroud) => keywords.push(k),
            other => return Err(gap(&format!("player-abilities:{other:?}"))),
        }
    }
    keywords.sort_unstable();
    keywords.dedup();
    Ok(Rule::PlayerKeywords {
        player,
        keywords,
        protection,
    })
}

pub(in crate::rules) fn keyword(grant: &ast::GainedAbility) -> Result<KeywordAbility, Failure> {
    let ast::GainedAbility::Keyword(g) = grant else {
        return Err(gap(&format!("modifier:grant:{}", variant(grant))));
    };
    crate::compose::keywords::alone(&g.keyword)
        .ok_or_else(|| gap(&format!("keyword:{}", g.keyword.keyword)))
}
