//! Public-view quote planning and departure stability checks.
use super::board::{
    ObjectRows, PlannedOutput, PossibleAbilityLoss, object_rows, planned_outputs,
    possible_ability_loss, printed_mana,
};
use super::planner::{Makes, Planner, Source};
use super::{
    FundingQuote, PlannedMana, Work, available_tap, condition_holds, controlled_permanent,
    granted_mana, spendable_pool, usable_printed,
};
use crate::query;
use crate::query::mana_steps::{holds_once_paid, step_effects, step_effects_if};
use mtg_contracts::kir::{Amount, Atom, Pred, Ref, SetExpr, ZoneExpr};
use mtg_contracts::{
    Act, CardKind, Catalog, Color, CostTerm, ManaAbility, ManaColors, Quantity, SourceMarks,
    StaticEffect, basic_land_color,
};
use mtg_view::{
    ManaAbilityIdentity, ManaEffect, ObjectHandle, PermittedView, VisibleEffectKind, VisibleObject,
    Zone,
};
use std::collections::{BTreeMap, BTreeSet};

/// CR 611.3b, 613.1: a public departure can end a continuous effect or change
/// its applicability. This planner prices departures on boards where it can
/// read the remaining objects' characteristics and abilities directly.
pub(super) fn stable_departures(catalog: &Catalog, view: &PermittedView) -> bool {
    !view
        .effects
        .iter()
        .any(|effect| effect.kind == VisibleEffectKind::Continuous)
        && view
            .objects
            .iter()
            .filter(|object| {
                object.zone == Zone::Battlefield && !object.phased_out && !object.face_down
            })
            .all(|object| {
                let keeps_stable = |ability: &mtg_contracts::StaticAbility| {
                    !matches!(
                        ability.effect,
                        StaticEffect::Continuous(_) | StaticEffect::DefinePowerToughness { .. }
                    )
                };
                object_rows(catalog, object)
                    .is_some_and(|rows| rows.possible().flat_map(|r| r.statics).all(keeps_stable))
            })
}

/// CR 602.2b: a tap symbol and the exact-source sacrifice are independent terms.
fn plain_source_sacrifice(ability: &ManaAbility) -> bool {
    ability.cost().terms.iter().all(|term| {
        matches!(
            term,
            CostTerm::Tap
                | CostTerm::The {
                    act: Act::Sacrifice,
                    ..
                }
        )
    }) && ability.cost().hybrid().is_empty()
        && ability.then.is_none()
        && ability.spend_restriction.is_none()
        && ability.production.instead.is_none()
        && (ability.production.options.iter().flatten())
            .all(|output| output.colors.listed().is_some() && output.amount.as_fixed().is_some())
}

/// Whether an ability yields the same mana after another object departs:
/// no condition, and no count or event read when it resolves. With
/// `counters`, also after a counter leaves another permanent. `uncounted`
/// says whether a departure may change a battlefield count that the caller
/// doesn't recount: of a filter, or of devotion (`None`).
pub(super) fn departure_stable(
    ability: &ManaAbility,
    counters: bool,
    uncounted: &impl Fn(Option<&Pred>) -> bool,
) -> bool {
    ability.condition.is_none()
        && ability.production.instead.is_none()
        && ability.production.options.iter().flatten().all(|output| {
            stable_colors(&output.colors, uncounted)
                && (output.amount.as_fixed().is_some()
                    || stable_count(&output.amount, counters, uncounted))
        })
}

fn stable_colors(colors: &ManaColors, uncounted: &impl Fn(Option<&Pred>) -> bool) -> bool {
    match colors {
        ManaColors::Listed { .. } | ManaColors::Commander {} | ManaColors::Chosen { .. } => true,
        // CR 106.7: an opponent's lands stay, and could produce the same as
        // long as no land that they may read departs.
        ManaColors::CouldProduce {
            lands: SetExpr::Matching { filter, .. },
            ..
        } => filter.0.iter().any(
            |atom| matches!(atom, Atom::ControlledBy { player } if player.is_opponents_of_you()),
        ) && !uncounted(Some(&Pred(vec![Atom::Type {
            kind: CardKind::Land,
        }]))),
        ManaColors::CouldProduce { .. } | ManaColors::Among { .. } | ManaColors::Produced {} => {
            false
        }
    }
}

/// A planner that recounts a battlefield set without the departed objects
/// still can't see a counter leave: CR 122.1a, such a set must not read
/// counters or power.
fn stable_count(
    count: &Amount,
    counters: bool,
    uncounted: &impl Fn(Option<&Pred>) -> bool,
) -> bool {
    match count {
        Amount::Count {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
        } => (!counters || query::production::tap_stable(filter, true)) && !uncounted(Some(filter)),
        Amount::CountersOn {
            on: SetExpr::One {
                object: Ref::Source,
            },
            ..
        } => true,
        Amount::Times { of, .. } => stable_count(of, counters, uncounted),
        Amount::Devotion { .. } => !uncounted(None),
        _ => false,
    }
}

