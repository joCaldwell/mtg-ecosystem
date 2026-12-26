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

/// CR 113.10a, 611.2c: a resolving verb's quoted mana, activated or triggered
/// grant, lowered at the block's site (`compose::resolving_quoted`).
pub(super) fn quoted_grant(ability: &ast::Ability, verb: &str) -> Result<kir::Change, Failure> {
    use crate::rules::statics::QuotedAbility;
    let ability = match crate::compose::resolving_quoted(ability)? {
        QuotedAbility::Activated(a) => kir::GrantedAbility::Activated(a),
        QuotedAbility::Triggered(a) => kir::GrantedAbility::Triggered(a),
        QuotedAbility::Mana(a) => kir::GrantedAbility::Mana(a),
        QuotedAbility::Static(statics) => crate::rules::statics::held_keywords(statics)
            .ok_or_else(|| step(verb, "quoted:static"))?,
    };
    Ok(kir::Change::GrantAbility { ability })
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
    // CR 702.34a, 611.2c: the recipients gain the ability, not a live
    // permission over a changing set of cards.
    if let [ast::GainedAbility::Keyword(grant)] = abilities
        && grant.protection_attachment_exception.is_none()
        && let Some(ast::GrantedKeywordCost {
            mana_cost_of: ast::LitEachRecipient::EachRecipient,
            reduced_by: None,
            additional: None,
        }) = grant.cost_definition.as_deref()
        && keywords::alone(&grant.keyword) == Some(KeywordAbility::Flashback)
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
                SetExpr::Matching {
                    zone: kir::ZoneExpr::Graveyard {
                        of: PlayerExpr::you(cx.context),
                    },
                    filter: cx.zoned(&each.filter)?,
                }
            }
            _ => return Err(operand("flashback_subject", variant(object))),
        };
        return Ok(cx.act(Verb::Permit {
            permit: kir::Permit::flashback(what, PlayerExpr::you(cx.context)),
            until: kir::Until::EndOfTurn,
        }));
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
            quoted.push(quoted_grant(&grant.ability, "gain-abilities")?);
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
fn protection_changes<'v>(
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
                    kir::Change::ColorProtection {
                        colors: kir::ColorsValue::Chosen { of },
                    },
                ),
                Category::CardType => (
                    kir::ValueDomain::CardType {
                        among: kir::CardTypeName::ALL.to_vec(),
                    },
                    kir::Change::QualityProtection {
                        qualities: vec![kir::Pred(vec![kir::Atom::Chosen {
                            what: kir::ValueKind::CardType,
                            of,
                            negated: false,
                        }])],
                    },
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
