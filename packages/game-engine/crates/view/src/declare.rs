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
use crate::{Answer, Broken, Closing, Declare, Requirement, Unmet};
use mtg_contracts::kir::Declaration;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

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
    if board.best_above(board.score(&board.picks)).is_some() {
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

/// The draft itself when it is legal, else a legal declaration that keeps
/// what it can of the draft. It never elects a payment the draft did not.
pub fn repair(problem: &Declare, draft: &[Vec<u32>]) -> Vec<Vec<u32>> {
    if check(problem, draft).is_ok() {
        return draft.to_vec();
    }
    let board = Board::new(problem, draft);
    // Keep the draft's own cases when they reach the best score.
    let kept = board.realize(&board.drafted());
    let floor = kept.as_ref().map_or(-1, |(score, _)| *score);
    let picks = match board.best_above(floor) {
        Some(plan) => board.realize(&board.planned(&plan)),
        None => kept,
    }
    .expect("the solver's own case holds a declaration")
    .1;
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

/// Requirements obeyed and room left by one candidate being chosen.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct End {
    least: usize,
    most: usize,
    wants: i64,
    /// Requirements to be chosen by exactly this many, largest first.
    exactly: Vec<(i64, usize)>,
    /// The smallest limit over some candidates that holds it.
    group: Option<usize>,
}

/// A limit over some candidates, inside the next larger one.
struct Group {
    /// Its place among the problem's limits.
    limit: u32,
    most: usize,
    wants: i64,
    parent: Option<usize>,
}

/// The problem by position, holding only the pairs one draft may use: the
/// free ones, and those whose price it elected.
struct Board<'a> {
    problem: &'a Declare,
    candidates: Vec<u32>,
    places: BTreeMap<u32, usize>,
    /// The draft's usable picks.
    picks: Vec<Vec<usize>>,
    /// Row by candidate: what the pair obeys, or `None` when it is closed.
    worth: Vec<Vec<Option<i64>>>,
    most: Vec<usize>,
    ends: Vec<End>,
    groups: Vec<Group>,
    /// Creatures the whole declaration may hold, and what one of them obeys.
    total: usize,
    total_wants: i64,
}

impl<'a> Board<'a> {
    fn new(problem: &'a Declare, draft: &[Vec<u32>]) -> Self {
        let rows = problem.rows.len();
        let candidates: BTreeSet<u32> = problem
            .rows
            .iter()
            .flat_map(|r| r.allowed.iter().copied())
            .collect();
        let candidates: Vec<u32> = candidates.into_iter().collect();
        let places: BTreeMap<u32, usize> = candidates
            .iter()
            .enumerate()
            .map(|(i, c)| (*c, i))
            .collect();
        let mut worth = vec![vec![None; candidates.len()]; rows];
        for (row, r) in problem.rows.iter().enumerate() {
            for c in &r.allowed {
                worth[row][places[c]] = Some(0);
            }
        }
        let picks: Vec<Vec<usize>> = (0..rows)
            .map(|row| {
                let mut picked: Vec<usize> = vec![];
                for c in draft.get(row).into_iter().flatten() {
                    if let Some(&c) = places.get(c)
                        && worth[row][c].is_some()
                        && !picked.contains(&c)
                        && picked.len() < problem.rows[row].most as usize
                    {
                        picked.push(c);
                    }
                }
                picked
            })
            .collect();
        // A pair no row offers (an altered save) says nothing.
        let pairs: Vec<_> = (problem.pairs.iter())
            .filter_map(|p| {
                let (row, c) = (p.row as usize, *places.get(&p.candidate)?);
                worth.get(row)?[c].map(|_| (p, row, c))
            })
            .collect();
        // CR 509.1c-d: what one payment buys is every pair it covers.
        let elected: BTreeSet<(u32, u32)> = (pairs.iter())
            .filter(|(_, row, c)| picks[*row].contains(c))
            .map(|(p, ..)| (p.row, p.charge))
            .collect();
        for (pair, row, c) in pairs {
            let open = pair.charge == 0 || elected.contains(&(pair.row, pair.charge));
            worth[row][c] = open.then_some(i64::from(pair.wants));
        }
        let most = (problem.rows.iter().zip(&worth))
            .map(|(r, w)| (r.most as usize).min(w.iter().flatten().count()))
            .collect();
        let mut board = Self {
            problem,
            picks,
            worth,
            most,
            ends: vec![],
            groups: vec![],
            total: rows,
            total_wants: 0,
            places,
            candidates,
        };
        board.read_limits();
        board.read_ends();
        board
    }

