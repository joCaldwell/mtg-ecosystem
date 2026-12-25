//! Mana spending restrictions, spend-time riders, delayed triggers, and purchase predicates.
use crate::ast;
use crate::compose::vars::VarIds;
use crate::operands::{fixed_positive_amount, present_fields};
use crate::{Failure, unsupported};
use mtg_contracts::kir::{self, Atom, EventPattern, HistoryZone, PlayerExpr, Pred};
use mtg_contracts::mana_spend::CostMark;
use mtg_contracts::{
    CardKind, CastKeyword, FunctioningZone, KeywordAbility, ManaPurchase, ManaSpendEffect,
    ManaUnitRule, SpellProgram, SpellTiming, TriggerCondition, TriggeredAbility,
};

/// CR 106.6: prove the permit and spend-time rider for each unit of mana.
/// A printed mana ability's "when that mana is spent" rider names the
/// delayed trigger its face carries at index `trigger` (CR 603.7a); with
/// no index the rider rejects.
pub(crate) fn lower_spend_rule(
    restriction: Option<&ast::ManaSpendingRestriction>,
    riders: Option<&[ast::ManaSpendingRider]>,
    trigger: Option<u32>,
) -> Result<Option<ManaUnitRule>, Failure> {
    if restriction.is_none() && riders.is_none() {
        return Ok(None);
    }
    let purchases =
        restriction.map_or(Ok(vec![]), |restriction| spend_purchases(&restriction.uses))?;
    let on_spend = match riders {
        None => None,
        Some([ast::ManaSpendingRider::Effect(rider)])
            if rider.mana == ast::ManaSpendingRiderEffectMana::That
                && cannot_counter_purchased_spell(&rider.effects) =>
        {
            let [purchase] = rider.spent_on.as_slice() else {
                return Err(unsupported("mana", "unsupported spend-time rider"));
            };
            Some(ManaSpendEffect::CannotBeCountered {
                spell: rider_spell(purchase)?,
            })
        }
        Some([ast::ManaSpendingRider::Entry(rider)]) => Some(entry_counters_rider(rider)?),
        Some([ast::ManaSpendingRider::DelayedTrigger(_)]) => Some(ManaSpendEffect::Trigger {
            ability: trigger
                .ok_or_else(|| unsupported("mana", "mana-spent trigger outside a mana ability"))?,
            origin: None,
        }),
        Some(_) => return Err(unsupported("mana", "unsupported spend-time rider")),
    };
    let rule = match restriction.map(|restriction| restriction.restriction) {
        Some(ast::ManaSpendingRestrictionRestriction::Not) => {
            ManaUnitRule::forbidding(purchases, on_spend)
        }
        Some(ast::ManaSpendingRestrictionRestriction::Only) | None => {
            ManaUnitRule::new(purchases, on_spend)
        }
    };
    if !rule.valid_production() {
        return Err(unsupported("mana", "unsupported spend predicate"));
    }
    Ok(Some(rule))
}

/// The spell a rider on the mana names, by its characteristics alone.
fn rider_spell(purchase: &ast::ManaSpendingUse) -> Result<Pred, Failure> {
    match spend_purchases(std::slice::from_ref(purchase))?.as_slice() {
        [
            ManaPurchase::Spell {
                filter,
                from: None,
                has: None,
                paid: None,
            },
        ] => Ok(filter.clone()),
        _ => Err(unsupported("mana", "unsupported spend-time rider")),
    }
}

/// CR 903.3d: "your commander" as a purchase: a spell that is a commander
/// the player who casts it owns.
fn your_commander(purchase: &ast::ManaSpendingUse, context: kir::Context) -> Option<Pred> {
    matches!(purchase, ast::ManaSpendingUse::CastCommander(cast)
        if matches!(*cast.whose, ast::PlayerRef::You(_)))
    .then(|| {
        Pred(vec![Atom::CommanderOf {
            player: PlayerExpr::you(context),
        }])
    })
}

