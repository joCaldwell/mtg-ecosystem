//! Continuous-effect modifier statics (CR 611.3a, 613).
use super::*;

/// CR 611.3a: a recipient read must refer to the very set this static describes.
pub(super) fn refers_to_member(
    object: &ast::ObjectRef,
    set: &ast::ObjectRef,
) -> Result<bool, Failure> {
    let Some(crate::references::Resolved {
        entry: crate::resolution::RefEntry::Ref(entry),
    }) = crate::references::object(object)
    else {
        return Ok(false);
    };
    let crate::resolution::ResolvedRef::BoundVar(bound) = &*entry.r#ref else {
        return Ok(false);
    };
    if crate::references::path(set).as_deref() != Some(bound.id.as_str()) {
        return Err(gap("modifier:member-scope"));
    }
    Ok(true)
}

fn signed(n: &ast::SignedAmount) -> Result<Amount, Failure> {
    let n_value = fixed_nonnegative(&n.amount)?;
    Ok(Amount::fixed(match &*n.sign {
        ast::SignedAmountSign::N1 => n_value,
        ast::SignedAmountSign::Minus1 => negative(&n_value),
    }))
}

/// CR 608.2h, 613.4c: "+N/+M for each [filter]": each stat gains its
/// printed bonus times the number of matching public objects, recounted
/// whenever it is read. A bonus of zero contributes nothing.
fn counted(n: &ast::SignedAmount, set: &SetExpr) -> Result<Amount, Failure> {
    scaled(n, Amount::Count { set: set.clone() })
}

fn scaled(n: &ast::SignedAmount, count: Amount) -> Result<Amount, Failure> {
    let value = fixed_nonnegative(&n.amount)?;
    if value == Quantity::zero() {
        return Ok(Amount::fixed(0));
    }
    let factor = match &*n.sign {
        ast::SignedAmountSign::N1 => value,
        ast::SignedAmountSign::Minus1 => negative(&value),
    };
    Ok(if factor == Quantity::from(1) {
        count
    } else {
        Amount::Times {
            factor,
            of: Box::new(count),
        }
    })
}

pub(super) fn negative(value: &Quantity) -> Quantity {
    let mut result = Quantity::zero();
    result.subtract(value);
    result
}

/// CR 702.16a, 105.2, 613.1e-f: "each creature has protection from its own
/// colors". A recipient's colors are settled in layer 5, before this
/// layer-6 grant, so the effect is one grant per color over the recipients
/// of that color: a colorless one gets none, a multicolored one each of its
/// colors. The grant must be the effect's only change.
fn own_color_protection(
    affects: Scope,
    changes: Vec<Change>,
    rules: Vec<StaticAbility>,
    every_type: Vec<StaticAbility>,
    reads_member: bool,
) -> Result<Vec<StaticAbility>, Failure> {
    let Scope::Matching {
        filter,
        member: None,
        zone: kir::ZoneExpr::Battlefield,
    } = affects
    else {
        return Err(gap("modifier:protection:colors-of:scope"));
    };
    if !changes.is_empty() || !rules.is_empty() || !every_type.is_empty() || reads_member {
        return Err(gap("modifier:protection:colors-of:mixed"));
    }
    [Color::W, Color::U, Color::B, Color::R, Color::G]
        .into_iter()
        .map(|color| {
            let mut filter = filter.clone();
            filter.0.push(kir::Atom::Color { color });
            Ok(ability(
                FunctioningZone::Battlefield,
                StaticEffect::Continuous(kir::Lasting {
                    hold: kir::Open {
                        scope: Scope::Matching {
                            filter,
                            member: None,
                            zone: kir::ZoneExpr::Battlefield,
                        },
                        condition: None,
                    },
                    changes: vec![kir::ProtectionFrom::colors([color]).grant()],
                }),
            ))
        })
        .collect()
}

