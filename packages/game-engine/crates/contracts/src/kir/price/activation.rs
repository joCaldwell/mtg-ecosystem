//! CR 602.2b, 605.3: the terms an activation can pay.
use super::{Act, CostCardZone, CostN, CostNumber, CostTerm, On, Terms};
use crate::kir::{PlayerCounterKind, Ref, cost_characteristic_predicate};
use crate::{FunctioningZone, Quantity};

/// A finite activation has at most one term for each payment slot.
/// CR 601.2h: a source and a selected cohort have separate subject slots.
/// `immediate` is a mana ability (CR 605.3b).
pub(super) fn valid_terms<A: CostNumber>(
    terms: &Terms<A>,
    mana: bool,
    zone: FunctioningZone,
    immediate: bool,
) -> bool {
    if terms.competing_counter_cost().is_some() {
        return false;
    }
    let battlefield = zone == FunctioningZone::Battlefield;
    let alone = terms.len() == 1 && !mana;
    let positive = |n: &CostN<A>| n.fixed().is_some_and(Quantity::is_positive);
    let mut seen = [false; 9];
    for (at, term) in terms.iter().enumerate() {
        let (slot, valid) = match term {
            CostTerm::Tap => (0, battlefield),
            CostTerm::The { act, what } => (
                1,
                *what == Ref::Source
                    && match act {
                        // CR 602.2a, 701.20a: a hand card reveals itself.
                        Act::Discard | Act::Reveal => zone == FunctioningZone::Hand,
                        Act::Exile if battlefield => {
                            at + 1 == terms.len()
                                && match &terms[..at] {
                                    [] | [CostTerm::Tap] => true,
                                    // CR 702.167a: craft.
                                    [CostTerm::Things(cost)] => {
                                        mana && cost.act == Act::Exile
                                            && cost.excludes_source()
                                            && cost.only_from(CostCardZone::BattlefieldOrGraveyard)
                                    }
                                    _ => false,
                                }
                        }
                        Act::Exile => zone == FunctioningZone::Graveyard,
                        Act::Sacrifice | Act::Return | Act::Exert | Act::Untap => battlefield,
                        Act::Behold | Act::Tap => false,
                    },
            ),
            // CR 605.1a: no mana ability moves a card out of a library.
            CostTerm::Mill(n) => (8, !immediate && positive(n)),
            // CR 602.2b, 601.2h: a hand or graveyard source pays with
            // permanents (CR 702.49a), and a graveyard one with any objects.
            CostTerm::Things(cost) => (
                2,
                // CR 601.2b, 602.2b: only an activation announces X.
                (if immediate {
                    cost.valid() && !cost.random || cost.valid_taking_all() && battlefield
                } else {
                    cost.valid_counting_x() && !cost.picked_count()
                        || cost.valid_taking_all() && battlefield
                }) && (cost.act != Act::Tap || cost.together.is_none() || cost.excludes_source())
                    && match zone {
                        FunctioningZone::Battlefield | FunctioningZone::Graveyard => true,
                        FunctioningZone::Hand => {
                            cost.act != Act::Exile && cost.only_from(CostCardZone::Battlefield)
                        }
                        _ => false,
                    },
            ),
            CostTerm::Player { kind, n } => (
                3,
                (battlefield || zone == FunctioningZone::Graveyard && !immediate && alone)
                    && *kind == PlayerCounterKind::Energy
                    && positive(n)
                    && (!immediate || terms.taps_source())
                    && terms.iter().all(|term| {
                        matches!(term, CostTerm::Tap | CostTerm::Player { .. })
                            || !immediate
                                && matches!(
                                    term,
                                    CostTerm::The {
                                        act: Act::Sacrifice,
                                        ..
                                    }
                                )
                    }),
            ),
            CostTerm::Life(n) => (
                4,
                matches!(n, CostN::Is(life) if life.admitted() && (!immediate || life.known().is_some())),
            ),
            CostTerm::Loyalty { n, .. } => (
                5,
                battlefield && !immediate && alone && n.fixed().is_some_and(|n| !n.is_negative()),
            ),
            CostTerm::Counters {
                put,
                on: On::The(what),
                kind,
                n,
            } => (
                if *put { 6 } else { 7 },
                battlefield
                    && *what == Ref::Source
                    && kind.as_ref().is_some_and(|kind| kind.admitted())
                    && match n {
                        CostN::Is(_) => positive(n) && !(*put && immediate),
                        // CR 601.2b, 601.2g-h: an announced count is paid
                        // beside the source's tap or a mana cost.
                        CostN::X | CostN::Any => {
                            !put && (!immediate
                                || terms.len() + usize::from(mana) == 2
                                    && (terms.taps_source() || mana))
                        }
                        CostN::UpTo(_) | CostN::All => false,
                    },
            ),
            CostTerm::Counters {
                put,
                on: On::One(filter),
                kind,
                n,
            } => (
                2,
                battlefield
                    && !immediate
                    && cost_characteristic_predicate(filter, true)
                    && match kind {
                        Some(kind) => kind.admitted() && positive(n),
                        None => !put && n.fixed() == Some(&Quantity::from(1)),
                    },
            ),
        };
        if !valid || std::mem::replace(&mut seen[slot], true) {
            return false;
        }
    }
    let Some(cost) = terms.things() else {
        return true;
    };
    // CR 601.2h: the source's own departure can't also be one of "all".
    if terms.source_acts().any(|act| cost.all_disturbed_by(act)) {
        return false;
    }
    // CR 601.2h, 701.21a: the source is sacrificed once, so a chosen
    // sacrifice beside its own takes only other permanents.
    !(cost.act == Act::Sacrifice
        && terms.source_act(Act::Sacrifice)
        && (immediate || !cost.excludes_source()))
}
