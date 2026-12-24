//! Activated and mana abilities and their costs (CR 602, 605).
//!
//! CR 605.1a: a nonloyalty activated ability that could add mana as it
//! resolves is a mana ability if it needs no target and moves no cards to
//! or from a library. Its production, costs and limits lower here; what it does
//! after its mana lowers as any ability's steps do (`compose/mana_steps.rs`).
//! CR 106.1, 106.7, 118.3, 119.4.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::HistoryZone;
use mtg_contracts::mana_spend::CostMark;

/// CR 605.1a: whether the ability itself adds mana and needs no target. Its
/// lowered steps then say whether it is a mana ability
/// ([`kir::immediate_mana_program`]). Ignores abilities created by the
/// resolving body (CR 113.7a, 603.7).
pub(crate) fn adds_mana(ability: &ast::Ability) -> Result<bool, Failure> {
    let ast::Ability::Activated(_) = ability else {
        return Ok(false);
    };
    let mut adds = false;
    let mut targets = false;
    let mut modal = false;
    let mut separate_bodies: Vec<String> = vec![];
    ability.visit_operands(|path, node| {
        if separate_bodies.iter().any(|body| {
            path.strip_prefix(body)
                .is_some_and(|rest| rest.starts_with('/'))
        }) {
            return;
        }
        use ast::{AbilityNode as N, Effect as E};
        match node {
            N::Effect(E::CreateDelayedTrigger(_) | E::CreateReflexiveTrigger(_)) => {
                separate_bodies.push(format!("{path}/effects"));
            }
            N::GainedAbility(_) | N::TriggeredAbility(_) | N::RiderEntry(_) => {
                separate_bodies.push(path.to_string());
            }
            N::Object(ast::ObjectRef::Target(_))
            | N::Player(ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_))
            | N::DamageTarget(ast::DamageTarget::AnyTarget(_))
            | N::Effect(E::DeclareTarget(_)) => targets = true,
            N::Effect(E::AddMana(added)) => {
                adds = true;
                // CR 106.6: a spend rider's delayed trigger is its own ability.
                for (index, rider) in added.riders.iter().flatten().enumerate() {
                    if matches!(rider, ast::ManaSpendingRider::DelayedTrigger(_)) {
                        separate_bodies.push(format!("{path}/riders/{index}/effects"));
                    }
                }
            }
            N::Effect(E::DoubleManaPool(_) | E::LookTopMayRevealForMana(_)) => adds = true,
            N::Effect(E::Modal(_)) => modal = true,
            _ => {}
        }
    });
    // CR 700.2c: the chosen mode determines which targets are required.
    // Before that choice, a target in another mode proves nothing about a
    // mana-producing mode. This executor has no immediate modal route.
    if modal && adds {
        return Err(unsupported("effects.steps", "verb:modal:mana_ability"));
    }
    Ok(adds && !targets)
}

/// CR 107.3a, 119.4: "Pay X life", whose X the caster announces.
pub(crate) fn pays_x_life(cost: &ast::Cost) -> bool {
    matches!(cost, ast::Cost::PayLife(pay)
        if pay.multiplier.is_none() && matches!(*pay.amount, ast::Amount::X(_)))
}

/// CR 107.3a, 602.2b: "Remove X counters", whose X is the number removed.
pub(crate) fn removes_x_counters(cost: &ast::Cost) -> bool {
    matches!(cost, ast::Cost::RemoveCounters(remove)
        if matches!(&*remove.count, ast::CostRemoveCountersCount::Amount(count)
            if matches!(**count, ast::Amount::X(_))))
}

