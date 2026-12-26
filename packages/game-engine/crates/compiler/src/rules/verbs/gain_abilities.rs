//! CR 611.2c, 613.1f and 613.7b: a resolved grant captures the affected
//! permanents and applies in layer 6 from the timestamp of its creation.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::compose::keywords;

/// CR 113.10, 611.2c: what a resolving effect gives with one keyword. A
/// keyword of a creature does nothing on anything else.
pub(crate) fn keyword(grant: &ast::GainedAbility, block: u32) -> Result<keywords::Recipe, Failure> {
    keywords::expand(&keywords::Instance {
        keyword: instance(grant)?,
        holder: keywords::Holder {
            creature: true,
            permanent: true,
        },
        block,
        line: None,
        mana_value: None,
    })
}

/// CR 113.10a, 611.2c: what a resolving verb gives with one quote, lowered at
/// the block's site (`compose::resolving_quoted`).
pub(super) fn quoted_grant(ability: &ast::Ability) -> Result<Vec<kir::Change>, Failure> {
    let given = crate::compose::resolving_quoted(ability)?;
    Ok((given.into_iter())
        .map(|ability| kir::Change::GrantAbility { ability })
        .collect())
}

/// The keyword a grant names, when nothing outside it changes it.
fn instance(grant: &ast::GainedAbility) -> Result<&ast::KeywordInstance, Failure> {
    let ast::GainedAbility::Keyword(grant) = grant else {
        return Err(operand("granted_ability", variant(grant)));
    };
    if grant.protection_attachment_exception.is_some() {
        return Err(operand("granted_protection", "attachment-exception"));
    }
    if grant.cost_definition.is_some() || grant.variants_among.is_some() {
        return Err(step("gain-abilities", "qualified_keyword"));
    }
    Ok(&grant.keyword)
}

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::EffectGainAbilitiesWhat,
    abilities: &[ast::GainedAbility],
    duration: Option<&ast::Duration>,
) -> Result<Instruction, Failure> {
    // CR 608.2d: "gains your choice of [keyword] or [keyword]".
    if let Some((at, choice)) = (abilities.iter().enumerate()).find_map(|(at, grant)| match grant {
        ast::GainedAbility::KeywordChoice(choice) => Some((at, choice)),
        _ => None,
    }) {
        if !matches!(&*choice.count, ast::Amount::Fixed(one) if one.value == 1) {
            return Err(operand("granted_ability", "keyword_choice:count"));
        }
        let announced = cx.program.targets.len();
        let chooser = cx.doer(&choice.who)?;
        return choices::choose_one(cx, chooser, announced, &choice.options, |cx, keyword| {
            let mut abilities = abilities.to_vec();
            abilities[at] = ast::GainedAbility::Keyword(Box::new(ast::GainedAbilityKeyword {
                keyword: Box::new(keyword.clone()),
                protection_attachment_exception: None,
                cost_definition: None,
                variants_among: None,
            }));
            lower(cx, what, &abilities, duration)
        });
    }
    if let ([grant], ast::EffectGainAbilitiesWhat::ObjectRef(object)) = (abilities, what)
        && let Some(given) = given_cast(cx, grant, object, duration)
    {
        return given;
    }
    // CR 400.7j, 611.2a, 702.62a: only the card this ability just
    // exiled gains the keyword and both exile triggers.
    if duration.is_none()
        && let (ast::EffectGainAbilitiesWhat::ObjectRef(object), [grant]) = (what, abilities)
        && instance(grant).is_ok_and(|k| keywords::alone(k) == Some(KeywordAbility::Suspend))
        && let Some(
            what @ SetExpr::Past {
                of: kir::Past::Step { .. },
                reached: Some(kir::ZoneExpr::Exile),
                ..
            },
        ) = named::live(cx, object)?
    {
        return Ok(cx.act(continuous::effect(
            what,
            keyword(grant, cx.source_block)?.changes()?,
            kir::Until::Indefinite,
        )));
    }
    // CR 611.2a-c: the one duration mapping; an "as long as" bound that may
    // name the captured recipient is read again with it. The checker admits
    // a grant's durations (`Until::admits`).
    let unread = || {
        let printed = duration.map_or_else(|| "none".into(), variant);
        operand("granted_ability_duration", printed)
    };
    let early = continuous::early_until(cx, duration, &unread)?;
    let vars = cx.vars;
    let (mut names, mut quoted, mut protection, mut fresh) = (Vec::new(), Vec::new(), None, None);
    for ability in abilities {
        if let ast::GainedAbility::Quoted(grant) = ability {
            quoted.extend(quoted_grant(&grant.ability)?);
        } else if let ast::GainedAbility::Keyword(grant) = ability
            && let Some(among) = &grant.variants_among
        {
            // CR 702.1c: each variant the tested objects have.
            let keyword = keywords::alone(&grant.keyword)
                .ok_or_else(|| step("gain-abilities", "parameterized_keyword"))?;
            let zone = among.zone.as_deref();
            let zone = match zone.is_some_and(crate::compose::costs::your_graveyard) {
                true => kir::ZoneExpr::Graveyard {
                    of: PlayerExpr::you(cx.context),
                },
                false if zone.is_none() => kir::ZoneExpr::Battlefield,
                false => return Err(operand("granted_ability", "variants:zone")),
            };
            let filter = cx.zoned(among)?;
            quoted.push(kir::Change::KeywordsAmong {
                keyword,
                among: SetExpr::Matching { zone, filter },
            });
        } else if let ast::GainedAbility::Keyword(grant) = ability
            && grant.keyword.keyword == "protection"
            && let Some(from) = &grant.keyword.from
            && !from.is_empty()
            && protection.is_none()
        {
            if keywords::parameters(instance(ability)?) != ["from"] {
                return Err(step("gain-abilities", "parameterized_keyword"));
            }
            protection = Some(protection_changes(vars, from, &mut fresh)?);
        } else {
            let (given, abilities) = keyword(ability, cx.source_block)?.given()?;
            names.extend(given);
            quoted.extend(
                (abilities.into_iter()).map(|ability| kir::Change::GrantAbility { ability }),
            );
        }
    }
    if names.is_empty() && quoted.is_empty() && protection.is_none() {
        return Err(step("gain-abilities", "unsupported_keyword_list"));
    }
    let what = match what {
        // CR 611.2a, 400.7: with no stated duration the grant follows just
        // this battlefield incarnation, even after the source leaves.
        ast::EffectGainAbilitiesWhat::ObjectRef(what) => match duration {
            None => named::live(cx, what)?,
            Some(_) => None,
        }
        .map_or_else(
            || named::acts_on(cx, what, TargetRequirement::Permanent),
            Ok,
        ),
        // CR 611.2c, 608.2c: "they" is the set an earlier step captured.
        ast::EffectGainAbilitiesWhat::Recipient(_) => card_result::recipient_result(cx, what)
            .and_then(|set| set.ok_or_else(|| operand("grant_recipient", "step_result"))),
    };
    let (what, until) = continuous::late_until(cx, duration, early, what, &unread)?;
    let names = (!names.is_empty()).then_some(kir::Change::AddKeywords { keywords: names });

    let instruction = cx.act(continuous::effect(
        what,
        names
            .into_iter()
            .chain(protection.into_iter().flatten())
            .chain(quoted)
            .collect(),
        until,
    ));
    with_choice(cx, instruction, fresh)
}

