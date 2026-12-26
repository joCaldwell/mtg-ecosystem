//! Finite public-information planner for the v16 mana pool. No native state,
//! hidden hands, library order, receipts or query recovery data are consulted.
//!
//! Children: `board` (object text, ability loss, devotion and land productions),
//! `live` (advice for a committed live payment offer), `order` (plan ordering and
//! color-switch backtracking), `planner` (greedy mana-source planner and nested
//! cost funding), `quote` (public-view quote planning and departure stability).
use self::board::{
    AbilityRows, ObjectRows, PossibleAbilityLoss, active_production, chosen_color,
    definition_faces, devotion_of, no_mana_text, object_rows, possible_ability_loss,
};
use self::order::kept_for;
use self::planner::{Flow, Makes, Planner, Saved, Source, add_mana};
use self::quote::{Departures, departure_stable, plan_quote, stable_departures};
use crate::query;
use crate::query::mana_made::ManaMade;
use mtg_contracts::kir::{Amount, CounterPick, Past, PickedValue, Pred, Ref, SetExpr, ZoneExpr};
use mtg_contracts::{
    Act, CardKind, Catalog, Color, CostTerm, ManaAbility, ManaColors, ManaCost, ManaProduction, On,
    Quantity,
};
use mtg_view::{
    GrantedAbilityId, ManaAbilityIdentity, ObjectHandle, PermittedView, PlayerId, VisibleObject,
    Zone,
};
use std::collections::BTreeMap;

mod board;
mod live;
mod order;
mod planner;
mod quote;
#[cfg(feature = "testkit")]
pub use live::payment_advice_with_limit;
pub use live::{
    ActivationAdvice, PaymentAdvice, advice_around, payment_advice, starves_taps, surely_made,
};

#[derive(Default)]
struct Work {
    remaining: Option<usize>,
}

impl Work {
    fn charge(&mut self, steps: usize) -> Option<()> {
        if let Some(remaining) = &mut self.remaining {
            *remaining = remaining.checked_sub(steps)?;
        }
        Some(())
    }
}

/// CR 113.10a, 613.1f: look up a visible granted ability's KIR payload from
/// the public catalog using its grantor oracle ID and face.
pub fn granted_ability<'a>(
    catalog: &'a Catalog,
    granted: &'a mtg_view::VisibleGrantedAbility,
) -> Option<query::GrantedRef<'a>> {
    let oracle_id = granted.grantor_oracle_id.as_deref()?;
    let root = catalog.definition_by_oracle_id(oracle_id)?;
    let face = root.face(granted.grantor_face.into())?;
    query::granted_ability(face, &granted.id).ok()
}

/// CR 113.10a, 613.1f: each mana ability statics grant `o`, with its grant.
pub fn granted_mana<'a>(
    catalog: &'a Catalog,
    o: &'a VisibleObject,
) -> impl Iterator<Item = (&'a GrantedAbilityId, &'a ManaAbility)> {
    o.granted_abilities.iter().filter_map(|granted| {
        if granted.kind != mtg_view::GrantedAbilityKind::Mana {
            return None;
        }
        match granted_ability(catalog, granted)? {
            query::GrantedRef::Mana(ability) => Some((&granted.id, ability)),
            _ => None,
        }
    })
}

#[derive(Clone)]
pub struct PlannedMana {
    pub source: ObjectHandle,
    pub color: Option<Color>,
    pub bundle: Option<Vec<Color>>,
    pub ability: Option<ManaAbilityIdentity>,
    /// The offered `ManaSource` option and output index, for a live offer.
    pub offer: Option<(u32, u32)>,
    pub tap_other: Option<ObjectHandle>,
    /// CR 107.4e, 605.3a: the announced alternative of each hybrid symbol
    /// of the ability's cost, in printed order.
    pub hybrid: Vec<mtg_contracts::HybridPayment>,
}

pub fn repeated_amount(
    operand: &Amount,
    source: Option<&VisibleObject>,
    count: impl FnOnce(&ZoneExpr, &Pred) -> usize,
) -> Quantity {
    match operand {
        Amount::Count {
            set: SetExpr::Matching { zone, filter },
        } => Quantity::from(i64::try_from(count(zone, filter)).expect("bounded visible objects")),
        Amount::CountersOn {
            on: SetExpr::One {
                object: Ref::Source,
            },
            counter: CounterPick::Named(counter),
        } => source.map_or_else(Quantity::zero, |object| object.counter_count(counter)),
        Amount::Times { factor, of } => {
            let mut value = repeated_amount(of, source, count);
            value.multiply(factor);
            value
        }
        _ => Quantity::zero(),
    }
}

