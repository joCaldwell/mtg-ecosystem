//! CR 701.23: what a search must and may find. A search for a stated quality
//! may fail to find in a hidden zone, never in a public one (CR 701.23b); a
//! search for cards of any kind finds as many as it can (CR 701.23d). Cards
//! that must fit together are found one at a time, each question offering
//! only what still fits, and a stop is lawful once no public card does.
use super::execution::capped;
use super::*;
use crate::query::ObjectFacts;
use mtg_contracts::kir::is_land_subtype;
use mtg_contracts::{Compared, Together};

impl RulesTxn {
    /// Whether `found` could be found together under another rule.
    pub(in crate::engine) fn found_fit(
        &self,
        task: &Task,
        together: &Together,
        found: &[ObjectId],
    ) -> Result<bool, String> {
        fits(self, task, together, found)
    }
}

/// CR 608.2h: a search has begun once the player sees the library.
/// The offer uses these counts even if another player has since left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SearchCounts {
    players: usize,
    minimum: u32,
    maximum: u32,
}

fn count(txn: &RulesTxn, task: &Task, amount: &Amount) -> Result<u32, String> {
    Ok(match txn.number(task, amount)? {
        Resolved::Present(n) if n.is_positive() => n.to_u32().unwrap_or(u32::MAX),
        _ => 0,
    })
}

pub(super) fn measure(
    txn: &RulesTxn,
    task: &Task,
    domain: &ChoiceDomain,
) -> Result<Option<SearchCounts>, String> {
    let ChoiceDomain::Objects {
        set,
        minimum,
        maximum,
        ..
    } = domain
    else {
        return Err("missing search domain".into());
    };
    if task.searched(set).is_none() || minimum.as_fixed().is_some() && maximum.as_fixed().is_some()
    {
        return Ok(None);
    }
    let players = txn.live_players().len();
    if let Stage::Ask(AskKind::Pick {
        search: Some(saved),
        ..
    }) = &task.stage
        && saved.players > players
    {
        // Restore authenticates the original measurement by replay. Check
        // fixed values and the admitted expression's ceiling independently.
        let fits = |amount: &Amount, n: u32| {
            let value = Quantity::from_u64(u64::from(n));
            amount.as_fixed().is_none_or(|fixed| *fixed == value)
                && crate::engine::kir::resolution_count_bound(txn.seating(), amount)
                    .is_none_or(|limit| value <= limit)
        };
        if saved.players > txn.seating().len()
            || !fits(minimum, saved.minimum)
            || !fits(maximum, saved.maximum)
        {
            return Err("invalid frozen search counts".into());
        }
        return Ok(Some(*saved));
    }
    Ok(Some(SearchCounts {
        players,
        minimum: count(txn, task, minimum)?,
        maximum: count(txn, task, maximum)?,
    }))
}

/// The fewest and the most a choice takes of `candidates`, which `set` reads.
pub(super) fn pick_bounds(
    txn: &RulesTxn,
    task: &Task,
    domain: &ChoiceDomain,
    candidates: &[ObjectId],
) -> Result<(usize, usize), String> {
    let ChoiceDomain::Objects {
        set,
        minimum,
        maximum,
        together,
    } = domain
    else {
        return Err("missing object choice".into());
    };
    let Some(filter) = task.searched(set) else {
        let min = txn.amount(task, minimum)?;
        let max = txn.amount(task, maximum)?;
        if min.is_negative() || max < min {
            return Err("invalid kernel choice bounds".into());
        }
        // One question for each card that must fit, until the player stops or
        // nothing everyone sees fits: as below, their number is no secret kept.
        let most = match together {
            Some(_) if !maximum.counts_all_of(set) => usize::MAX,
            _ => candidates.len(),
        };
        return Ok((capped(&min, candidates.len()), capped(&max, most)));
    };
    let (minimum, maximum) = match measure(txn, task, domain)? {
        Some(numbers) => (numbers.minimum, numbers.maximum),
        None => (count(txn, task, minimum)?, count(txn, task, maximum)?),
    };
    // Cards that must fit together are asked for one at a time, however
    // few there are, so the number of questions reveals nothing.
    let maximum = if together.is_some() {
        maximum as usize
    } else {
        (maximum as usize).min(candidates.len())
    };
    // Whose zone a card is found in is not a quality of the card.
    let quality = |atom: &Atom| !matches!(atom, Atom::OwnedBy { .. });
    let stated = filter.0.iter().any(quality);
    let owed = match stated {
        // One question for each of them; see `owes`.
        _ if together.is_some() => 0,
        true => candidates.iter().filter(|card| public(txn, **card)).count(),
        false => candidates.len(),
    };
    Ok(((minimum as usize).min(owed).min(maximum), maximum))
}

fn public(txn: &RulesTxn, card: ObjectId) -> bool {
    matches!(txn.zone(card), Some(Zone::Graveyard { .. }))
}

