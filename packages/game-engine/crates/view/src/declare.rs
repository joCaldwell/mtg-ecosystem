//! CR 508.1c-d, 509.1b-c: which attack and block declarations are legal. A
//! legal one breaks no restriction and obeys as many requirements as any
//! declaration could, counting a priced pair only where the draft elected to
//! pay for it (a requirement never forces a payment).
//!
//! Alike creatures are one kind, so the work grows with the number of kinds.
//! A best flow answers every rule but four: at least n blockers, exactly n
//! blockers, a limit on creatures some of which block several, and creatures
//! declared only with others. Those are tried case by case, and only where the
//! flow without the rule breaks it and could still beat the best case so far.
//!
//! - `board`: indexed declaration board, restriction checking, and requirement scoring.
//! - `flow`: max-gain flow network, per-case routing, and kind grouping.
//! - `search`: case search over non-flow constraints and declaration realization.
use crate::{Answer, Broken, Closing, Declare, Requirement, Unmet};
use std::collections::{BTreeMap, BTreeSet};

mod board;
mod flow;
mod search;

use board::Board;

/// Whether a declaration obeys the rules, else why not.
pub(super) fn check(problem: &Declare, picks: &[Vec<u32>]) -> Result<(), String> {
    let board = Board::new(problem, picks);
    if board.picks != picks.iter().map(|p| board.positions(p)).collect::<Vec<_>>()
        || picks.len() != problem.rows.len()
        || picks
            .iter()
            .flatten()
            .any(|c| !board.places.contains_key(c))
    {
        return Err("invalid declaration selection".into());
    }
    if broken(problem, picks).is_some() {
        return Err("declaration breaks a restriction".into());
    }
    let floor = board.score(&board.picks);
    let mut board = board;
    if board.credit(0, &mut |case| case.best_above(floor).is_some()) {
        return Err("declaration could obey more requirements".into());
    }
    Ok(())
}

impl Declare {
    /// A legal answer that pays nothing: no creature, unless a rule asks for one.
    pub fn default_answer(&self) -> Answer {
        let none = || vec![vec![]; self.rows.len()];
        Answer::Pick {
            picks: self.default.clone().unwrap_or_else(none),
        }
    }
}

/// Whether the problem holds a requirement. Without one, declaring nothing is legal.
pub fn wants(problem: &Declare) -> bool {
    problem.rows.iter().any(|r| r.wants > 0)
        || problem.pairs.iter().any(|p| p.wants > 0)
        || (problem.ends.iter()).any(|e| e.wants > 0 || !e.exactly.is_empty())
        || problem.limits.iter().any(|l| l.wants > 0)
}

/// Whether each row is declared in every legal answer. Rows a price could let
/// off count as free to stay out.
pub fn required(problem: &Declare) -> Vec<bool> {
    let Some(default) = &problem.default else {
        return vec![false; problem.rows.len()];
    };
    // With no rule over several creatures each has its own best declaration.
    let apart = problem.limits.is_empty()
        && problem.ends.is_empty()
        && problem.rows.iter().all(|row| row.others == 0);
    let board = Board::new(problem, default);
    let best = board.score(&board.picks);
    let mut alike: Vec<(usize, bool)> = vec![];
    let said = |at: usize| {
        let pairs = problem.pairs.iter().filter(move |p| p.row as usize == at);
        pairs.map(|p| (p.candidate, p.wants, p.charge > 0))
    };
    let mut answer = |at: usize| {
        if default[at].is_empty() || apart {
            return !default[at].is_empty();
        }
        if (problem.pairs.iter()).any(|p| p.charge > 0 && p.row as usize != at) {
            return false;
        }
        let same = |other: usize| {
            let (one, two) = (&problem.rows[at], &problem.rows[other]);
            (&one.allowed, one.most, one.wants, one.others)
                == (&two.allowed, two.most, two.wants, two.others)
                && said(at).eq(said(other))
                && problem
                    .limits
                    .iter()
                    .all(|l| l.subjects.contains(&one.subject) == l.subjects.contains(&two.subject))
        };
        if let Some((_, known)) = alike.iter().find(|(other, _)| same(*other)) {
            return *known;
        }
        let mut without = problem.clone();
        without.rows[at].allowed.clear();
        let nothing = vec![vec![]; problem.rows.len()];
        let picks = repair(&without, &nothing);
        let board = Board::new(&without, &picks);
        let must = board.score(&board.picks) < best;
        alike.push((at, must));
        must
    };
    (0..problem.rows.len()).map(&mut answer).collect()
}

