//! Spell and activation static rules: cost changes, uncounterable, split-second, and flash permissions.
use crate::engine::ability_layers::Maker;
use crate::engine::described::Binder;
use mtg_contracts::kir::AbilitySort;
use mtg_contracts::kir::Resolved;
use mtg_contracts::kir::{
    Amount, CastOrigin, Deed, Pred, Priced, PricedAction, Rule, SpellRuleGift, StaticEffect,
    Subject, ZoneExpr,
};
use mtg_contracts::{CardFace, Characteristics, Definition, FunctioningZone, Quantity};
use std::borrow::Cow;

use crate::engine::{
    FaceDown, Object, ObjectId, PlayerId, RulesTxn, StackInstance, Zone, costs, spell_gifts,
    triggers,
};

use super::{Facts, Holder, ReadAt};

impl RulesTxn {
    /// CR 601.2a, 601.2f, 208.2a: `object` as the spell `caster` casts or
    /// has cast: on the stack under its caster, with `base`'s types and
    /// colours and the power and toughness `definition`'s
    /// characteristic-defining ability sets. A face-down spell's definition
    /// has none (CR 708.2). The mana cost keeps its X; a rule reads the
    /// announced X through its holder (CR 107.3, 202.3e). Every spell rule
    /// reads these values.
    #[inline]
    pub(in crate::engine) fn spell_values(
        &self,
        object: &Object,
        caster: PlayerId,
        definition: &Definition,
        base: Characteristics,
    ) -> Result<(Object, Characteristics), String> {
        spell_values(self, object, caster, definition, base)
    }

    /// The battlefield's static rules plus `target`'s own stack statics,
    /// read from `definition`: the spell's values at the moment the caller
    /// asks about (a live spell, or a proposal's face or face-down values).
    #[inline]
    pub(in crate::engine::effects) fn spell_static_rules<'a>(
        &'a self,
        target: &'a Object,
        definition: &'a Definition,
        wanted: fn(&Rule) -> bool,
    ) -> Result<impl Iterator<Item = (Maker<'a>, &'a Rule)> + 'a, String> {
        spell_static_rules(self, target, definition, wanted)
    }

    /// CR 702.61a–c: a completed spell restricts actions anywhere on the
    /// stack, even when a triggered ability is above it.
    #[inline]
    pub(in crate::engine) fn stack_restricts_actions(&self) -> Result<bool, String> {
        Ok(stack_restrictor(self)?.is_some())
    }

    /// The spell that makes [`Self::stack_restricts_actions`] true.
    #[inline]
    pub(in crate::engine) fn stack_restrictor(&self) -> Result<Option<&StackInstance>, String> {
        stack_restrictor(self)
    }

    #[inline]
    pub(in crate::engine) fn has_uncounterable_static(
        &self,
        target: ObjectId,
        caster: PlayerId,
    ) -> Result<bool, String> {
        has_uncounterable_static(self, target, caster)
    }

    /// CR 601.2f: the static changes to `proposed`'s total cost, cast
    /// from `from` (CR 601.2a: where the cast began, never the stack),
    /// with `targets` announced target instances (zero before 601.2c) and
    /// X `x` (CR 601.2b), and what one that waits on the targets can take off.
    #[inline]
    pub(in crate::engine) fn static_cost_changes(
        &self,
        proposed: ObjectId,
        caster: PlayerId,
        from: Zone,
        targets: u32,
        chosen: &[ObjectId],
        announced: (Option<&Quantity>, &[crate::engine::cast::ChosenOption]),
    ) -> Result<(Vec<costs::LockedChange>, costs::OpenCut), String> {
        static_cost_changes(self, proposed, caster, from, targets, chosen, announced)
    }

    /// CR 601.2f, 602.2b, 605.1a: the changes battlefield statics make to
    /// what `activator` pays to activate an ability of `source` that targets
    /// `targets`, and whether a reduction waits on the targets it chooses.
    #[inline]
    pub(in crate::engine) fn static_activation_changes(
        &self,
        source: ObjectId,
        activator: PlayerId,
        mana_ability: bool,
        sort: Option<AbilitySort>,
        targets: &[ObjectId],
    ) -> Result<(Vec<costs::LockedChange>, costs::OpenCut), String> {
        static_activation_changes(self, source, activator, mana_ability, sort, targets)
    }

    #[inline]
    pub(in crate::engine) fn static_action_changes(
        &self,
        player: PlayerId,
        action: PricedAction,
    ) -> Result<Vec<costs::LockedChange>, String> {
        static_action_changes(self, player, action)
    }

    /// CR 601.3e: whether `cast` is one of the `spells` a static of `source`
    /// names, as it would be on the stack.
    #[inline]
    pub(in crate::engine) fn spell_told(
        &self,
        spells: &Pred,
        source: Maker<'_>,
        cast: &spell_gifts::SpellCast<'_>,
    ) -> Result<bool, String> {
        spell_told(self, spells, source, cast)
    }

    #[inline]
    pub(in crate::engine) fn has_flash_permission(
        &self,
        object: &Object,
        face: CardFace,
        face_down: bool,
        caster: PlayerId,
    ) -> Result<bool, String> {
        has_flash_permission(self, object, face, face_down, caster)
    }
}