/// CR 701.23b: whether a pick with cards `found` must go on: something still
/// fits, in a search where everyone sees it, and not all are found.
pub(super) fn owes(
    txn: &RulesTxn,
    task: &Task,
    domain: &ChoiceDomain,
    found: &[ObjectId],
    fit: &[ObjectId],
) -> Result<bool, String> {
    let ChoiceDomain::Objects { set, minimum, .. } = domain else {
        return Err("missing object choice".into());
    };
    // CR 608.2d, 609.3: any other pick takes as many as it can.
    let searched = task.searched(set).is_some();
    let minimum = match measure(txn, task, domain)? {
        Some(numbers) => numbers.minimum,
        None => count(txn, task, minimum)?,
    };
    Ok(fit.iter().any(|&card| !searched || public(txn, card)) && minimum as usize > found.len())
}

/// CR 701.23b: the public `candidates`, when all there are must be found: a
/// card no one else sees can't stand in for one everyone does.
pub(super) fn found_first(
    txn: &RulesTxn,
    task: &Task,
    domain: &ChoiceDomain,
    candidates: &[ObjectId],
) -> Result<Vec<ObjectId>, String> {
    let ChoiceDomain::Objects {
        set,
        minimum,
        together: None,
        ..
    } = domain
    else {
        return Ok(vec![]);
    };
    let all = task.searched(set).is_some()
        && match measure(txn, task, domain)? {
            Some(numbers) => numbers.minimum as usize >= candidates.len(),
            None => count(txn, task, minimum)? as usize >= candidates.len(),
        };
    let seen = candidates.iter().copied();
    Ok(seen.filter(|&card| all && public(txn, card)).collect())
}

/// The cards that fit with those already `found`.
pub(super) fn fitting(
    txn: &RulesTxn,
    task: &Task,
    together: &Together,
    candidates: &[ObjectId],
    found: &[ObjectId],
) -> Result<Vec<ObjectId>, String> {
    let mut trial = found.to_vec();
    let mut fit = vec![];
    for &card in candidates.iter().filter(|card| !found.contains(card)) {
        trial.push(card);
        if fits(txn, task, together, &trial)? {
            fit.push(card);
        }
        trial.pop();
    }
    Ok(fit)
}

/// Whether `found` are what one search may find together.
pub(super) fn fits(
    txn: &RulesTxn,
    task: &Task,
    together: &Together,
    found: &[ObjectId],
) -> Result<bool, String> {
    match together {
        // CR 201.2: no two have a name in common; a split card has both names
        // in the library (CR 709.4a).
        Together::Different { by: Compared::Name } => {
            let mut names = BTreeSet::new();
            for &card in found {
                for name in txn.object_names(txn.current(card)?)? {
                    if !names.insert(name) {
                        return Ok(false);
                    }
                }
            }
            Ok(true)
        }
        // CR 205.3i: every two have a land type in common.
        Together::Same {
            by: Compared::LandType,
            with: None,
        } => {
            let types = (found.iter())
                .map(|&card| {
                    let facts = txn.object_facts(txn.current(card)?);
                    // COR-20: unknown characteristics are an error, not "no land types".
                    let known = facts.structural().ok_or("found card characteristics")?;
                    let land = |s: &&String| is_land_subtype(s);
                    Ok(known.subtypes.iter().filter(land).cloned().collect())
                })
                .collect::<Result<Vec<BTreeSet<String>>, String>>()?;
            Ok((types.iter().enumerate())
                .all(|(i, a)| types[i + 1..].iter().all(|b| !a.is_disjoint(b))))
        }
        Together::Each { of } => {
            let binder = Binder::resolving(txn, txn.kernel_root()?, Some(task))?;
            let mut fills = vec![vec![false; of.len()]; found.len()];
            for (slot, filter) in of.iter().enumerate() {
                if let Resolved::Present(is) = binder.bind(txn, filter)? {
                    let within = is.among(txn, found.iter().copied())?;
                    for (card, fills) in found.iter().zip(&mut fills) {
                        fills[slot] = within.contains(card);
                    }
                }
            }
            let mut taken = vec![None; of.len()];
            Ok((0..found.len())
                .all(|card| allocate(card, &fills, &mut taken, &mut vec![false; of.len()])))
        }
        Together::Different { by } => {
            let of = match by {
                Compared::Power => mtg_contracts::kir::Stat::Power,
                Compared::ManaValue => mtg_contracts::kir::Stat::ManaValue,
                _ => return Err("objects picked together by an unread rule".into()),
            };
            let mut seen = vec![];
            for &card in found {
                let value = txn.total_stat([card], of)?;
                if seen.contains(&value) {
                    return Ok(false);
                }
                seen.push(value);
            }
            Ok(true)
        }
        // CR 107.1b: a comparison uses the signed value, even below zero.
        Together::TotalAtMost { stat, amount } => Ok(matches!(
            txn.number(task, amount)?,
            Resolved::Present(limit) if txn.total_stat(found.iter().copied(), *stat)? <= limit
        )),
        _ => Err("objects picked together by an unread rule".into()),
    }
}

/// Extends the matching, moving a flexible earlier card to another slot if
/// necessary. Only existence of an assignment matters, never its order.
fn allocate(
    card: usize,
    fills: &[Vec<bool>],
    taken: &mut [Option<usize>],
    visited: &mut [bool],
) -> bool {
    for (slot, &fits) in fills[card].iter().enumerate() {
        if !fits || visited[slot] {
            continue;
        }
        visited[slot] = true;
        if taken[slot].is_none_or(|other| allocate(other, fills, taken, visited)) {
            taken[slot] = Some(card);
            return true;
        }
    }
    false
}
