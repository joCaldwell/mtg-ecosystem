//! The combat declaration solver against every declaration of small boards,
//! and against its work limit on wide ones.
use mtg_contracts::kir::Declaration;
use mtg_view::declare::{broken, repair, unmet, work};
use mtg_view::*;
use std::collections::{BTreeMap, BTreeSet};

type Picks = Vec<Vec<u32>>;

struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: u32) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.0 >> 32) as u32) % sides
    }
    /// A number from 1 to `most`, one time in `odds`; else 0.
    fn rare(&mut self, odds: u32, most: u32) -> u32 {
        if self.roll(odds) == 0 {
            1 + self.roll(most)
        } else {
            0
        }
    }
}

fn row(subject: u32, allowed: Vec<u32>, most: u32, wants: u32, others: u32) -> DeclareRow {
    DeclareRow {
        subject,
        allowed,
        most,
        wants,
        others,
    }
}
fn end(candidate: u32, least: u32, wants: u32, exactly: &[(u32, u32)]) -> DeclareEnd {
    let exactly = exactly
        .iter()
        .map(|&(count, wants)| DeclareExactly { count, wants });
    DeclareEnd {
        candidate,
        least,
        most: None,
        wants,
        exactly: exactly.collect(),
    }
}
fn limit(candidates: Option<Vec<u32>>, most: Option<u32>, wants: u32) -> DeclareLimit {
    DeclareLimit {
        subjects: vec![],
        candidates,
        most,
        wants,
    }
}
fn problem(act: Declaration, rows: Vec<DeclareRow>, ends: Vec<DeclareEnd>) -> Declare {
    Declare {
        act,
        rows,
        pairs: vec![],
        prices: vec![],
        ends,
        limits: vec![],
        default: None,
    }
}

/// Up to four creatures and three candidates, with every part of the shape.
/// Few distinct values, so that alike creatures are common.
fn small(dice: &mut Dice) -> Declare {
    let blocks = dice.roll(3) > 0;
    let (rows, ends) = (1 + dice.roll(4), 1 + dice.roll(3));
    let mut p = problem(Declaration::Attack, vec![], vec![]);
    if blocks {
        p.act = Declaration::Block;
    }
    let several = if blocks { dice.rare(2, 2) } else { 0 };
    for r in 0..rows {
        let allowed: Vec<u32> = (0..ends).filter(|_| dice.roll(5) > 0).collect();
        let most = 1 + if dice.roll(2) == 0 { several } else { 0 };
        let (wants, others) = (dice.rare(3, 2), dice.rare(6, 2));
        let price = dice.rare(5, 2);
        for &candidate in &allowed {
            let wants = dice.rare(5, 2);
            let charge = if dice.roll(3) == 0 { price } else { 0 };
            if wants + charge > 0 {
                p.pairs.push(DeclarePair {
                    row: r,
                    candidate,
                    wants,
                    charge,
                });
            }
        }
        p.rows.push(row(10 + r, allowed, most, wants, others));
    }
    for c in 0..ends {
        if dice.roll(3) > 0 {
            let exactly = [(1, dice.rare(6, 2)), (2, dice.rare(5, 2))];
            let exactly: Vec<_> = exactly.into_iter().filter(|e| e.1 > 0).collect();
            let least = 1 + dice.rare(2, 2);
            let mut at = end(c, least, dice.rare(3, 2), &exactly);
            at.most = Some(dice.rare(5, 3)).filter(|m| *m > 0);
            p.ends.push(at);
        }
    }
    if dice.roll(3) == 0 {
        let most = (dice.roll(4) > 0).then_some(dice.roll(4));
        p.limits.push(limit(None, most, dice.rare(3, 2)));
    }
    // A defending player's candidates, and one of them inside.
    for size in [1, 2].into_iter().filter(|s| !blocks && *s <= ends) {
        if dice.roll(3) == 0 {
            let most = (dice.roll(4) > 0).then_some(dice.roll(3));
            p.limits
                .push(limit(Some((0..size).collect()), most, dice.rare(3, 2)));
        }
    }
    p
}