/// CR 113.10, 611.2c, 702.34a: cards in your graveyard gain a keyword that
/// lets them be cast from there, or "You may cast this card from your
/// graveyard". Later cards don't have it. `None` for any other grant.
fn given_cast(
    cx: &mut StepCx<'_>,
    grant: &ast::GainedAbility,
    object: &ast::ObjectRef,
    duration: Option<&ast::Duration>,
) -> Option<Result<Instruction, Failure>> {
    let you = PlayerExpr::you(cx.context);
    let given = if let Some(given) = keywords::given(grant) {
        given.map(|given| given.permit(SetExpr::source(), you, true))
    } else {
        let ast::GainedAbility::Quoted(quote) = grant else {
            return None;
        };
        let ast::Ability::Static(_) = &*quote.ability else {
            return None;
        };
        let lowered = crate::compose::resolving_quoted(&quote.ability).ok()?;
        let [kir::GrantedAbility::Static(one)] = lowered.as_slice() else {
            return None;
        };
        match &one.effect {
            mtg_contracts::StaticEffect::Rule {
                rule: kir::Rule::Permit(permit),
                condition: None,
            } if permit.cards == SetExpr::source()
                && one.functioning_zone == mtg_contracts::FunctioningZone::Graveyard
                && permit.who == kir::PermitHolder::Is(PlayerExpr::static_controller()) =>
            {
                Ok(kir::Permit {
                    fixed: true,
                    who: kir::PermitHolder::Is(you),
                    ..permit.clone()
                })
            }
            _ => return None,
        }
    };
    Some(given.and_then(|permit| {
        if !matches!(duration, Some(ast::Duration::EndOfTurn(_))) {
            return Err(operand("casting_keyword", "duration"));
        }
        let cards = match object {
            ast::ObjectRef::Target(_) => {
                SetExpr::target(card_slot(cx, object, Cards::YourGraveyard, false, None)?)
            }
            _ => crate::operands::group_filter(object)
                .and_then(|filter| crate::operands::your_graveyard_cards(filter, &mut cx.at(None)))
                .ok_or_else(|| operand("casting_keyword", variant(object)))??,
        };
        Ok(cx.act(Verb::Permit {
            permit: kir::Permit { cards, ..permit },
            until: kir::Until::EndOfTurn,
        }))
    }))
}