/// Which sources a quote may give up.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Departures {
    None,
    /// Those that only the steps after their mana give up: a board whose
    /// departures can't all be priced.
    BySteps,
    Any,
}

pub(super) fn plan_quote(
    catalog: &Catalog,
    view: &PermittedView,
    exclude: Option<&ObjectHandle>,
    eligible: &[mtg_view::VisibleMana],
    quote: &FundingQuote<'_>,
    departures: Departures,
) -> Option<std::collections::VecDeque<PlannedMana>> {
    let FundingQuote {
        cost,
        reserved,
        reserved_energy,
    } = *quote;
    let mut energy = view
        .players
        .iter()
        .find(|p| p.player == view.viewer)?
        .counters
        .get(&mtg_contracts::kir::PlayerCounterKind::Energy)
        .cloned()
        .unwrap_or_default();
    if let Some(amount) = reserved_energy {
        if energy < *amount {
            return None;
        }
        energy.subtract(amount);
    }
    let pool = spendable_pool(view)?;
    let mut scoped_mana = BTreeMap::<Color, Quantity>::new();
    for unit in eligible {
        scoped_mana.entry(unit.color).or_default().add(&unit.amount);
    }
    let mut sources = vec![];
    let loss = possible_ability_loss(catalog, view);
    for (object_index, o) in view.objects.iter().enumerate() {
        quote_object_sources(
            catalog,
            view,
            exclude,
            reserved,
            departures,
            &loss,
            object_index,
            o,
            &mut sources,
        );
    }
    if departures != Departures::None && !sources.iter().any(|source| source.sacrifices) {
        return None;
    }
    let mut planner = Planner {
        energy,
        floating: vec![],
        catalog,
        view,
        reserved,
        exclude,
        sources,
        used: vec![false; view.objects.len()],
        converted: BTreeMap::new(),
        tapped: vec![false; view.objects.len()],
        departed: BTreeSet::new(),
        counters_removed: false,
        pool,
        scoped_mana,
        held: BTreeMap::new(),
        holds: false,
        held_back: false,
        keeps: false,
        plan: vec![],
        flows: vec![],
        taps: vec![],
        chosen: vec![],
        careful: false,
        by_class: false,
        shuns: |_| false,
        filters_first: false,
        feeds: false,
        targets: BTreeSet::new(),
        colorless_first: false,
        later: BTreeMap::new(),
    };
    planner
        .plan_cost(cost, &mut Work::default())?
        .then(|| planner.plan.into())
}

/// Adds printed, granted, and intrinsic mana sources for one permanent `o`.
fn quote_object_sources<'a>(
    catalog: &Catalog,
    view: &'a PermittedView,
    exclude: Option<&ObjectHandle>,
    reserved: &[&ObjectHandle],
    departures: Departures,
    loss: &PossibleAbilityLoss<'_>,
    object_index: usize,
    o: &'a VisibleObject,
    sources: &mut Vec<Source<'a>>,
) {
    // CR 602.5, 605.1a: the view proves each permanent's activation bans.
    // One that covers mana abilities forbids all of them, printed,
    // granted and intrinsic (CR 305.6) alike.
    if !controlled_permanent(view, o)
        || exclude == Some(&o.handle)
        || reserved.contains(&&o.handle)
        || (o.activation_bans.iter()).any(|ban| ban.abilities.covers(true))
    {
        return;
    }
    let rows = object_rows(catalog, o);
    if rows.is_none() && o.granted_abilities.is_empty() {
        return;
    }
    let d = rows.as_ref().and_then(ObjectRows::active);
    let (land, subtypes) = match (&o.characteristics, d) {
        (Some(c), _) => (c.has_type(CardKind::Land), c.subtypes.as_slice()),
        (None, Some(d)) => (
            d.characteristics.has_type(CardKind::Land),
            d.characteristics.subtypes.as_slice(),
        ),
        (None, None) => return,
    };
    // CR 119.4, 119.8: the life the viewer can pay. One who can't lose
    // life pays only 0, and the view proves that rule's absence.
    let life = view
        .players
        .iter()
        .find(|p| p.player == view.viewer)
        .filter(|p| !p.cant_lose_life)
        .map(|p| p.life.clone())
        .unwrap_or_default();
    let printed = printed_mana(o, rows.as_ref(), loss)
        .iter()
        .enumerate()
        .map(|(index, a)| {
            (
                ManaAbilityIdentity::Printed {
                    index: index as u32,
                },
                a,
            )
        });
    let granted = granted_mana(catalog, o)
        .map(|(id, a)| (ManaAbilityIdentity::Granted { grant: id.clone() }, a));
    for (identity, ability) in printed.chain(granted) {
        quote_ability_sources(
            catalog,
            view,
            departures,
            object_index,
            o,
            land,
            &life,
            identity,
            ability,
            sources,
        );
    }
    if land && d.is_some() && available_tap(o) && loss.intrinsic_is_proved(o) {
        for color in subtypes
            .iter()
            .filter_map(|subtype| basic_land_color(subtype))
        {
            sources.push(Source {
                object_index,
                energy: Quantity::zero(),
                from: SourceMarks::NONE,
                own: vec![],
                ability: Some(ManaAbilityIdentity::Intrinsic { color }),
                offer: None,
                scoped: false,
                payer: None,
                handle: &o.handle,
                amount: 1.into(),
                land,
                creature: None,
                taps: true,
                sacrifices: false,
                stable_after_departure: true,
                counts_departing: false,
                removes_counters: false,
                stable_after_counters: true,
                tap_other: None,
                helpers: vec![],
                makes: Makes::Fixed {
                    symbols: vec![color],
                },
                choose_bundle: false,
                colors: vec![color],
                flex: 1,
                cost: None,
                hybrid: vec![],
                harm: false,
                last: false,
                steps: false,
                converts: None,
            });
        }
    }
}