fn controlled_permanent(view: &PermittedView, object: &VisibleObject) -> bool {
    object.zone == Zone::Battlefield && !object.phased_out && object.controller == view.viewer
}

pub fn available_tap(object: &VisibleObject) -> bool {
    !object.tapped
        && (!object
            .characteristics
            .as_ref()
            .is_some_and(|c| c.has_type(CardKind::Creature))
            || object.attack_ready
            || object.has_keyword_ability(mtg_contracts::KeywordAbility::Haste))
}

fn usable_printed(ability: &ManaAbility, object: &VisibleObject, life: &Quantity) -> bool {
    ability.cost().terms.things().is_none_or(|cost| {
        cost.act == Act::Tap && cost.single()
    }) && ability.cost().terms.life().is_none_or(|n| *life >= n.least())
        && (!ability.taps_source() || available_tap(object))
        && ability
            .cost()
            .terms.removed_counters()
            .is_none_or(|(kind, n)| n.fixed().is_some() && object.can_remove_counters(kind, n))
        && !(ability.limit.is_some() && object.mana_ability_used == Some(true))
        // A window isn't read here, and "only as an instant" needs priority.
        && ability.window.is_none()
        && ability.timing.is_none()
        && ability.cost().terms.iter().all(|term| match term {
            CostTerm::Tap
            | CostTerm::Counters { put: false, on: On::The(_), .. }
            | CostTerm::Things(_) => true,
            CostTerm::The { act, .. } => *act == Act::Sacrifice,
            CostTerm::Player { kind, .. } => {
                *kind == mtg_contracts::kir::PlayerCounterKind::Energy
            }
            // Life paid without a tap could be paid again and again.
            CostTerm::Life(_) => ability.taps_source(),
            CostTerm::Counters { .. }
            | CostTerm::Loyalty { .. }
            | CostTerm::Top { .. }
            | CostTerm::RevealChoice { .. } => false,
        })
}

/// CR 602.5: whether an "Activate only if" condition provably holds in the
/// permitted view, read the way the rules core reads it. Each counted object
/// must be decided from public facts; an undecided object or an unaudited
/// condition leaves the source out, so a plan never names a source the
/// payment window may not offer.
fn condition_holds(
    view: &PermittedView,
    source: &VisibleObject,
    condition: Option<&mtg_contracts::kir::Cond>,
) -> bool {
    let Some(condition) = condition else {
        return true;
    };
    mtg_contracts::kir::Asker::PERMANENT
        .check(condition)
        .is_ok()
        && view_condition(view, view.viewer, Some(source), condition, true) == Some(true)
}

