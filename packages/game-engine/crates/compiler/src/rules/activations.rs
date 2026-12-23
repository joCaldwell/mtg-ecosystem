//! Activated and mana abilities and their costs (CR 602, 605).
//!
//! CR 605.1a: a nonloyalty activated ability that could add mana as it
//! resolves is a mana ability if it needs no target and moves no cards to
//! or from a library. Production, costs and riders lower here. Riders are
//! Kernel nodes that `kir::mana_rider` admits. CR 106.1, 106.7, 118.3, 119.4.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 605.1a: classify before choosing a stack or immediate route. The
/// typed walk includes modal control and self-replacement clauses, and
/// ignores abilities created by the resolving body (CR 113.7a, 603.7).
pub(crate) fn is_mana_activation(ability: &ast::Ability) -> Result<bool, Failure> {
    let ast::Ability::Activated(_) = ability else {
        return Ok(false);
    };
    let mut adds = false;
    let mut targets = false;
    let mut moves_library_card = false;
    let mut modal = false;
    let mut separate_bodies: Vec<String> = vec![];
    let library_source = |from: Option<&ast::ZoneRef>, object: &ast::ObjectRef| {
        from.is_some_and(|zone| zone.zone == ast::Zone::Library)
            || matches!(object, ast::ObjectRef::LibraryCards(_))
            || matches!(object, ast::ObjectRef::ZoneCards(cards)
                if cards.zone == ast::ObjectRefZoneCardsZone::Library)
    };
    ability.visit_operands(|path, node| {
        if separate_bodies.iter().any(|body| {
            path.strip_prefix(body)
                .is_some_and(|rest| rest.starts_with('/'))
        }) {
            return;
        }
        use ast::{AbilityNode as N, Cost, Effect as E, Zone};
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
            N::Effect(E::DoubleManaPool(_)) => adds = true,
            N::Effect(E::LookTopMayRevealForMana(_)) => {
                adds = true;
                moves_library_card = true;
            }
            N::Effect(E::Modal(_)) => modal = true,
            N::Effect(E::Draw(_) | E::Mill(_) | E::ShuffleIntoLibrary(_))
            | N::Cost(Cost::Mill(_)) => moves_library_card = true,
            N::Effect(E::Search(search)) => {
                moves_library_card |= search
                    .zones
                    .of
                    .iter()
                    .any(|zone| zone.zone == Zone::Library);
            }
            N::Effect(E::MoveZone(mv)) => {
                moves_library_card |=
                    mv.to.zone == Zone::Library || library_source(mv.from.as_deref(), &mv.what);
            }
            N::Effect(E::Exile(exile)) => {
                moves_library_card |= library_source(exile.from.as_deref(), &exile.what);
            }
            N::Effect(E::ReturnToHand(ret)) => {
                moves_library_card |= library_source(ret.from.as_deref(), &ret.what);
            }
            N::Cost(Cost::MoveZone(mv)) => {
                moves_library_card |= mv.to.zone == Zone::Library || library_source(None, &mv.what);
            }
            N::Cost(Cost::Exile(exile)) => {
                moves_library_card |= library_source(exile.from.as_deref(), &exile.what);
            }
            N::Cost(Cost::Return(ret)) => {
                moves_library_card |= library_source(ret.from.as_deref(), &ret.what);
            }
            _ => {}
        }
    });
    // CR 700.2c: the chosen mode determines which targets are required.
    // Before that choice, a target in another mode proves nothing about a
    // mana-producing mode. This executor has no immediate modal route.
    if modal && adds {
        return Err(unsupported("effects.steps", "verb:modal:mana_ability"));
    }
    Ok(adds && !targets && !moves_library_card)
}

const ALL_COLORS: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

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
    ManaCost {
        generic: Quantity::zero(),
        colored: vec![],
    }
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
    Ok(ManaProduction::Repeated {
        symbols,
        count: Box::new(count),
    })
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
    Ok(ManaProduction::Repeated {
        symbols: vec![mana_symbol(&scaled.symbol)?],
        count: Box::new(removed),
    })
}

/// A printed mana count: X is the ability's bound count; without one it
/// rejects by name.
fn bound_count(amount: &ast::Amount, x: Option<&Amount>) -> Result<Amount, Failure> {
    match (amount, x) {
        (ast::Amount::X(_), Some(x)) => Ok(x.clone()),
        (ast::Amount::X(_), None) => Err(unsupported("effects.steps", "mana:x_amount")),
        (amount, _) => Ok(Amount::Fixed {
            value: fixed_positive_amount(amount)?,
        }),
    }
}

