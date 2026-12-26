//! CR 602.2b, 605.3: the terms an activation can pay.
use super::{Act, CostCardZone, CostN, CostNumber, CostTerm, On, Terms, Things, split_source};
use crate::kir::{Acting, Atom, CounterKind, CounterPick, PlayerCounterKind, Ref};
use crate::{FunctioningZone, Quantity};

/// The most terms one payment orders (CR 601.2h).
const MOST_TERMS: usize = 7;

/// Every cost of an activation is payable unless the engine lacks a way to
/// pay it; each refusal says which. `immediate` is a mana ability (CR 605.3b).
pub(super) fn valid_terms<A: CostNumber>(
    terms: &Terms<A>,
    mana: bool,
    zone: FunctioningZone,
    immediate: bool,
) -> bool {
    terms.len() <= MOST_TERMS
        && terms.competing_counter_cost().is_none()
        && apart(terms, immediate)
        && terms
            .iter()
            .all(|term| payable(term, terms, mana, zone, immediate))
        && leaves_source(terms, zone, immediate)
}

/// CR 601.2h: the terms that can stand beside each other. A second number of
/// one kind has no place to be locked in, and the choice of one permanent's
/// counters none beside chosen things.
fn apart<A: CostNumber>(terms: &Terms<A>, immediate: bool) -> bool {
    // CR 118.10: several chosen things, each of a stated number.
    let several = |cost: &Things| {
        !immediate && !cost.random && cost.count().is_some() && cost.together.is_none()
    };
    let same = |one: &CostTerm<A>, other: &CostTerm<A>| match (one, other) {
        (CostTerm::Things(one), CostTerm::Things(other)) => !several(one) || !several(other),
        (CostTerm::Things(_), other) | (other, CostTerm::Things(_)) => {
            other.counters_on_chosen().is_some()
        }
        (
            CostTerm::Counters { put, on, .. },
            CostTerm::Counters {
                put: other,
                on: its,
                ..
            },
        ) => {
            let chosen = |on: &On| !matches!(on, On::The(_));
            chosen(on) == chosen(its) && (put == other || chosen(on))
        }
        (one, other) => std::mem::discriminant(one) == std::mem::discriminant(other),
    };
    (terms.iter().enumerate()).all(|(at, term)| !terms[..at].iter().any(|prior| same(prior, term)))
}

fn payable<A: CostNumber>(
    term: &CostTerm<A>,
    terms: &Terms<A>,
    mana: bool,
    zone: FunctioningZone,
    immediate: bool,
) -> bool {
    let battlefield = zone == FunctioningZone::Battlefield;
    let alone = terms.len() == 1 && !mana;
    let positive = |n: &CostN<A>| n.fixed().is_some_and(Quantity::is_positive);
    match term {
        CostTerm::Tap => battlefield,
        CostTerm::RevealChoice { .. } => battlefield && !immediate && alone,
        CostTerm::The { act, what } => {
            // CR 201.5a: "sacrifice [the Equipment that granted this]".
            (*what == Ref::Source || *what == Ref::Grantor && !immediate)
                && match act {
                    // CR 602.2a, 701.20a: a hand card reveals itself.
                    Act::Discard | Act::Reveal => zone == FunctioningZone::Hand,
                    Act::Exile => battlefield || zone == FunctioningZone::Graveyard,
                    Act::Sacrifice | Act::Return | Act::Exert | Act::Unattach | Act::Untap => {
                        battlefield
                    }
                    // {T} taps the source.
                    Act::Tap => battlefield && *what == Ref::Grantor,
                    Act::Behold => false,
                }
        }
        // CR 605.1a: no mana ability moves a card out of a library.
        CostTerm::Top { n, .. } => !immediate && positive(n),
        CostTerm::Things(cost) => {
            // CR 601.2b, 602.2b: only an activation announces X.
            let counted = match immediate {
                // A mana ability's record compares nothing but the source.
                true => {
                    cost.valid()
                        && !cost.random
                        && !(cost.any_of.iter()).any(|part| part.kind().has(&Atom::compares))
                }
                false => cost.valid_counting_x() && !cost.picked_count() || cost.valid_compared(),
            };
            (counted || cost.valid_taking_all() && battlefield)
                && (cost.act != Act::Tap || cost.total().is_none() || cost.excludes_source())
                // CR 702.167a: craft alone takes from both zones at once.
                && (!cost.only_from(CostCardZone::BattlefieldOrGraveyard)
                    || mana && terms.source_act(Act::Exile))
                && match zone {
                    FunctioningZone::Battlefield | FunctioningZone::Graveyard => true,
                    // CR 602.2b, 601.2h: a hand source pays with permanents
                    // (CR 702.49a).
                    FunctioningZone::Hand => {
                        cost.act != Act::Exile && cost.only_from(CostCardZone::Battlefield)
                    }
                    _ => false,
                }
        }
        CostTerm::Player { kind, n } => {
            *kind == PlayerCounterKind::Energy
                && match immediate {
                    false => {
                        (battlefield || zone == FunctioningZone::Graveyard)
                            && (positive(n) || matches!(n, CostN::X))
                    }
                    true => {
                        battlefield
                            && positive(n)
                            && terms.taps_source()
                            && (terms.iter())
                                .all(|term| matches!(term, CostTerm::Tap | CostTerm::Player { .. }))
                    }
                }
        }
        CostTerm::Life(n) => {
            matches!(n, CostN::Is(life) if life.admitted() && (!immediate || life.known().is_some()))
        }
        CostTerm::Loyalty { up, n } => {
            battlefield
                && !immediate
                && alone
                && (!up && matches!(n, CostN::X) || n.fixed().is_some_and(|n| !n.is_negative()))
        }
        CostTerm::Counters {
            put,
            on: On::The(what),
            kind,
            n,
        } => {
            battlefield
                && *what == Ref::Source
                && kind.named().is_some_and(CounterKind::valid)
                && match n {
                    CostN::Is(_) => positive(n) && !(*put && immediate),
                    // CR 601.2b, 601.2g-h: a mana ability's announced count
                    // is paid beside the source's tap or a mana cost.
                    CostN::X | CostN::Any => {
                        !put && (!immediate
                            || terms.len() + usize::from(mana) == 2
                                && (terms.taps_source() || mana))
                    }
                    CostN::All => !put && !immediate,
                    CostN::UpTo(_) => false,
                }
        }
        CostTerm::Counters {
            put,
            on: on @ (On::One(filter) | On::Among(filter)),
            kind,
            n,
        } => {
            let among = matches!(on, On::Among(_));
            battlefield
                && !immediate
                && Acting::Payment { battlefield: true }.reads(&split_source(filter).1)
                && match kind {
                    CounterPick::Named(kind) => kind.valid(),
                    CounterPick::Any => !put,
                    CounterPick::Chosen { .. } | CounterPick::Each => false,
                }
                && !(*put && among)
                && (positive(n) || among && matches!(n, CostN::X))
        }
    }
}

/// CR 601.2h, 701.21a: a source that pays with itself is paid once, so what
/// is chosen beside it is something else ([`Terms::apart_from_source`]), and
/// what "all" takes can't depend on when the source goes.
fn leaves_source<A: CostNumber>(terms: &Terms<A>, zone: FunctioningZone, immediate: bool) -> bool {
    terms.all_things().all(|cost| {
        !(terms.source_acts()).any(|act| cost.all_disturbed_by(act))
            && !(terms.moves_source()
                && cost.empties(zone)
                && (immediate || !cost.excludes_source()))
    })
}
