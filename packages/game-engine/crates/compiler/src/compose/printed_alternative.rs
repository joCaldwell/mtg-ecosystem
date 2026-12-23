//! CR 118.9, 601.2b: a spell's own printed alternative cost, the one
//! [`CastOption`] a keyword would otherwise fill, and what it pays to be cast
//! as though it had flash (CR 601.3b). "If [condition], you may cast this
//! spell without paying its mana cost" pays nothing in place of the mana
//! cost; "[If condition,] you may [costs] rather than pay this spell's mana
//! cost" pays the printed cost terms instead. The printed condition is read once, as the caster
//! announces the cost ([`kir::CondSite::SpellAnnouncement`]). Any other
//! form, or a second alternative cost on the card (CR 118.9a), rejects by
//! name.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

fn reject(what: &str) -> Failure {
    unsupported("static", format!("static:alternative-cost:{what}"))
}

/// `Some` when `effect` is this spell's own printed alternative cost, or its
/// price for flash.
pub(super) fn lower(effect: &ast::StaticEffect) -> Option<Result<CastOption, Failure>> {
    if let ast::StaticEffect::AlternativeCost(cost) = effect
        && names_spell(&cost.spells)
    {
        return Some(rather_than_mana_cost(cost));
    }
    let permission = own_play_permission(effect)?;
    Some(match &permission.alternative_cost {
        Some(alternative) => without_mana_cost(permission, alternative),
        None => as_though_flash(permission),
    })
}

/// Whether [`lower`] reads `effect`, and then whether it is a price for flash.
pub(super) fn declared(effect: &ast::StaticEffect) -> Option<bool> {
    if matches!(effect, ast::StaticEffect::AlternativeCost(cost) if names_spell(&cost.spells)) {
        return Some(false);
    }
    own_play_permission(effect).map(|permission| permission.alternative_cost.is_none())
}

/// "This spell".
fn names_spell(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::This(this) if this.noun == "spell")
}

/// "You may cast this spell [for an alternative cost]" or "as though it had
/// flash if you pay [cost] more to cast it."
fn own_play_permission(effect: &ast::StaticEffect) -> Option<&ast::CardPlayInstruction> {
    let ast::StaticEffect::PlayPermission(permission) = effect else {
        return None;
    };
    let permission = &*permission.permission;
    let priced = permission.alternative_cost.is_some()
        || permission.timing.is_some() && permission.additional_costs.is_some();
    (names_spell(&permission.what) && priced).then_some(permission)
}

/// CR 601.3b: "You may cast this spell as though it had flash if you pay
/// [cost] more to cast it": an additional cost only a cast at such a time pays.
fn as_though_flash(permission: &ast::CardPlayInstruction) -> Result<CastOption, Failure> {
    let ast::CardPlayInstruction {
        who,
        action: ast::CardPlayInstructionAction::Cast,
        what: _,
        from: None,
        from_among: None,
        alternative_cost: None,
        optional_alternative_cost: None,
        required_if_able: None,
        additional_costs: Some(costs),
        spell_abilities: None,
        timing: Some(_),
        using_keyword: None,
        as_adventure: None,
        occurrence: None,
        condition: None,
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
    let role = CastRole::Extra {
        required: false,
        repeat: false,
    };
    let mut option = keywords::cast_option(None, role, &fixed(costs)?);
    option.label = "Cast as though it had flash".into();
    option.timing = Some(mtg_contracts::CastTiming::Flash);
    Ok(option)
}

/// CR 118.9: the option, its terms already the engine's, with its printed
/// condition.
fn option(terms: &[CostTerm], when: Option<kir::Cond>) -> CastOption {
    let mut option = keywords::cast_option(None, CastRole::Instead, terms);
    option.label = match (&option.mana, option.terms.as_slice()) {
        (None, []) => "Cast for free".into(),
        (Some(_), []) => "Alternative cost".into(),
        _ => String::new(),
    };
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
        .map(|clause| announced(clause, "/permission/condition", &reject))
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
    let when = condition
        .as_deref()
        .map(|clause| announced(clause, "/condition", &reject))
        .transpose()?;
    Ok(option(&fixed(costs)?, when))
}

/// The engine's terms of a cost that announces nothing.
fn fixed(costs: &[ast::Cost]) -> Result<Vec<CostTerm>, Failure> {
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
    Ok(terms.0)
}

/// CR 601.2b, 903.3d: the printed condition, read for the caster as they
/// announce the cost, over public facts only.
pub(super) fn announced(
    clause: &ast::Condition,
    path: &str,
    reject: &dyn Fn(&str) -> Failure,
) -> Result<kir::Cond, Failure> {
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