macro_rules! plain {
    ($m:ident) => {
        if $m.for_each.is_some() || $m.multiplier.is_some() || $m.value_scope.is_some() {
            return Err(gap("modifier:qualified"));
        }
    };
}

fn pt_modifier(
    m: &ast::StaticModifierPt,
    what: &ast::ObjectRef,
    member_id: u32,
    affects: &Scope,
    bound: Option<&Amount>,
    bound_read: &mut bool,
    reads_member: &mut bool,
) -> Result<Change, Failure> {
    match &m.for_each {
        None if let Some(multiplier) = m.multiplier.as_deref() => {
            let count = match multiplier {
                ast::Amount::CounterCount(count)
                    if let ast::ConditionTargetsTarget::ObjectRef(on) = &*count.on
                        && refers_to_member(on, what)? =>
                {
                    // The resolved binder covers singular and plural pronouns.
                    *reads_member = true;
                    crate::operands::lower_counter_amount(count, |_| {
                        Ok(crate::operands::CounterHolder::Objects(SetExpr::One {
                            object: Ref::BoundVar { id: member_id },
                        }))
                    })
                    .map_err(|_| gap("modifier:member-counter"))?
                }
                ast::Amount::OpponentCount(count)
                    if matches!(*count.who, ast::PlayerRef::You(_)) =>
                {
                    Amount::CountPlayers {
                        players: PlayerExpr::opponents_of(PlayerExpr::static_controller()),
                    }
                }
                ast::Amount::DistinctCount(count) if refers_to_member(&count.among, what)? => {
                    *reads_member = true;
                    let mut at = Printed::rule().changing(Ref::BoundVar { id: member_id });
                    crate::operands::lower_number(&mut at, multiplier)?
                }
                other => number(other)?,
            };
            Ok(Change::PowerToughness {
                power: scaled(&m.power, count.clone())?,
                toughness: scaled(&m.toughness, count)?,
            })
        }
        Some(each) if m.multiplier.is_none() => {
            let changed = match affects {
                Scope::Source => Ref::Source,
                _ if affects.attachment().is_some() => Ref::AttachedTo,
                _ => Ref::BoundVar { id: member_id },
            };
            let set = crate::operands::matching(each, &mut Printed::rule().changing(changed))
                .map_err(|e| {
                    gap(&format!(
                        "modifier:for-each:{}",
                        e.reason.strip_prefix("static:").unwrap_or(&e.reason)
                    ))
                })?;
            *reads_member |= matches!(&set, SetExpr::Matching { filter, .. }
                if filter.any_object(&|object| *object == Ref::BoundVar { id: member_id }));
            Ok(Change::PowerToughness {
                power: counted(&m.power, &set)?,
                toughness: counted(&m.toughness, &set)?,
            })
        }
        _ => {
            plain!(m);
            let mut stat = |n: &ast::SignedAmount| match (bound, &*n.amount, &*n.sign) {
                (Some(bound), ast::Amount::X(_), sign) => {
                    *bound_read = true;
                    Ok(match sign {
                        ast::SignedAmountSign::N1 => bound.clone(),
                        ast::SignedAmountSign::Minus1 => Amount::negated(bound.clone()),
                    })
                }
                _ => signed(n),
            };
            Ok(Change::PowerToughness {
                power: stat(&m.power)?,
                toughness: stat(&m.toughness)?,
            })
        }
    }
}