fn spell_values(
    txn: &RulesTxn,
    object: &Object,
    caster: PlayerId,
    definition: &Definition,
    base: Characteristics,
) -> Result<(Object, Characteristics), String> {
    let spell = Object {
        choices: vec![],
        completion_costs: None,
        controller: caster,
        zone: Zone::Stack,
        ..object.clone()
    };
    let mut characteristics = base;
    txn.defined_power_toughness(&spell, definition, &mut characteristics)?;
    Ok((spell, characteristics))
}

fn spell_static_rules<'a>(
    txn: &'a RulesTxn,
    target: &'a Object,
    definition: &'a Definition,
    wanted: fn(&Rule) -> bool,
) -> Result<impl Iterator<Item = (Maker<'a>, &'a Rule)> + 'a, String> {
    // CR 601.2f, 708.4: a spell's own statics are those of the values it
    // has, so a face-down proposal has none of its printed face's.
    let mut rules: Vec<_> = (txn.static_rules(None, wanted)?.into_iter())
        .map(|held| (held.maker, held.rule))
        .collect();
    let maker = Maker::from(target);
    for ability in &definition.static_abilities {
        if let StaticEffect::Rule { rule, condition } = &ability.effect
            && ability.functioning_zone == FunctioningZone::Stack
            && wanted(rule)
            && txn.rule_holds(maker, condition.as_ref())?
        {
            rules.push((maker, rule));
        }
    }
    Ok(rules.into_iter())
}