/// A condition read from the permitted view: battlefield counts, the
/// viewer's graveyard and hand size, and the source's own facts. `None`
/// when any read is undecided or is not planned from the view (turn
/// history, opponents' boards, names, life). With `taps`, a read of tapped
/// status is undecided: the plan's own taps would change it.
fn view_condition(
    view: &PermittedView,
    you: PlayerId,
    source: Option<&VisibleObject>,
    condition: &mtg_contracts::kir::Cond,
    taps: bool,
) -> Option<bool> {
    use mtg_contracts::kir::{Amount, Atom, Cmp, Cond, Pred, Ref, SetExpr, ZoneExpr};
    use query::{Tri, in_view, matches_battlefield_pred, matches_pred};
    fn reads_tapped(atoms: &[Atom]) -> bool {
        atoms.iter().any(|a| match a {
            Atom::Tapped | Atom::Untapped => true,
            a => a.parts().iter().any(|p| reads_tapped(&p.0)),
        })
    }
    let usable = |filter: &Pred| !(taps && reads_tapped(&filter.0));
    let decided = |answers: &mut dyn Iterator<Item = Tri>| -> Option<i64> {
        let mut count = 0i64;
        for answer in answers {
            match answer {
                Tri::Yes => count += 1,
                Tri::No => {}
                Tri::Unknown => return None,
            }
        }
        Some(count)
    };
    let count = |set: &SetExpr| -> Option<i64> {
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } if usable(filter) => decided(
                &mut view
                    .objects
                    .iter()
                    .filter(|o| o.zone == Zone::Battlefield)
                    .map(|o| matches_battlefield_pred(&in_view(view, o), you, filter)),
            ),
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } if of.is_you() => decided(
                &mut view
                    .objects
                    .iter()
                    .filter(|o| o.zone == (Zone::Graveyard { owner: you }) && o.token.is_none())
                    .map(|o| matches_pred(&in_view(view, o), you, filter)),
            ),
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of },
                filter,
            } if of.is_you() && filter.0.is_empty() => view
                .players
                .iter()
                .find(|p| p.player == you)
                .map(|p| i64::from(p.hand_count)),
            // CR 607.2a: the face-up exiled rows the view links to the source,
            // without those only exiled until it leaves (CR 610.3).
            SetExpr::Past {
                of: Past::Linked { .. },
                ..
            } => {
                let source = &source?.handle;
                i64::try_from(
                    view.objects
                        .iter()
                        .filter(|o| {
                            o.zone == Zone::Exile
                                && !o.face_down
                                && view.links.iter().any(|l| {
                                    l.kind == mtg_view::VisibleLinkKind::LinkedExile
                                        && l.from == o.handle
                                        && &l.to == source
                                })
                        })
                        .count(),
                )
                .ok()
            }
            _ => None,
        }
    };
    match condition {
        Cond::Not { condition } => {
            view_condition(view, you, source, condition, taps).map(|held| !held)
        }
        Cond::All { conditions } => conditions
            .iter()
            .map(|c| view_condition(view, you, source, c, taps))
            .collect::<Option<Vec<_>>>()
            .map(|held| held.into_iter().all(|h| h)),
        Cond::Exists { set } => count(set).map(|n| n > 0),
        Cond::Compare {
            left,
            cmp,
            right: Amount::Fixed { value },
        } if *condition != Cond::lands_played() => {
            let actual = match left {
                Amount::Count { set } => Quantity::from(count(set)?),
                Amount::CountersOn {
                    on:
                        SetExpr::One {
                            object: Ref::Source,
                        },
                    counter: CounterPick::Named(counter),
                } => source?.counter_count(counter),
                _ => return None,
            };
            Some(match cmp {
                Cmp::AtLeast => actual >= *value,
                Cmp::AtMost => actual <= *value,
                Cmp::Exactly => actual == *value,
            })
        }
        Cond::Satisfies {
            object: Ref::Source,
            filter,
        } if usable(filter) => match matches_pred(&in_view(view, source?), you, filter) {
            Tri::Yes => Some(true),
            Tri::No => Some(false),
            Tri::Unknown => None,
        },
        // CR 305.3: only the active player can have played one.
        condition if *condition == Cond::lands_played() => {
            Some(view.active == Some(you) && view.turn.lands_played > 0)
        }
        _ => None,
    }
}

/// The most mana the viewer's `source` could add: a count is as large as
/// the board.
pub fn most_made(
    view: &PermittedView,
    source: &VisibleObject,
    production: &ManaProduction,
) -> Quantity {
    let production = active_production(view, source.controller, Some(source), production)
        .bind_color(|_| {
            Some(PickedValue::Colors {
                colors: vec![Color::C],
            })
        });
    let made = ManaMade::read::<std::convert::Infallible>(
        &production,
        |colors| {
            Ok(match colors {
                ManaColors::Listed { colors } => colors.clone(),
                _ => vec![Color::C],
            })
        },
        |amount| {
            Ok(match amount {
                Amount::Devotion { colors, .. } => {
                    devotion_of(view.objects.iter(), source.controller, colors)
                }
                amount => repeated_amount(amount, Some(source), |_, _| view.objects.len()),
            })
        },
    );
    made.unwrap_or_else(|never| match never {}).most()
}

/// The mana of `pool` that any payment may spend, and the rest, by color.
fn split_pool(pool: &[mtg_view::VisibleMana]) -> [BTreeMap<Color, Quantity>; 2] {
    let mut split = [BTreeMap::new(), BTreeMap::new()];
    for mana in pool {
        split[usize::from(mana.rule.is_some())]
            .entry(mana.color)
            .or_insert_with(Quantity::zero)
            .add(&mana.amount);
    }
    split
}

fn spendable_pool(view: &PermittedView) -> Option<BTreeMap<Color, Quantity>> {
    let player = view.players.iter().find(|p| p.player == view.viewer)?;
    let [pool, _] = split_pool(&player.mana);
    Some(pool)
}

pub fn plan_for(
    catalog: &Catalog,
    view: &PermittedView,
    cost: &ManaCost,
    exclude: Option<&ObjectHandle>,
) -> Option<std::collections::VecDeque<PlannedMana>> {
    plan_for_payment(catalog, view, cost, exclude, &[])
}

pub fn plan_for_payment(
    catalog: &Catalog,
    view: &PermittedView,
    cost: &ManaCost,
    exclude: Option<&ObjectHandle>,
    eligible: &[mtg_view::VisibleMana],
) -> Option<std::collections::VecDeque<PlannedMana>> {
    plan_with_reservations(catalog, view, cost, exclude, eligible, &[])
}