/// Whether a row may take one more candidate within the row, end and limit
/// maximums. The finished draft still needs `repair`.
pub fn room(problem: &Declare, picks: &[Vec<u32>], row: usize, candidate: u32) -> bool {
    let held = |named: &dyn Fn(u32) -> bool| {
        let others = (picks.iter().enumerate())
            .filter(|(at, picks)| *at != row && picks.iter().any(|c| named(*c)))
            .count();
        others as u32
    };
    let (own, picked) = (&problem.rows[row], &picks[row]);
    own.allowed.contains(&candidate)
        && !picked.contains(&candidate)
        && picked.len() < own.most as usize
        && (problem.ends.iter())
            .filter(|end| end.candidate == candidate)
            .all(|end| end.most.is_none_or(|most| held(&|c| c == candidate) < most))
        && problem.limits.iter().all(|limit| {
            let named = |c| (limit.candidates.as_ref()).is_none_or(|named| named.contains(&c));
            !named(candidate) || limit.most.is_none_or(|most| held(&named) < most)
        })
}

/// CR 509.1b, 702.111b: gives a candidate that has some creatures, but fewer
/// than its least, idle ones with room. `repair` withdraws one still short.
pub fn reinforce(problem: &Declare, draft: &mut [Vec<u32>]) {
    for end in &problem.ends {
        let n = draft.iter().filter(|p| p.contains(&end.candidate)).count();
        for _ in n..if n == 0 { 0 } else { end.least as usize } {
            let idle = (0..draft.len())
                .find(|&at| draft[at].is_empty() && room(problem, draft, at, end.candidate));
            let Some(at) = idle else { break };
            draft[at].push(end.candidate);
        }
    }
}

/// Whether a pair costs something to declare.
pub fn priced(problem: &Declare, row: usize, candidate: u32) -> bool {
    (problem.pairs.iter())
        .any(|p| p.charge > 0 && p.row as usize == row && p.candidate == candidate)
}

impl Board<'_> {
    /// CR 509.1c: one blocker of the kind suffices. Try giving the
    /// requirement's credit to each eligible pair in turn. A declaration
    /// with several such blockers still receives that credit only once.
    fn credit(&mut self, start: usize, visit: &mut impl FnMut(&Self) -> bool) -> bool {
        let limits = &self.problem.limits;
        let Some((at, limit)) = limits
            .iter()
            .enumerate()
            .skip(start)
            .find(|(_, l)| !l.subjects.is_empty())
        else {
            return visit(self);
        };
        let Some(&c) = limit
            .candidates
            .as_ref()
            .and_then(|cs| cs.first())
            .and_then(|c| self.places.get(c))
        else {
            return self.credit(at + 1, visit);
        };
        let eligible = (0..self.problem.rows.len()).filter(|&r| {
            limit.subjects.contains(&self.problem.rows[r].subject) && self.worth[r][c].is_some()
        });
        // Equal blockers are interchangeable, including in later requirements.
        let kinds = flow::kinds(eligible, |r| {
            let row = &self.problem.rows[r];
            let later: Vec<_> = limits[at + 1..]
                .iter()
                .map(|l| l.subjects.contains(&row.subject))
                .collect();
            (self.most[r], row.wants, row.others, &self.worth[r], later)
        });
        if kinds.is_empty() {
            return self.credit(at + 1, visit);
        }
        for kind in kinds {
            let r = kind
                .into_iter()
                .max_by_key(|r| self.picks[*r].contains(&c))
                .unwrap();
            let worth = self.worth[r][c];
            self.worth[r][c] = worth.map(|n| n + i64::from(limit.wants));
            let done = self.credit(at + 1, visit);
            self.worth[r][c] = worth;
            if done {
                return true;
            }
        }
        false
    }
}

