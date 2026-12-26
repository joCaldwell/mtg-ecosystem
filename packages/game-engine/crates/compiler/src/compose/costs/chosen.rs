//! Chosen things a cost takes (CR 118.3, 602.2b, 701.4, 701.9, 701.13, 701.20,
//! 701.21, 701.26): each is described as a target is, and the act says where
//! it is taken from.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::operands::{Printed, Thing};
use kir::Act::{Behold, Discard, Exile, Return, Reveal, Sacrifice, Tap, Untap};
use kir::{CostCardZone, Part, Stat, Things};
use mtg_contracts::{Compared, Together};

pub(crate) fn lower(cost: &ast::Cost) -> Result<Things, Failure> {
    let gap = || match cost {
        ast::Cost::Sacrifice(_) => unsupported("cost", "unsupported complete sacrifice filter"),
        _ => unsupported("compose.cost", "unsupported complete chosen-object cost"),
    };
    let mut random = false;
    let (
        act,
        Group {
            filter,
            n,
            mut together,
        },
    ) = match cost {
        ast::Cost::CollectEvidence(evidence) => {
            let least = fixed_count(&evidence.amount).filter(|n| *n > 0);
            return least.map(Things::evidence).ok_or_else(gap);
        }
        // CR 701.4a: one quality, of a permanent or of a card.
        ast::Cost::Behold(behold) if behold.exile.is_none() => {
            let count = fixed_count(&behold.count).filter(|n| *n > 0);
            let n = CostN::of(i64::from(count.ok_or_else(gap)?));
            (Behold, Group::of(&behold.quality, n))
        }
        ast::Cost::Discard(discard) => {
            random = discard.random.is_some();
            match &*discard.what {
                ast::CostDiscardWhat::ObjectRef(what) if !own_hand(what) => {
                    (Discard, group(what).ok_or_else(gap)?)
                }
                // CR 701.9a: "discard your hand".
                _ if random => return Err(gap()),
                _ => return Ok(Things::new(Discard, Pred::default(), 1).number(CostN::All)),
            }
        }
        // The card's zone is in its filter.
        ast::Cost::Reveal(reveal) if reveal.from.is_none() => {
            (Reveal, group(&reveal.what).ok_or_else(gap)?)
        }
        ast::Cost::Exile(exile) if exile.from.is_none() => {
            (Exile, group(&exile.what).ok_or_else(gap)?)
        }
        ast::Cost::Return(ret)
            if ret.from.is_none() && matches!(ret.owner, ast::CostReturnOwner::Owner) =>
        {
            (Return, group(&ret.what).ok_or_else(gap)?)
        }
        ast::Cost::TapObjects(tap) => (Tap, group(&tap.what).ok_or_else(gap)?),
        ast::Cost::UntapObjects(untap) => (Untap, group(&untap.what).ok_or_else(gap)?),
        ast::Cost::Sacrifice(sacrifice) => (Sacrifice, group(&sacrifice.what).ok_or_else(gap)?),
        _ => return Err(gap()),
    };
    // CR 404.1: "two cards from a single graveyard" have one owner.
    let single = (filter.zone.as_deref())
        .is_some_and(|zone| whose_graveyard(zone, &ast::ZoneRefOwner::AnySingle));
    if single && n != CostN::of(1) {
        let owner = Together::Same {
            by: Compared::Owner,
            with: None,
        };
        if together.replace(owner).is_some() {
            return Err(gap());
        }
    }
    let mut any_of = vec![];
    for one in alternatives(act, filter).ok_or_else(gap)? {
        for (zone, card) in places(act, one, &n).ok_or_else(gap)? {
            let battlefield = zone == CostCardZone::Battlefield;
            let thing = match battlefield {
                true => Thing::Permanent,
                false => Thing::Card(None),
            };
            let filter = Printed::cost().describe(&card, thing)?;
            if !(kir::Acting::Payment { battlefield }).reads(&filter) {
                return Err(gap());
            }
            any_of.push(Part { filter, zone });
        }
    }
    Ok(Things {
        act,
        n,
        random,
        any_of,
        together,
    })
}

/// What the words of a cost take: such things, how many, and what they come
/// to together.
struct Group {
    filter: ast::ObjectFilter,
    n: CostN,
    together: Option<Together>,
}

impl Group {
    fn of(filter: &ast::ObjectFilter, n: CostN) -> Self {
        Self {
            filter: filter.clone(),
            n,
            together: None,
        }
    }
}

/// All the cards in "your hand" or "their hand", the payer's.
fn own_hand(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::ZoneCards(cards)
        if matches!(cards.zone, ast::ObjectRefZoneCardsZone::Hand)
            && matches!(*cards.owner, ast::PlayerRef::You(_) | ast::PlayerRef::They(_)))
}

