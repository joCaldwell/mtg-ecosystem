//! Continuous-effect modifier statics (CR 611.3a, 613).
use super::*;

/// CR 611.3a: a recipient read must refer to the very set this static describes.
fn refers_to_member(object: &ast::ObjectRef, set: &ast::ObjectRef) -> Result<bool, Failure> {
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

/// CR 613.4b: a base P/T setter may read the recipient's mana value.
fn member_read(n: &ast::Amount, set: &ast::ObjectRef, id: u32) -> Result<Option<Amount>, Failure> {
    let ast::Amount::Attribute(attribute) = n else {
        return Ok(None);
    };
    if !refers_to_member(&attribute.of, set)? {
        return Ok(None);
    }
    if attribute.attribute != ast::PropertyConstraintProperty::ManaValue {
        return Err(gap("modifier:member-stat"));
    }
    Ok(Some(Amount::StatOf {
        object: Ref::BoundVar { id },
        stat: kir::Stat::ManaValue,
    }))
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
    condition: Option<Cond>,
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
                        condition: condition.clone(),
                    },
                    changes: vec![Change::ColorProtection {
                        colors: kir::ColorsValue::Listed {
                            colors: vec![color],
                        },
                    }],
                }),
            ))
        })
        .collect()
}

macro_rules! plain {
    ($m:ident) => {
        if $m.for_each.is_some()
            || $m.multiplier.is_some()
            || $m.value_scope.is_some()
            || $m.condition.is_some()
            || $m.condition_scope.is_some()
        {
            return Err(gap("modifier:qualified"));
        }
    };
}

