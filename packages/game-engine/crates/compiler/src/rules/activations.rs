//! Activated and mana abilities and their costs (CR 602, 605).
//!
//! CR 605.1a: a nonloyalty activated ability that could add mana as it
//! resolves is a mana ability if it needs no target and moves no cards to
//! or from a library. Its production, costs and limits lower here; what it does
//! after its mana lowers as any ability's steps do (`compose/mana_steps.rs`).
//! CR 106.1, 106.7, 118.3, 119.4.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Children: `production` (mana production lowering), `spend` (spend restrictions, riders, triggers).
use super::*;

mod production;
mod spend;

pub(crate) use production::mana_symbol;
pub(super) use production::{AddedMana, lower_mana_output, lower_resolving_mana_output};
use production::{chosen_color_production, own_number, paid_counter_production, production};
pub(super) use spend::{command_zone_cast_object, spend_purchases};
pub(crate) use spend::{lower_spend_rule, lower_spend_trigger};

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

/// CR 107.1c, 601.2b, 602.1a: the cost names the source and one counter kind.
/// A chosen count is announced at activation. Other variable forms and
/// counters distributed among several permanents are separate costs.
pub(crate) fn lower_remove_counter_cost(
    cost: &ast::CostRemoveCounters,
) -> Result<kir::CostTerm, Failure> {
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
    let count = match &**count {
        ast::CostRemoveCountersCount::Amount(count) => Some(&**count),
        ast::CostRemoveCountersCount::All => None,
    };
    let amount =
        match count {
            None => kir::CostN::All,
            Some(ast::Amount::Chosen(chosen)) if chosen.maximum.is_some() => {
                return Err(operand("amount", "chosen_counter_removal_maximum"));
            }
            // CR 107.1c: "any number of", none too, or "one or more".
            Some(ast::Amount::Chosen(chosen)) if chosen.minimum == 0 => kir::CostN::X,
            Some(ast::Amount::Chosen(chosen)) if chosen.minimum == 1 => kir::CostN::Any,
            Some(ast::Amount::Chosen(_)) => {
                return Err(operand("amount", "chosen_counter_removal_minimum"));
            }
            Some(ast::Amount::X(_)) => kir::CostN::X,
            Some(count) => kir::CostN::of(i64::from(fixed_count(count).ok_or_else(|| {
                unsupported("cost", "source counter removal of a variable count")
            })?)),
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
        return Ok(kir::CostTerm::Counters {
            put: false,
            on: kir::On::The(kir::Ref::Source),
            kind: Some(crate::operands::object_counter_kind(&counter.r#type)?),
            n: amount,
        });
    }
    Err(unsupported("cost", "unsupported source counter removal"))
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
        [sentence] => crate::operands::printed_x(sentence.bindings.as_deref().unwrap_or_default())?
            .map(own_number)
            .transpose()?,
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
        matches!(cost, ast::Cost::RemoveCounters(remove)
            if matches!(&*remove.count, ast::CostRemoveCountersCount::Amount(amount)
                if matches!(&**amount, ast::Amount::X(_) | ast::Amount::Chosen(_))))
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
            Some(&*more.mana)
        }
        _ => return Err(unsupported("mana", "extra mana steps")),
    };
    if steps.next().is_some() {
        return Err(unsupported("mana", "extra mana steps"));
    }
    let cost = crate::compose::costs::activation(costs)?;
    crate::compose::costs::printed_life(&cost)?;
    if cost.xs() > 0 {
        return Err(unsupported("cost", "mana ability with X"));
    }
    if cost
        .hybrid()
        .iter()
        .any(|h| h.colors.contains(&HybridPayment::PayTwoLife))
    {
        return Err(unsupported("cost", "mana ability with Phyrexian mana"));
    }
    let (production, spend_restriction, until) = match ordinary_output {
        Some(output) => output,
        None => chosen_counter_mana_output(
            &cost,
            add,
            added,
            additional,
            trigger,
            bound_x.is_some(),
            choice.is_some(),
        )?,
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
        price: cost.into(),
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

/// CR 601.2b, 601.2g-h, 602.2b: the removal is announced, then paid
/// beside the source's tap or a fixed mana cost.
fn chosen_counter_mana_output(
    cost: &Cost,
    add: &ast::Effect,
    added: &ast::EffectAddMana,
    additional: Option<&ast::ManaProduction>,
    trigger: Option<u32>,
    has_bound_x: bool,
    has_choice: bool,
) -> Result<AddedMana, Failure> {
    let Some((removed, _)) = cost.terms.picked_removal() else {
        return Err(unsupported(
            "cost",
            "missing chosen counter removal for immediate mana",
        ));
    };
    if has_bound_x
        || has_choice
        || cost.terms.len() + usize::from(cost.mana.is_some()) != 2
        || !(cost.terms.taps_source() || cost.mana.is_some())
        || !cost.hybrid().is_empty()
    {
        return Err(unsupported(
            "cost",
            "chosen counter removal for immediate mana",
        ));
    }
    let production = match additional {
        None => paid_counter_production(&added.mana, removed)?,
        Some(more) => {
            let outputs = [
                production(&added.mana, None)?,
                paid_counter_production(more, removed)?,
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
    )
}
