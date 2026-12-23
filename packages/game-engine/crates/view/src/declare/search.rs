//! Case search over non-flow declaration constraints and declaration realization.
use std::collections::BTreeSet;

use super::board::{Board, End};
use super::flow::{Part, Routed, Supply, kinds};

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
pub(super) struct Plan {
    rows: Vec<Vec<usize>>,
    ends: Vec<Vec<usize>>,
    case: Case,
}

/// Every row and candidate settled: what `realize` fills.
pub(super) struct Spec {
    company: usize,
    /// Rows that may be declared, and whether the case reserved them room.
    rows: Vec<Option<bool>>,
    ends: Vec<Option<Part>>,
}

impl Board<'_> {
    /// The best case scoring above `floor`.
    pub(super) fn best_above(&self, floor: i64) -> Option<Plan> {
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
    pub(super) fn drafted(&self) -> Spec {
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
    pub(super) fn planned(&self, plan: &Plan) -> Spec {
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
    pub(super) fn realize(&self, spec: &Spec) -> Option<(i64, Vec<Vec<usize>>)> {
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
