//! What a printed keyword instance carries, and the forms with no row (CR 702).
use super::*;

pub(in crate::compose) fn missing_machinery(name: &str) -> Option<&'static str> {
    match name {
        "splice" => Some("keyword:splice:private-reveal-and-spell-text-composition"),
        _ => None,
    }
}

pub(in crate::compose) fn unproved_form(keyword: &ast::KeywordInstance) -> Option<String> {
    let nonmana = keyword
        .cost
        .as_deref()
        .is_some_and(|cost| cost.iter().any(|part| !matches!(part, ast::Cost::Mana(_))));
    match keyword.keyword.as_str() {
        "protection" => keyword.from.as_deref().and_then(|from| {
            protection(from, true)
                .err()
                .map(|why| format!("keyword:protection:{why}"))
        }),
        "flashback" if nonmana => Some("keyword:flashback:compound-graveyard-cast-payment".into()),
        "madness" if nonmana => Some("keyword:madness:nonmana-cost".into()),
        "miracle" if nonmana => Some("keyword:miracle:nonmana-cost".into()),
        "enchant" if keyword.enchant_player.is_some() => {
            Some("keyword:enchant-player:attachment-host".into())
        }
        // The restriction's own located rejection, or a quality it lowers
        // but has no printed form for.
        "enchant" if keyword.filter.is_some() => Some(match enchant_restriction(keyword) {
            Err(failure) => failure.reason,
            Ok(_) => "keyword:enchant:printed".into(),
        }),
        _ => None,
    }
}

pub(in crate::compose) fn proves_complex_keyword(
    keyword: &ast::KeywordInstance,
    text: &str,
    line: &SourceLine,
) -> bool {
    match keyword.keyword.as_str() {
        "affinity" if parameters(keyword) == ["filter"] => affinity_atoms(keyword, text).is_ok(),
        "escape" if parameters(keyword) == ["cost"] => escape(keyword, text).is_ok(),
        "flashback" => flashback(keyword, line).is_ok(),
        _ if keyword
            .cost
            .as_deref()
            .is_some_and(|costs| costs.iter().any(|c| !matches!(c, ast::Cost::Mana(_)))) =>
        {
            costs::keyword_spelled(keyword, line).is_ok()
        }
        "casualty" => casualty(keyword, text).is_ok(),
        "teamwork" => teamwork(keyword, text).is_ok(),
        "gift" if parameters(keyword) == ["gift"] => super::gift(keyword, text).is_ok(),
        "suspend" if parameters(keyword) == ["amount", "cost"] => suspend(keyword, text).is_ok(),
        "awaken" if parameters(keyword) == ["amount", "cost"] => {
            numbered_alternative(keyword, CastKeyword::Awaken, text).is_ok()
        }
        "impending" if parameters(keyword) == ["amount", "cost"] => {
            numbered_alternative(keyword, CastKeyword::Impending, text).is_ok()
        }
        "enchant" if parameters(keyword) == ["filter"] => enchant(keyword, text).is_ok(),
        _ => false,
    }
}

/// CR 702.124a: a partner ability's line is its name and, for "partner
/// with", the paired name (CR 702.124j), which the normalized line quotes,
/// as printed: case and the apostrophe's form aside.
pub(in crate::compose) fn deck_construction_line(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> bool {
    let printed = match &keyword.paired_with {
        Some(name) if keyword.keyword == "partner with" => format!("partner with \"{name}\""),
        None => keyword.keyword.clone(),
        Some(_) => return false,
    };
    let fold = |text: &str| text.replace('\u{2019}', "'").to_lowercase();
    text.starts_with(|c: char| c.is_uppercase()) && fold(text) == fold(&printed)
}

/// The parameters one keyword instance prints, by archived field name in
/// archived (sorted) order. Exhaustive over `ast::KeywordInstance`.
pub(crate) fn parameters(keyword: &ast::KeywordInstance) -> Vec<&'static str> {
    let ast::KeywordInstance {
        keyword: _,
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
    } = keyword;
    [
        ("additionalCosts", additional_costs.is_some()),
        ("amount", amount.is_some()),
        ("bindings", bindings.is_some()),
        ("companion", companion.is_some()),
        ("cost", cost.is_some()),
        ("costModifications", cost_modifications.is_some()),
        ("enchantPlayer", enchant_player.is_some()),
        ("filter", filter.is_some()),
        ("from", from.is_some()),
        ("gift", gift.is_some()),
        ("materials", materials.is_some()),
        ("pairedWith", paired_with.is_some()),
        ("prototype", prototype.is_some()),
        ("restriction", restriction.is_some()),
        ("variableConstraints", variable_constraints.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, present)| present.then_some(name))
    .collect()
}

/// The printed fixed positive N of a parameterized keyword ("Bushido 2",
/// CR 702.45a).
pub(super) fn amount(keyword: &ast::KeywordInstance) -> Option<u32> {
    match keyword.amount.as_deref()? {
        ast::KeywordInstanceAmount::Number(n) => u32::try_from(*n).ok().filter(|n| *n >= 1),
        ast::KeywordInstanceAmount::X => None,
    }
}