fn base_pt_modifier(
    m: &ast::StaticModifierBasePt,
    what: &ast::ObjectRef,
    member_id: u32,
    reads_member: &mut bool,
    bound: Option<&Amount>,
    bound_read: &mut bool,
) -> Result<Change, Failure> {
    if m.for_each.is_some() || m.multiplier.is_some() || m.power.is_none() && m.toughness.is_none()
    {
        return Err(gap("modifier:base-pt"));
    }
    let mut base = |n: &ast::Amount| {
        if let ast::Amount::X(_) = n
            && let Some(value) = bound
        {
            *bound_read = true;
            return Ok(value.clone());
        }
        if let ast::Amount::Attribute(of) = n
            && refers_to_member(&of.of, what)?
        {
            if m.value_scope.is_none() {
                return Err(gap("modifier:member-scope"));
            }
            *reads_member = true;
            if of.attribute != ast::PropertyConstraintProperty::ManaValue {
                return Err(gap("modifier:member-stat"));
            }
            return Ok(Amount::StatOf {
                object: Ref::BoundVar { id: member_id },
                stat: kir::Stat::ManaValue,
            });
        }
        number(n)
    };
    let change = Change::SetPowerToughness {
        power: m.power.as_deref().map(&mut base).transpose()?,
        toughness: m.toughness.as_deref().map(&mut base).transpose()?,
    };
    Ok(change)
}

fn abilities_modifier(
    m: &ast::StaticModifierAbilities,
    what: &ast::ObjectRef,
    affects: &Scope,
    site: &StaticSite<'_>,
    changes: &mut Vec<Change>,
    own_colors: &mut bool,
) -> Result<(), Failure> {
    plain!(m);
    // CR 113.10, 613.1f: one layer-6 effect may add keywords and
    // quoted abilities; each kind is its own change.
    let (mut keywords, mut quoted) = (Vec::new(), Vec::new());
    // The printed noun proves the recipient for keyword lowering,
    // without becoming a live filter on the attachment.
    let proof = match what {
        ast::ObjectRef::Variant28(host) if host.noun == "creature" => {
            &Scope::attached(Pred::creature())
        }
        _ => affects,
    };
    for grant in &m.abilities {
        if let Some(recipe) = (site.keyword)(grant, proof)? {
            let (names, abilities) = recipe.given()?;
            keywords.extend(names);
            quoted.extend(abilities);
            continue;
        }
        match grant {
            ast::GainedAbility::Quoted(ability) => {
                quoted.extend((site.quoted)(&ability.ability)?);
            }
            // CR 113.10, 607.2a, 613.1f: the set is read in layer 6.
            ast::GainedAbility::AbilitiesOf(grant)
                if grant.kinds == [ast::GainedAbilityAbilitiesOfKindsItem::Activated]
                    && grant.except.is_none() =>
            {
                let of = match crate::compose::links::borrowed(grant, what)? {
                    Some(linked) => linked,
                    None if matches!(
                        grant.of.as_ref(),
                        ast::ObjectRef::All(_) | ast::ObjectRef::Each(_)
                    ) =>
                    {
                        let filter = crate::operands::described(&grant.of)
                            .ok_or_else(|| gap("modifier:abilities-of:set"))?;
                        crate::operands::set(filter, &mut crate::operands::Printed::rule())?
                    }
                    _ => return Err(gap("modifier:abilities-of")),
                };
                changes.push(Change::AbilitiesOf { of });
            }
            other => {
                if let Some(grants) = granted_protection(other, what)? {
                    changes.extend(grants);
                } else {
                    *own_colors = true;
                }
            }
        }
    }
    if !keywords.is_empty() {
        changes.push(Change::AddKeywords { keywords });
    }
    changes.extend(
        quoted
            .into_iter()
            .map(|ability| Change::GrantAbility { ability }),
    );
    Ok(())
}