pub fn plan_with_reservations(
    catalog: &Catalog,
    view: &PermittedView,
    cost: &ManaCost,
    exclude: Option<&ObjectHandle>,
    eligible: &[mtg_view::VisibleMana],
    reserved: &[&ObjectHandle],
) -> Option<std::collections::VecDeque<PlannedMana>> {
    plan_quotes(
        catalog,
        view,
        exclude,
        eligible,
        &[FundingQuote {
            cost,
            reserved,
            reserved_energy: None,
        }],
        true,
    )
}

/// A mana quote with the other objects its caller needs to keep for payment.
pub struct FundingQuote<'a> {
    pub reserved_energy: Option<&'a Quantity>,
    pub cost: &'a ManaCost,
    pub reserved: &'a [&'a ObjectHandle],
}

/// Try every quote without a sacrifice before changing the set of sources.
pub fn plan_quotes(
    catalog: &Catalog,
    view: &PermittedView,
    exclude: Option<&ObjectHandle>,
    eligible: &[mtg_view::VisibleMana],
    quotes: &[FundingQuote<'_>],
    allow_sacrifice: bool,
) -> Option<std::collections::VecDeque<PlannedMana>> {
    for sacrifices in [false, true] {
        if sacrifices && !allow_sacrifice {
            break;
        }
        let departures = match sacrifices {
            false => Departures::None,
            true if stable_departures(catalog, view) => Departures::Any,
            true => Departures::BySteps,
        };
        for quote in quotes {
            if let Some(plan) = plan_quote(catalog, view, exclude, eligible, quote, departures) {
                return Some(plan);
            }
        }
    }
    None
}

/// CR 107.4e-f, 601.2f: the first announcement whose `cost` plus its
/// announced mana the view funds.
pub fn hybrid_plan(
    catalog: &Catalog,
    view: &PermittedView,
    cost: ManaCost,
    symbols: &[mtg_contracts::ColorHybridSymbol],
) -> Option<(
    Vec<mtg_contracts::HybridPayment>,
    std::collections::VecDeque<PlannedMana>,
)> {
    first_funded_announcement(view, symbols, |choices, allow_sacrifice| {
        let mut total = cost.clone();
        for choice in choices {
            choice.add_to(&mut total);
        }
        plan_quotes(
            catalog,
            view,
            None,
            &[],
            &[FundingQuote {
                reserved_energy: None,
                cost: &total,
                reserved: &[],
            }],
            allow_sacrifice,
        )
    })
}

/// Complete the sacrifice-free announcement pass before allowing a sacrifice.
pub fn first_funded_announcement<T>(
    view: &PermittedView,
    symbols: &[mtg_contracts::ColorHybridSymbol],
    mut fund: impl FnMut(&[mtg_contracts::HybridPayment], bool) -> Option<T>,
) -> Option<(Vec<mtg_contracts::HybridPayment>, T)> {
    [false, true].into_iter().find_map(|allow_sacrifice| {
        first_announcement(view, symbols, |choices| fund(choices, allow_sacrifice))
    })
}

/// CR 107.4e-f, 119.4: the first announcement, one alternative per symbol in
/// candidate order (each symbol's colored alternative first), whose
/// Phyrexian life the viewer can pay and that `fund` accepts. The choices
/// are enumerated lazily, so the first viable one allocates nothing more.
pub fn first_announcement<T>(
    view: &PermittedView,
    symbols: &[mtg_contracts::ColorHybridSymbol],
    mut fund: impl FnMut(&[mtg_contracts::HybridPayment]) -> Option<T>,
) -> Option<(Vec<mtg_contracts::HybridPayment>, T)> {
    use mtg_contracts::HybridPayment;
    let payer = view.players.iter().find(|p| p.player == view.viewer)?;
    let mut digits = vec![0usize; symbols.len()];
    let mut choices: Vec<HybridPayment> = symbols.iter().map(|s| s.colors[0]).collect();
    loop {
        let life = choices
            .iter()
            .filter(|c| **c == HybridPayment::PayTwoLife)
            .count();
        // CR 119.8: no life payment other than 0 while the payer can't lose life.
        let payable =
            life == 0 || (payer.life >= Quantity::from(2 * life as i64) && !payer.cant_lose_life);
        if payable && let Some(found) = fund(&choices) {
            return Some((choices, found));
        }
        // Advance the last symbol fastest, so earlier symbols keep their
        // colored alternative longest.
        let mut i = symbols.len();
        loop {
            if i == 0 {
                return None;
            }
            i -= 1;
            digits[i] += 1;
            if digits[i] < symbols[i].colors.len() {
                choices[i] = symbols[i].colors[digits[i]];
                break;
            }
            digits[i] = 0;
            choices[i] = symbols[i].colors[0];
        }
    }
}