fn pt_modifier(
    m: &ast::StaticModifierPt,
    what: &ast::ObjectRef,
    member_id: u32,
    bound: Option<&Amount>,
    bound_read: &mut bool,
    reads_member: &mut bool,
) -> Result<Change, Failure> {
    match &m.for_each {
        None if let Some(multiplier) = m.multiplier.as_deref()
            && m.condition.is_none()
            && m.condition_scope.is_none() =>
        {
            let count = match multiplier {
                ast::Amount::CounterCount(count)
                    if let ast::AmountCounterCountOn::ObjectRef(on) = &*count.on
                        && refers_to_member(on, what)? =>
                {
                    if m.value_scope.is_none() {
                        return Err(gap("modifier:member-scope"));
                    }
                    *reads_member = true;
                    crate::operands::lower_counter_amount(count, |_| {
                        Ok(crate::operands::CounterHolder::Object(Ref::BoundVar {
                            id: member_id,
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
                other => amount(other)?,
            };
            Ok(Change::PowerToughness {
                power: scaled(&m.power, count.clone())?,
                toughness: scaled(&m.toughness, count)?,
            })
        }
        Some(each)
            if m.multiplier.is_none()
                && m.value_scope.is_none()
                && m.condition.is_none()
                && m.condition_scope.is_none() =>
        {
            let set = count_set(each).map_err(|e| {
                gap(&format!(
                    "modifier:for-each:{}",
                    e.reason.strip_prefix("static:cda-pt:").unwrap_or(&e.reason)
                ))
            })?;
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
) -> Result<Change, Failure> {
    if m.for_each.is_some()
        || m.multiplier.is_some()
        || m.condition.is_some()
        || m.condition_scope.is_some()
    {
        return Err(gap("modifier:qualified"));
    }
    if m.power.is_none() && m.toughness.is_none() {
        return Err(gap("modifier:missing-base-pt"));
    }
    // "each equal to its mana value": the grammar's value scope
    // and the account's member answer must agree.
    let each = m.value_scope.is_some();
    let mut base = |n: &ast::Amount| match member_read(n, what, member_id)? {
        Some(read) if each => {
            *reads_member = true;
            Ok(read)
        }
        Some(_) => Err(gap("modifier:member-scope")),
        None => Ok(Amount::fixed(fixed_value(n)?)),
    };
    let change = Change::SetPowerToughness {
        power: m.power.as_deref().map(&mut base).transpose()?,
        toughness: m.toughness.as_deref().map(&mut base).transpose()?,
    };
    if each && !*reads_member {
        return Err(gap("modifier:qualified"));
    }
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
    let mut qualities = vec![];
    let (mut keywords, mut quoted, mut protection) = (Vec::new(), Vec::new(), Vec::new());
    for grant in &m.abilities {
        if let Some(ability) = (site.keyword)(grant, affects)? {
            quoted.push(ability);
            continue;
        }
        match grant {
            ast::GainedAbility::Quoted(ability) => {
                quoted.push(match (site.quoted)(&ability.ability)? {
                    QuotedAbility::Mana(ability) => GrantedAbility::Mana(ability),
                    QuotedAbility::Activated(ability) => GrantedAbility::Activated(ability),
                    QuotedAbility::Triggered(ability) => GrantedAbility::Triggered(ability),
                    QuotedAbility::Static(statics) => held_keywords(&statics)
                        .ok_or_else(|| gap("modifier:grant:quoted:static"))?,
                });
            }
            // CR 113.10, 607.2a: every activated ability of the linked cards.
            ast::GainedAbility::AbilitiesOf(grant)
                if let Some(of) = crate::compose::linked_exile::borrowed(grant, what)? =>
            {
                changes.push(Change::AbilitiesOf { of });
            }
            other => {
                if let Some(grants) = granted_keywords(other, what)? {
                    for grant in grants {
                        match grant {
                            Change::AddKeywords { keywords: granted } => keywords.extend(granted),
                            Change::ColorProtection {
                                colors: kir::ColorsValue::Listed { colors },
                            } => protection.extend(colors),
                            grant @ Change::ColorProtection { .. } => changes.push(grant),
                            Change::QualityProtection { qualities: granted } => {
                                qualities.extend(granted)
                            }
                            _ => return Err(gap("modifier:grant")),
                        }
                    }
                } else {
                    *own_colors = true;
                }
            }
        }
    }
    if !keywords.is_empty() {
        changes.push(Change::AddKeywords { keywords });
    }
    if !protection.is_empty() {
        changes.push(Change::ColorProtection {
            colors: kir::ColorsValue::Listed { colors: protection },
        });
    }
    if !qualities.is_empty() {
        changes.push(Change::QualityProtection { qualities });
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
    if x.condition_scope.is_some() || x.duration.is_some() || x.modifiers.is_empty() {
        return Err(gap("modifier:qualifier"));
    }
    // CR 611.3a, 613.4c: "where X is [a number]" is read again whenever the
    // static's changes are applied. One binding, read by a +X/+X bonus.
    let bound = match x.bindings.as_deref() {
        None => None,
        Some([binding]) => {
            let ast::LitX::X = binding.variable;
            Some(amount(&binding.value)?)
        }
        Some(_) => return Err(gap("modifier:bindings")),
    };
    let mut bound_read = false;
    if let Some(rule) = granted_graveyard_flashback(x)? {
        return Ok(vec![rule]);
    }
    if let Some((filter, cast)) = cast_spells(&x.what) {
        return spell_ability_grant(x, filter, cast, site);
    }
    if let Some(parts) = class_alternatives(&x.what) {
        let mut out = Vec::new();
        for what in parts {
            let part = ast::StaticEffectModify {
                what: Box::new(what),
                ..x.clone()
            };
            out.extend(modify(&part, site)?);
        }
        // An object of two classes (a card spell) gets each part's changes;
        // only additions leave it as one static would (CR 613.1d-e).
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
        if !out.iter().all(|s| match &s.effect {
            StaticEffect::Continuous(kir::Lasting { changes, .. }) => changes.iter().all(additive),
            _ => false,
        }) {
            return Err(gap("scope:class-alternatives"));
        }
        return Ok(out);
    }
    let condition = x.condition.as_deref().map(condition).transpose()?;
    let mut affects = match zoned_scope(&x.what)? {
        Some(zoned) => zoned,
        None => scope(&x.what, false)?,
    };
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
    for modifier in &x.modifiers {
        let change = match modifier {
            M::Pt(m) => pt_modifier(
                m,
                &x.what,
                member.id(),
                bound.as_ref(),
                &mut bound_read,
                &mut reads_member,
            )?,
            M::BasePt(m) => base_pt_modifier(m, &x.what, member.id(), &mut reads_member)?,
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
                    _ if affects.attachment()
                        == Some(&[kir::Atom::Type {
                            kind: CardKind::Creature,
                        }]) =>
                    {
                        Scope::attached(Pred(vec![]))
                    }
                    _ if affects.is_set() => affects.clone(),
                    _ => return Err(gap("modifier:all-creature-types:scope")),
                };
                if condition.is_some() {
                    return Err(gap("modifier:all-creature-types:condition"));
                }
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
                match type_changes::of_chosen_type(&m.change) {
                    Some(change) => changes.push(change),
                    None => changes.extend(type_changes::lower(&m.change, &gap, &mut |_| None)?),
                }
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
                rules.push(rule(
                    FunctioningZone::Battlefield,
                    StaticRule::Combat {
                        affects: affects.clone(),
                        rules: prohibition(&m.action)?,
                    },
                    condition.clone(),
                ));
                continue;
            }
            M::Goaded(m) => {
                plain!(m);
                rules.push(rule(
                    FunctioningZone::Battlefield,
                    StaticRule::Designate {
                        affects: affects.clone(),
                        designation: kir::ObjectDesignation::Goaded,
                    },
                    condition.clone(),
                ));
                continue;
            }
            M::CombatRule(m) => {
                plain!(m);
                let mut ability = combat_rule(&x.what, &m.rule)?;
                if let StaticEffect::Rule {
                    condition: guard, ..
                } = &mut ability.effect
                {
                    *guard = and(guard.take(), condition.clone());
                }
                rules.push(ability);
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
        return own_color_protection(affects, changes, rules, every_type, condition, reads_member);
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
                        condition,
                    },
                    changes,
                }),
            ),
        );
    }
    rules.extend(every_type);
    Ok(rules)
}

/// CR 113.10–11: only the named keyword, without any quality or other parameter.
pub(in crate::rules) fn bare_keyword_ability(
    k: &ast::KeywordInstance,
) -> Result<KeywordAbility, Failure> {
    if !bare_keyword(k, &k.keyword) {
        return Err(gap("modifier:parameterized-keyword"));
    }
    KeywordAbility::deserialize(
        serde::de::value::StrDeserializer::<serde::de::value::Error>::new(&k.keyword),
    )
    .map_err(|_| gap(&format!("keyword:{}", k.keyword)))
}

/// The keyword alone, with no cost, amount, filter or other parameter.
pub(in crate::rules) fn bare_keyword(k: &ast::KeywordInstance, name: &str) -> bool {
    let ast::KeywordInstance {
        keyword,
        cost,
        cost_modifications,
        restriction,
        amount,
        bindings,
        variable_constraints,
        from,
        filter,
        materials,
        companion,
        paired_with,
        enchant_player,
        prototype,
        additional_costs,
        gift,
    } = k;
    keyword == name
        && cost.is_none()
        && cost_modifications.is_none()
        && restriction.is_none()
        && amount.is_none()
        && bindings.is_none()
        && variable_constraints.is_none()
        && from.is_none()
        && filter.is_none()
        && materials.is_none()
        && companion.is_none()
        && paired_with.is_none()
        && enchant_player.is_none()
        && prototype.is_none()
        && additional_costs.is_none()
        && gift.is_none()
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
            Ok(kir::ColorsValue::SourceChosen {})
        }
        Colors::Choice(_) => Err(gap("modifier:chosen-color:which")),
    }
}