    fn read_limits(&mut self) {
        let rows = self.problem.rows.len();
        let mut sets = vec![];
        for (at, limit) in (0..).zip(&self.problem.limits) {
            let most = limit.most.map_or(rows, |m| rows.min(m as usize));
            let wants = i64::from(limit.wants);
            match &limit.candidates {
                None => {
                    self.total = self.total.min(most);
                    self.total_wants += wants;
                }
                Some(c) => sets.push((
                    self.positions(c).into_iter().collect::<BTreeSet<_>>(),
                    most,
                    wants,
                    at,
                )),
            }
        }
        sets.sort_by_key(|(set, ..)| set.len());
        self.ends = (0..self.candidates.len())
            .map(|c| End {
                least: 0,
                most: rows,
                wants: 0,
                exactly: vec![],
                group: sets.iter().position(|(set, ..)| set.contains(&c)),
            })
            .collect();
        // A combat rule names one defending player, so limits nest or are apart.
        self.groups = (0..sets.len())
            .map(|i| Group {
                limit: sets[i].3,
                most: sets[i].1,
                wants: sets[i].2,
                parent: (i + 1..sets.len()).find(|&j| !sets[i].0.is_disjoint(&sets[j].0)),
            })
            .collect();
        debug_assert!(self.groups.iter().zip(&sets).all(|(group, (set, ..))| {
            group
                .parent
                .is_none_or(|parent| set.is_subset(&sets[parent].0))
        }));
    }

    fn read_ends(&mut self) {
        let rows = self.problem.rows.len();
        for end in &self.problem.ends {
            let Some(&c) = self.places.get(&end.candidate) else {
                continue;
            };
            let to = &mut self.ends[c];
            to.least = end.least as usize;
            to.most = end.most.map_or(rows, |m| rows.min(m as usize));
            to.wants = i64::from(end.wants);
            let mut exactly = BTreeMap::new();
            for e in &end.exactly {
                if (to.least.max(1)..=to.most).contains(&(e.count as usize)) {
                    *exactly.entry(e.count as usize).or_default() += i64::from(e.wants);
                }
            }
            to.exactly = exactly
                .into_iter()
                .map(|(count, wants)| (wants, count))
                .collect();
            to.exactly.sort_unstable_by(|a, b| b.cmp(a));
        }
    }

    fn positions(&self, picks: &[u32]) -> Vec<usize> {
        picks
            .iter()
            .filter_map(|c| self.places.get(c).copied())
            .collect()
    }

    /// How many creatures chose each candidate.
    fn chosen(&self, picks: &[Vec<usize>]) -> Vec<usize> {
        let mut chosen = vec![0; self.candidates.len()];
        picks.iter().flatten().for_each(|c| chosen[*c] += 1);
        chosen
    }

    /// Creatures inside each limit over some candidates.
    fn grouped(&self, chosen: &[usize]) -> Vec<usize> {
        let mut inside = vec![0; self.groups.len()];
        for (end, count) in self.ends.iter().zip(chosen) {
            let mut at = end.group;
            while let Some(group) = at {
                inside[group] += count;
                at = self.groups[group].parent;
            }
        }
        inside
    }

    /// Whether these picks break no restriction.
    fn permits(&self, picks: &[Vec<usize>]) -> bool {
        let declared = picks.iter().filter(|p| !p.is_empty()).count();
        let chosen = self.chosen(picks);
        declared <= self.total
            && picks.iter().zip(&self.problem.rows).all(|(p, row)| {
                p.len() <= row.most as usize && (p.is_empty() || declared > row.others as usize)
            })
            && (self.ends.iter().zip(&chosen))
                .all(|(end, n)| *n == 0 || (end.least..=end.most).contains(n))
            && (self.groups.iter().zip(self.grouped(&chosen))).all(|(g, n)| n <= g.most)
    }

    /// How many requirements these picks obey.
    fn score(&self, picks: &[Vec<usize>]) -> i64 {
        let mut score = 0;
        self.count(picks, |_, wants| score += wants);
        score
    }

    /// The requirements these picks obey.
    fn obeyed(&self, picks: &[Vec<usize>]) -> Obeyed {
        let mut obeyed = Obeyed::new();
        self.count(picks, |requirement, wants| {
            obeyed.insert(requirement, wants);
        });
        obeyed.retain(|_, wants| *wants > 0);
        obeyed
    }