/// CR 107.1c, 601.2b, 602.1a: the cost names the source and one counter kind.
/// A chosen count is announced at activation. Other variable forms and
/// counters distributed among several permanents are separate costs.
pub(crate) fn lower_remove_counter_cost(
    cost: &ast::CostRemoveCounters,
) -> Result<RemoveCounterCost, Failure> {
    let ast::CostRemoveCounters {
        counter,
        count,
        from,
        distributed,
    } = cost;
    let ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(counter) = &**counter else {
        return Err(unsupported(
            "cost",
            "source counter removal of any counter kind",
        ));
    };
    let ast::CostRemoveCountersCount::Amount(count) = &**count else {
        return Err(unsupported(
            "cost",
            "source counter removal of a variable count",
        ));
    };
    let amount = match count.as_ref() {
        ast::Amount::Chosen(chosen) if chosen.maximum.is_some() => {
            return Err(operand("amount", "chosen_counter_removal_maximum"));
        }
        ast::Amount::Chosen(chosen) if chosen.minimum >= 0 => CounterCostAmount::Chosen {
            minimum: chosen.minimum.into(),
        },
        ast::Amount::Chosen(_) => {
            return Err(operand("amount", "chosen_counter_removal_minimum"));
        }
        // CR 107.3a, 602.2b: X is chosen as the cost is paid, from zero up
        // to the counters present.
        ast::Amount::X(_) => CounterCostAmount::Chosen {
            minimum: Quantity::zero(),
        },
        count => CounterCostAmount::Fixed(Quantity::from(i64::from(
            fixed_count(count)
                .ok_or_else(|| unsupported("cost", "source counter removal of a variable count"))?,
        ))),
    };
    if distributed.is_some() {
        return Err(unsupported("cost", "distributed source counter removal"));
    }
    let source = match &**from {
        ast::ObjectRef::SelfObject(_) => !crate::references::in_quoted(),
        ast::ObjectRef::This(_) => crate::references::names_source(from),
        _ => false,
    };
    if source && amount.fixed().is_none_or(|count| count > &Quantity::zero()) {
        return Ok(RemoveCounterCost {
            kind: crate::operands::object_counter_kind(&counter.r#type)?,
            amount,
        });
    }
    Err(unsupported("cost", "unsupported source counter removal"))
}

fn zero_cost() -> ManaCost {
    ManaCost::default()
}

/// CR 106.4, 608.2h: a repeated bundle of one mana type counts the set once.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
fn repeated_production(
    mana: &ast::ManaProduction,
    for_each: &ast::ObjectFilter,
    context: kir::Context,
) -> Result<ManaProduction, Failure> {
    let ast::ManaProduction::Fixed(fixed) = mana else {
        return Err(unsupported("mana", "repeated mana requires a fixed bundle"));
    };
    let symbols = mana_symbols(&fixed.symbols)?;
    let count = crate::operands::lower_for_each(
        for_each,
        &ast::Amount::Fixed(Box::new(ast::AmountFixed { value: 1 })),
        context,
    )?;
    Ok(ManaProduction::repeated(symbols, count))
}

/// CR 106.1a: printed mana symbols as mana types; any other symbol rejects.
fn mana_symbols(symbols: &[String]) -> Result<Vec<Color>, Failure> {
    symbols.iter().map(|symbol| mana_symbol(symbol)).collect()
}

pub(crate) fn mana_symbol(symbol: &str) -> Result<Color, Failure> {
    match symbol {
        "W" => Ok(Color::W),
        "U" => Ok(Color::U),
        "B" => Ok(Color::B),
        "R" => Ok(Color::R),
        "G" => Ok(Color::G),
        "C" => Ok(Color::C),
        _ => Err(unsupported("mana", "mana symbol")),
    }
}

/// CR 601.2h, 602.2b, 605.3b: the output counts the counters removed
/// by this activation's checked cost.
fn paid_counter_production(
    mana: &ast::ManaProduction,
    cost: &RemoveCounterCost,
) -> Result<ManaProduction, Failure> {
    let removed = Amount::Var {
        of: kir::Ref::Past {
            of: kir::Past::Cost,
            role: kir::StepRole::Amount,
            side: None,
        },
    };
    // CR 107.3a: "Remove X counters: Add X mana in any combination" or
    // "of any one color".
    let printed = match mana {
        ast::ManaProduction::Combination(combination) => Some(&*combination.amount),
        ast::ManaProduction::AnyOneColor(any) => Some(&*any.amount),
        _ => None,
    };
    if let Some(amount) = printed {
        if !matches!(amount, ast::Amount::X(_)) {
            return Err(operand("amount", "chosen_counter_removal_reference"));
        }
        return production(mana, Some(&removed));
    }
    let ast::ManaProduction::ScaledSymbol(scaled) = mana else {
        return Err(operand("mana", "chosen_counter_removal_output"));
    };
    match &*scaled.amount {
        ast::Amount::ThatMuch(_) => {}
        ast::Amount::Variant(event) => {
            let ast::AmountVariant::CounterRemoval(removed) = event.as_ref() else {
                return Err(operand("amount", "chosen_counter_removal_reference"));
            };
            let ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(counter) =
                removed.counter.as_ref()
            else {
                return Err(operand("amount", "chosen_counter_removal_reference"));
            };
            if removed.scope != ast::AmountVariantLifeChangeScope::ThisWay
                || crate::operands::object_counter_kind(&counter.r#type)? != cost.kind
            {
                return Err(operand("amount", "chosen_counter_removal_reference"));
            }
        }
        _ => return Err(operand("amount", "chosen_counter_removal_reference")),
    }
    Ok(ManaProduction::repeated(
        [mana_symbol(&scaled.symbol)?],
        removed,
    ))
}

/// CR 608.2h: a printed mana count, read as the mana is added. X is the
/// ability's bound count; without one it rejects by name.
fn mana_amount(amount: &ast::Amount, x: Option<&Amount>) -> Result<Amount, Failure> {
    match (amount, x) {
        (ast::Amount::X(_), Some(x)) => Ok(x.clone()),
        (ast::Amount::X(_), None) => Err(unsupported("effects.steps", "mana:x_amount")),
        (ast::Amount::Fixed(_), _) => Ok(Amount::Fixed {
            value: fixed_positive_amount(amount)?,
        }),
        (ast::Amount::Product(product), _) => crate::operands::fixed_product(
            (product.factors.iter())
                .map(|factor| mana_amount(factor, x))
                .collect::<Result<_, _>>()?,
        ),
        // "For each different power among creatures you control."
        (ast::Amount::DistinctCount(distinct), _)
            if distinct.characteristic == ast::AmountDistinctCountCharacteristic::Power =>
        {
            Ok(Amount::Distinct {
                set: crate::operands::lower_board_set(
                    &distinct.among,
                    kir::Context::Activated,
                    false,
                )?,
                characteristic: kir::DistinctCharacteristic::Power,
            })
        }
        // CR 607.2d: "of the chosen type" is what the source chose as it entered.
        (ast::Amount::Count(count), _) if count.of.chosen_type.is_some() => {
            let site =
                crate::operands::FilterSite::linked(PlayerExpr::you(kir::Context::Activated));
            crate::operands::lower_count_with(&count.of, kir::Context::Activated, None, |filter| {
                crate::operands::lower_filter_for(filter, &site)
            })
        }
        (amount, _) => crate::operands::lower_number(
            amount,
            kir::Context::Activated,
            &crate::compose::vars::VarIds::default(),
        ),
    }
}

/// The cards or permanents of `filter`, whose colors a production reads.
fn color_set(filter: &ast::ObjectFilter) -> Result<SetExpr, Failure> {
    match crate::operands::lower_count_with(filter, kir::Context::Activated, None, |filter| {
        crate::operands::board_filter(filter, kir::Context::Activated, false)
    })? {
        Amount::Count { set } => Ok(set),
        _ => Err(unsupported("mana", "mana color set")),
    }
}

/// One mana of any color among `set`.
fn one_among(set: SetExpr) -> ManaProduction {
    ManaProduction::of([ManaOutput {
        colors: ManaColors::Among { set },
        amount: Amount::fixed(1),
        split: ManaSplit::One,
    }])
}

/// CR 608.2d: "Choose a color", or a color of a set, and then mana of that
/// color.
fn chosen_color_production(
    choice: &ast::EffectColor,
    added: &ast::EffectAddMana,
    x: Option<&Amount>,
) -> Result<ManaProduction, Failure> {
    use ast::ObjectFilterChosenColorWhich::Chosen;
    let ast::ManaProduction::ChosenColor(chosen) = &*added.mana else {
        return Err(unsupported("mana", "chosen color"));
    };
    if added.for_each.is_some() || chosen.choice.which != Chosen {
        return Err(unsupported("mana", "chosen color"));
    }
    if let Some(among) = &choice.among {
        return if fixed_count(&chosen.amount) == Some(1) {
            Ok(one_among(color_set(among)?))
        } else {
            Err(unsupported("mana", "chosen color"))
        };
    }
    if let ast::Amount::Devotion(devotion) = &*chosen.amount
        && let ast::AmountDevotionColors::Choice(colors) = &*devotion.colors
    {
        if !matches!(*devotion.who, ast::PlayerRef::You(_)) || colors.which != Chosen {
            return Err(unsupported("mana", "chosen color devotion"));
        }
        let devotion = |color| {
            let amount = Amount::Devotion {
                player: PlayerExpr::you(kir::Context::Activated),
                colors: vec![color],
            };
            vec![ManaOutput::listed([color], amount, ManaSplit::Each)]
        };
        return Ok(ManaProduction {
            options: ManaProduction::COLORS.map(devotion).into(),
            instead: None,
        });
    }
    Ok(ManaProduction::one_of(
        ManaProduction::COLORS,
        mana_amount(&chosen.amount, x)?,
    ))
}

/// CR 106.1a, 106.7: the complete production of one AddMana step. A choice
/// lists distinct fixed bundles. `x` is the amount the ability binds to X.
fn production(mana: &ast::ManaProduction, x: Option<&Amount>) -> Result<ManaProduction, Failure> {
    use ast::ManaProduction as M;
    let unsupported_production = || unsupported("mana", "unsupported complete mana production");
    let one = |amount: &ast::Amount| fixed_count(amount) == Some(1);
    Ok(match mana {
        M::Fixed(fixed) if !fixed.symbols.is_empty() => {
            ManaProduction::fixed(mana_symbols(&fixed.symbols)?)
        }
        M::EachColorAmong(each) => ManaProduction::of([ManaOutput {
            colors: ManaColors::Among {
                set: crate::operands::lower_board_set(&each.among, kir::Context::Activated, false)?,
            },
            amount: Amount::fixed(1),
            split: ManaSplit::Each,
        }]),
        M::ColorAmong(among) if one(&among.amount) => match &*among.among {
            ast::ObjectRef::Each(each) => one_among(color_set(&each.filter)?),
            _ => return Err(unsupported("mana", "mana color set")),
        },
        M::ScaledSymbol(scaled) => ManaProduction::repeated(
            [mana_symbol(&scaled.symbol)?],
            source_counter_amount(&scaled.amount, &PlayerExpr::you(kir::Context::Activated))?,
        ),
        M::AnyColor(any) if one(&any.amount) => ManaProduction::any_color(),
        M::DifferentColors(different) => ManaProduction::of([ManaOutput::listed(
            ManaProduction::COLORS,
            Amount::Fixed {
                value: fixed_positive_amount(&different.amount)?,
            },
            ManaSplit::Different,
        )]),
        // CR 607.2d: the color its source chose as it entered.
        M::ChosenColor(chosen)
            if chosen.choice.which == ast::ObjectFilterChosenColorWhich::Chosen
                && let Some(of) = crate::operands::chosen_color(true) =>
        {
            ManaProduction::of([ManaOutput {
                colors: ManaColors::Chosen { of },
                amount: Amount::Fixed {
                    value: fixed_positive_amount(&chosen.amount)?,
                },
                split: ManaSplit::One,
            }])
        }
        M::CommanderColor(commander)
            if one(&commander.amount) && matches!(*commander.whose, ast::PlayerRef::You(_)) =>
        {
            ManaProduction::of([ManaOutput {
                colors: ManaColors::Commander {},
                amount: Amount::fixed(1),
                split: ManaSplit::One,
            }])
        }
        // CR 106.1a, 607.2d: "Add {G} or one mana of the chosen color".
        M::Choice(choice) => {
            let mut options = vec![];
            for option in &choice.options {
                let option = match option {
                    M::Fixed(fixed) if (1..=5).contains(&fixed.symbols.len()) => {
                        let mut symbols = mana_symbols(&fixed.symbols)?;
                        symbols.sort();
                        ManaProduction::fixed(symbols)
                    }
                    M::ChosenColor(_) => production(option, None)?,
                    _ => return Err(unsupported_production()),
                };
                options.extend(option.options);
            }
            let single = |option: &Vec<ManaOutput>| match option.as_slice() {
                [output] => match output.colors.listed()? {
                    [color] => Some(*color),
                    _ => None,
                },
                _ => None,
            };
            if options.len() < 2 {
                return Err(unsupported_production());
            }
            match options.iter().map(single).collect::<Option<Vec<_>>>() {
                Some(colors) => ManaProduction::one_of(colors, Amount::fixed(1)),
                None => ManaProduction {
                    options,
                    instead: None,
                },
            }
        }
        // CR 106.1a, 605.3b, 608.2h: the count is read and the split among
        // the listed colors chosen as the ability resolves.
        M::Combination(combination) => ManaProduction::of([ManaOutput::listed(
            combination_colors(&combination.options)?,
            mana_amount(&combination.amount, x)?,
            ManaSplit::Combination,
        )]),
        M::AnyOneColor(any) => {
            ManaProduction::one_of(ManaProduction::COLORS, mana_amount(&any.amount, x)?)
        }
        M::What(what)
            if what.mana == ast::ManaProductionWhatMana::CouldProduce && one(&what.amount) =>
        {
            let filter = match &*what.what {
                ast::ObjectRef::Filter(lands)
                    if one(&lands.count)
                        && lands.up_to.is_none()
                        && lands.group_constraints.is_none()
                        && lands.random.is_none() =>
                {
                    &lands.filter
                }
                _ => return Err(unsupported("mana", "could-produce source set")),
            };
            let mut lands = crate::operands::board_filter(filter, kir::Context::Activated, false)?;
            // CR 106.7 reads lands only: "a Gate you control" is a land.
            let land = Atom::Type {
                kind: CardKind::Land,
            };
            if !lands.0.contains(&land) {
                lands.0.insert(0, land);
            }
            ManaProduction::of([ManaOutput {
                colors: ManaColors::CouldProduce {
                    lands: SetExpr::battlefield(lands),
                    colors_only: what.color_only,
                },
                amount: Amount::fixed(1),
                split: ManaSplit::One,
            }])
        }
        _ => return Err(unsupported_production()),
    })
}

/// The distinct colors "in any combination of" names, in color order.
fn combination_colors(
    options: &ast::ManaProductionCombinationOptions,
) -> Result<Vec<Color>, Failure> {
    let colors = match options {
        ast::ManaProductionCombinationOptions::Colors => ManaProduction::COLORS.to_vec(),
        ast::ManaProductionCombinationOptions::Array(listed) => mana_symbols(listed)?,
        ast::ManaProductionCombinationOptions::Types => vec![],
    };
    split_colors(colors)
}

/// CR 106.1a: a split is among two or more different colors.
fn split_colors(mut colors: Vec<Color>) -> Result<Vec<Color>, Failure> {
    colors.sort();
    if colors.len() < 2
        || colors.contains(&Color::C)
        || colors.windows(2).any(|pair| pair[0] == pair[1])
    {
        return Err(unsupported("mana", "unsupported complete mana production"));
    }
    Ok(colors)
}

/// CR 106.4, 605.5a, 608.2d, 608.2h: the production of a spell or ability
/// that uses the stack. `count` reads the printed amount, for each member of
/// the printed set. A color chosen again for each one is a split, and "any
/// one color" is one choice for the whole amount.
fn resolving_production(
    added: &ast::EffectAddMana,
    count: impl FnOnce(&ast::Amount) -> Result<Amount, Failure>,
) -> Result<ManaProduction, Failure> {
    use ast::ManaProduction as M;
    let one = ast::Amount::Fixed(Box::new(ast::AmountFixed { value: 1 }));
    let repeated = added.for_each.is_some();
    let combination = |colors: Vec<Color>, amount| {
        ManaProduction::of([ManaOutput::listed(colors, amount, ManaSplit::Combination)])
    };
    Ok(match &*added.mana {
        M::Fixed(fixed) if repeated && !fixed.symbols.is_empty() => {
            ManaProduction::repeated(mana_symbols(&fixed.symbols)?, count(&one)?)
        }
        M::ScaledSymbol(scaled) => {
            ManaProduction::repeated([mana_symbol(&scaled.symbol)?], count(&scaled.amount)?)
        }
        M::Choice(choice) if repeated => {
            let colors = (choice.options.iter()).map(|option| match option {
                M::Fixed(fixed) if fixed.symbols.len() == 1 => mana_symbol(&fixed.symbols[0]),
                _ => Err(unsupported("mana", "repeated mana choice")),
            });
            combination(
                split_colors(colors.collect::<Result<_, _>>()?)?,
                count(&one)?,
            )
        }
        M::AnyColor(any) if repeated || fixed_count(&any.amount).is_none() => {
            combination(ManaProduction::COLORS.to_vec(), count(&any.amount)?)
        }
        M::Combination(split) => {
            combination(combination_colors(&split.options)?, count(&split.amount)?)
        }
        M::AnyOneColor(any) => ManaProduction::one_of(ManaProduction::COLORS, count(&any.amount)?),
        mana if !repeated => production(mana, None)?,
        _ => return Err(unsupported("mana", "repeated mana requires a fixed bundle")),
    })
}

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
pub(super) fn command_zone_cast_object(cast: &ast::AmountTimesCast) -> Option<&ast::ObjectRef> {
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
    super::triggered_effects(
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
pub(super) fn spend_purchases(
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

/// One printed production, its unit rule and how long its mana lasts.
pub(super) type AddedMana = (ManaProduction, Option<ManaUnitRule>, ManaUntil);

/// CR 106.4, 106.6, 608.2h: lower one printed production, its unit rule and
/// its retention (CR 500.5, 514.2: "Until end of turn, you don't lose this
/// mana as steps and phases end" keeps it until the cleanup step ends).
pub(super) fn lower_mana_output(
    step: &ast::Effect,
    added: &ast::EffectAddMana,
    context: kir::Context,
    trigger: Option<u32>,
    bound_choice: Option<ManaProduction>,
    x: Option<&Amount>,
) -> Result<AddedMana, Failure> {
    mana_output(step, added, trigger, || {
        match (bound_choice, &added.for_each) {
            (Some(production), None) => Ok(production),
            (Some(_), Some(_)) => Err(unsupported("mana", "repeated mana choice")),
            (None, _) => printed_production(added, context, x),
        }
    })
}

fn printed_production(
    added: &ast::EffectAddMana,
    context: kir::Context,
    x: Option<&Amount>,
) -> Result<ManaProduction, Failure> {
    match &added.for_each {
        Some(filter) => repeated_production(&added.mana, filter, context),
        None => production(&added.mana, x),
    }
}

/// CR 605.5a: the output of a spell or ability that uses the stack. `own`
/// marks the controller's own mana, whose counts need no player but "you".
pub(super) fn lower_resolving_mana_output(
    step: &ast::Effect,
    added: &ast::EffectAddMana,
    context: kir::Context,
    own: bool,
    count: impl FnOnce(&ast::Amount) -> Result<Amount, Failure>,
) -> Result<AddedMana, Failure> {
    mana_output(step, added, None, || {
        match printed_production(added, context, None) {
            Ok(production) if own => Ok(production),
            _ => resolving_production(added, count),
        }
    })
}

/// The unit rule and retention around one production.
fn mana_output(
    step: &ast::Effect,
    added: &ast::EffectAddMana,
    trigger: Option<u32>,
    production: impl FnOnce() -> Result<ManaProduction, Failure>,
) -> Result<AddedMana, Failure> {
    super::verbs::reads_only(
        step,
        &[
            "who",
            "mana",
            "forEach",
            "restriction",
            "riders",
            "keptUntil",
        ],
    )?;
    use ast::EffectAddManaKeptUntilDuration as Kept;
    let until = match added.kept_until.as_deref().map(|kept| kept.duration) {
        None => ManaUntil::Step,
        Some(Kept::EndOfTurn) => ManaUntil::Turn,
        // "Until end of combat, you don't lose this mana as steps end."
        Some(Kept::EndOfCombat) => ManaUntil::Combat,
    };
    let production = production()?;
    let rule = lower_spend_rule(
        added.restriction.as_deref(),
        added.riders.as_deref(),
        trigger,
    )?;
    Ok((production, rule, until))
}

/// What gates a mana ability beside its costs (CR 602.5, 602.5b).
#[derive(Default)]
pub(crate) struct ManaGate {
    pub limit: Option<Limit>,
    pub window: Option<PlayWindow>,
    pub timing: Option<SpellTiming>,
    pub condition: Option<kir::Cond>,
}

/// `effects` holds the sentences up to the mana; `then` what follows it.
pub(crate) fn lower_mana_ability(
    costs: &[ast::Cost],
    effects: &[ast::Sentence],
    gate: ManaGate,
    then: Option<SpellProgram>,
    block: usize,
    trigger: Option<u32>,
) -> Result<Option<ManaAbility>, Failure> {
    if !effects
        .iter()
        .flat_map(|s| &s.steps)
        .any(|s| matches!(s, ast::Effect::AddMana(_)))
    {
        return Ok(None);
    }
    let outside = || unsupported("bindings", "bindings outside spell instructions");
    if effects
        .iter()
        .any(|s| s.condition.is_some() || s.condition_kind.is_some())
    {
        return Err(outside());
    }
    // CR 107.3, 608.2h: "where X is [a number]" on the producing sentence
    // binds the count of "X mana in any combination", read as it resolves.
    let bound_x = match effects {
        [sentence] => crate::operands::lower_x_binding(
            sentence.bindings.as_deref().unwrap_or_default(),
            kir::Context::Activated,
            &crate::compose::vars::VarIds::default(),
        )?,
        _ if effects
            .iter()
            .any(|s| !s.bindings.as_ref().is_none_or(Vec::is_empty)) =>
        {
            return Err(outside());
        }
        _ => None,
    };
    let mut steps = effects.iter().flat_map(|s| &s.steps).peekable();
    // "Choose a color" by the controller, with nothing else printed.
    let chose_color = match steps.peek() {
        Some(choice @ ast::Effect::Color(color))
            if choice
                .first_unread_field(&["category", "who", "among"])
                .is_none()
                && matches!(*color.who, ast::PlayerRef::You(_)) =>
        {
            steps.next();
            Some(color)
        }
        _ => None,
    };
    // CR 608.2c: the mana is added first.
    let Some(add @ ast::Effect::AddMana(added)) = steps.next() else {
        return Err(unsupported("mana", "extra mana steps"));
    };
    let choice = (chose_color)
        .map(|color| chosen_color_production(color, added, bound_x.as_ref()))
        .transpose()?;
    if bound_x.is_some()
        && !matches!(&*added.mana, ast::ManaProduction::Combination(combination)
            if matches!(*combination.amount, ast::Amount::X(_)))
        && !matches!(&*added.mana, ast::ManaProduction::AnyOneColor(any)
            if matches!(*any.amount, ast::Amount::X(_)))
    {
        return Err(outside());
    }
    let chosen_removal = costs.iter().any(|cost| {
        removes_x_counters(cost)
            || matches!(cost, ast::Cost::RemoveCounters(remove)
                if matches!(&*remove.count, ast::CostRemoveCountersCount::Amount(amount)
                    if matches!(&**amount, ast::Amount::Chosen(_))))
    });
    let ordinary_output = if chosen_removal {
        None
    } else {
        Some(lower_mana_output(
            add,
            added,
            kir::Context::Activated,
            trigger,
            choice.clone(),
            bound_x.as_ref(),
        )?)
    };
    if !matches!(*added.who, ast::PlayerRef::You(_)) {
        return Err(unsupported("mana", "unsupported mana recipient"));
    }
    // "Add {R}, then add an additional {R} for each charge counter removed
    // this way": the counters the cost removed are all the mana read of them.
    let additional = match (steps.next(), chosen_removal) {
        (None, _) => None,
        (Some(ast::Effect::AddMana(more)), true)
            if matches!(*more.who, ast::PlayerRef::You(_))
                && (&more.for_each, &more.restriction) == (&None, &None)
                && (&more.riders, &more.kept_until) == (&None, &None)
                && (&added.restriction, &added.riders) == (&None, &None) =>
        {
            Some(&more.mana)
        }
        _ => return Err(unsupported("mana", "extra mana steps")),
    };
    if steps.next().is_some() {
        return Err(unsupported("mana", "extra mana steps"));
    }
    let (costs, hybrid_mana, x) = crate::compose::costs::announced_terms(costs)?;
    let costs = crate::compose::costs::printed_life(costs)?;
    if x > 0 {
        return Err(unsupported("cost", "mana ability with X"));
    }
    if hybrid_mana
        .iter()
        .any(|h| h.colors.contains(&HybridPayment::PayTwoLife))
    {
        return Err(unsupported("cost", "mana ability with Phyrexian mana"));
    }
    // CR 107.4e: with only hybrid symbols there is no fixed portion.
    let mut costs = costs;
    if !hybrid_mana.is_empty() {
        costs
            .0
            .retain(|term| !matches!(term, CostTerm::Mana { cost } if *cost == zero_cost()));
    }
    let (production, spend_restriction, until) = if let Some(output) = ordinary_output {
        output
    } else if let Some(removal) = costs.chosen_counter_removal() {
        // CR 601.2b, 601.2g-h, 602.2b: the removal is announced, then paid
        // beside the source's tap or a fixed mana cost.
        if bound_x.is_some()
            || choice.is_some()
            || costs.0.len() != 2
            || !(costs.taps_source() || costs.mana().is_some())
            || !hybrid_mana.is_empty()
        {
            return Err(unsupported(
                "cost",
                "chosen counter removal for immediate mana",
            ));
        }
        let production = match additional {
            None => paid_counter_production(&added.mana, removal)?,
            Some(more) => {
                let outputs = [
                    production(&added.mana, None)?,
                    paid_counter_production(more, removal)?,
                ];
                let outputs = outputs.into_iter().flat_map(|made| made.options.concat());
                ManaProduction::of(outputs.collect::<Vec<_>>())
            }
        };
        lower_mana_output(
            add,
            added,
            kir::Context::Activated,
            trigger,
            Some(production),
            None,
        )?
    } else {
        return Err(unsupported(
            "cost",
            "missing chosen counter removal for immediate mana",
        ));
    };
    // CR 106.4: a mana ability carries no retention; only a resolving
    // instruction's `Verb::AddMana` keeps its mana until end of turn.
    if !until.is_step() {
        return Err(unsupported("mana", "mana-ability:kept-until"));
    }
    let ManaGate {
        limit,
        window,
        timing,
        condition,
    } = gate;
    let ability = ManaAbility {
        limit,
        window,
        timing,
        condition,
        costs,
        hybrid_mana,
        production,
        spend_restriction,
        until,
        then: then.map(Box::new),
        source_block: source_block(block)?,
    };
    if !kir::immediate_mana_payment_supported(&ability) {
        return Err(unsupported("mana", "unsupported mana cost/restriction"));
    }
    Ok(Some(ability))
}
