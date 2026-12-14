//! CR 611.2c, 613.1f and 613.7b: a resolved grant captures the affected
//! permanents and applies in layer 6 from the timestamp of its creation.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(crate) fn keyword(grant: &ast::GainedAbility) -> Result<KeywordAbility, Failure> {
    let keyword = bare_keyword(grant, None)?;
    serde::Deserialize::deserialize(
        serde::de::value::StrDeserializer::<serde::de::value::Error>::new(keyword),
    )
    .map_err(|_| operand("granted_keyword", keyword))
}

/// CR 113.10a, 611.2c: a resolving verb's quoted activated or triggered
/// grant, lowered at the block's site (`compose::resolving_quoted`).
pub(super) fn quoted_grant(ability: &ast::Ability, verb: &str) -> Result<kir::Change, Failure> {
    use crate::rules::statics::QuotedAbility;
    let ability = match crate::compose::resolving_quoted(ability)? {
        QuotedAbility::Activated(a) => kir::GrantedAbility::Activated(a),
        QuotedAbility::Triggered(a) => kir::GrantedAbility::Triggered(a),
        QuotedAbility::Mana(_) => return Err(step(verb, "quoted:mana")),
        QuotedAbility::Static(_) => return Err(step(verb, "quoted:static")),
    };
    Ok(kir::Change::GrantAbility { ability })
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
    duration: Option<&ast::Duration>,
) -> Result<Instruction, Failure> {
    // CR 400.7j, 611.2a, 702.62a: only the card this ability just
    // exiled gains the keyword and both exile triggers.
    let Some(duration) = duration else {
        if let (ast::EffectGainAbilitiesWhat::ObjectRef(object), [grant]) = (what, abilities)
            && bare_keyword(grant, None)? == "suspend"
            && let Some((
                what @ SetExpr::LiveResult {
                    zone: kir::ResultZone::Exile,
                    ..
                },
                _,
            )) = card_result::step_result(cx, object)?
        {
            return Ok(cx.act(continuous::effect(
                what,
                kir::Change::suspend_grant(cx.source_block),
                kir::Until::Indefinite,
            )));
        }
        // CR 611.2a, 400.7: no stated duration. The keyword follows
        // just this battlefield incarnation, even after the source leaves.
        if let ast::EffectGainAbilitiesWhat::ObjectRef(object) = what
            && let Some(recipient) = card_result::single_entry_result(cx, object)?
        {
            let keywords = abilities
                .iter()
                .map(keyword)
                .collect::<Result<Vec<_>, _>>()?;
            if !mtg_contracts::supported_temporary_keywords(&keywords) {
                return Err(step("gain-abilities", "unsupported_keyword_list"));
            }
            return Ok(cx.act(continuous::effect(
                recipient,
                vec![kir::Change::AddKeywords { keywords }],
                kir::Until::Indefinite,
            )));
        }
        return Err(step("gain-abilities", "duration"));
    };
    // CR 611.2a-c: the one duration mapping; an "as long as" bound that may
    // name the captured recipient is read again with it. The checker admits
    // a grant's durations (`ContinuousKind::admits_until`).
    let unread = || operand("granted_ability_duration", variant(duration));
    let early = continuous::early_until(cx, Some(duration), &unread)?;
    let (mut keywords, mut quoted) = (Vec::new(), Vec::new());
    for ability in abilities {
        if let ast::GainedAbility::Quoted(grant) = ability {
            quoted.push(quoted_grant(&grant.ability, "gain-abilities")?);
        } else if let ast::GainedAbility::Keyword(grant) = ability
            && grant.keyword.keyword == "protection"
            && let Some(from) = &grant.keyword.from
            && !from.is_empty()
        {
            bare_keyword(ability, Some(from))?;
            keywords.extend(
                crate::compose::keywords::fixed_color_grant(from)
                    .map_err(|reason| operand("granted_protection", reason))?,
            );
        } else {
            keywords.push(keyword(ability)?);
        }
    }
    if !(keywords.is_empty() && !quoted.is_empty())
        && !mtg_contracts::supported_temporary_keywords(&keywords)
    {
        return Err(step("gain-abilities", "unsupported_keyword_list"));
    }
    let what = match what {
        ast::EffectGainAbilitiesWhat::ObjectRef(what) => object_recipient(cx, what),
        // CR 611.2c, 608.2c: "they" is the set an earlier step captured.
        ast::EffectGainAbilitiesWhat::Recipient(_) => card_result::recipient_result(cx, what)
            .and_then(|set| set.ok_or_else(|| operand("grant_recipient", "step_result"))),
    };
    let (what, until) = continuous::late_until(cx, Some(duration), early, what, &unread)?;
    let keywords = (!keywords.is_empty()).then_some(kir::Change::AddKeywords { keywords });
    Ok(cx.act(continuous::effect(
        what,
        keywords.into_iter().chain(quoted).collect(),
        until,
    )))
}

fn object_recipient(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    Ok(if is_set(what) {
        referent::board_set(cx, what)?
    } else if crate::references::names_source(what) && cx.context != Context::Spell {
        SetExpr::source()
    } else if let Some(set) = card_result::counted_group(cx, what) {
        set
    } else if let Some(set) = card_result::linked_capture(cx, crate::references::object(what)) {
        set
    } else if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        SetExpr::One { object }
    } else if let Some(set) = card_result::battlefield_result(cx, what)? {
        set
    } else if let Some(set) = card_result::acted_selection(cx, what)? {
        set
    } else if let Some(set) = referent::pronoun(cx, what)? {
        set
    } else {
        printed_set(cx, what, TargetRequirement::Permanent)?
    })
}