    /// Calls `obey` once for each requirement these picks serve.
    fn count(&self, picks: &[Vec<usize>], mut obey: impl FnMut(Requirement, i64)) {
        use Requirement::*;
        let attack = self.problem.act == Declaration::Attack;
        let chosen = self.chosen(picks);
        for (row, picked) in picks.iter().enumerate().filter(|(_, p)| !p.is_empty()) {
            let at = |c: &usize| self.worth[row][*c].unwrap_or(0);
            // An attacker attacks once, so its best candidate says it all.
            let best = picked.iter().map(at).max().filter(|_| attack);
            let wants = i64::from(self.problem.rows[row].wants) + best.unwrap_or(0);
            obey(Own(row as u32, None), wants);
            for c in picked.iter().filter(|_| !attack) {
                obey(Own(row as u32, Some(self.candidates[*c])), at(c));
            }
        }
        for (c, &n) in chosen.iter().enumerate().filter(|(_, n)| **n > 0) {
            obey(End(self.candidates[c], None), self.ends[c].wants);
            for (wants, count) in self.ends[c].exactly.iter().filter(|e| e.1 == n) {
                obey(End(self.candidates[c], Some(*count as u32)), *wants);
            }
        }
        for (group, n) in self.groups.iter().zip(self.grouped(&chosen)) {
            obey(Limit(group.limit), if n > 0 { group.wants } else { 0 });
        }
        for (at, limit) in (0..).zip(&self.problem.limits) {
            if limit.candidates.is_none() && !chosen.iter().all(|n| *n == 0) {
                obey(Limit(at), i64::from(limit.wants));
            }
        }
    }

    /// Every requirement some open pair serves, whether or not all can be
    /// obeyed together.
    fn asked(&self) -> Obeyed {
        let open = |worth: &Vec<Option<i64>>| {
            let all = 0..worth.len();
            all.filter(|c| worth[*c].is_some()).collect::<Vec<_>>()
        };
        let open: Vec<_> = self.worth.iter().map(open).collect();
        let mut asked = self.obeyed(&open);
        for c in open.into_iter().flatten() {
            for (wants, count) in &self.ends[c].exactly {
                let exactly = Some(*count as u32);
                asked.insert(Requirement::End(self.candidates[c], exactly), *wants);
            }
        }
        asked
    }
}

/// Feasibility first, then requirements obeyed, then draft picks kept.
type Gain = [i64; 3];

