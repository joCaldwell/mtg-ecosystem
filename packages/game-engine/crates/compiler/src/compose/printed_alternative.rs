//! CR 118.9, 601.2b: a spell's own printed alternative cost, the one
//! [`Definition::alternative_cost`] declaration a keyword would otherwise
//! fill. "If [condition], you may cast this spell without paying its mana
//! cost" pays nothing in place of the mana cost; "[If condition,] you may
//! [costs] rather than pay this spell's mana cost" pays the printed cost
//! terms instead. The printed condition is read once, as the caster
//! announces the cost ([`kir::CondSite::SpellAnnouncement`]). Any other
//! form, or a second alternative cost on the card (CR 118.9a), rejects by
//! name.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

fn reject(what: &str) -> Failure {
    unsupported("static", format!("static:alternative-cost:{what}"))
}

/// `Some` when `effect` is this spell's own printed alternative cost.
pub(super) fn lower(
    effect: &ast::StaticEffect,
    block: u32,
) -> Option<Result<OptionalCostDeclaration, Failure>> {
    if let ast::StaticEffect::AlternativeCost(cost) = effect {
        return Some(rather_than_mana_cost(cost, block));
    }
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
        condition: condition
            .as_deref()
            .map(|clause| announced(clause, "/permission/condition"))
            .transpose()?,
    })
}

/// CR 118.9, 601.2f-h: "[If condition,] you may [costs] rather than pay this
/// spell's mana cost." The terms are the engine's cost terms; the spell is
/// on the stack while they are paid (CR 601.2a), so it is never its own
/// chosen object.
fn rather_than_mana_cost(
    cost: &ast::StaticEffectAlternativeCost,
    block: u32,
) -> Result<OptionalCostDeclaration, Failure> {
    let ast::StaticEffectAlternativeCost {
        who,
        spells,
        costs,
        condition,
        bindings: None,
        use_limit: None,
        payment_restriction: None,
    } = cost
    else {
        return Err(reject("qualifier"));
    };
    if !matches!(**who, ast::PlayerRef::You(_)) {
        return Err(reject("player"));
    }
    if !matches!(&**spells, ast::ObjectRef::This(this) if this.noun == "spell") {
        return Err(reject("spells"));
    }
    let (terms, hybrid, x) = costs::announced_terms(costs).map_err(|_| reject("cost"))?;
    let terms = costs::printed_life(terms).map_err(|_| reject("cost"))?;
    if x > 0
        || !hybrid.is_empty()
        || terms.0.iter().any(|term| {
            matches!(
                term,
                CostTerm::Object {
                    cost: ObjectCost::Source { .. }
                }
            )
        })
    {
        return Err(reject("cost"));
    }
    Ok(OptionalCostDeclaration {
        identity: mtg_contracts::PRINTED_ALTERNATIVE_COST.into(),
        source_block: block,
        terms: terms.0,
        repeatable: false,
        permanent_completion: None,
        condition: condition
            .as_deref()
            .map(|clause| announced(clause, "/condition"))
            .transpose()?,
    })
}

/// CR 601.2b, 903.3d: the printed condition, read for the caster as they
/// announce the cost, over public facts only.
fn announced(clause: &ast::Condition, path: &str) -> Result<kir::Cond, Failure> {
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
        amount: &|_, _| Err(refuse("amount")),
        reject: &refuse,
        object: None,
        at: condition::ReadAt::SpellAnnouncement,
        leaf: None,
        vars: &vars::VarIds::default(),
    };
    condition::lower_checked(&site, path, clause, kir::CondSite::SpellAnnouncement)
}

#[cfg(test)]
#[path = "printed_alternative_tests.rs"]
mod tests;