/// CR 903.8: the object whose casts from the command zone this game
/// "the number of times [it]'s been cast from the command zone" counts.
pub(in crate::rules) fn command_zone_cast_object(
    cast: &ast::AmountTimesCast,
) -> Option<&ast::ObjectRef> {
    let ast::AmountTimesCast {
        what,
        from,
        during: ast::LitThisGame::ThisGame,
    } = cast;
    let ast::AmountTimesCastWhat::ObjectRef(what) = what.as_ref() else {
        return None;
    };
    let command = ast::ZoneRef {
        zone: ast::Zone::Command,
        position: None,
        depth: None,
        owner: None,
    };
    (**from == command).then_some(what)
}

/// CR 106.6, 614.1c: "If that mana is spent on [spell], that creature
/// enters with N additional [kind] counters on it." "That creature" or "it"
/// is the spell's permanent; a filter on it may only restate the purchase.
/// "Your commander" is a spell that is your commander (CR 903.3d). N is
/// fixed, or how many times its card has been cast from the command zone
/// this game (CR 903.8), read as it enters.
fn entry_counters_rider(rider: &ast::ManaSpendingRiderEntry) -> Result<ManaSpendEffect, Failure> {
    let reject = || unsupported("mana", "unsupported spend-time rider");
    let [purchase] = rider.spent_on.as_slice() else {
        return Err(reject());
    };
    let spell = rider_spell(purchase)?;
    let effect = rider.effect.as_ref();
    if effect.additional.is_none()
        || effect.multiplier.is_some()
        || effect.condition.is_some()
        || effect.condition_kind.is_some()
        || effect.bindings.is_some()
    {
        return Err(reject());
    }
    match effect.what.as_ref() {
        ast::ObjectRef::It(_) => {}
        ast::ObjectRef::That(that) if that.plural.is_none() => {
            let mut filter = that.filter.as_ref().clone();
            filter.cls = None;
            let restated = spend_filter(filter, kir::Context::Spell)?;
            if !restated.0.iter().all(|atom| spell.0.contains(atom)) {
                return Err(reject());
            }
        }
        _ => return Err(reject()),
    }
    let kind =
        crate::operands::object_counter_kind(&effect.counter.r#type).map_err(|_| reject())?;
    let amount = match effect.count.as_ref() {
        ast::Amount::TimesCast(cast)
            if matches!(command_zone_cast_object(cast), Some(ast::ObjectRef::It(_))) =>
        {
            kir::HistoryQuery::source_command_casts().amount()
        }
        count => kir::Amount::Fixed {
            value: fixed_positive_amount(count).map_err(|_| reject())?,
        },
    };
    Ok(ManaSpendEffect::EntryCounters {
        spell,
        kind,
        amount,
    })
}

/// "Shares a creature type with your commander" (CR 903.3): the shared
/// creature type of exactly one commander you own, with no "among" scope.
fn shares_creature_type_with_your_commander(relation: &ast::CharacteristicRelation) -> bool {
    let ast::CharacteristicRelation::SharedValue(shared) = relation else {
        return false;
    };
    let ast::CharacteristicOperand::Object(operand) = shared.with.as_ref() else {
        return false;
    };
    let ast::CharacteristicOperandObjectWhat::ObjectRef(what) = operand.what.as_ref() else {
        return false;
    };
    let ast::ObjectRef::Commander(commander) = what.as_ref() else {
        return false;
    };
    shared.characteristic == ast::SharedCharacteristic::CreatureType
        && shared.among.is_none()
        && matches!(*commander.owner, ast::PlayerRef::You(_))
        && matches!(commander.count.as_ref(), ast::Amount::Fixed(fixed) if fixed.value == 1)
}

/// CR 106.6, 603.7a: "When that mana is spent to cast [spell], [effects]."
/// The spell is read as cast (CR 601.2i); "shares a creature type with your
/// commander" compares it with that player's commanders (CR 903.3,
/// 702.124e: with two, either one). Other relations reject.
pub(crate) fn lower_spend_trigger(
    rider: &ast::ManaSpendingRiderDelayedTrigger,
    block: usize,
) -> Result<TriggeredAbility, Failure> {
    let [purchase] = rider.spent_on.as_slice() else {
        return Err(spend_trigger_reject("purchase"));
    };
    let spell = match your_commander(purchase, kir::Context::Triggered) {
        Some(commander) => commander,
        None => spend_trigger_filter(purchase)?,
    };
    let condition = TriggerCondition::Event {
        pattern: EventPattern::ManaSpent { spell },
        intervening_if: None,
        match_if: None,
        once_each_turn: false,
        action_once_each_turn: false,
        turn: None,
    };
    name_spent_spell(&rider.effects);
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    // CR 603.7a: the delayed trigger is its own ability.
    crate::rules::triggered_effects(
        &condition,
        None,
        &rider.effects,
        block,
        &mut program,
        &VarIds::default(),
    )?;
    Ok(TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition,
        program,
    })
}