fn group(what: &ast::ObjectRef) -> Option<Group> {
    if let Some((filter, n)) = chosen_quantity(what) {
        return Some(Group::of(filter, n));
    }
    match what {
        ast::ObjectRef::All(all) => Some(Group::of(&all.filter, CostN::All)),
        // "Two cards that share a color".
        ast::ObjectRef::Filter(some)
            if some.up_to.is_none()
                && some.random.is_none()
                && let Some(count @ 2..) = fixed_count(&some.count) =>
        {
            let refused = &mut |_: &ast::Amount| Err(unsupported("cost", "a limited total"));
            let ties = some.group_constraints.as_deref();
            Some(Group {
                together: Some(crate::operands::together(ties, refused).ok()??),
                ..Group::of(&some.filter, CostN::of(i64::from(count)))
            })
        }
        // CR 702.122a: "any number of [creatures] with total power N or
        // greater".
        ast::ObjectRef::Filter(some)
            if some.up_to.is_none() && some.random.is_none() && any_number(&some.count) =>
        {
            let [ast::Compared::Total(sum)] = some.group_constraints.as_deref()? else {
                return None;
            };
            let least = fixed_count(&sum.comparison.value).filter(|least| *least > 0)?;
            (sum.attribute == ast::ComparedRanksAttribute::Power
                && sum.comparison.op == ast::ComparisonOp::Ge)
                .then(|| Group {
                    together: Some(Together::TotalAtLeast {
                        stat: Stat::Power,
                        amount: kir::Amount::fixed(i64::from(least)),
                    }),
                    ..Group::of(&some.filter, CostN::Any)
                })
        }
        _ => None,
    }
}

/// "Another creature or an artifact" excludes the source only from the
/// creature branch; the parser keeps "another creature or artifact" apart,
/// as one alternative inside `allOf`.
/// Throne of Eldraine Release Notes, Elite Headhunter:
/// https://magic.wizards.com/en/news/feature/throne-eldraine-release-notes-2019-09-20
fn alternatives(act: kir::Act, mut filter: ast::ObjectFilter) -> Option<Vec<ast::ObjectFilter>> {
    let apart = |branches: &[ast::ObjectFilter]| branches.iter().any(|one| one.other.is_some());
    let first = filter.other.is_some();
    if act != Sacrifice || !(first || filter.any_of.as_deref().is_some_and(apart)) {
        return Some(vec![filter]);
    }
    let Some(mut branches) = filter.any_of.take() else {
        return Some(vec![filter]);
    };
    let other = filter.other.take();
    if let Some(branch) = branches.first_mut() {
        branch.other = branch.other.or(other);
    }
    present_fields(&filter).is_empty().then_some(branches)
}

/// Where `act` takes such things from, each with what is left to say of them:
/// the act binds the zone, the controller and the tap state.
fn places(
    act: kir::Act,
    mut filter: ast::ObjectFilter,
    n: &CostN,
) -> Option<Vec<(CostCardZone, ast::ObjectFilter)>> {
    use CostCardZone::{AnyGraveyard, Battlefield, Graveyard, Hand};
    use ast::ObjectFilterCls::Card;
    let all = *n == CostN::All;
    // "A land card or Shrine card" says it of each.
    let card = filter.cls == Some(Card)
        || (filter.any_of.iter().flatten()).any(|one| one.cls == Some(Card));
    let yours = filter.control == Some(ast::ObjectFilterControl::You);
    let zone = match act {
        Behold => {
            let mut card = filter.clone();
            card.cls = Some(Card);
            return Some(vec![(Battlefield, filter), (Hand, card)]);
        }
        Discard if card => Hand,
        // CR 701.20b: the revealed card stays in its owner's hand.
        Reveal if card && filter.zone.take().as_deref().is_some_and(your_hand) => Hand,
        Exile if card || all => match filter.zone.take().as_deref()? {
            zone if your_graveyard(zone) || all && theirs(zone) => Graveyard,
            zone if your_hand(zone) && !all => Hand,
            zone if !all
                && (whose_graveyard(zone, &ast::ZoneRefOwner::Any)
                    || whose_graveyard(zone, &ast::ZoneRefOwner::AnySingle)) =>
            {
                AnyGraveyard
            }
            _ => return None,
        },
        // CR 701.21a: only its controller sacrifices a permanent.
        Sacrifice if yours || !all && !present_fields(&filter).is_empty() => Battlefield,
        Exile | Return if yours => Battlefield,
        Tap | Untap if yours => {
            let state = if act == Tap { "untapped" } else { "tapped" };
            let mut status = filter.status.take()?;
            let at = status.iter().position(|one| one == state)?;
            status.remove(at);
            filter.status = (!status.is_empty()).then_some(status);
            Battlefield
        }
        _ => return None,
    };
    if zone == Battlefield && yours {
        filter.control = None;
    }
    Some(vec![(zone, filter)])
}

/// "Their graveyard", the payer's.
fn theirs(zone: &ast::ZoneRef) -> bool {
    whose_graveyard(zone, &ast::ZoneRefOwner::Their)
}

fn whose_graveyard(zone: &ast::ZoneRef, whose: &ast::ZoneRefOwner) -> bool {
    zone.zone == ast::Zone::Graveyard
        && zone.position.is_none()
        && zone.depth.is_none()
        && zone.owner.as_deref() == Some(whose)
}