/// CR 106.1a, 106.7: the complete production of the ability's one AddMana
/// step. A choice lists distinct fixed bundles. A "could produce" over anything but one land
/// controlled by "you" or "an opponent" rejects.
/// `x` is the amount the ability binds to X, read by a combination's count.
fn production(mana: &ast::ManaProduction, x: Option<&Amount>) -> Result<ManaProduction, Failure> {
    use ast::ManaProduction as M;
    let unsupported_production = || unsupported("mana", "unsupported complete mana production");
    let one = |amount: &ast::Amount| fixed_count(amount) == Some(1);
    Ok(match mana {
        M::Fixed(fixed) if !fixed.symbols.is_empty() => ManaProduction::Fixed {
            symbols: mana_symbols(&fixed.symbols)?,
        },
        M::EachColorAmong(each) => ManaProduction::EachColorAmong {
            set: crate::operands::lower_board_set(&each.among, kir::Context::Activated, false)?,
        },
        M::ScaledSymbol(scaled) => {
            let count =
                source_counter_amount(&scaled.amount, &PlayerExpr::you(kir::Context::Activated))?;
            ManaProduction::Repeated {
                symbols: vec![mana_symbol(&scaled.symbol)?],
                count: Box::new(count),
            }
        }
        M::AnyColor(any) if one(&any.amount) => ManaProduction::AnyColor,
        M::ChosenColor(chosen)
            if one(&chosen.amount)
                && chosen.choice.which == ast::ObjectFilterChosenColorWhich::Chosen =>
        {
            ManaProduction::SourceChosenColor
        }
        M::CommanderColor(commander)
            if one(&commander.amount) && matches!(*commander.whose, ast::PlayerRef::You(_)) =>
        {
            ManaProduction::CommanderColor
        }
        // CR 106.1a, 607.2d: "Add {G} or one mana of the chosen color".
        M::Choice(choice)
            if choice
                .options
                .iter()
                .any(|option| matches!(option, M::ChosenColor(_))) =>
        {
            let mut colors = vec![];
            let mut chosen = 0;
            for option in &choice.options {
                match production(option, None)? {
                    ManaProduction::Fixed { symbols } if symbols.len() == 1 => {
                        if colors.contains(&symbols[0]) || symbols[0] == Color::C {
                            return Err(unsupported_production());
                        }
                        colors.push(symbols[0]);
                    }
                    ManaProduction::SourceChosenColor => chosen += 1,
                    _ => return Err(unsupported_production()),
                }
            }
            if chosen != 1 || colors.is_empty() {
                return Err(unsupported_production());
            }
            ManaProduction::Choose {
                colors,
                amount: Box::new(Amount::fixed(1)),
                source_chosen: true,
            }
        }
        M::Choice(choice) => {
            let mut bundles = vec![];
            for option in &choice.options {
                let M::Fixed(fixed) = option else {
                    return Err(unsupported_production());
                };
                let mut symbols = mana_symbols(&fixed.symbols)?;
                symbols.sort();
                if symbols.is_empty() || symbols.len() > 5 || bundles.contains(&symbols) {
                    return Err(unsupported_production());
                }
                bundles.push(symbols);
            }
            if bundles.len() < 2 || bundles.len() > 128 {
                return Err(unsupported_production());
            }
            if bundles.iter().all(|bundle| bundle.len() == 1) {
                ManaProduction::Choose {
                    colors: bundles.into_iter().map(|bundle| bundle[0]).collect(),
                    amount: Box::new(Amount::fixed(1)),
                    source_chosen: false,
                }
            } else {
                ManaProduction::Bundles { options: bundles }
            }
        }
        // CR 106.1a, 605.3b, 608.2h: the count is read and the split among
        // the listed colors chosen as the ability resolves. X is the
        // ability's bound count; without one it rejects by name.
        M::Combination(combination) => ManaProduction::Combination {
            colors: combination_colors(&combination.options)?,
            count: Box::new(bound_count(&combination.amount, x)?),
        },
        M::AnyOneColor(any) => ManaProduction::Choose {
            colors: ALL_COLORS.to_vec(),
            amount: Box::new(bound_count(&any.amount, x)?),
            source_chosen: false,
        },
        M::What(what)
            if what.mana == ast::ManaProductionWhatMana::CouldProduce && one(&what.amount) =>
        {
            // One land controlled by "you" or "an opponent", nothing else printed.
            let control = match &*what.what {
                ast::ObjectRef::Filter(lands)
                    if matches!(
                        &**lands,
                        ast::ObjectRefFilter {
                            filter,
                            count,
                            up_to: None,
                            group_constraints: None,
                            random: None,
                        } if one(count)
                            && present_fields(filter) == ["types", "control"]
                            && strings(&filter.types) == ["land"]
                    ) =>
                {
                    lands.filter.control
                }
                _ => None,
            };
            let controller = match control {
                Some(ast::ObjectFilterControl::You) => ManaLandController::You,
                Some(ast::ObjectFilterControl::Opponent) => ManaLandController::Opponents,
                _ => return Err(unsupported("mana", "could-produce source set")),
            };
            ManaProduction::LandsCouldProduce {
                controller,
                colors_only: what.color_only,
            }
        }
        _ => return Err(unsupported_production()),
    })
}