fn plus(a: Gain, b: Gain) -> Gain {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

struct Arc {
    from: usize,
    to: usize,
    room: usize,
    gain: Gain,
}

#[derive(Default)]
struct Flow {
    arcs: Vec<Arc>,
    out: Vec<Vec<usize>>,
}

impl Flow {
    fn node(&mut self) -> usize {
        self.out.push(vec![]);
        self.out.len() - 1
    }

    fn arc(&mut self, from: usize, to: usize, room: usize, gain: Gain) -> usize {
        let id = self.arcs.len();
        let back = gain.map(|g| -g);
        for (from, to, room, gain) in [(from, to, room, gain), (to, from, 0, back)] {
            self.out[from].push(self.arcs.len());
            self.arcs.push(Arc {
                from,
                to,
                room,
                gain,
            });
        }
        id
    }

    /// The first unit obeys `wants`; the rest are free.
    fn first(&mut self, from: usize, to: usize, first: usize, room: usize, wants: i64) {
        let first = if wants > 0 { first.min(room) } else { 0 };
        if first > 0 {
            self.arc(from, to, first, [0, wants, 0]);
        }
        if room > first {
            self.arc(from, to, room - first, [0; 3]);
        }
    }

    fn used(&self, arc: usize) -> usize {
        self.arcs[arc ^ 1].room
    }

    /// Fill along best paths until none gains. Each best path keeps the flow
    /// the best of its size, so no cycle ever gains.
    fn fill(&mut self, source: usize, sink: usize) -> Gain {
        let mut total = [0; 3];
        let mut steps = 0;
        loop {
            let mut best: Vec<Option<Gain>> = vec![None; self.out.len()];
            let mut via = vec![0; self.out.len()];
            let mut waiting = vec![false; self.out.len()];
            let mut queue = VecDeque::from([source]);
            best[source] = Some([0; 3]);
            while let Some(node) = queue.pop_front() {
                waiting[node] = false;
                let Some(at) = best[node] else { continue };
                steps += self.out[node].len();
                for &id in &self.out[node] {
                    let arc = &self.arcs[id];
                    if arc.room == 0 || arc.to == source {
                        continue;
                    }
                    let gain = plus(at, arc.gain);
                    if best[arc.to].is_none_or(|b| gain > b) {
                        best[arc.to] = Some(gain);
                        via[arc.to] = id;
                        if arc.to != sink && !std::mem::replace(&mut waiting[arc.to], true) {
                            queue.push_back(arc.to);
                        }
                    }
                }
            }
            let Some(gain) = best[sink].filter(|g| *g > [0; 3]) else {
                work::add(1, steps);
                return total;
            };
            let mut path = vec![];
            let mut node = sink;
            while node != source {
                path.push(via[node]);
                node = self.arcs[via[node]].from;
            }
            let units = path.iter().map(|id| self.arcs[*id].room).min().unwrap_or(0);
            for id in path {
                self.arcs[id].room -= units;
                self.arcs[id ^ 1].room += units;
            }
            total = plus(total, gain.map(|g| g * units as i64));
        }
    }
}

/// Some alike creatures. Without `counted`, the case already reserved them
/// room under the limit on creatures.
struct Supply {
    count: usize,
    most: usize,
    wants: i64,
    counted: bool,
}

/// Some alike candidates that a case holds between these counts. One that
/// must be chosen (`least` above 0) always earns `wants`.
#[derive(Clone)]
struct Part {
    count: usize,
    least: usize,
    most: usize,
    wants: i64,
    group: Option<usize>,
}

struct Routed {
    score: i64,
    /// By supply and part.
    units: Vec<Vec<usize>>,
    /// Creatures counted as declared, by supply.
    declared: Vec<usize>,
}

impl Board<'_> {
    /// The best flow for one case, or none when it can't hold.
    fn route(
        &self,
        supplies: &[Supply],
        parts: &[Part],
        worth: impl Fn(usize, usize) -> Option<Gain>,
        company: usize,
        room: usize,
    ) -> Option<Routed> {
        let any: usize = supplies.iter().map(|s| s.count * s.most).sum();
        let mut flow = Flow::default();
        let [source, sink, all, counted, root] = std::array::from_fn(|_| flow.node());
        flow.arc(source, all, company, [1, 0, 0]);
        flow.arc(source, all, any, [0; 3]);
        flow.arc(all, counted, room, [0; 3]);
        flow.first(root, sink, 1, any, self.total_wants);
        let groups: Vec<usize> = self.groups.iter().map(|_| flow.node()).collect();
        for (group, &node) in self.groups.iter().zip(&groups) {
            let to = group.parent.map_or(root, |p| groups[p]);
            flow.first(node, to, 1, group.most, group.wants);
        }
        let mut needed = company as i64;
        let mut score = 0;
        let ends: Vec<usize> = (parts.iter())
            .map(|part| {
                let node = flow.node();
                let to = part.group.map_or(root, |g| groups[g]);
                let least = part.count * part.least;
                if least > 0 {
                    needed += least as i64;
                    score += part.count as i64 * part.wants;
                    flow.arc(node, to, least, [1, 0, 0]);
                    flow.arc(node, to, part.count * part.most - least, [0; 3]);
                } else {
                    flow.first(node, to, part.count, part.count * part.most, part.wants);
                }
                node
            })
            .collect();
        let mut declared = vec![];
        let mut pairs = vec![];
        for (i, s) in supplies.iter().enumerate() {
            let node = flow.node();
            let from = if s.counted { counted } else { all };
            declared.push(flow.arc(from, node, s.count, [0, s.wants, 0]));
            flow.arc(source, node, s.count * (s.most - 1), [0; 3]);
            pairs.push(
                (ends.iter().zip(parts).enumerate())
                    .map(|(j, (&end, part))| {
                        worth(i, j).map(|gain| flow.arc(node, end, s.count * part.count, gain))
                    })
                    .collect::<Vec<_>>(),
            );
        }
        let gain = flow.fill(source, sink);
        (gain[0] == needed).then(|| Routed {
            score: score + gain[1],
            units: (pairs.iter())
                .map(|row| {
                    row.iter()
                        .map(|arc| arc.map_or(0, |a| flow.used(a)))
                        .collect()
                })
                .collect(),
            declared: declared.into_iter().map(|a| flow.used(a)).collect(),
        })
    }
}

/// Group positions by key, in order of first appearance.
fn kinds<K: Ord>(items: impl Iterator<Item = usize>, key: impl Fn(usize) -> K) -> Vec<Vec<usize>> {
    let mut order = BTreeMap::new();
    let mut kinds: Vec<Vec<usize>> = vec![];
    for item in items {
        let at = *order.entry(key(item)).or_insert_with(|| {
            kinds.push(vec![]);
            kinds.len() - 1
        });
        kinds[at].push(item);
    }
    kinds
}

