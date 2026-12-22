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
    if grant.protection_attachment_exception.is_some() {
        return Err(operand("granted_protection", "attachment-exception"));
    }
    let ast::GainedAbilityKeyword {
        keyword,
        protection_attachment_exception: None,
        cost_definition: None,
    } = &**grant
    else {
        return Err(step("gain-abilities", "qualified_keyword"));
    };
    unqualified_keyword(keyword, read_from)
}

fn unqualified_keyword<'a>(
    keyword: &'a ast::KeywordInstance,
    read_from: Option<&[ast::ProtectionScope]>,
) -> Result<&'a str, Failure> {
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
    } = keyword
    else {
        return Err(step("gain-abilities", "parameterized_keyword"));
    };
    if from.as_deref() != read_from {
        return Err(step("gain-abilities", "parameterized_keyword"));
    }
    crate::operands::check_keyword_grant(keyword)?;
    Ok(keyword)
}

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::EffectGainAbilitiesWhat,
    abilities: &[ast::GainedAbility],
    duration: Option<&ast::Duration>,
) -> Result<Instruction, Failure> {
    // CR 702.34a, 611.2c: the recipients gain the ability, not a live
    // permission over a changing set of cards.
    if let [ast::GainedAbility::Keyword(grant)] = abilities
        && grant.protection_attachment_exception.is_none()
        && let Some(ast::GrantedKeywordCost {
            mana_cost_of: ast::LitEachRecipient::EachRecipient,
            reduced_by: None,
            additional: None,
        }) = grant.cost_definition.as_deref()
        && unqualified_keyword(&grant.keyword, None)? == "flashback"
        && matches!(duration, Some(ast::Duration::EndOfTurn(_)))
        && let ast::EffectGainAbilitiesWhat::ObjectRef(object) = what
    {
        let what = match object.as_ref() {
            ast::ObjectRef::Target(_) => SetExpr::target(graveyard_target(cx, object, true)?),
            ast::ObjectRef::Each(each)
                if each.filter.cls == Some(ast::ObjectFilterCls::Card)
                    && each
                        .filter
                        .zone
                        .as_deref()
                        .is_some_and(crate::compose::costs::your_graveyard) =>
            {
                let mut filter = each.filter.clone();
                filter.zone = None;
                SetExpr::Matching {
                    zone: kir::ZoneExpr::Graveyard {
                        of: PlayerExpr::you(cx.context),
                    },
                    filter: crate::operands::lower_card_filter(&filter)?,
                }
            }
            _ => return Err(operand("flashback_subject", variant(object))),
        };
        return Ok(cx.act(Verb::GrantPlay {
            what,
            action: kir::PlayAction::Cast,
            cost: Some(kir::PermissionCost::granted_flashback()),
            spend: None,
            until: kir::Until::EndOfTurn,
        }));
    }
    // CR 400.7j, 611.2a, 702.62a: only the card this ability just
    // exiled gains the keyword and both exile triggers.
    let Some(duration) = duration else {
        if let (ast::EffectGainAbilitiesWhat::ObjectRef(object), [grant]) = (what, abilities)
            && bare_keyword(grant, None)? == "suspend"
            && let Some((
                what @ SetExpr::Past {
                    reached: Some(kir::ZoneExpr::Exile),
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
    let vars = cx.vars;
    let (mut keywords, mut quoted, mut protection, mut fresh) =
        (Vec::new(), Vec::new(), None, None);
    for ability in abilities {
        if let ast::GainedAbility::Quoted(grant) = ability {
            quoted.push(quoted_grant(&grant.ability, "gain-abilities")?);
        } else if let ast::GainedAbility::Keyword(grant) = ability
            && grant.keyword.keyword == "protection"
            && let Some(from) = &grant.keyword.from
            && !from.is_empty()
            && protection.is_none()
        {
            bare_keyword(ability, Some(from))?;
            protection = Some(protection_changes(vars, from, &mut fresh)?);
        } else {
            keywords.push(keyword(ability)?);
        }
    }
    if (keywords.is_empty() && quoted.is_empty() && protection.is_none())
        || (!keywords.is_empty() && !mtg_contracts::supported_temporary_keywords(&keywords))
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

    let instruction = cx.act(continuous::effect(
        what,
        keywords
            .into_iter()
            .chain(protection.into_iter().flatten())
            .chain(quoted)
            .collect(),
        until,
    ));
    let Some(bound) = fresh else {
        return Ok(instruction);
    };
    // CR 608.2d, 105.4, 611.2c: one colour is chosen as the effect begins,
    // for the whole group it fixes then.
    let Instruction::Kernel { node, source_block } = instruction;
    Ok(Instruction::Kernel {
        node: kir::Node::Choose {
            var: bound.id(),
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Value {
                kind: kir::ValueDomain::Colors {
                    minimum: 1,
                    maximum: 1,
                },
            },
            body: Box::new(node),
        },
        source_block,
    })
}

/// CR 702.16a: the colours one protection grant names. "The color of your
/// choice" binds `fresh`, a colour chosen as the effect is applied; "the
/// chosen color" reads an enclosing colour choice (CR 608.2d, 105.4).
fn protection_changes<'v>(
    vars: &'v crate::compose::vars::VarIds,
    from: &[ast::ProtectionScope],
    fresh: &mut Option<crate::compose::vars::BoundId<'v>>,
) -> Result<Vec<kir::Change>, Failure> {
    use ast::ProtectionScope as P;
    let chosen_change = |var| {
        vec![kir::Change::ColorProtection {
            colors: kir::ColorsValue::Chosen { var },
        }]
    };
    match from {
        [P::FreshChoice(choice)]
            if choice.category == ast::ProtectionScopeFreshChoiceCategory::Color
                && matches!(*choice.who, ast::PlayerRef::You(_)) =>
        {
            let bound = vars.bind();
            let var = bound.id();
            *fresh = Some(bound);
            Ok(chosen_change(var))
        }
        [P::ChosenValue(chosen)]
            if chosen.value.category == ast::ChosenValueCategory::Color
                && chosen.value.which == ast::ObjectFilterChosenColorWhich::Chosen =>
        {
            crate::operands::read_chosen_color()
                .map(chosen_change)
                .ok_or_else(|| operand("granted_protection", "chosen_value"))
        }
        _ => crate::compose::keywords::protection(from)
            .map(|p| p.changes())
            .map_err(|reason| operand("granted_protection", reason)),
    }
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