fn stack_restrictor(txn: &RulesTxn) -> Result<Option<&StackInstance>, String> {
    for entry in &txn.state.rules.stack {
        let Some(source) = entry.source.and_then(|source| txn.current(source).ok()) else {
            continue;
        };
        if entry.kind.is_spell()
            && txn.stack_entry_complete(entry)
            && txn
                .statics_in(source, FunctioningZone::Stack)?
                .any(|effect| {
                    matches!(
                        effect,
                        StaticEffect::Rule {
                            rule: Rule::RestrictStackActions,
                            condition: None,
                        }
                    )
                })
        {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

fn has_uncounterable_static(
    txn: &RulesTxn,
    target: ObjectId,
    caster: PlayerId,
) -> Result<bool, String> {
    let definition = txn.copiable_definition(target)?;
    // CR 611.3a: the spell's values on the stack.
    let (object, characteristics) = txn.spell_values(
        txn.current(target)?,
        caster,
        definition,
        txn.color_layer(target)?.into_owned(),
    )?;
    let x = txn.spell_x_on_stack(target);
    let spell = Facts::spell(&object, &characteristics, definition);
    for (source, rule) in txn.spell_static_rules(&object, definition, |r| {
        matches!(
            r,
            Rule::Cant {
                deed: Deed::BeCountered,
                ..
            }
        )
    })? {
        if let Some(affects) = rule.subject().and_then(Subject::scope)
            && txn.action_scope_matches(affects, source, &spell, x)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn static_cost_changes(
    txn: &RulesTxn,
    proposed: ObjectId,
    caster: PlayerId,
    from: Zone,
    targets: u32,
    chosen: &[ObjectId],
    (x, options): (Option<&Quantity>, &[crate::engine::cast::ChosenOption]),
) -> Result<(Vec<costs::LockedChange>, costs::OpenCut), String> {
    let object = txn
        .state
        .rules
        .objects
        .get(&proposed.card)
        .ok_or("missing spell object")?;
    let face_down = txn.is_face_down(proposed);
    let object = Object {
        id: proposed,
        controller: caster,
        face_down: FaceDown::cast(txn, object.id.card, face_down)?,
        ..object.clone()
    };
    let definition = txn.proposal_definition(proposed, face_down)?;
    // CR 601.2f, 601.3e: the spell's values as it is cast.
    let (object, characteristics) = txn.spell_values(
        &object,
        caster,
        definition,
        txn.proposal_characteristics(&object, &definition.characteristics)?
            .into_owned(),
    )?;
    let spell = Facts::spell(&object, &characteristics, definition);
    let mut changes = Vec::new();
    let mut open = costs::OpenCut::None;
    for (source, rule) in txn.spell_static_rules(&object, definition, |r| {
        matches!(
            r,
            Rule::CostChange {
                of: Priced::Spells { .. },
                ..
            }
        )
    })? {
        let Rule::CostChange {
            of:
                Priced::Spells {
                    affects,
                    caster: who,
                    cast_from,
                    casts,
                    paid,
                },
            change,
        } = rule
        else {
            continue;
        };
        if txn.static_player(who, txn.seats(source), caster)
            && txn.action_scope_matches(affects, source, &spell, x)?
            // CR 601.2a: the zone the cast began in, "your" zones the
            // static controller's.
            && cast_from.is_none_or(|origin| {
                let (zone, not) = match origin {
                    CastOrigin::From { zone } => (Some(zone), None),
                    CastOrigin::NotFrom { zone } => (None, Some(zone)),
                };
                triggers::cast_zone_holds(zone, not, from, source.you())
            })
            // CR 601.2f: the Nth such spell this turn; this cast is not
            // yet in the turn's history.
            && paid.is_none_or(|keyword| options.iter().filter_map(|o| o.option.resolve(definition)).any(|o| o.keyword == Some(keyword)))
            && spell_gifts::priced_cast(txn, caster, *casts, affects, *cast_from, *paid)?
        {
            changes.extend(costs::LockedChange::made(
                txn, source, change, targets, chosen, &mut open,
            )?);
        }
    }
    // CR 601.2f, 611.2f: and the changes resolved rules make to it.
    let cast = spell_gifts::SpellCast {
        caster,
        from,
        object: std::borrow::Cow::Borrowed(&object),
        characteristics: std::borrow::Cow::Borrowed(&characteristics),
        entry: (txn.state.rules.stack.iter())
            .find(|entry| entry.kind.is_spell() && entry.source == Some(proposed))
            .map(|entry| entry.id),
    };
    for (effect, rule, bound) in cast.rules(txn) {
        if let SpellRuleGift::Cost(change) = &rule.gives {
            let mut change = change.by.clone();
            if let Some(times) = &bound.times {
                let mana = change.mana_mut();
                *mana = mana.times(times)?;
            }
            changes.push(costs::LockedChange::installed(
                txn.seating(),
                &effect.origin,
                change,
            ));
        }
    }
    Ok((changes, open))
}

fn static_activation_changes(
    txn: &RulesTxn,
    source: ObjectId,
    activator: PlayerId,
    mana_ability: bool,
    sort: Option<AbilitySort>,
    targets: &[ObjectId],
) -> Result<(Vec<costs::LockedChange>, costs::OpenCut), String> {
    let target = txn.current(source)?;
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.activation_costs {
        return Ok((vec![], costs::OpenCut::None));
    }
    let mut rules = txn
        .static_rules(None, |r| {
            matches!(
                r,
                Rule::CostChange {
                    of: Priced::Abilities { .. },
                    ..
                }
            )
        })?
        .into_iter()
        .filter_map(|held| match held.rule {
            Rule::CostChange {
                of:
                    Priced::Abilities {
                        affects,
                        abilities,
                        activator: who,
                        sort: named,
                    },
                change,
            } if abilities.covers(mana_ability)
                && named.is_none_or(|wanted| match (wanted, sort) {
                    (AbilitySort::Keyword(family), Some(AbilitySort::Keyword(k))) => k.counts_as(family),
                    _ => Some(wanted) == sort,
                })
                && txn.static_player(who, txn.seats(held.maker), activator)
                // `Anywhere` (KIR admits it only with no filter): the ability wherever it functions.
                && affects.zone().is_none_or(|zone| {
                    *zone == ZoneExpr::Anywhere
                        || crate::engine::layers::types::zone_reaches(zone, target)
                }) =>
            {
                Some((held.maker, affects, change))
            }
            _ => None,
        })
        .peekable();
    if rules.peek().is_none() {
        return Ok((vec![], costs::OpenCut::None));
    }
    // CR 601.2f, 602.2b: read as the cost is determined, on the source's
    // values then, in whatever zone the ability functions.
    let facts = txn.facts_now(target, None)?;
    let mut changes = Vec::new();
    let mut open = costs::OpenCut::None;
    for (static_source, affects, change) in rules {
        if !txn.action_scope_matches(affects, static_source, &facts, None)? {
            continue;
        }
        changes.extend(costs::LockedChange::made(
            txn,
            static_source,
            change,
            0,
            targets,
            &mut open,
        )?);
    }
    Ok((changes, open))
}

/// CR 116.2, 601.2f by analogy: the changes battlefield statics make to what
/// `player` pays for a special action.
fn static_action_changes(
    txn: &RulesTxn,
    player: PlayerId,
    action: PricedAction,
) -> Result<Vec<costs::LockedChange>, String> {
    let wanted = |r: &Rule| {
        matches!(
            r,
            Rule::CostChange {
                of: Priced::Action { .. },
                ..
            }
        )
    };
    let mut changes = vec![];
    for held in txn.static_rules(None, wanted)? {
        let maker = held.maker;
        if let Rule::CostChange {
            of:
                Priced::Action {
                    action: of,
                    player: who,
                },
            change,
        } = held.rule
            && *of == action
            && txn.static_player(who, txn.seats(maker), player)
        {
            let mut open = costs::OpenCut::None;
            changes.extend(costs::LockedChange::made(
                txn,
                maker,
                change,
                0,
                &[],
                &mut open,
            )?);
        }
    }
    Ok(changes)
}

fn has_flash_permission(
    txn: &RulesTxn,
    object: &Object,
    face: CardFace,
    face_down: bool,
    caster: PlayerId,
) -> Result<bool, String> {
    let from = object.zone;
    let object = Object {
        id: ObjectId { face, ..object.id },
        controller: caster,
        face_down: FaceDown::cast(txn, object.id.card, face_down)?,
        ..object.clone()
    };
    // CR 708.4: a face-down cast reads the face-down spell's values, its
    // statics included.
    let definition = txn.proposal_definition(object.id, face_down)?;
    let (object, characteristics) = txn.spell_values(
        &object,
        caster,
        definition,
        txn.proposal_characteristics(&object, &definition.characteristics)?
            .into_owned(),
    )?;
    let cast = spell_gifts::SpellCast {
        caster,
        from,
        object: std::borrow::Cow::Borrowed(&object),
        characteristics: std::borrow::Cow::Borrowed(&characteristics),
        entry: None,
    };
    let given =
        |gift: &SpellRuleGift| matches!(gift, SpellRuleGift::AsThoughFlash { targets: None });
    if (cast.rules(txn)).any(|(_, rule, _)| given(&rule.gives))
        || !cast.grants(txn, given)?.is_empty()
    {
        return Ok(true);
    }
    // CR 113.6e: "you may cast this spell as though it had flash if ...".
    for ability in &definition.static_abilities {
        if let StaticEffect::Rule { rule, condition } = &ability.effect
            && ability.functioning_zone == FunctioningZone::Stack
            && matches!(rule, Rule::SpellAbility(grant) if given(&grant.gives))
            && txn.rule_holds((&object).into(), condition.as_ref())?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn spell_told(
    txn: &RulesTxn,
    spells: &Pred,
    source: Maker<'_>,
    cast: &spell_gifts::SpellCast<'_>,
) -> Result<bool, String> {
    let object = &*cast.object;
    let definition = txn.proposal_definition(object.id, object.face_down.is_some())?;
    let values = cast.characteristics.clone().into_owned();
    let (spell, values) = txn.spell_values(object, cast.caster, definition, values)?;
    let x = (cast.entry).and_then(|_| txn.spell_x_on_stack(object.id));
    // CR 611.3a: "mana value less than or equal to the number of ...".
    let counted = (spells.computed_bounds())
        .any(|bound| !matches!(bound.candidate_bound(), Some((Amount::StatOf { .. }, _))));
    let told = match counted {
        false => Cow::Borrowed(spells),
        true => match spells.measured(&mut |bound| {
            let count = Binder::holding(source, ReadAt::Now).amount(txn, bound)?;
            Ok::<_, String>(Some(Resolved::Present(count)))
        })? {
            Resolved::Present(told) => Cow::Owned(told),
            Resolved::Absent(_) => return Ok(false),
        },
    };
    txn.static_predicate(
        &told,
        Holder::of(txn, source).with_spell_x(x),
        &Facts::spell(&spell, &values, definition),
    )
}