/// One combination of the rules a flow can't state, by kind.
#[derive(Clone)]
struct Case {
    /// Creatures declared at least; those needing more company stay home.
    company: usize,
    /// How each kind of candidate is met; none until a flow breaks its rule.
    ends: Vec<Option<Vec<Part>>>,
    /// How many of a kind that can block several do block.
    rows: Vec<Option<usize>>,
}

struct Search<'a> {
    board: &'a Board<'a>,
    rows: Vec<Vec<usize>>,
    ends: Vec<Vec<usize>>,
    best: i64,
    plan: Option<Case>,
}

/// A solved case: the kinds and how each is used.
struct Plan {
    rows: Vec<Vec<usize>>,
    ends: Vec<Vec<usize>>,
    case: Case,
}

/// Every row and candidate settled: what `realize` fills.
struct Spec {
    company: usize,
    /// Rows that may be declared, and whether the case reserved them room.
    rows: Vec<Option<bool>>,
    ends: Vec<Option<Part>>,
}

impl Board<'_> {
    /// The best case scoring above `floor`.
    fn best_above(&self, floor: i64) -> Option<Plan> {
        let problem = self.problem;
        let wanted = |c: usize| self.ends[c].wants > 0 || !self.ends[c].exactly.is_empty();
        if floor >= 0
            && self.total_wants == 0
            && problem.rows.iter().all(|r| r.wants == 0)
            && self.groups.iter().all(|g| g.wants == 0)
            && !(0..self.ends.len()).any(wanted)
            && self.worth.iter().flatten().flatten().all(|w| *w == 0)
        {
            return None;
        }
        let rows = kinds((0..self.worth.len()).filter(|r| self.most[*r] > 0), |r| {
            let row = &problem.rows[r];
            (self.most[r], row.wants, row.others, &self.worth[r])
        });
        let ends = kinds(0..self.ends.len(), |c| {
            let column: Vec<_> = rows.iter().map(|kind| self.worth[kind[0]][c]).collect();
            (&self.ends[c], column)
        });
        let companies: BTreeSet<u32> = (rows.iter())
            .map(|kind| problem.rows[kind[0]].others)
            .chain([0])
            .collect();
        let mut search = Search {
            board: self,
            rows,
            ends,
            best: floor,
            plan: None,
        };
        for others in companies {
            let company = if others == 0 { 0 } else { others as usize + 1 };
            let case = Case {
                company,
                ends: (0..search.ends.len())
                    .map(|j| search.start(j, company))
                    .collect(),
                rows: vec![None; search.rows.len()],
            };
            search.explore(case);
        }
        search.plan.map(|case| Plan {
            rows: search.rows,
            ends: search.ends,
            case,
        })
    }
}