fn every(rows: &[DeclareRow]) -> Vec<Picks> {
    rows.iter().fold(vec![vec![]], |all, row| {
        let subsets = (0..1u32 << row.allowed.len()).filter(|s| s.count_ones() <= row.most);
        let picked = subsets.map(|s| {
            let bits = row.allowed.iter().enumerate();
            bits.filter(|(i, _)| s >> i & 1 == 1)
                .map(|(_, c)| *c)
                .collect::<Vec<_>>()
        });
        let picked: Vec<_> = picked.collect();
        all.iter()
            .flat_map(|d| {
                picked
                    .iter()
                    .map(move |p| [d.as_slice(), std::slice::from_ref(p)].concat())
            })
            .collect()
    })
}

/// The rules read straight off the shape: the requirements obeyed, or none
/// when a restriction is broken. All that an attack obeys is one entry.
fn obeyed(p: &Declare, picks: &Picks) -> Option<BTreeMap<Requirement, u32>> {
    let declared = picks.iter().filter(|r| !r.is_empty()).count() as u32;
    let mut obeyed = BTreeMap::new();
    let mut obey = |requirement, wants| *obeyed.entry(requirement).or_default() += wants;
    for (r, row) in p.rows.iter().enumerate() {
        if picks[r].is_empty() {
            continue;
        }
        if declared <= row.others {
            return None;
        }
        obey(Requirement::Own(r as u32, None), row.wants);
        let own = p.pairs.iter().filter(|q| q.row as usize == r);
        for q in own.filter(|q| picks[r].contains(&q.candidate)) {
            let at = (p.act == Declaration::Block).then_some(q.candidate);
            obey(Requirement::Own(q.row, at), q.wants);
        }
    }
    for e in &p.ends {
        let n = picks
            .iter()
            .flatten()
            .filter(|c| **c == e.candidate)
            .count() as u32;
        if n > 0 {
            if n < e.least || e.most.is_some_and(|m| n > m) {
                return None;
            }
            obey(Requirement::End(e.candidate, None), e.wants);
            for x in e.exactly.iter().filter(|x| x.count == n) {
                obey(Requirement::End(e.candidate, Some(n)), x.wants);
            }
        }
    }
    for (at, l) in (0..).zip(&p.limits) {
        let inside = |c: &u32| l.candidates.as_ref().is_none_or(|all| all.contains(c));
        let n = picks.iter().filter(|r| r.iter().any(inside)).count() as u32;
        if l.most.is_some_and(|m| n > m) {
            return None;
        }
        obey(Requirement::Limit(at), if n > 0 { l.wants } else { 0 });
    }
    Some(obeyed)
}

fn payments(p: &Declare, picks: &Picks) -> BTreeSet<(u32, u32)> {
    let paid = p.pairs.iter().filter(|q| q.charge > 0);
    paid.filter(|q| picks[q.row as usize].contains(&q.candidate))
        .map(|q| (q.row, q.charge))
        .collect()
}

