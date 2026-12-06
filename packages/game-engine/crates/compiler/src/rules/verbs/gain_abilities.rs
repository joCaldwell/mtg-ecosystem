//! CR 611.2c, 613.1f and 613.7b: a resolved grant captures the affected
//! permanents and applies in layer 6 from the timestamp of its creation.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

pub(super) fn keyword(grant: &ast::GainedAbility) -> Result<KeywordAbility, Failure> {
    let keyword = bare_keyword(grant, None)?;
    serde::Deserialize::deserialize(
        serde::de::value::StrDeserializer::<serde::de::value::Error>::new(keyword),
    )
    .map_err(|_| operand("granted_keyword", keyword))
}

fn bare_keyword<'a>(
    grant: &'a ast::GainedAbility,
    read_from: Option<&[ast::ProtectionScope]>,
) -> Result<&'a str, Failure> {
    let grant = match grant {
        ast::GainedAbility::Keyword(keyword) => keyword,
        ast::GainedAbility::KeywordChoice(_)
        | ast::GainedAbility::AbilitiesOf(_)
        | ast::GainedAbility::ThisAbility(_)
        | ast::GainedAbility::Quoted(_) => {
            return Err(operand("granted_ability", variant(grant)));
        }
    };
    let ast::GainedAbilityKeyword {
        keyword,
        protection_attachment_exception: None,
        cost_definition: None,
    } = &**grant
    else {
        return Err(step("gain-abilities", "qualified_keyword"));
    };
    let ast::KeywordInstance {
        keyword,
        cost: None,
        cost_modifications: None,
        restriction: None,
        amount: None,
        bindings: None,
        variable_constraints: None,
        from,
        filter: None,
        materials: None,
        companion: None,
        paired_with: None,
        enchant_player: None,
        prototype: None,
        additional_costs: None,
        gift: None,
    } = &**keyword
    else {
        return Err(step("gain-abilities", "parameterized_keyword"));
    };
    if from.as_deref() != read_from {
        return Err(step("gain-abilities", "parameterized_keyword"));
    }
    Ok(keyword)
}

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::EffectGainAbilitiesWhat,
    abilities: &[ast::GainedAbility],
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    let until = match duration {
        ast::Duration::AsLongAs(_) => None,
        _ => continuous::until(cx, Some(duration), None),
    }
    .ok_or_else(|| operand("granted_ability_duration", variant(duration)))?;
    let mut keywords = Vec::new();
    for ability in abilities {
        if let ast::GainedAbility::Keyword(grant) = ability
            && grant.keyword.keyword == "protection"
            && let Some(from) = &grant.keyword.from
            && !from.is_empty()
        {
            bare_keyword(ability, Some(from))?;
            let protection = crate::compose::keywords::fixed_color_grant(from)
                .map_err(|reason| operand("granted_protection", reason))?;
            // CR 109.2, 205.3m: a bare subtype can name a kindred permanent.
            // The shared binder currently adds Creature for this filter.
            if let ast::EffectGainAbilitiesWhat::ObjectRef(what) = what
                && let Ok((filter, _, _)) = crate::operands::target_occurrence(what)
                && filter.types.is_none()
                && filter
                    .subtypes
                    .iter()
                    .flatten()
                    .any(|kind| kir::is_creature_subtype(kind))
            {
                return Err(operand("granted_protection", "bare_subtype_target"));
            }
            keywords.extend(protection);
        } else {
            keywords.push(keyword(ability)?);
        }
    }
    if !mtg_contracts::supported_temporary_keywords(&keywords) {
        return Err(step("gain-abilities", "unsupported_keyword_list"));
    }
    let what = match what {
        ast::EffectGainAbilitiesWhat::ObjectRef(what) => object_recipient(cx, what)?,
        // CR 611.2c, 608.2c: "they" is the set an earlier step captured.
        ast::EffectGainAbilitiesWhat::Recipient(_) => card_result::recipient_result(cx, what)?
            .ok_or_else(|| operand("grant_recipient", "step_result"))?,
    };
    Ok(cx.act(continuous::effect(
        what,
        vec![kir::Change::AddKeywords { keywords }],
        until,
    )))
}

fn object_recipient(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    Ok(if is_set(what) {
        lower_board_set(what, cx.context)?
    } else if crate::references::names_source(what) && cx.context != Context::Spell {
        SetExpr::source()
    } else if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        SetExpr::One { object }
    } else if let Some(set) = referent::pronoun(cx, what)? {
        set
    } else {
        SetExpr::target(bind_printed_target(
            cx.program,
            cx.slots,
            what,
            TargetRequirement::Permanent,
        )?)
    })
}