/// Adds planned `Source` rows for one printed or granted mana ability on `o`.
fn quote_ability_sources<'a>(
    catalog: &Catalog,
    view: &'a PermittedView,
    departures: Departures,
    object_index: usize,
    o: &'a VisibleObject,
    land: bool,
    life: &Quantity,
    identity: ManaAbilityIdentity,
    ability: &ManaAbility,
    sources: &mut Vec<Source<'a>>,
) {
    let sacrifices = ability.cost().terms.source_act(Act::Sacrifice);
    if sacrifices
        && !(departures == Departures::Any
            && matches!(identity, ManaAbilityIdentity::Printed { .. })
            && !o.face_down
            && plain_source_sacrifice(ability))
    {
        return;
    }
    if ability
        .spend_restriction
        .as_ref()
        .is_some_and(|rule| !rule.unlimited())
        || !usable_printed(ability, o, life)
        // CR 602.5b: the view says only whether the source's first
        // printed ability was used up.
        || (ability.limit.is_some()
            && !matches!(identity, ManaAbilityIdentity::Printed { index: 0 }))
        || !condition_holds(view, o, ability.condition.as_ref())
    {
        return;
    }
    let (then, _) = step_effects(ability.instructions());
    if then == mtg_view::ManaSteps::Unknown {
        return;
    }
    // With the counters it has now, whether its steps give the source up.
    let holds = |cond: &_| holds_once_paid(ability, cond, |kind| Some(o.counter_count(kind)));
    let (_, steps) = step_effects_if(ability.instructions(), &holds);
    let leaves = sacrifices || steps.iter().any(ManaEffect::takes_source);
    if leaves && departures == Departures::None {
        return;
    }
    // A departed object might enter another zone or cease to exist.
    // Preserve only conditions and production we can read without
    // guessing its destination or recalculating active abilities.
    let stable_after_departure = matches!(identity, ManaAbilityIdentity::Printed { .. })
        && departure_stable(ability, false, &|_| false);
    for output in planned_outputs(catalog, view, o, &ability.production) {
        let PlannedOutput {
            makes,
            amount,
            colors,
            bundle: choose_bundle,
        } = output;
        // CR 107.4e, 602.2b: each announcement fixes one cost; the
        // object is still used at most once.
        for (cost, hybrid) in
            mtg_contracts::mana_announcements(ability.cost().base(), ability.cost().hybrid())
        {
            sources.push(Source {
                object_index,
                energy: ability.cost().terms.energy().cloned().unwrap_or_default(),
                from: SourceMarks::NONE,
                own: vec![],
                ability: Some(identity.clone()),
                offer: None,
                scoped: false,
                payer: None,
                handle: &o.handle,
                amount: amount.clone(),
                land,
                creature: None,
                taps: ability.taps_source(),
                sacrifices: leaves,
                stable_after_departure,
                counts_departing: false,
                removes_counters: false,
                stable_after_counters: false,
                tap_other: ability.cost().terms.things().cloned(),
                helpers: vec![],
                makes: makes.clone(),
                choose_bundle,
                flex: colors.len(),
                colors: colors.clone(),
                cost,
                hybrid,
                harm: then == mtg_view::ManaSteps::Costly || ability.cost().terms.life().is_some(),
                last: false,
                steps: then == mtg_view::ManaSteps::Harmless,
                converts: (!ability.taps_source() && !leaves && ability.cost().terms.is_empty())
                    .then_some(1),
            });
        }
    }
}