/// The draft itself when it is legal, else a legal declaration that keeps
/// what it can of the draft. It never elects a payment the draft did not.
pub fn repair(problem: &Declare, draft: &[Vec<u32>]) -> Vec<Vec<u32>> {
    if check(problem, draft).is_ok() {
        return draft.to_vec();
    }
    let mut board = Board::new(problem, draft);
    let mut best = None;
    board.credit(0, &mut |case| {
        // Keep the draft's own cases when they reach the best score.
        let kept = case.realize(&case.drafted());
        let score = |result: &Option<(i64, Vec<Vec<usize>>)>| result.as_ref().map_or(-1, |r| r.0);
        if score(&kept) > score(&best) {
            best = kept;
        }
        if let Some(plan) = case.best_above(score(&best)) {
            best = case.realize(&case.planned(&plan));
        }
        false
    });
    let picks = best.expect("the solver's own case holds a declaration").1;
    picks
        .into_iter()
        .map(|row| row.into_iter().map(|c| board.candidates[c]).collect())
        .collect()
}

/// CR 508.1c, 509.1b: the first restriction a draft breaks, in row order.
pub fn broken(problem: &Declare, draft: &[Vec<u32>]) -> Option<Broken> {
    let all = draft.iter().filter(|picks| !picks.is_empty()).count() as u32;
    let creatures = |named: &dyn Fn(u32) -> bool| {
        let declared = draft.iter().filter(|p| p.iter().any(|c| named(*c)));
        declared.count() as u32
    };
    let rows = (0..).zip(&problem.rows).zip(draft);
    rows.filter(|(_, picks)| !picks.is_empty())
        .find_map(|((at, row), picks)| {
            if picks.len() > row.most as usize {
                return Some(Broken::Row {
                    row: at,
                    most: row.most,
                });
            }
            if all <= row.others {
                return Some(Broken::Alone {
                    row: at,
                    others: row.others,
                });
            }
            let ends = problem.ends.iter();
            let end = ends
                .filter(|end| picks.contains(&end.candidate))
                .find_map(|end| {
                    let n = creatures(&|c| c == end.candidate);
                    let candidate = end.candidate;
                    if n < end.least {
                        return Some(Broken::Fewer {
                            candidate,
                            least: end.least,
                        });
                    }
                    end.most
                        .filter(|most| n > *most)
                        .map(|most| Broken::Together {
                            candidates: Some(vec![candidate]),
                            most,
                        })
                });
            end.or_else(|| {
                problem.limits.iter().find_map(|limit| {
                    let named = |c| (limit.candidates.as_ref()).is_none_or(|n| n.contains(&c));
                    let most = limit.most?;
                    (picks.iter().any(|c| named(*c)) && creatures(&named) > most).then(|| {
                        Broken::Together {
                            candidates: limit.candidates.clone(),
                            most,
                        }
                    })
                })
            })
        })
}

