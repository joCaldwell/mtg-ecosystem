//! Limits that other cost terms still due put on a payment plan.
use crate::mana_advice::{Work, object_rows};
use crate::query::production::{tap_stable, taps_keep};
use mtg_contracts::kir::Pred;
use mtg_contracts::{Act, Catalog, CostCardZone, CostTerm, On, Things};
use mtg_view::{PermittedView, VisibleAbility, VisibleObject, VisibleStackEntry, Zone};
use std::collections::BTreeMap;

/// Which sources a plan may use while other terms of the same cost are
/// still to pay. CR 601.2g-h: the mana window comes before them, so a plan
/// must leave each one payable. The strictest answer wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Limit {
    /// No mana source can spend what the other terms need.
    Free,
    /// As `Free`; a picked source may have spent the player's counters.
    Counters,
    /// Only sources that keep every permanent, and never the source of the
    /// ability being activated: no life total or counter changes what is owed.
    Permanents,
    /// As `Permanents`, and only sources that keep every life total. The last pass may still take
    /// counters from one: `cost_limit` then refuses every other term that
    /// could need them.
    Plain,
    /// As `Permanents`, and what is owed is chosen by its power or toughness,
    /// which nothing that reads what is tapped, or a life total, may change.
    Sized,
    /// No plan: the seat pays by hand.
    Refuse,
}

/// The strictest limit among cost terms still to pay, for a pass that may
/// remove `counters` from its sources. Those that tap chosen permanents join
/// `taps`; beside a {T}, each means another permanent than the source.
fn cost_limit<'t, A: 't>(
    terms: impl IntoIterator<Item = &'t CostTerm<A>>,
    counters: bool,
    taps: &mut Vec<Things>,
    work: &mut Work,
) -> Option<Limit> {
    let chosen = |filter: &Pred| match taps_keep(filter) {
        _ if tap_stable(filter, true) => Limit::Permanents,
        _ if tap_stable(filter, counters) => Limit::Plain,
        Some(reads_pt) if !counters => {
            if reads_pt {
                Limit::Sized
            } else {
                Limit::Plain
            }
        }
        _ => Limit::Refuse,
    };
    let mut limit = Limit::Free;
    let (before, mut taps_source) = (taps.len(), false);
    for term in terms {
        work.charge(1)?;
        taps_source |= matches!(term, CostTerm::Tap);
        limit = limit.max(match term {
            CostTerm::Player { .. } => Limit::Counters,
            CostTerm::Tap => Limit::Permanents,
            CostTerm::Life(_)
            | CostTerm::Counters { on: On::The(_), .. }
            | CostTerm::Top { .. }
            | CostTerm::Loyalty { .. }
            | CostTerm::RevealChoice { .. } => Limit::Plain,
            // The one counter that pays it might be the one a source removes.
            CostTerm::Counters { put: false, .. } if counters => Limit::Refuse,
            CostTerm::Counters {
                on: On::One(filter) | On::Among(filter),
                ..
            } => chosen(filter),
            CostTerm::The { act, .. } => match act {
                Act::Discard | Act::Reveal => Limit::Free,
                Act::Sacrifice => Limit::Permanents,
                // A source that is tapped for mana can then pay its {Q}.
                _ => Limit::Plain,
            },
            // CR 601.2h: "all" takes what is left, so no source is needed.
            CostTerm::Things(cost) if cost.takes_all() => Limit::Free,
            CostTerm::Things(cost) => {
                if cost.act == Act::Tap {
                    // CR 702.122a: total power may move as sources tap.
                    if cost.together.is_some() {
                        return Some(Limit::Refuse);
                    }
                    taps.push(cost.clone());
                }
                let from = |part: &mtg_contracts::kir::Part| match part.zone {
                    CostCardZone::Graveyard | CostCardZone::AnyGraveyard | CostCardZone::Hand => {
                        Limit::Free
                    }
                    CostCardZone::Battlefield | CostCardZone::BattlefieldOrGraveyard => {
                        chosen(&part.filter)
                    }
                };
                cost.any_of.iter().map(from).max().unwrap_or(Limit::Refuse)
            }
        });
    }
    if taps_source {
        for cost in &mut taps[before..] {
            *cost = cost.clone().other_than_source();
        }
    }
    Some(limit)
}

/// What the stack entry a payment belongs to still has to pay.
pub(super) fn entry_limit(
    catalog: &Catalog,
    view: &PermittedView,
    objects: &BTreeMap<&String, (usize, &VisibleObject)>,
    entry: &VisibleStackEntry,
    counters: bool,
    taps: &mut Vec<Things>,
    work: &mut Work,
) -> Option<Limit> {
    let incomplete = |spell: bool| {
        view.stack
            .iter()
            .filter(|row| !row.cast_complete && (!spell || row.spell.is_some()))
            .count()
    };
    if entry.cast_complete {
        return (incomplete(false) == 0).then_some(Limit::Free);
    }
    if entry.controller != view.viewer || entry.triggered.is_some() {
        return None;
    }
    if let Some(ability) = &entry.ability {
        return (incomplete(false) == 1)
            .then(|| activation_limit(catalog, objects, ability, counters, taps, work))?;
    }
    if incomplete(true) != 1 {
        return None;
    }
    let (_, spell) = *objects.get(&entry.spell.as_ref()?.0)?;
    if spell.zone != Zone::Stack || spell.controller != view.viewer || spell.token.is_some() {
        return None;
    }
    // CR 107.4e-f: the payment's cost and life already hold what each
    // announced hybrid symbol asks for.
    cost_limit(entry.terms.as_deref()?, counters, taps, work)
}

/// CR 602.2b: a printed ability with no mode left to read; any
/// other activation needs manual control.
fn activation_limit(
    catalog: &Catalog,
    objects: &BTreeMap<&String, (usize, &VisibleObject)>,
    ability: &VisibleAbility,
    counters: bool,
    taps: &mut Vec<Things>,
    work: &mut Work,
) -> Option<Limit> {
    let index = ability.ability.printed_index()?;
    let (_, source) = *objects.get(&ability.source.current.as_ref()?.0)?;
    // CR 607.2a, 707.9a: a borrowed or copy-gained ability is printed on the
    // card the item names; one with two faces leaves the face unsaid.
    // CR 111.10: a predefined token's own ability is its row's.
    let abilities = if ability.oracle_id == source.values_oracle_id() {
        object_rows(catalog, source)?.activated()?
    } else {
        &catalog
            .definition_by_oracle_id(&ability.oracle_id)
            .filter(|card| card.back_face.is_none())?
            .activated
    };
    let activated = abilities.get(index as usize)?;
    work.charge(1)?;
    if activated.modal.is_some() {
        return None;
    }
    cost_limit(&activated.cost().terms, counters, taps, work)
}
