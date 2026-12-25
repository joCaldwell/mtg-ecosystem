//! Printed mana production expressions, symbols, amounts, and output wrappers.
use crate::ast;
use crate::operands::{fixed_count, fixed_positive_amount, operand};
use crate::{Failure, unsupported};
use mtg_contracts::kir::{self, Amount, Atom, PlayerExpr, SetExpr};
use mtg_contracts::{
    CardKind, Color, ManaColors, ManaOutput, ManaProduction, ManaSplit, ManaUnitRule, ManaUntil,
};

use super::spend::lower_spend_rule;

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
pub(super) fn paid_counter_production(
    mana: &ast::ManaProduction,
    removed_kind: &kir::CounterKind,
) -> Result<ManaProduction, Failure> {
    let removed = Amount::Var {
        of: kir::Ref::Past {
            of: kir::Past::COST,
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
                || crate::operands::object_counter_kind(&counter.r#type)? != *removed_kind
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

/// A number an activated ability reads of its source and the game.
pub(super) fn own_number(amount: &ast::Amount) -> Result<Amount, Failure> {
    crate::operands::lower_number(
        &mut crate::operands::Printed {
            context: kir::Context::Activated,
            vars: &crate::compose::vars::VarIds::default(),
        },
        amount,
    )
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
        (amount, _) => own_number(amount),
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
pub(super) fn chosen_color_production(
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
pub(super) fn production(
    mana: &ast::ManaProduction,
    x: Option<&Amount>,
) -> Result<ManaProduction, Failure> {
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
        M::ScaledSymbol(scaled) => {
            ManaProduction::repeated([mana_symbol(&scaled.symbol)?], own_number(&scaled.amount)?)
        }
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

/// One printed production, its unit rule and how long its mana lasts.
pub(in crate::rules) type AddedMana = (ManaProduction, Option<ManaUnitRule>, ManaUntil);

/// CR 106.4, 106.6, 608.2h: lower one printed production, its unit rule and
/// its retention (CR 500.5, 514.2: "Until end of turn, you don't lose this
/// mana as steps and phases end" keeps it until the cleanup step ends).
pub(in crate::rules) fn lower_mana_output(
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
pub(in crate::rules) fn lower_resolving_mana_output(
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
    crate::rules::verbs::reads_only(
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