#[test]
fn the_solver_agrees_with_every_declaration() {
    let mut boards = vec![
        // One creature that can block two attackers is not two blockers.
        problem(
            Declaration::Block,
            vec![row(10, vec![0, 1], 2, 0, 0)],
            vec![end(0, 2, 1, &[]), end(1, 2, 1, &[])],
        ),
        // Blocking a plain menace attacker keeps another blocker company.
        problem(
            Declaration::Block,
            vec![
                row(10, vec![0], 1, 1, 1),
                row(11, vec![1], 1, 0, 0),
                row(12, vec![1], 1, 0, 0),
            ],
            vec![end(1, 2, 0, &[])],
        ),
        // Four blockers can meet two of three wanted menace attackers.
        problem(
            Declaration::Block,
            (0..4)
                .map(|r| row(10 + r, vec![0, 1, 2], 1, 0, 0))
                .collect(),
            (0..3).map(|c| end(c, 2, 1, &[])).collect(),
        ),
        // Five creatures that block if able, and room for exactly two on each.
        problem(
            Declaration::Block,
            (0..5)
                .map(|r| row(10 + r, vec![0, 1, 2], 1, 1, 0))
                .collect(),
            (0..3)
                .map(|c| DeclareEnd {
                    most: Some(2),
                    ..end(c, 2, 0, &[])
                })
                .collect(),
        ),
    ];
    let mut dice = Dice(20261222);
    boards.extend((0..4000).map(|_| small(&mut dice)));
    for p in boards {
        let all = every(&p.rows);
        let scored: Vec<_> = all
            .iter()
            .map(|d| (d, obeyed(&p, d), payments(&p, d)))
            .map(|(d, met, paid)| (d, met.as_ref().map(|m| m.values().sum()), paid, met))
            .collect();
        let legal_ones = scored.iter().filter(|(d, ..)| repair(&p, d) == **d);
        let legal_ones: Vec<_> = legal_ones.map(|(.., met)| met).collect();
        let mut best = BTreeMap::new();
        for (draft, score, paid, met) in &scored {
            // CR 508.1d, 509.1c: only payments the draft makes count.
            let target: u32 = *best.entry(paid.clone()).or_insert_with(|| {
                let open = scored
                    .iter()
                    .filter(|(_, _, other, _)| other.is_subset(paid));
                open.filter_map(|(_, score, ..)| *score).max().unwrap()
            });
            let legal = *score == Some(target);
            let shape: Shape = Shape::Declare(p.clone());
            let answer = Answer::Pick {
                picks: draft.to_vec(),
            };
            assert_eq!(shape.check(&answer).is_ok(), legal, "{draft:?} of {p:?}");
            let repaired = repair(&p, draft);
            if legal {
                assert_eq!(repaired, **draft, "{p:?}");
            } else {
                let answer = Answer::Pick {
                    picks: repaired.clone(),
                };
                assert_eq!(shape.check(&answer), Ok(()), "{draft:?} of {p:?}");
                assert!(
                    payments(&p, &repaired).is_subset(paid),
                    "{draft:?} of {p:?}"
                );
            }
            let restricted = broken(&p, draft).is_some();
            assert_eq!(restricted, score.is_none(), "{draft:?} of {p:?}");
            let missing = unmet(&p, draft);
            let shortfall = score.map_or(0, |score| target - score);
            assert_eq!(
                missing.as_ref().map_or(0, |m| m.shortfall),
                shortfall,
                "{draft:?} of {p:?}"
            );
            // Some best declaration for the draft obeys all of each one
            // creature's way, and what the draft obeys unless it gives that up.
            let times = |met: &Option<BTreeMap<_, u32>>, r: &Requirement| {
                met.iter().find_map(|met| met.get(r).copied()).unwrap_or(0)
            };
            let obeys = |way: &Vec<Requirement>, given_up| {
                scored.iter().any(|(_, score, other, after)| {
                    *score == Some(target)
                        && other.is_subset(paid)
                        && way.iter().all(|r| times(after, r) > times(met, r))
                        && (given_up > 0
                            || (met.iter().flatten()).all(|(r, n)| times(after, r) >= *n))
                })
            };
            match missing.map(|m| m.closing) {
                None => {}
                Some(Closing::One { ways, given_up }) => assert!(
                    !ways.is_empty() && ways.iter().all(|way| obeys(way, given_up)),
                    "{ways:?} for {draft:?} of {p:?}"
                ),
                // "Must" holds whatever else is declared or paid for.
                Some(Closing::All(gained)) => assert!(
                    !gained.is_empty()
                        && (legal_ones.iter())
                            .all(|after| gained.iter().all(|r| times(after, r) > times(met, r))),
                    "{gained:?} for {draft:?} of {p:?}"
                ),
                Some(Closing::Several { gained, .. }) => {
                    assert!(!gained.is_empty(), "{draft:?} of {p:?}")
                }
            }
        }
    }
}

/// Four players, 200 creatures in ten kinds, three planeswalkers each: the
/// first two opponents goad, attacking the first costs, and the last lets two
/// creatures attack them.
fn wide_attack() -> Declare {
    let mut p = problem(Declaration::Attack, vec![], vec![]);
    for r in 0..200 {
        let kind = r % 10;
        let allowed: Vec<u32> = (0..12).filter(|c| kind < 8 || c % 4 != kind - 7).collect();
        let goaded = [kind & 1, kind >> 1 & 1];
        for &candidate in &allowed {
            let elsewhere = if candidate == 0 { goaded[1] } else { goaded[0] };
            let both = goaded[0] + goaded[1];
            let wants = match candidate {
                0 | 4 => elsewhere,
                8 => both,
                _ => 0,
            };
            let charge = if candidate < 4 { candidate + 1 } else { 0 };
            if wants + charge > 0 {
                p.pairs.push(DeclarePair {
                    row: r,
                    candidate,
                    wants,
                    charge,
                });
            }
        }
        let wants = goaded[0] + goaded[1] + (kind >> 2 & 1);
        p.rows.push(row(100 + r, allowed, 1, wants, 0));
    }
    p.limits.push(limit(Some(vec![8]), Some(2), 0));
    p
}