impl Search<'_> {
    fn end(&self, j: usize) -> &End {
        &self.board.ends[self.ends[j][0]]
    }

    fn worth(&self, i: usize, j: usize) -> Option<i64> {
        self.board.worth[self.rows[i][0]][self.ends[j][0]]
    }

    fn joins(&self, i: usize, company: usize) -> bool {
        let others = self.board.problem.rows[self.rows[i][0]].others as usize;
        others == 0 || others < company
    }

    /// Whether some requirement names this kind, beside exact counts.
    fn wanted(&self, j: usize) -> bool {
        self.end(j).wants > 0 || (0..self.rows.len()).any(|i| self.worth(i, j) > Some(0))
    }

    /// Whether choosing this kind could obey a rule that names no candidate of
    /// it: "blocks if able", or keeping another creature company.
    fn absorbs(&self, j: usize, company: usize) -> bool {
        let board = self.board;
        let mut group = self.end(j).group;
        while let Some(g) = group {
            if board.groups[g].wants > 0 {
                return true;
            }
            group = board.groups[g].parent;
        }
        company > 0
            || board.total_wants > 0
            || (0..self.rows.len()).any(|i| {
                self.worth(i, j).is_some() && board.problem.rows[self.rows[i][0]].wants > 0
            })
    }

    fn part(&self, j: usize, count: usize, least: usize, most: usize, wants: i64) -> Part {
        Part {
            count,
            least,
            most,
            wants,
            group: self.end(j).group,
        }
    }

    /// A kind no flow can break, or that nothing asks for, is settled at once.
    fn start(&self, j: usize, company: usize) -> Option<Vec<Part>> {
        let end = self.end(j);
        if end.least > end.most {
            return Some(vec![]);
        }
        if !end.exactly.is_empty() {
            return None;
        }
        if end.least < 2 {
            return Some(vec![self.part(
                j,
                self.ends[j].len(),
                0,
                end.most,
                end.wants,
            )]);
        }
        (!self.wanted(j) && !self.absorbs(j, company)).then(Vec::new)
    }

    /// Every way to divide a kind between met exactly, chosen and left alone.
    fn splits(&self, j: usize, company: usize) -> Vec<Vec<Part>> {
        let end = self.end(j);
        let mut splits = vec![(self.ends[j].len(), vec![])];
        for (wants, count) in &end.exactly {
            splits = (splits.into_iter())
                .flat_map(|(left, parts)| {
                    (0..=left).rev().map(move |n| {
                        let mut parts = parts.clone();
                        if n > 0 {
                            parts.push(self.part(j, n, *count, *count, end.wants + wants));
                        }
                        (left - n, parts)
                    })
                })
                .collect();
        }
        (splits.into_iter())
            .flat_map(|(left, parts)| {
                let least = if end.least < 2 { 0 } else { end.least };
                let counts = if least == 0 {
                    left..=left
                } else if self.wanted(j) {
                    0..=left
                } else if !self.absorbs(j, company) {
                    0..=0
                } else if end.most < self.board.problem.rows.len() {
                    0..=left
                } else {
                    // One of them can take every blocker of the others.
                    0..=left.min(1)
                };
                counts.rev().map(move |n| {
                    let mut parts = parts.clone();
                    if n > 0 {
                        parts.push(self.part(j, n, least, end.most, end.wants));
                    }
                    parts
                })
            })
            .collect()
    }

    /// The division a flow without this kind's rule already obeys.
    fn settled(&self, j: usize, units: &[usize], counts: &[usize]) -> Option<Vec<Part>> {
        let end = self.end(j);
        let all = self.ends[j].len();
        let sum: usize = units.iter().sum();
        if sum == 0 {
            return Some(vec![]);
        }
        if let Some((wants, count)) = end.exactly.first() {
            return (sum == count * all)
                .then(|| vec![self.part(j, all, *count, *count, end.wants + wants)]);
        }
        (1..=all)
            .rev()
            .find(|&n| {
                (n * end.least..=n * end.most).contains(&sum)
                    && units.iter().zip(counts).all(|(u, count)| *u <= count * n)
                    && (end.wants == 0 || n == sum.min(all))
            })
            .map(|n| vec![self.part(j, n, end.least, end.most, end.wants)])
    }

    fn explore(&mut self, case: Case) {
        let board = self.board;
        let open: Vec<usize> = (0..self.rows.len())
            .filter(|&i| self.joins(i, case.company))
            .collect();
        // Creatures that block one attacker each count as they flow.
        let limited = open.iter().map(|i| self.rows[*i].len()).sum::<usize>() > board.total;
        let reserved: usize = case.rows.iter().flatten().sum();
        let supplies: Vec<Supply> = (open.iter())
            .map(|&i| {
                let row = self.rows[i][0];
                Supply {
                    count: case.rows[i].unwrap_or(self.rows[i].len()),
                    most: board.most[row],
                    wants: i64::from(board.problem.rows[row].wants),
                    counted: case.rows[i].is_none(),
                }
            })
            .collect();
        let mut of = vec![];
        let mut parts = vec![];
        for (j, decided) in case.ends.iter().enumerate() {
            let end = self.end(j);
            // Without its rule, a kind earns the most it ever could.
            let exact = end.exactly.first().map_or(0, |e| e.0);
            let loose = || vec![self.part(j, self.ends[j].len(), 0, end.most, end.wants + exact)];
            for part in decided.clone().unwrap_or_else(loose) {
                of.push(j);
                parts.push(part);
            }
        }
        let gain = |i: usize, p: usize| self.worth(open[i], of[p]).map(|w| [0, w, 0]);
        let Some(routed) = board.route(
            &supplies,
            &parts,
            gain,
            case.company,
            board.total - reserved,
        ) else {
            return;
        };
        if routed.score <= self.best {
            return;
        }
        let counts: Vec<usize> = supplies.iter().map(|s| s.count).collect();
        let mut solved = case.clone();
        for p in 0..parts.len() {
            let j = of[p];
            if case.ends[j].is_some() {
                continue;
            }
            let units: Vec<usize> = routed.units.iter().map(|row| row[p]).collect();
            let Some(settled) = self.settled(j, &units, &counts) else {
                for split in self.splits(j, case.company) {
                    let mut next = case.clone();
                    next.ends[j] = Some(split);
                    self.explore(next);
                }
                return;
            };
            parts[p].count = settled.first().map_or(1, |part| part.count);
            solved.ends[j] = Some(settled);
        }
        if limited && !self.fits(&case, &mut solved, &open, &supplies, &parts, &routed) {
            // Creatures that block several count once: fix how many block.
            let i = (open.iter().copied().zip(&supplies))
                .find(|(i, s)| s.most > 1 && case.rows[*i].is_none())
                .expect("only an undecided kind can miscount")
                .0;
            for count in (0..=self.rows[i].len().min(board.total - reserved)).rev() {
                let mut next = case.clone();
                next.rows[i] = Some(count);
                self.explore(next);
            }
            return;
        }
        self.best = routed.score;
        self.plan = Some(solved);
    }

    /// Whether few enough creatures can carry this flow under the limit on
    /// creatures; if so, `solved` says how many of each kind.
    fn fits(
        &self,
        case: &Case,
        solved: &mut Case,
        open: &[usize],
        supplies: &[Supply],
        parts: &[Part],
        routed: &Routed,
    ) -> bool {
        let mut held = 0;
        let mut declared = 0;
        for (s, (&i, supply)) in open.iter().zip(supplies).enumerate() {
            let units: usize = routed.units[s].iter().sum();
            let count = if supply.most == 1 {
                units
            } else if let Some(count) = case.rows[i] {
                count
            } else {
                let wanted = if supply.wants > 0 {
                    routed.declared[s]
                } else {
                    0
                };
                let shares = routed.units[s].iter().zip(parts);
                let count = (shares.map(|(u, part)| u.div_ceil(part.count)))
                    .fold(units.div_ceil(supply.most).max(wanted), usize::max);
                solved.rows[i] = Some(count);
                count
            };
            held += count;
            declared += count.min(units);
        }
        // Let more of a kind share its blocks until there is company enough.
        for (s, (&i, supply)) in open.iter().zip(supplies).enumerate() {
            if let (None, Some(count)) = (case.rows[i], &mut solved.rows[i]) {
                let units: usize = routed.units[s].iter().sum();
                let more = (case.company.saturating_sub(declared))
                    .min(units.min(supply.count).saturating_sub(*count));
                *count += more;
                held += more;
                declared += more;
            }
        }
        held <= self.board.total && declared >= case.company
    }
}

