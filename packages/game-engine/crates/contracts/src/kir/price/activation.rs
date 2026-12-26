//! CR 602.2b, 605.3: the terms an activation can pay.
use super::{Act, CostCardZone, CostN, CostNumber, CostTerm, On, Terms, split_source};
use crate::kir::{Acting, CounterKind, CounterPick, PlayerCounterKind, Ref};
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
    let mut seen = [false; 10];
    for (at, term) in terms.iter().enumerate() {
        let (slot, valid) = match term {
            CostTerm::Tap => (0, battlefield),
            CostTerm::RevealChoice { .. } => (9, battlefield && !immediate && alone),
            CostTerm::The { act, what } => (
                1,
                // CR 201.5a: "unattach [the Equipment that granted this]".
                (*what == Ref::Source
                    || *what == Ref::Grantor && *act == Act::Unattach && !immediate)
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
                        Act::Sacrifice | Act::Return | Act::Exert | Act::Unattach | Act::Untap => {
                            battlefield
                        }
                        Act::Behold | Act::Tap => false,
                    },
            ),
            // CR 605.1a: no mana ability moves a card out of a library.
            CostTerm::Top { n, .. } => (8, !immediate && positive(n)),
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
                    && (positive(n) || !immediate && matches!(n, CostN::X))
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
            CostTerm::Loyalty { up, n } => (
                5,
                battlefield
                    && !immediate
                    && alone
                    && (!up && matches!(n, CostN::X)
                        || n.fixed().is_some_and(|n| !n.is_negative())),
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
                    && kind.named().is_some_and(CounterKind::valid)
                    && match n {
                        CostN::Is(_) => positive(n) && !(*put && immediate),
                        // CR 601.2b, 601.2g-h: an announced count is paid
                        // beside the source's tap or a mana cost.
                        CostN::X | CostN::Any => {
                            !put && (!immediate
                                || terms.len() + usize::from(mana) == 2
                                    && (terms.taps_source() || mana))
                        }
                        CostN::All => !put && !immediate,
                        CostN::UpTo(_) => false,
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
                    && Acting::Payment { battlefield: true }.reads(&split_source(filter).1)
                    && match kind {
                        CounterPick::Named(kind) => kind.valid() && positive(n),
                        CounterPick::Any => !put && n.fixed() == Some(&Quantity::from(1)),
                        CounterPick::Chosen { .. } | CounterPick::Each => false,
                    },
            ),
        };
        // CR 118.10: several chosen things, each of a stated number.
        let several = |cost: &super::Things| {
            !immediate && !cost.random && cost.count().is_some() && cost.together.is_none()
        };
        let again =
            seen[slot] && !(slot == 2 && terms.iter().all(|t| t.things().is_none_or(several)));
        seen[slot] = true;
        if !valid || again {
            return false;
        }
    }
    let takes_source = terms.source_act(Act::Sacrifice);
    let mut chosen = terms.all_things();
    chosen.all(|cost| {
        // CR 601.2h: the source's own departure can't also be one of "all".
        !terms.source_acts().any(|act| cost.all_disturbed_by(act))
    // CR 601.2h, 701.21a: the source is sacrificed once, so a chosen
    // sacrifice beside its own takes only other permanents.
            && !(cost.act == Act::Sacrifice
                && takes_source
                && (immediate || !cost.excludes_source()))
    })
}