pub(super) fn modify(
    x: &ast::StaticEffectModify,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    if x.duration.is_some()
        || x.modifiers.is_empty()
        || (x.condition_scope.is_some() && x.condition.is_none())
    {
        return Err(gap("modifier:duration-or-missing-term"));
    }
    // CR 611.3a, 613.4c: "where X is [a number]" is read again whenever the
    // static's changes are applied. One binding, read by a +X/+X bonus.
    let bound = match x.bindings.as_deref() {
        None => None,
        Some([binding]) => {
            let ast::LitX::X = binding.variable;
            Some(number(&binding.value)?)
        }
        Some(_) => return Err(gap("modifier:bindings")),
    };
    if let Some(rule) = granted_graveyard_cost(x)? {
        return Ok(vec![rule]);
    }
    if let Some((filter, cast)) = cast_spells(&x.what) {
        return spell_ability_grant(x, filter, cast, site);
    }
    let mut zones = reached(&x.what)?;
    if zones.len() == 1 {
        return reaching(x, zones.remove(0), bound, site);
    }
    // A spell is a card outside the battlefield too, and gets both parts'
    // changes; only additions leave it as one effect would (CR 613.1d-e).
    let twice = [ZoneExpr::Stack, ZoneExpr::NotBattlefield]
        .iter()
        .all(|zone| zones.iter().any(|scope| scope.zone() == Some(zone)));
    let mut out = Vec::new();
    for zone in zones {
        out.extend(reaching(x, zone, bound.clone(), site)?);
    }
    let additive = |change: &Change| {
        matches!(
            change,
            Change::AddTypes { .. }
                | Change::AllCreatureTypes
                | Change::Colors {
                    op: kir::ChangeOp::Add,
                    ..
                }
                | Change::Subtypes {
                    op: kir::ChangeOp::Add,
                    ..
                }
        )
    };
    let adds = |rule: &StaticAbility| {
        matches!(&rule.effect, StaticEffect::Continuous(kir::Lasting { changes, .. })
            if changes.iter().all(additive))
    };
    if twice && !out.iter().all(adds) {
        return Err(gap("scope:zones"));
    }
    Ok(out)
}

/// The changes `x` makes to what `affects` names.
pub(super) fn reaching(
    x: &ast::StaticEffectModify,
    affects: Scope,
    bound: Option<Amount>,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    use ast::StaticModifier as M;
    fn local(modifier: &M) -> Result<Option<&ast::Condition>, Failure> {
        let (test, marked) = match modifier {
            M::CombatRule(m) => (m.condition.as_deref(), m.condition_scope.is_some()),
            M::Cant(m) => (m.condition.as_deref(), m.condition_scope.is_some()),
            M::Goaded(m) => (m.condition.as_deref(), m.condition_scope.is_some()),
            M::Pt(m) => (m.condition.as_deref(), m.condition_scope.is_some()),
            M::BasePt(m) => (m.condition.as_deref(), m.condition_scope.is_some()),
            M::Colors(m) => (m.condition.as_deref(), m.condition_scope.is_some()),
            M::Types(m) => (m.condition.as_deref(), m.condition_scope.is_some()),
            M::LoseAbilities(m) => (m.condition.as_deref(), m.condition_scope.is_some()),
            M::CantHaveAbilities(m) => (m.condition.as_deref(), m.condition_scope.is_some()),
            M::CantHaveCounters(m) => (m.condition.as_deref(), m.condition_scope.is_some()),
            M::Abilities(m) => (m.condition.as_deref(), m.condition_scope.is_some()),
        };
        if marked && test.is_none() {
            return Err(gap("modifier:missing-condition"));
        }
        Ok(test)
    }
    let mut out = Vec::new();
    let mut start = 0;
    while start < x.modifiers.len() {
        let guard = local(&x.modifiers[start])?;
        let mut end = start + 1;
        while end < x.modifiers.len() && guard.is_none() && local(&x.modifiers[end])?.is_none() {
            end += 1;
        }
        let terms = &x.modifiers[start..end];
        if bound.is_some() && terms.len() != x.modifiers.len() {
            return Err(gap("modifier:bindings"));
        }
        let mut tests: Vec<_> = x.condition.as_deref().into_iter().chain(guard).collect();
        let mut abilities = if let [M::Cant(m)] = terms
            && let [test] = tests.as_slice()
            && let Some(rules) = against_defenders(&m.action, Some(test), true)
        {
            plain!(m);
            tests.clear();
            vec![rule(
                FunctioningZone::Battlefield,
                Rule::Combat {
                    affects: affects.clone().into(),
                    rules: rules?,
                },
                None,
            )]
        } else {
            group(x, terms, affects.clone(), bound.clone(), site)?
        };
        for test in tests {
            abilities = qualify(abilities, test, Some(&x.what), false)?;
        }
        out.extend(abilities);
        start = end;
    }
    Ok(out)
}