/// 200 creatures in ten kinds, two of them at a price, against 40 attackers
/// in eight kinds: two with menace that must be blocked, one that all able
/// creatures block, one to be blocked by exactly one, and four others.
fn wide_block() -> Declare {
    let mut p = problem(Declaration::Block, vec![], vec![]);
    for r in 0..200 {
        let kind = r % 10;
        let allowed: Vec<u32> = (0..40)
            .filter(|c| kind % 4 > 0 || c % 8 != 4 + kind / 4)
            .collect();
        for &candidate in &allowed {
            let (wants, charge) = (u32::from(candidate % 8 == 2), u32::from(kind < 2));
            if wants + charge > 0 {
                p.pairs.push(DeclarePair {
                    row: r,
                    candidate,
                    wants,
                    charge,
                });
            }
        }
        p.rows
            .push(row(100 + r, allowed, 1 + kind % 3, u32::from(kind > 6), 0));
    }
    for c in 0..40 {
        match c % 8 {
            0 => p.ends.push(end(c, 2, 1, &[])),
            1 => p.ends.push(end(c, 2, 2, &[])),
            3 => p.ends.push(end(c, 1, 0, &[(1, 1)])),
            7 => p.ends.push(end(c, 2, 0, &[])),
            _ => {}
        }
    }
    p
}

#[test]
fn wide_boards_stay_inside_the_work_limit() {
    // Twenty creatures paid for and the rest at the opponent who lets two in;
    // and twenty priced creatures, with every free one, on plain attackers.
    let attack = (0..200).map(|r| vec![if r < 20 { 0 } else { 8 }]).collect();
    let blocks: Picks = (0..200)
        .map(|r| {
            if r % 10 < 2 && r >= 100 {
                vec![]
            } else {
                vec![5 + r % 8 / 2 * 8]
            }
        })
        .collect();
    let boards = [
        (wide_attack(), attack, 1, 10_000, 40_000),
        (wide_block(), blocks, 100, 250_000, 500_000),
    ];
    for (p, draft, cases, checked, repaired) in boards {
        let shape: Shape = Shape::Declare(p.clone());
        let check = |picks: &Picks| {
            let answer = Answer::Pick {
                picks: picks.clone(),
            };
            shape.check(&answer).is_ok()
        };
        for draft in [vec![vec![]; 200], draft] {
            work::take();
            check(&draft);
            let mut taken = vec![work::take()];
            let fixed = repair(&p, &draft);
            let (_, steps) = work::take();
            assert!(steps <= repaired, "{steps} steps");
            assert!(check(&fixed));
            taken.push(work::take());
            for (flows, steps) in taken {
                assert!(
                    flows <= cases && steps <= checked,
                    "{flows} cases, {steps} steps"
                );
            }
        }
    }
}

#[test]
fn a_repaired_draft_keeps_what_it_can() {
    let rows = (0..3).map(|r| row(10 + r, vec![0, 1], 1, 0, 0)).collect();
    let mut p = problem(Declaration::Attack, rows, vec![]);
    p.limits.push(limit(None, Some(2), 0));
    let draft = vec![vec![1], vec![0], vec![1]];
    let fixed = repair(&p, &draft);
    let kept = fixed.iter().zip(&draft).filter(|(f, d)| f == d).count();
    assert_eq!(kept, 2, "{fixed:?}");
    // An altered save may price a row that isn't there.
    p.pairs.push(DeclarePair {
        row: 9,
        candidate: 0,
        wants: 1,
        charge: 1,
    });
    assert_eq!(repair(&p, &draft), fixed);
}

/// CR 508.1d: any one of three will do where only one may attack.
#[test]
fn creatures_that_must_attack_under_a_limit_are_alternatives() {
    let rows = (0..3).map(|r| row(10 + r, vec![0], 1, 1, 0)).collect();
    let mut p = problem(Declaration::Attack, rows, vec![]);
    p.limits.push(limit(None, Some(1), 0));
    let unmet = unmet(&p, &[vec![], vec![], vec![]]).unwrap();
    let ways = (0..3)
        .map(|row| vec![Requirement::Own(row, None)])
        .collect();
    assert_eq!(unmet.closing, Closing::One { ways, given_up: 0 });
}
