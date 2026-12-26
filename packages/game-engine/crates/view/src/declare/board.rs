//! Indexed declaration board, restriction checking, and requirement scoring.
use std::collections::{BTreeMap, BTreeSet};

use mtg_contracts::kir::Declaration;

use super::Obeyed;
use crate::{Declare, Requirement};

/// Requirements obeyed and room left by one candidate being chosen.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct End {
    pub(super) least: usize,
    pub(super) most: usize,
    pub(super) wants: i64,
    /// Requirements to be chosen by exactly this many, largest first.
    pub(super) exactly: Vec<(i64, usize)>,
    /// The smallest limit over some candidates that holds it.
    pub(super) group: Option<usize>,
}

/// A limit over some candidates, inside the next larger one.
pub(super) struct Group {
    /// Its place among the problem's limits.
    pub(super) limit: u32,
    pub(super) most: usize,
    pub(super) wants: i64,
    pub(super) parent: Option<usize>,
}

/// The problem by position, holding only the pairs one draft may use: the
/// free ones, and those whose price it elected.
pub(super) struct Board<'a> {
    pub(super) problem: &'a Declare,
    pub(super) candidates: Vec<u32>,
    pub(super) places: BTreeMap<u32, usize>,
    /// The draft's usable picks.
    pub(super) picks: Vec<Vec<usize>>,
    /// Row by candidate: what the pair obeys, or `None` when it is closed.
    pub(super) worth: Vec<Vec<Option<i64>>>,
    pub(super) most: Vec<usize>,
    pub(super) ends: Vec<End>,
    pub(super) groups: Vec<Group>,
    /// Creatures the whole declaration may hold, and what one of them obeys.
    pub(super) total: usize,
    pub(super) total_wants: i64,
}

impl<'a> Board<'a> {
    pub(super) fn new(problem: &'a Declare, draft: &[Vec<u32>]) -> Self {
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
            if !limit.subjects.is_empty() {
                continue;
            }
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

    pub(super) fn positions(&self, picks: &[u32]) -> Vec<usize> {
        picks
            .iter()
            .filter_map(|c| self.places.get(c).copied())
            .collect()
    }

    /// How many creatures chose each candidate.
    pub(super) fn chosen(&self, picks: &[Vec<usize>]) -> Vec<usize> {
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
    pub(super) fn permits(&self, picks: &[Vec<usize>]) -> bool {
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
    pub(super) fn score(&self, picks: &[Vec<usize>]) -> i64 {
        let mut score = 0;
        self.count(picks, |_, wants| score += wants);
        score
    }

    /// The requirements these picks obey.
    pub(super) fn obeyed(&self, picks: &[Vec<usize>]) -> Obeyed {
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
            if !limit.subjects.is_empty() {
                if picks.iter().zip(&self.problem.rows).any(|(picked, row)| {
                    limit.subjects.contains(&row.subject)
                        && picked.iter().any(|c| {
                            limit
                                .candidates
                                .as_ref()
                                .is_some_and(|cs| cs.contains(&self.candidates[*c]))
                        })
                }) {
                    obey(Limit(at), i64::from(limit.wants));
                }
            } else if limit.candidates.is_none() && !chosen.iter().all(|n| *n == 0) {
                obey(Limit(at), i64::from(limit.wants));
            }
        }
    }

    /// Every requirement some open pair serves, whether or not all can be
    /// obeyed together.
    pub(super) fn asked(&self) -> Obeyed {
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