fn group(
    x: &ast::StaticEffectModify,
    terms: &[ast::StaticModifier],
    mut affects: Scope,
    bound: Option<Amount>,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    let mut bound_read = false;
    // CR 611.3a, 613.1: the variable bound to each object the effect applies
    // to while its changes are read; it is the static's only binder.
    let vars = crate::compose::vars::VarIds::default();
    let member = vars.bind();
    let mut reads_member = false;
    let mut own_colors = false;
    let mut changes = Vec::new();
    let mut rules = Vec::new();
    let mut every_type = Vec::new();
    // A modifier's value or condition may refer to each recipient rather
    // than the source. Those forms need their own binding and admission.
    use ast::StaticModifier as M;
    for modifier in terms {
        let change = match modifier {
            M::Pt(m) => pt_modifier(
                m,
                &x.what,
                member.id(),
                &affects,
                bound.as_ref(),
                &mut bound_read,
                &mut reads_member,
            )?,
            M::BasePt(m) => base_pt_modifier(
                m,
                &x.what,
                member.id(),
                &mut reads_member,
                bound.as_ref(),
                &mut bound_read,
            )?,
            M::Abilities(m) => {
                abilities_modifier(m, &x.what, &affects, site, &mut changes, &mut own_colors)?;
                continue;
            }
            M::Colors(m) => {
                plain!(m);
                Change::Colors {
                    op: super::super::verbs::change_op(m.operation),
                    colors: static_colors(&m.colors)?,
                }
            }
            M::Types(m) if every_creature_type(&m.change) => {
                plain!(m);
                // CR 205.3d: the change matters only while the recipient is
                // a creature, so it needs no type filter; it is its own
                // layer-4 effect beside the printed sentence's other changes.
                let affects = match &affects {
                    Scope::Source => Scope::Source,
                    _ if affects.attachment().is_some() => affects.clone(),
                    _ if affects.is_set() => affects.clone(),
                    _ => return Err(gap("modifier:all-creature-types:scope")),
                };

                every_type.push(ability(
                    FunctioningZone::Battlefield,
                    StaticEffect::Continuous(kir::Lasting {
                        hold: kir::Open {
                            scope: affects,
                            condition: None,
                        },
                        changes: vec![Change::AllCreatureTypes],
                    }),
                ));
                continue;
            }
            M::Types(m) => {
                plain!(m);
                let gap = |reason: &str| gap(&format!("modifier:{reason}"));
                changes.extend(type_changes::lower(&m.change, &gap, true, &mut |_| None)?);
                continue;
            }
            M::LoseAbilities(m) => {
                plain!(m);
                use ast::AbilityRemoval as R;
                match &*m.removal {
                    R::All(_) => Change::RemoveAllAbilities,
                    // "loses all other abilities": the grants of this effect
                    // stay, so they follow it.
                    R::AllOther(_) => {
                        let grant = |c: &Change| c.grants_unquoted() || c.grants_ability();
                        let first = changes.iter().position(grant).unwrap_or(changes.len());
                        changes.insert(first, Change::RemoveAllAbilities);
                        continue;
                    }
                    R::Listed(listed) => Change::RemoveKeywords {
                        keywords: listed
                            .abilities
                            .iter()
                            .map(keyword)
                            .collect::<Result<_, _>>()?,
                    },
                    R::ThisAbility(_) => return Err(gap("modifier:lose-abilities:this-ability")),
                    R::Choice(_) => return Err(gap("modifier:lose-abilities:choice")),
                }
            }
            M::CantHaveAbilities(m) => {
                plain!(m);
                Change::ForbidKeywords {
                    keywords: m
                        .abilities
                        .iter()
                        .map(bare_keyword_ability)
                        .collect::<Result<_, _>>()?,
                }
            }
            M::Cant(m) => {
                plain!(m);
                let said = match done_to(&m.action)? {
                    Some(deed) => cant(affects.clone(), deed),
                    None => Rule::Combat {
                        affects: affects.clone().into(),
                        rules: prohibition(&m.action)?,
                    },
                };
                rules.push(rule(FunctioningZone::Battlefield, said, None));
                continue;
            }
            M::Goaded(m) => {
                plain!(m);
                rules.push(rule(
                    FunctioningZone::Battlefield,
                    Rule::Mark {
                        affects: affects.clone(),
                        name: kir::MarkName::Goaded,
                    },
                    None,
                ));
                continue;
            }
            M::CombatRule(m) => {
                plain!(m);
                rules.push(combat_rule(&x.what, &m.rule, site.vars)?);
                continue;
            }
            other => return Err(gap(&format!("modifier:{}", variant(other)))),
        };
        changes.push(change);
    }
    if bound.is_some() && !bound_read {
        return Err(gap("modifier:bindings"));
    }
    // The rule reads a filtered set anew once every layer has applied. What
    // the source is, or is attached to, doesn't move with its own changes
    // (CR 303.4m).
    if !rules.is_empty()
        && affects.is_set()
        && changes.iter().any(|c| c.layer() <= kir::Layer::Color)
    {
        return Err(gap("modifier:mixed-selection-layer"));
    }
    if own_colors {
        return own_color_protection(affects, changes, rules, every_type, reads_member);
    }
    if reads_member {
        // Only the effect's own changes read the member, so only its
        // `affects` binds it.
        let Scope::Matching { member: bound, .. } = &mut affects else {
            return Err(gap("modifier:member-scope"));
        };
        *bound = Some(member.id());
    }
    drop(member);
    if !changes.is_empty() {
        rules.insert(
            0,
            ability(
                FunctioningZone::Battlefield,
                StaticEffect::Continuous(kir::Lasting {
                    hold: kir::Open {
                        scope: affects,
                        condition: None,
                    },
                    changes,
                }),
            ),
        );
    }
    rules.extend(every_type);
    Ok(rules)
}