/// The distinct colors "in any combination of" names, in color order.
fn combination_colors(
    options: &ast::ManaProductionCombinationOptions,
) -> Result<Vec<Color>, Failure> {
    let colors = match options {
        ast::ManaProductionCombinationOptions::Colors => ALL_COLORS.to_vec(),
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
    Ok(match &*added.mana {
        M::Fixed(fixed) if repeated && !fixed.symbols.is_empty() => ManaProduction::Repeated {
            symbols: mana_symbols(&fixed.symbols)?,
            count: Box::new(count(&one)?),
        },
        M::ScaledSymbol(scaled) => ManaProduction::Repeated {
            symbols: vec![mana_symbol(&scaled.symbol)?],
            count: Box::new(count(&scaled.amount)?),
        },
        M::Choice(choice) if repeated => ManaProduction::Combination {
            colors: split_colors(
                choice
                    .options
                    .iter()
                    .map(|option| match option {
                        M::Fixed(fixed) if fixed.symbols.len() == 1 => {
                            mana_symbol(&fixed.symbols[0])
                        }
                        _ => Err(unsupported("mana", "repeated mana choice")),
                    })
                    .collect::<Result<_, _>>()?,
            )?,
            count: Box::new(count(&one)?),
        },
        M::AnyColor(any) if repeated || fixed_count(&any.amount).is_none() => {
            ManaProduction::Combination {
                colors: ALL_COLORS.to_vec(),
                count: Box::new(count(&any.amount)?),
            }
        }
        M::Combination(combination) => ManaProduction::Combination {
            colors: combination_colors(&combination.options)?,
            count: Box::new(count(&combination.amount)?),
        },
        M::AnyOneColor(any) => ManaProduction::Choose {
            colors: ALL_COLORS.to_vec(),
            amount: Box::new(count(&any.amount)?),
            source_chosen: false,
        },
        mana if !repeated => production(mana, None)?,
        _ => return Err(unsupported("mana", "repeated mana requires a fixed bundle")),
    })
}

/// CR 605.1a, 605.3b: an instruction after the AddMana step. The admitted
/// rows read only the ability's source and controller: "[this] deals N
/// damage to you" (CR 120.3a) and "you gain N life" (CR 119.3).
fn rider(effect: &ast::Effect) -> Result<kir::Node, Failure> {
    let controller = || kir::Ref::controller(Context::Activated);
    let node = match effect {
        ast::Effect::Damage(_) | ast::Effect::Variant99(_) => {
            if let ast::Effect::Damage(damage) = effect
                && let ast::EffectDamage {
                    optional: None,
                    decided_by: None,
                    starting_with: None,
                    for_each: None,
                    for_each_beyond: None,
                    for_each_vote: None,
                    duration: None,
                    source,
                    amount,
                    to,
                    unpreventable: None,
                    excess_to: None,
                    excess_condition: None,
                } = damage.as_ref()
                && match source.as_ref() {
                    ast::ObjectRef::This(_) => crate::references::names_source(source),
                    ast::ObjectRef::SelfObject(_) => !crate::references::in_quoted(),
                    _ => false,
                }
                && matches!(to.as_ref(), ast::DamageTarget::Player(to) if matches!(to.r#ref.as_ref(), ast::PlayerRef::You(_)))
            {
                return Ok(kir::Node::Do(Verb::damage(
                    kir::Ref::Source,
                    kir::DamageTo::Ref { who: controller() },
                    Amount::Fixed {
                        value: fixed_positive_amount(amount)?,
                    },
                )));
            }
            let ast::Effect::Variant99(life) = effect else {
                return Err(unsupported("mana", "unsupported mana ability rider"));
            };
            let ast::EffectVariant99 {
                optional: None,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
                effect: ast::ReplacementEventVariant4Event::GainLife,
                who,
                amount,
            } = life.as_ref()
            else {
                return Err(unsupported("mana", "unsupported mana ability rider"));
            };
            if !matches!(who.as_ref(), ast::PlayerRef::You(_)) {
                return Err(unsupported("mana", "unsupported mana ability rider"));
            }
            kir::Node::Do(Verb::GainLife {
                player: PlayerExpr::you(Context::Activated),
                amount: kir::Amount::Fixed {
                    value: fixed_positive_amount(amount)?,
                },
            })
        }
        _ => return Err(unsupported("mana", "unsupported mana ability rider")),
    };
    kir::mana_rider(&node).map_err(|e| unsupported("mana", format!("mana ability rider: {e}")))?;
    Ok(node)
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
    let permit = match restriction {
        None if riders.is_none() => return Ok(None),
        None => vec![
            ManaSpendPermit::Spell {
                filter: Pred::default(),
            },
            ManaSpendPermit::Activation {
                source: Pred::default(),
                battlefield: false,
            },
            ManaSpendPermit::Resolution {},
        ],
        Some(restriction)
            if restriction.restriction == ast::ManaSpendingRestrictionRestriction::Only =>
        {
            restriction
                .uses
                .iter()
                .map(spend_purchase)
                .collect::<Result<_, _>>()?
        }
        Some(_) => return Err(unsupported("mana", "unsupported spend restriction")),
    };
    let on_spend = match riders {
        None => None,
        Some([ast::ManaSpendingRider::Effect(rider)])
            if rider.mana == ast::ManaSpendingRiderEffectMana::That
                && cannot_counter_purchased_spell(&rider.effects) =>
        {
            let [purchase] = rider.spent_on.as_slice() else {
                return Err(unsupported("mana", "unsupported spend-time rider"));
            };
            let ManaSpendPermit::Spell { filter } = spend_purchase(purchase)? else {
                return Err(unsupported("mana", "unsupported spend-time rider"));
            };
            Some(ManaSpendEffect::CannotBeCountered { spell: filter })
        }
        Some([ast::ManaSpendingRider::Entry(rider)]) => Some(entry_counters_rider(rider)?),
        Some([ast::ManaSpendingRider::DelayedTrigger(_)]) => Some(ManaSpendEffect::Trigger {
            ability: trigger
                .ok_or_else(|| unsupported("mana", "mana-spent trigger outside a mana ability"))?,
            origin: None,
        }),
        Some(_) => return Err(unsupported("mana", "unsupported spend-time rider")),
    };
    let rule = ManaUnitRule::new(permit, on_spend);
    if !rule.valid_production() {
        return Err(unsupported("mana", "unsupported spend predicate"));
    }
    Ok(Some(rule))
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
    let spell = match your_commander(purchase, kir::Context::Spell) {
        Some(commander) => commander,
        None => match spend_purchase(purchase)? {
            ManaSpendPermit::Spell { filter } => filter,
            _ => return Err(reject()),
        },
    };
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

fn spend_purchase(purchase: &ast::ManaSpendingUse) -> Result<ManaSpendPermit, Failure> {
    use ast::{ManaSpendingUse, ObjectFilterCls};
    match purchase {
        ManaSpendingUse::Cast(cast)
            if cast.from.is_none()
                && matches!(cast.filter.cls, None | Some(ObjectFilterCls::Spell)) =>
        {
            let mut filter = cast.filter.as_ref().clone();
            filter.cls = None;
            Ok(ManaSpendPermit::Spell {
                filter: spend_filter(filter, kir::Context::Spell)?,
            })
        }
        ManaSpendingUse::Activate(activate) if activate.ability_keyword.is_none() => {
            let Some(source) = activate.source.as_deref() else {
                return Ok(ManaSpendPermit::Activation {
                    source: Pred::default(),
                    battlefield: false,
                });
            };
            let mut source = source.clone();
            let battlefield = match source.cls.take() {
                // CR 109.2: a bare type or subtype denotes a permanent.
                None | Some(ObjectFilterCls::Permanent) => true,
                // CR 113.7: a source of an ability can be in any zone.
                Some(ObjectFilterCls::Source) => false,
                _ => return Err(unsupported("mana", "unsupported spend source class")),
            };
            Ok(ManaSpendPermit::Activation {
                source: spend_filter(source, kir::Context::Activated)?,
                battlefield,
            })
        }
        // CR 107.3: costs that contain {X}; {C} costs stay refused.
        ManaSpendingUse::PayCostContaining(cost)
            if matches!(cost.symbol, ast::ManaSpendingUsePayCostContainingSymbol::X) =>
        {
            Ok(ManaSpendPermit::CostContainsX {})
        }
        _ => Err(unsupported("mana", "unsupported spend purchase")),
    }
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

/// One printed production, its unit rule and whether it is kept until end
/// of turn.
pub(super) type ManaOutput = (ManaProduction, Option<ManaUnitRule>, bool);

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
) -> Result<ManaOutput, Failure> {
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
) -> Result<ManaOutput, Failure> {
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
) -> Result<ManaOutput, Failure> {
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
    let kept = match added.kept_until.as_deref().map(|kept| kept.duration) {
        None => false,
        Some(Kept::EndOfTurn) => true,
        // "Until end of combat, you don't lose this mana as steps end."
        Some(Kept::EndOfCombat) => {
            return Err(unsupported(
                "mana",
                "verb:add-mana:kept-until-end-of-combat",
            ));
        }
    };
    let production = production()?;
    let rule = lower_spend_rule(
        added.restriction.as_deref(),
        added.riders.as_deref(),
        trigger,
    )?;
    Ok((production, rule, kept))
}

pub(crate) fn lower_mana_ability(
    costs: &[ast::Cost],
    effects: &[ast::Sentence],
    restriction: Option<ManaActivationRestriction>,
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
    let chose_color = matches!(steps.peek(), Some(choice @ ast::Effect::Color(color))
        if choice.first_unread_field(&["category", "who"]).is_none()
            && matches!(*color.who, ast::PlayerRef::You(_)));
    if chose_color {
        steps.next();
    }
    // CR 608.2c: the mana is added first, then the riders in printed order.
    let Some(add @ ast::Effect::AddMana(added)) = steps.next() else {
        return Err(unsupported("mana", "extra mana steps"));
    };
    let choice = if chose_color {
        use ast::ObjectFilterChosenColorWhich::Chosen;
        match &*added.mana {
            ast::ManaProduction::ChosenColor(chosen)
                if added.for_each.is_none()
                    && chosen.choice.which == Chosen
                    && matches!(&*chosen.amount, ast::Amount::Devotion(devotion)
                        if matches!(*devotion.who, ast::PlayerRef::You(_))
                            && matches!(&*devotion.colors,
                                ast::AmountDevotionColors::Choice(colors) if colors.which == Chosen))
                    && effects.len() == 2
                    && effects.iter().all(|sentence| sentence.steps.len() == 1) =>
            {
                Some(ManaProduction::ChooseDevotion {})
            }
            _ => return Err(unsupported("mana", "chosen color devotion")),
        }
    } else {
        None
    };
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
    let riders = steps
        .map(|step| {
            if matches!(step, ast::Effect::AddMana(_)) {
                Err(unsupported("mana", "extra mana steps"))
            } else {
                rider(step)
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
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
    let sacrifices = costs.has_source_object_cost(ChosenCostAction::Sacrifice);
    let (production, spend_restriction, kept) = if let Some(output) = ordinary_output {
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
        let production = paid_counter_production(&added.mana, removal)?;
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
    if kept {
        return Err(unsupported("mana", "mana-ability:kept-until"));
    }
    let ability = ManaAbility {
        restriction,
        condition: None,
        costs,
        hybrid_mana,
        production,
        spend_restriction,
        riders,
        source_block: source_block(block)?,
    };
    // The printed restriction is currently lowered only with a fixed
    // counter payment without a tap symbol.
    if !kir::immediate_mana_payment_supported(&ability)
        || ability.restriction.is_some()
            && (ability.costs.taps_source() || ability.costs.removed_counters().is_none())
    {
        return Err(unsupported("mana", "unsupported mana cost/restriction"));
    }
    if sacrifices && !ability.riders.is_empty() {
        return Err(unsupported("mana", "rider on a sacrificed mana source"));
    }
    Ok(Some(ability))
}
