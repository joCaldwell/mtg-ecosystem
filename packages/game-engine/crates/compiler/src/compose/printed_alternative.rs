//! CR 118.9, 601.2b: a spell's own printed alternative cost, the one
//! [`CastOption`] a keyword would otherwise fill. "If [condition], you may cast this spell without paying its mana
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
pub(super) fn lower(effect: &ast::StaticEffect) -> Option<Result<CastOption, Failure>> {
    if let ast::StaticEffect::AlternativeCost(cost) = effect
        && names_spell(&cost.spells)
    {
        return Some(rather_than_mana_cost(cost));
    }
    own_play_permission(effect)
        .map(|(permission, alternative)| without_mana_cost(permission, alternative))
}

/// Whether [`lower`] reads `effect`.
pub(super) fn declared(effect: &ast::StaticEffect) -> bool {
    matches!(effect, ast::StaticEffect::AlternativeCost(cost) if names_spell(&cost.spells))
        || own_play_permission(effect).is_some()
}

/// "This spell".
fn names_spell(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::This(this) if this.noun == "spell")
}

/// "You may cast this spell [for an alternative cost]."
fn own_play_permission(
    effect: &ast::StaticEffect,
) -> Option<(
    &ast::CardPlayInstruction,
    &ast::CardPlayInstructionAlternativeCost,
)> {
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
    names_spell(what).then_some((&permission.permission, alternative))
}

/// CR 118.9: the option in a hand or command zone cast, its terms already
/// the engine's, with its printed condition.
fn option(terms: &[CostTerm], when: Option<kir::Cond>) -> CastOption {
    let mut option = keywords::cast_option(None, CastRole::Instead, terms);
    option.label = match (&option.mana, option.terms.as_slice()) {
        (None, []) => "Cast for free".into(),
        (Some(_), []) => "Alternative cost".into(),
        _ => String::new(),
    };
    option.usable_from = keywords::announced_zones();
    option.when = when;
    option
}

fn without_mana_cost(
    permission: &ast::CardPlayInstruction,
    alternative: &ast::CardPlayInstructionAlternativeCost,
) -> Result<CastOption, Failure> {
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
    let when = condition
        .as_deref()
        .map(|clause| announced(clause, "/permission/condition"))
        .transpose()?;
    Ok(option(&[], when))
}

/// CR 118.9, 601.2f-h: "[If condition,] you may [costs] rather than pay this
/// spell's mana cost." The terms are the engine's cost terms; the spell is
/// on the stack while they are paid (CR 601.2a), so it is never its own
/// chosen object.
fn rather_than_mana_cost(cost: &ast::StaticEffectAlternativeCost) -> Result<CastOption, Failure> {
    let ast::StaticEffectAlternativeCost {
        who,
        spells: _,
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
    let when = condition
        .as_deref()
        .map(|clause| announced(clause, "/condition"))
        .transpose()?;
    Ok(option(&terms.0, when))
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