/// CR 113.10-11: only the named keyword, without any number or cost.
pub(in crate::rules) fn bare_keyword_ability(
    k: &ast::KeywordInstance,
) -> Result<KeywordAbility, Failure> {
    crate::compose::keywords::alone(k).ok_or_else(|| gap(&format!("keyword:{}", k.keyword)))
}

/// The keyword alone, with no cost, amount, filter or other parameter.
pub(in crate::rules) fn bare_keyword(k: &ast::KeywordInstance, name: &str) -> bool {
    k.keyword == name && crate::compose::keywords::parameters(k).is_empty()
}

/// The colors a static names (CR 105.4).
pub(super) fn static_colors(
    colors: &ast::StaticModifierColorsColors,
) -> Result<kir::ColorsValue, Failure> {
    use ast::StaticModifierColorsColors as Colors;
    match colors {
        Colors::Array(colors) => Ok(kir::ColorsValue::Listed {
            colors: colors.iter().map(color).collect(),
        }),
        // CR 607.2d: "the chosen color" is the source's linked entry
        // choice; the checker requires that choice.
        Colors::Choice(choice) if choice.which == ast::ObjectFilterChosenColorWhich::Chosen => {
            crate::operands::chosen_color(true)
                .map(|of| kir::ColorsValue::Chosen { of })
                .ok_or_else(|| gap("modifier:chosen-color:unchosen"))
        }
        Colors::Choice(_) => Err(gap("modifier:chosen-color:which")),
    }
}