impl Board<'_> {
    /// Settle each row and candidate the way the draft uses them.
    fn drafted(&self) -> Spec {
        let chosen = self.chosen(&self.picks);
        let declared: Vec<usize> = (0..self.picks.len())
            .filter(|r| !self.picks[*r].is_empty())
            .collect();
        let company = (declared.iter())
            .map(|r| self.problem.rows[*r].others as usize)
            .filter(|others| (1..declared.len()).contains(others))
            .max()
            .map_or(0, |others| others + 1);
        let several = (declared.iter().copied()).filter(|r| self.most[*r] > 1);
        let blocking: BTreeSet<usize> = several.take(self.total).collect();
        Spec {
            company,
            rows: self.spec_rows(company, |r| blocking.contains(&r)),
            ends: (self.ends.iter().zip(&chosen))
                .map(|(end, &n)| {
                    let exact = end.exactly.iter().find(|(_, count)| *count == n);
                    let (least, most) = match exact {
                        Some(_) => (n, n),
                        None if end.least < 2 => (0, end.most),
                        None if (end.least..=end.most).contains(&n) => (end.least, end.most),
                        None => return None,
                    };
                    Some(Part {
                        count: 1,
                        least,
                        most,
                        wants: end.wants + exact.map_or(0, |e| e.0),
                        group: end.group,
                    })
                })
                .collect(),
        }
    }

    /// Settle a solved case on the rows and candidates the draft uses most.
    fn planned(&self, plan: &Plan) -> Spec {
        let chosen = self.chosen(&self.picks);
        let mut blocking = BTreeSet::new();
        for (kind, count) in plan.rows.iter().zip(&plan.case.rows) {
            let mut kind = kind.clone();
            kind.sort_by_key(|r| self.picks[*r].is_empty());
            blocking.extend(kind.into_iter().take(count.unwrap_or(0)));
        }
        let mut ends = vec![None; self.ends.len()];
        for (kind, parts) in plan.ends.iter().zip(&plan.case.ends) {
            let mut left = kind.clone();
            for part in parts.iter().flatten() {
                // Exact counts take the nearest candidates, others the most chosen.
                let exact = part.least > 0 && part.least == part.most;
                let far = |c: &usize| {
                    if exact {
                        chosen[*c].abs_diff(part.least)
                    } else {
                        self.picks.len() - chosen[*c]
                    }
                };
                left.sort_by_key(far);
                for c in left.drain(..part.count) {
                    ends[c] = Some(Part {
                        count: 1,
                        ..part.clone()
                    });
                }
            }
        }
        Spec {
            company: plan.case.company,
            rows: self.spec_rows(plan.case.company, |r| blocking.contains(&r)),
            ends,
        }
    }

    fn spec_rows(&self, company: usize, blocking: impl Fn(usize) -> bool) -> Vec<Option<bool>> {
        let others = |r: usize| self.problem.rows[r].others as usize;
        let joins = |r: usize| self.most[r] > 0 && (others(r) == 0 || others(r) < company);
        let limited = (0..self.most.len()).filter(|r| joins(*r)).count() > self.total;
        (0..self.most.len())
            .map(|r| {
                let several = limited && self.most[r] > 1;
                (joins(r) && (!several || blocking(r))).then_some(several)
            })
            .collect()
    }

    /// The best declaration of a settled case that keeps the most of the
    /// draft, with what the flow counts it for.
    fn realize(&self, spec: &Spec) -> Option<(i64, Vec<Vec<usize>>)> {
        let problem = self.problem;
        let open = (0..spec.rows.len()).filter(|r| spec.rows[*r].is_some());
        let rows = kinds(open, |r| {
            let mut kept = self.picks[r].clone();
            kept.sort_unstable();
            let row = &problem.rows[r];
            (self.most[r], row.wants, spec.rows[r], &self.worth[r], kept)
        });
        let keeps = |kind: &Vec<usize>, c: usize| self.picks[kind[0]].contains(&c);
        let ends = kinds(
            (0..spec.ends.len()).filter(|c| spec.ends[*c].is_some()),
            |c| {
                let column: Vec<_> = (rows.iter())
                    .map(|kind| (self.worth[kind[0]][c], keeps(kind, c)))
                    .collect();
                let part = spec.ends[c]
                    .as_ref()
                    .map(|p| (p.least, p.most, p.wants, p.group));
                (part, column)
            },
        );
        let supplies: Vec<Supply> = (rows.iter())
            .map(|kind| Supply {
                count: kind.len(),
                most: self.most[kind[0]],
                wants: i64::from(problem.rows[kind[0]].wants),
                counted: spec.rows[kind[0]] == Some(false),
            })
            .collect();
        let parts: Vec<Part> = (ends.iter())
            .filter_map(|kind| {
                let part = spec.ends[kind[0]].clone()?;
                Some(Part {
                    count: kind.len(),
                    ..part
                })
            })
            .collect();
        let held = (supplies.iter().filter(|s| !s.counted))
            .map(|s| s.count)
            .sum::<usize>();
        let worth = |i: usize, j: usize| {
            let (row, c) = (&rows[i], ends[j][0]);
            self.worth[row[0]][c].map(|w| [0, w, i64::from(keeps(row, c))])
        };
        let room = self.total.saturating_sub(held);
        let routed = self.route(&supplies, &parts, worth, spec.company, room)?;
        Some((routed.score, self.deal(&rows, &ends, &routed.units)))
    }

    /// Turn units between kinds into picks. Dealing a kind's units round its
    /// candidates gives each an even share, at most one from each creature;
    /// dealing them round its creatures then never repeats a pick.
    fn deal(
        &self,
        rows: &[Vec<usize>],
        ends: &[Vec<usize>],
        units: &[Vec<usize>],
    ) -> Vec<Vec<usize>> {
        let mut shares = vec![vec![0; self.candidates.len()]; rows.len()];
        for (j, kind) in ends.iter().enumerate() {
            let mut turn = kind.iter().cycle();
            for (row, share) in units.iter().zip(&mut shares) {
                for c in turn.by_ref().take(row[j]) {
                    share[*c] += 1;
                }
            }
        }
        let mut picks = vec![vec![]; self.picks.len()];
        for (kind, share) in rows.iter().zip(shares) {
            let mut turn = kind.iter().cycle();
            for (c, count) in share.into_iter().enumerate() {
                for r in turn.by_ref().take(count) {
                    picks[*r].push(c);
                }
            }
        }
        picks
    }
}

/// Flows run and arcs looked at, so a test can hold the solver to its bound.
pub mod work {
    #[cfg(feature = "test-intents")]
    thread_local! {
        static DONE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    }
    #[cfg(feature = "test-intents")]
    pub(super) fn add(flows: usize, steps: usize) {
        DONE.with(|d| d.set((d.get().0 + flows, d.get().1 + steps)));
    }
    #[cfg(not(feature = "test-intents"))]
    pub(super) fn add(_: usize, _: usize) {}
    /// The flows and steps since the last call.
    #[cfg(feature = "test-intents")]
    pub fn take() -> (usize, usize) {
        DONE.with(std::cell::Cell::take)
    }
}