/// CR 608.2c: in a rider of one instruction, "it" and "that spell" name the
/// spell the mana was spent on when the instruction mentions no other
/// object. The account omits the rider, so nothing else answers for them.
fn name_spent_spell(effects: &[ast::Sentence]) {
    let [sentence] = effects else {
        return;
    };
    if sentence.steps.len() != 1 {
        return;
    }
    let mut mentions = vec![];
    sentence.visit_operands(|_, node| {
        if let ast::AbilityNode::Object(object) = node {
            mentions.push(object);
        }
    });
    let names_spell = |object: &&ast::ObjectRef| match object {
        ast::ObjectRef::It(_) => true,
        ast::ObjectRef::That(that) => {
            that.plural.is_none()
                && that.filter.cls == Some(ast::ObjectFilterCls::Spell)
                && present_fields(&that.filter) == ["cls"]
        }
        _ => false,
    };
    if mentions.iter().all(names_spell) {
        crate::references::name_event_spell(&mentions);
    }
}

fn spend_trigger_reject(detail: &str) -> Failure {
    unsupported("mana", format!("mana-spent trigger: {detail}"))
}

/// The spell a "when you spend this mana to cast [spell]" trigger watches.
fn spend_trigger_filter(purchase: &ast::ManaSpendingUse) -> Result<Pred, Failure> {
    let reject = spend_trigger_reject;
    let ast::ManaSpendingUse::Cast(cast) = purchase else {
        return Err(reject("purchase"));
    };
    if cast.from.is_some() || cast.filter.cls != Some(ast::ObjectFilterCls::Spell) {
        return Err(reject("purchase"));
    }
    let mut filter = cast.filter.as_ref().clone();
    filter.cls = None;
    let relations = filter.characteristic_relations.take().unwrap_or_default();
    let mut spell = spend_filter(filter, kir::Context::Triggered)?;
    for relation in &relations {
        if !shares_creature_type_with_your_commander(relation)
            || !spell.0.contains(&Atom::Type {
                kind: CardKind::Creature,
            })
        {
            return Err(reject("spell relation"));
        }
        spell.0.push(Atom::SharesValue {
            characteristic: kir::SharedCharacteristic::CreatureType,
            set: kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Anywhere,
                filter: Pred(vec![Atom::CommanderOf {
                    player: PlayerExpr::you(kir::Context::Triggered),
                }]),
            },
        });
    }
    if relations.len() > 1 {
        return Err(reject("spell relation"));
    }
    Ok(spell)
}

fn cannot_counter_purchased_spell(effects: &[ast::Sentence]) -> bool {
    let [
        ast::Sentence {
            condition: None,
            condition_kind: None,
            condition_position: None,
            otherwise: None,
            bindings: None,
            after_conditional: None,
            steps,
        },
    ] = effects
    else {
        return false;
    };
    let [ast::Effect::Cant(cant)] = steps.as_slice() else {
        return false;
    };
    let ast::EffectCant {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        what,
        action,
    } = cant.as_ref()
    else {
        return false;
    };
    matches!(action.as_ref(), ast::CantAction::BeCountered)
        && matches!(what.as_ref(), ast::ObjectRef::That(that)
            if matches!(that.as_ref(), ast::ObjectRefThat { filter, plural: None }
                if filter.cls == Some(ast::ObjectFilterCls::Spell)
                    && present_fields(filter) == ["cls"]))
}

