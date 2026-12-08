//! CR 118.9, 601.2b: a spell's own printed alternative cost, the one
//! [`Definition::alternative_cost`] declaration a keyword would otherwise
//! fill. "If [condition], you may cast this spell without paying its mana
//! cost" pays nothing in place of the mana cost. The printed condition is
//! read once, as the caster announces the cost
//! ([`kir::CondSite::SpellAnnouncement`]). Any other form, or a second
//! alternative cost on the card (CR 118.9a), rejects by name.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

fn reject(what: &str) -> Failure {
    unsupported("static", format!("static:alternative-cost:{what}"))
}

/// `Some` when `effect` is this spell's own printed alternative cost.
pub(super) fn lower(
    effect: &ast::StaticEffect,
    block: u32,
) -> Option<Result<OptionalCostDeclaration, Failure>> {
    let ast::StaticEffect::PlayPermission(permission) = effect else {
        return None;
    };
    let ast::CardPlayInstruction {
        what,
        alternative_cost: Some(alternative),
        ..
    } = &*permission.permission
    else {
        return None;
    };
    if !matches!(&**what, ast::ObjectRef::This(this) if this.noun == "spell") {
        return None;
    }
    Some(without_mana_cost(
        &permission.permission,
        alternative,
        block,
    ))
}

fn without_mana_cost(
    permission: &ast::CardPlayInstruction,
    alternative: &ast::CardPlayInstructionAlternativeCost,
    block: u32,
) -> Result<OptionalCostDeclaration, Failure> {
    let ast::CardPlayInstruction {
        who,
        action: ast::CardPlayInstructionAction::Cast,
        what: _,
        from: None,
        from_among: None,
        alternative_cost: _,
        optional_alternative_cost: None,
        required_if_able: None,
        additional_costs: None,
        spell_abilities: None,
        timing: None,
        using_keyword: None,
        as_adventure: None,
        occurrence: None,
        condition,
        use_limit: None,
        mana_payment: None,
        riders: None,
    } = permission
    else {
        return Err(reject("qualifier"));
    };
    if !matches!(**who, ast::PlayerRef::You(_)) {
        return Err(reject("player"));
    }
    let ast::CardPlayInstructionAlternativeCost::WithoutManaCost(_) = alternative else {
        return Err(reject("cost"));
    };
    Ok(OptionalCostDeclaration {
        identity: mtg_contracts::PRINTED_ALTERNATIVE_COST.into(),
        source_block: block,
        terms: vec![],
        repeatable: false,
        permanent_completion: None,
        condition: condition.as_deref().map(announced).transpose()?,
    })
}

/// CR 601.2b, 903.3d: the printed condition, read for the caster as they
/// announce the cost, over public facts only.
fn announced(clause: &ast::Condition) -> Result<kir::Cond, Failure> {
    let you = kir::PlayerExpr::you(kir::Context::Spell);
    let refuse = |what: &str| reject(&format!("condition:{what}"));
    let set = |filter: &ast::ObjectFilter, controller: Option<kir::PlayerExpr>| {
        condition::public_set(filter, &you, controller, || refuse("set"))
    };
    let site = condition::Site {
        you: you.clone(),
        resolved: None,
        event_pattern: None,
        set: &set,
        amount: &|_| Err(refuse("amount")),
        reject: &refuse,
        object: None,
        at: condition::ReadAt::SpellAnnouncement,
        leaf: None,
        vars: &vars::VarIds::default(),
    };
    condition::lower_checked(
        &site,
        "/permission/condition",
        clause,
        kir::CondSite::SpellAnnouncement,
    )
}

#[cfg(test)]
#[path = "printed_alternative_tests.rs"]
mod tests;