/// CR 508.1d, 509.1c: how far a draft that breaks no restriction is from the
/// most requirements it could obey, and requirements that would close the gap.
pub fn unmet(problem: &Declare, draft: &[Vec<u32>]) -> Option<Unmet> {
    let board = Board::new(problem, draft);
    let score = board.score(&board.picks);
    if board.picks.len() != draft.len() || !board.permits(&board.picks) {
        return None;
    }
    // A legal draft comes back as it was, so this is the best score.
    let repair = repair(problem, draft);
    let repaired: Vec<Vec<usize>> = repair.iter().map(|p| board.positions(p)).collect();
    let shortfall = u32::try_from(board.score(&repaired) - score).ok()?;
    if shortfall == 0 {
        return None;
    }
    let (before, after) = (board.obeyed(&board.picks), board.obeyed(&repaired));
    let (gained, given_up) = change(&before, &after);
    // A payment is never forced, so what one buys isn't needed. One not made
    // could buy a requirement that takes the place of another.
    let mut picks = (0..).zip(&repair);
    let free = picks.all(|(row, p)| !p.iter().any(|c| priced(problem, row, *c)));
    let mut unpriced = problem.clone();
    unpriced.pairs.iter_mut().for_each(|pair| pair.charge = 0);
    let closing = |closing| Some(Unmet { shortfall, closing });
    if free && after == Board::new(&unpriced, draft).asked() {
        return closing(Closing::All(gained));
    }
    // Each change to one row alone that obeys more: by how many, how many it
    // gives up, and what it gains.
    let mut single = vec![];
    let mut changed = board.picks.clone();
    for (row, picked) in board.picks.iter().enumerate() {
        for c in (0..board.candidates.len()).filter(|c| board.worth[row][*c].is_some()) {
            if picked.contains(&c) {
                continue;
            }
            // One more pick, or this one in place of another.
            let replaced = (0..picked.len()).map(Some).chain([None]);
            for out in replaced.filter(|o| o.is_some() || picked.len() < board.most[row]) {
                match out {
                    Some(i) => changed[row][i] = c,
                    None => changed[row].push(c),
                }
                let gain = board.score(&changed) - score;
                if gain > 0 && board.permits(&changed) {
                    let (gained, given_up) = change(&before, &board.obeyed(&changed));
                    single.push((gain, given_up, gained));
                }
                changed[row].clone_from(picked);
            }
        }
    }
    let closes = single.iter().filter(|s| s.0 == i64::from(shortfall));
    if let Some(given_up) = closes.clone().map(|s| s.1).min() {
        let ways = closes.filter(|s| s.1 == given_up).map(|s| s.2.clone());
        let mut ways: Vec<_> = ways.collect::<BTreeSet<_>>().into_iter().collect();
        let all = ways.clone();
        ways.retain(|way| {
            let within = |w: &Vec<_>| w.len() < way.len() && w.iter().all(|r| way.contains(r));
            !all.iter().any(within)
        });
        return closing(Closing::One { ways, given_up });
    }
    let others = single.into_iter().filter(|s| s.1 == 0).flat_map(|s| s.2);
    let others: BTreeSet<_> = others.filter(|r| !gained.contains(r)).collect();
    closing(Closing::Several {
        gained,
        others: others.into_iter().collect(),
        given_up,
    })
}

/// How many times each requirement is obeyed.
type Obeyed = BTreeMap<Requirement, i64>;

/// The requirements obeyed more after a change, and how many it gives up.
fn change(before: &Obeyed, after: &Obeyed) -> (Vec<Requirement>, i64) {
    let times = |obeyed: &Obeyed, r| obeyed.get(r).copied().unwrap_or(0);
    let gained = after.keys().filter(|r| times(after, r) > times(before, r));
    let fewer = before.iter().map(|(r, n)| (n - times(after, r)).max(0));
    (gained.copied().collect(), fewer.sum())
}

/// Flows run and arcs looked at, so a test can hold the solver to its bound.
pub mod work {
    #[cfg(feature = "test-intents")]
    thread_local! {
        static DONE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    }
    #[cfg(feature = "test-intents")]
    pub(in crate::declare) fn add(flows: usize, steps: usize) {
        DONE.with(|d| d.set((d.get().0 + flows, d.get().1 + steps)));
    }
    #[cfg(not(feature = "test-intents"))]
    pub(in crate::declare) fn add(_: usize, _: usize) {}
    /// The flows and steps since the last call.
    #[cfg(feature = "test-intents")]
    pub fn take() -> (usize, usize) {
        DONE.with(std::cell::Cell::take)
    }
}