/// CR 106.6: what "spend this mana only to ..." and its like name.
pub(in crate::rules) fn spend_purchases(
    purchases: &[ast::ManaSpendingUse],
) -> Result<Vec<ManaPurchase>, Failure> {
    use ast::{ManaSpendingUse as Use, ObjectFilterCls};
    let mut rows = vec![];
    for purchase in purchases {
        rows.push(match purchase {
            Use::Cast(cast) => {
                let from = cast.from.as_deref().map(cast_origin).transpose()?;
                // "An Elemental spell or a Chandra planeswalker spell" is two.
                let either = (cast.filter.any_of.as_deref()).filter(|either| {
                    (either.iter()).all(|spell| spell.cls == Some(ObjectFilterCls::Spell))
                        && present_fields(&cast.filter)
                            .iter()
                            .all(|field| ["any_of", "cls"].contains(field))
                });
                for spell in either.unwrap_or(std::slice::from_ref(&*cast.filter)) {
                    rows.push(cast_purchase(spell.clone(), from)?);
                }
                continue;
            }
            Use::CastCommander(_) => ManaPurchase::spell(
                your_commander(purchase, kir::Context::Spell)
                    .ok_or_else(|| unsupported("mana", "unsupported spend purchase"))?,
            ),
            Use::Activate(activate) => {
                let keyword = match activate.ability_keyword {
                    None => None,
                    Some(ast::ManaSpendingUseActivateAbilityKeyword::Equip) => {
                        Some(KeywordAbility::Equip)
                    }
                    Some(ast::ManaSpendingUseActivateAbilityKeyword::PowerUp) => {
                        return Err(unsupported("mana", "unsupported spend purchase"));
                    }
                };
                let Some(source) = activate.source.as_deref() else {
                    rows.push(ManaPurchase::Activation {
                        source: Pred::default(),
                        battlefield: false,
                        keyword,
                    });
                    continue;
                };
                let mut source = source.clone();
                let battlefield = match source.cls.take() {
                    // CR 109.2: a bare type or subtype denotes a permanent.
                    None | Some(ObjectFilterCls::Permanent) => true,
                    // CR 113.7: a source of an ability can be in any zone.
                    Some(ObjectFilterCls::Source) => false,
                    _ => return Err(unsupported("mana", "unsupported spend source class")),
                };
                ManaPurchase::Activation {
                    source: spend_filter(source, kir::Context::Activated)?,
                    battlefield,
                    keyword,
                }
            }
            Use::ActivateAbilitiesOf(of) if matches!(*of.source, ast::ObjectRef::This(_)) => {
                let this = Atom::Is {
                    object: kir::Ref::Source,
                };
                ManaPurchase::activation(Pred(vec![this]), false)
            }
            Use::PayCostContaining(cost) => ManaPurchase::CostContains {
                symbol: match cost.symbol {
                    ast::ManaSpendingUsePayCostContainingSymbol::X => CostMark::X,
                    ast::ManaSpendingUsePayCostContainingSymbol::C => CostMark::Colorless,
                },
            },
            Use::PayKeywordCost(cost) => match cost.keyword {
                // CR 702.146a: disturb is a cost to cast the card.
                ast::ManaSpendingUsePayKeywordCostKeyword::Disturb => ManaPurchase::Spell {
                    filter: Pred::default(),
                    from: None,
                    has: None,
                    paid: Some(CastKeyword::Disturb),
                },
                _ => return Err(unsupported("mana", "unsupported spend purchase")),
            },
            Use::TurnFaceUp(turned) => {
                let mut permanent = turned.what.as_ref().clone();
                if permanent.cls == Some(ObjectFilterCls::Permanent) {
                    permanent.cls = None;
                }
                ManaPurchase::TurnFaceUp {
                    permanent: spend_filter(permanent, kir::Context::Spell)?,
                }
            }
            Use::Foretell(_) => ManaPurchase::Foretell {},
            Use::UnlockDoor(_) => ManaPurchase::UnlockDoor {},
            _ => return Err(unsupported("mana", "unsupported spend purchase")),
        });
    }
    Ok(ManaPurchase::sorted(rows))
}