/// CR 608.2d: one choice for the whole grant, to permanents or to players.
pub(super) fn with_choice(
    cx: &StepCx<'_>,
    instruction: Instruction,
    fresh: Option<(crate::compose::vars::BoundId<'_>, kir::ValueDomain)>,
) -> Result<Instruction, Failure> {
    let Some((bound, kind)) = fresh else {
        return Ok(instruction);
    };
    // CR 608.2d, 105.4, 611.2c: one quality is chosen as the effect begins,
    // for the whole group it fixes then.
    let Instruction::Kernel { node, source_block } = instruction;
    Ok(Instruction::Kernel {
        node: kir::Node::Choose {
            var: bound.id(),
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Value { kind },
            body: Box::new(node),
            keep: None,
        },
        source_block,
    })
}

/// CR 702.16a: the qualities one protection grant names. "The color of your
/// choice" binds `fresh`, chosen as the effect is applied (CR 608.2d).
pub(super) fn protection_changes<'v>(
    vars: &'v crate::compose::vars::VarIds<'v>,
    from: &[ast::ProtectionScope],
    fresh: &mut Option<(crate::compose::vars::BoundId<'v>, kir::ValueDomain)>,
) -> Result<Vec<kir::Change>, Failure> {
    use ast::ProtectionScope as P;
    match from {
        [P::FreshChoice(choice)] if matches!(*choice.who, ast::PlayerRef::You(_)) => {
            use ast::ProtectionScopeFreshChoiceCategory as Category;
            let bound = vars.bind();
            let of = Ref::answer(bound.id());
            let (kind, change) = match choice.category {
                Category::Color => (
                    kir::ValueDomain::Colors {
                        minimum: 1,
                        maximum: 1,
                        except: vec![],
                    },
                    kir::ProtectionFrom::ChosenColors(of).grant(),
                ),
                Category::CardType => (
                    kir::ValueDomain::CardType {
                        among: kir::CardTypeName::ALL.to_vec(),
                    },
                    kir::ProtectionFrom::Qualities(vec![kir::Pred(vec![kir::Atom::Chosen {
                        what: kir::ValueKind::CardType,
                        of,
                        negated: false,
                    }])])
                    .grant(),
                ),
            };
            *fresh = Some((bound, kind));
            Ok(vec![change])
        }
        _ => crate::compose::keywords::protection(from, false)
            .map(|p| p.changes())
            .map_err(|reason| operand("granted_protection", reason)),
    }
}