/// CR 601.2a: the zone a purchase says the spell is cast from.
fn cast_origin(zone: &ast::ZoneRef) -> Result<HistoryZone, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    match (zone.zone, zone.owner.as_deref()) {
        _ if zone.position.is_some() || zone.depth.is_some() => None,
        (ast::Zone::Graveyard, Some(Owner::Your)) => Some(HistoryZone::OwnGraveyard),
        (ast::Zone::Graveyard, Some(Owner::Any)) => Some(HistoryZone::Graveyard),
        (ast::Zone::Exile, None) => Some(HistoryZone::Exile),
        _ => None,
    }
    .ok_or_else(|| unsupported("mana", "unsupported spend origin"))
}

fn cast_purchase(
    mut spell: ast::ObjectFilter,
    from: Option<HistoryZone>,
) -> Result<ManaPurchase, Failure> {
    if !matches!(spell.cls.take(), None | Some(ast::ObjectFilterCls::Spell)) {
        return Err(unsupported("mana", "unsupported spend purchase"));
    }
    let paid = spell.kicked.take().map(|_| CastKeyword::Kicker);
    let has = match spell.with_ability.as_deref() {
        Some([keyword]) => match keyword.as_str() {
            "flashback" => Some(CastKeyword::Flashback),
            "freerunning" => Some(CastKeyword::Freerunning),
            _ => None,
        },
        _ => None,
    };
    if has.is_some() {
        spell.with_ability = None;
    }
    let x_cost = (spell.mana_cost_contains).take_if(|symbols| symbols.as_slice() == ["X"]);
    let mut filter = spend_filter(spell, kir::Context::Spell)?;
    filter.0.extend(x_cost.map(|_| Atom::ManaCostX {}));
    Ok(ManaPurchase::Spell {
        filter,
        from,
        has,
        paid,
    })
}

fn spend_filter(mut filter: ast::ObjectFilter, context: kir::Context) -> Result<Pred, Failure> {
    if filter.cls.is_some() {
        return Err(unsupported("mana", "class in spend predicate group"));
    }
    let all_of = filter.all_of.take();
    let any_of = filter.any_of.take();
    let site = crate::operands::FilterSite::linked(kir::PlayerExpr::you(context));
    let mut pred = crate::operands::lower_filter_for(&filter, &site)?;
    if let Some(all_of) = all_of {
        match crate::operands::type_alternatives(&all_of, "spend") {
            Ok(kinds) => pred.0.push(Atom::AnyType { kinds }),
            Err(_) if !all_of.is_empty() => {
                for group in all_of {
                    let group = spend_filter(group, context)?;
                    if group.is_empty() {
                        return Err(unsupported("mana", "empty spend predicate conjunct"));
                    }
                    pred.0.extend(group.0);
                }
            }
            Err(error) => return Err(error),
        }
    }
    if let Some(any_of) = any_of {
        if any_of.len() < 2 {
            return Err(unsupported("mana", "spend predicate alternatives"));
        }
        let alternatives: Vec<_> = any_of
            .into_iter()
            .map(|filter| spend_filter(filter, context))
            .collect::<Result<_, _>>()?;
        if alternatives.iter().any(Pred::is_empty) {
            return Err(unsupported("mana", "empty spend predicate alternative"));
        }
        pred.0.push(Atom::AnyOf { alternatives });
    }
    Ok(pred)
}
