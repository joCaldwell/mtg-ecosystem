//! Automated seats. Every automated seat decides through one `SeatPolicy`:
//! the seat's permitted wire `Observation` (its `decision` carries the legal
//! candidates and answer shape), a per-decision seed and a deadline in, an
//! `Answer` out. The worker submits that answer through the same validated
//! command path as a human seat.
use mtg_contracts::{CardKind, Color, Quantity};
use mtg_core::{
    Action, Answer, Candidate, CommittedObservation, Decision, Declare, Flag, JointRule, ManaHint,
    ObjectHandle, Observation, PayAnswer, PayStep, PermittedView, Reason, Shape, Slot, TurnStep,
    Viewer, VisibleObject, VisiblePickFate, Zone, declare,
};
use std::collections::BTreeMap;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

/// One automated decision's inputs. Nothing beyond the seat's permitted view.
pub struct PolicyInput<'a> {
    pub seat: u8,
    pub observation: &'a Observation,
    /// Deterministic per (match, seat, decision); never derived from the
    /// match's private seed.
    pub seed: u64,
    /// An answer after this instant is discarded for the scripted fallback.
    pub deadline: Instant,
}

/// The seam a scripted bot, an in-process model or a local inference service
/// implements. `decide` may block until `input.deadline`; wrap a policy that
/// can overrun it in [`Threaded`].
pub trait SeatPolicy: Send {
    fn decide(&mut self, input: &PolicyInput<'_>) -> Result<Answer, String>;
}

/// The scripted seat: plain heuristics over the seat's permitted view. On its
/// own main phase with an empty stack it plays a land, then casts the most
/// expensive spell its mana could cover, then activates offered abilities;
/// it attacks planeswalkers it can remove, then the lowest-life opponent,
/// when no untapped blocker there would eat the attacker, blocks when the
/// blocker survives or a lethal attack must be chumped, and points targets
/// and choices at opponents. It skips casts core's hint marks short, and each
/// priority action is tried once a turn, so a cast whose payment rewinds is
/// never offered again in a loop.
/// After [`PAY_FINISHES`] failed finishes a payment is cancelled.
/// Anything it can't answer goes to [`fallback`].
#[derive(Clone, Default)]
pub struct Scripted {
    /// The turn `tried` belongs to.
    turn: u64,
    /// Priority actions already taken this turn; a cast by Oracle ID, since
    /// a rewound card returns to hand as a new object (CR 400.7).
    tried: Vec<String>,
    /// Colors the payment in progress still lacks, for a mana color choice.
    needed: Vec<Color>,
    /// Finishes with nothing left to pay since the last priority decision.
    finishes: u32,
}
/// After this many finishes with nothing left to pay, nested mana-ability
/// payments included, a payment is cancelled (CR 734.1) and an attack or
/// block is cut to its minimum. A source whose own cost can't be met
/// otherwise rewinds and is offered again forever.
pub const PAY_FINISHES: u32 = 8;
impl SeatPolicy for Scripted {
    fn decide(&mut self, input: &PolicyInput<'_>) -> Result<Answer, String> {
        let observation = input.observation;
        let d = observation.decision.as_ref().ok_or("no pending decision")?;
        if observation.view.viewer.0 != input.seat || d.player.0 != input.seat {
            return Err("foreign observation".into());
        }
        let table = Table(&observation.view);
        let answer = match (&d.reason, &d.shape) {
            (Reason::Priority, _) => self.priority(&table, d),
            (
                Reason::OpeningHand {
                    mulligans_taken, ..
                },
                _,
            ) => {
                let lands = table
                    .own()
                    .filter(|o| matches!(o.zone, Zone::Hand { .. }) && is_land(o))
                    .count();
                let flag = if *mulligans_taken == 0 && !(2..=5).contains(&lands) {
                    Flag::Mulligan
                } else {
                    Flag::Keep
                };
                d.pick_one(&Candidate::Flag { flag })
                    .or_else(|_| d.pick_one(&Candidate::Flag { flag: Flag::Keep }))
            }
            (Reason::CommanderReturn { .. }, _) => d.pick_one(&Candidate::Flag {
                flag: Flag::CommandZone,
            }),
            (Reason::OptionalEffect | Reason::OptionalResolution { .. }, _)
                if d.index(&Candidate::Flag { flag: Flag::Accept }).is_some() =>
            {
                d.pick_one(&Candidate::Flag { flag: Flag::Accept })
            }
            // A declaration whose cost keeps failing can't be cancelled:
            // declare as little as allowed.
            (Reason::Attackers | Reason::Blockers, _) if self.finishes >= PAY_FINISHES => {
                minimum_pick(&d.shape)
            }
            (Reason::Attackers, Shape::Declare(problem)) => Ok(attack(&table, d, problem)),
            (Reason::Blockers, Shape::Declare(problem)) => Ok(block(&table, d, problem)),
            // Targets and resolution choices: opponents first. An optional
            // target is still taken.
            (Reason::Targets { .. } | Reason::AttackDestination, Shape::Pick { slots, rules }) => {
                Ok(greedy(slots, rules, |i, _| {
                    (hostile_first(&table, d, &slots[i].allowed), 1)
                }))
            }
            (
                Reason::ResolveEntityChoice | Reason::ResolveObjectChoice,
                Shape::Pick { slots, rules },
            ) => Ok(greedy(slots, rules, |i, _| {
                let slot = &slots[i];
                if slot.min == 0 {
                    // Public reveals stay in place until the choice is made.
                    if slot.allowed.iter().all(|&c| {
                        table.candidate_object(d, c).is_some_and(|o| {
                            matches!(o.zone, Zone::Library { .. } | Zone::Hand { .. })
                        })
                    }) {
                        return (by_value(&table, d, &slot.allowed, true), slot.max as usize);
                    }
                }
                let fate = observation.decision_context.as_ref().and_then(|c| c.fate);
                by_fate(&table, d, fate, &slot.allowed)
            })),
            // Losing something of its own: the least valuable, as few as allowed.
            (
                Reason::Discard
                | Reason::ResolveDiscard
                | Reason::Sacrifice
                | Reason::SacrificeCost
                | Reason::ForcedSacrifice
                | Reason::ChosenObjectCost { .. },
                Shape::Pick { slots, rules },
            ) => Ok(greedy(slots, rules, |i, _| {
                (by_value(&table, d, &slots[i].allowed, false), 0)
            })),
            // Finding cards: as many as allowed, the most valuable first.
            (Reason::SearchLibrary, Shape::Pick { slots, rules }) => {
                Ok(greedy(slots, rules, |i, _| {
                    (
                        by_value(&table, d, &slots[i].allowed, true),
                        slots[i].max as usize,
                    )
                }))
            }
            (
                Reason::ManaColor { .. } | Reason::ManaAbility { .. },
                Shape::Pick { slots, rules },
            ) => Ok(greedy(slots, rules, |i, _| {
                let mut ranked = slots[i].allowed.clone();
                ranked.sort_by_key(|&c| match d.candidates.get(c as usize) {
                    Some(Candidate::Color { color }) => usize::from(!self.needed.contains(color)),
                    Some(Candidate::ManaBundle { symbols }) => {
                        symbols.len() - symbols.iter().filter(|s| self.needed.contains(s)).count()
                    }
                    _ => 0,
                });
                (ranked, 1)
            })),
            (
                _,
                Shape::Pay {
                    cost, pool, step, ..
                },
            ) => self.pay(&table, d, cost, pool, step),
            (Reason::AnnounceX, Shape::Number { min, max }) => {
                let fixed = table
                    .v()
                    .stack
                    .last()
                    .filter(|e| e.controller == table.v().viewer && !e.cast_complete)
                    .and_then(|e| table.object(e.spell.as_ref()?))
                    .map_or(0, mana_value);
                let x = Quantity::from_u64(table.mana_budget(d).saturating_sub(fixed));
                let x = x.max(min.clone());
                Ok(Answer::Number {
                    value: max.clone().map_or(x.clone(), |max| x.min(max)),
                })
            }
            // "Draw up to N": as many as offered.
            (Reason::OptionalResolution { .. }, Shape::Number { max: Some(max), .. }) => {
                Ok(Answer::Number { value: max.clone() })
            }
            (_, Shape::Number { min, .. }) => Ok(Answer::Number { value: min.clone() }),
            (_, Shape::Order { items, min, .. }) => Ok(Answer::Order {
                order: items.iter().take(*min as usize).copied().collect(),
            }),
            (
                _,
                Shape::CombatDistribute {
                    default_amounts, ..
                }
                | Shape::Distribute {
                    default_amounts, ..
                },
            ) => Ok(Answer::Distribute {
                amounts: default_amounts.clone(),
            }),
            _ => fallback(input),
        };
        match answer {
            Ok(answer) if d.check(&answer).is_ok() => Ok(answer),
            _ => fallback(input),
        }
    }
}
impl Scripted {
    fn priority(&mut self, table: &Table<'_>, d: &Decision<Viewer>) -> Result<Answer, String> {
        let v = table.v();
        self.finishes = 0;
        if self.turn != v.turn.number {
            self.turn = v.turn.number;
            self.tried.clear();
        }
        let short = match &d.mana_hint {
            Some(ManaHint::ShortCasts { candidates }) => candidates.as_slice(),
            _ => &[],
        };
        let key = |action: &Action<Viewer>| match action {
            Action::Cast { card }
            | Action::CastBackFace { card }
            | Action::CastGranted { card, .. }
                if table.object(card).is_some_and(|o| !o.oracle_id.is_empty()) =>
            {
                format!("cast {}", table.object(card).map_or("", |o| &o.oracle_id))
            }
            action => format!("{action:?}"),
        };
        let offered: Vec<&Action<Viewer>> = d
            .candidates
            .iter()
            .enumerate()
            .filter_map(|(i, c)| match c {
                Candidate::Action { action }
                    if !self.tried.contains(&key(action)) && !short.contains(&(i as u32)) =>
                {
                    Some(action)
                }
                _ => None,
            })
            .collect();
        let main = v.turn_owner == v.viewer
            && matches!(
                v.turn.step,
                TurnStep::PrecombatMain | TurnStep::PostcombatMain
            )
            && v.stack.is_empty();
        let land = || {
            offered
                .iter()
                .find(|a| matches!(a, Action::PlayLand { .. } | Action::PlayLandBackFace { .. }))
        };
        let spell = || {
            offered
                .iter()
                .filter_map(|a| match a {
                    Action::Cast { card }
                    | Action::CastBackFace { card }
                    | Action::CastGranted { card, .. } => table
                        .object(card)
                        .filter(|o| table.affordable(d, o))
                        .map(|o| (mana_value(o), a)),
                    _ => None,
                })
                .max_by_key(|(cost, _)| *cost)
                .map(|(_, a)| a)
        };
        let ability = || {
            offered
                .iter()
                .find(|a| matches!(a, Action::ActivateAbility { .. }))
        };
        let action = match main
            .then(|| land().or_else(spell).or_else(ability))
            .flatten()
        {
            Some(action) => {
                self.tried.push(key(action));
                (*action).clone()
            }
            None => Action::Pass,
        };
        d.pick_one(&Candidate::Action { action })
    }
    /// CR 601.2g-h: tap sources until the pool covers the cost, sources of a
    /// still-missing color first; with nothing left, finish and let the
    /// engine rewind the unpaid cast. Past [`PAY_FINISHES`], cancel.
    fn pay(
        &mut self,
        table: &Table<'_>,
        d: &Decision<Viewer>,
        cost: &mtg_contracts::ManaCost,
        pool: &mtg_core::ManaPool,
        step: &PayStep,
    ) -> Result<Answer, String> {
        if self.finishes >= PAY_FINISHES && d.cancel {
            return Ok(Answer::Cancel);
        }
        let finish = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        };
        let PayStep::Produce { sources, .. } = step else {
            let pay = pool.spend(cost).ok_or("pool cannot pay the cost")?;
            return Ok(Answer::Pay { pay });
        };
        if pool.spend(cost).is_some() || self.finishes >= PAY_FINISHES {
            return Ok(finish);
        }
        let mut available = pool.available();
        self.needed = cost
            .colored
            .iter()
            .filter(|color| {
                let left = available.entry(**color).or_default();
                if *left > Quantity::zero() {
                    left.subtract(&Quantity::from_u64(1));
                    false
                } else {
                    true
                }
            })
            .copied()
            .collect();
        let rank = |source: &u32| {
            let Some(Candidate::Action {
                action: Action::ActivateMana { object },
            }) = d.candidates.get(*source as usize)
            else {
                return 9;
            };
            let Some(o) = table.object(object) else {
                return 9;
            };
            let colors = basic_colors(o);
            let fit = match (self.needed.is_empty(), colors.is_empty()) {
                (_, false) if colors.iter().any(|c| self.needed.contains(c)) => 0,
                (true, false) => 0,
                (_, true) => 1,
                (false, false) => 2,
            };
            fit + if is_land(o) { 0 } else { 3 }
        };
        Ok(match sources.iter().map(|s| s.candidate).min_by_key(rank) {
            Some(source) => Answer::Pay {
                pay: PayAnswer::activate(source),
            },
            None => {
                self.finishes += 1;
                finish
            }
        })
    }
}

/// The Foundations fallback: passes priority, keeps its opening hand, returns
/// its commander to the command zone, completes required attacks and answers other decisions with
/// the first candidates that complete each slot and its joint constraints.
pub fn fallback(input: &PolicyInput<'_>) -> Result<Answer, String> {
    let observation = input.observation;
    let decision = observation.decision.as_ref().ok_or("no pending decision")?;
    if observation.view.viewer.0 != input.seat || decision.player.0 != input.seat {
        return Err("foreign observation".into());
    }
    let wanted = match decision.reason {
        Reason::Priority => Candidate::Action {
            action: Action::Pass,
        },
        Reason::CommanderReturn { .. } => Candidate::Flag {
            flag: Flag::CommandZone,
        },
        Reason::OpeningHand { .. } => Candidate::Flag { flag: Flag::Keep },
        _ => return minimum_pick(&decision.shape),
    };
    decision.pick_one(&wanted)
}
/// Decline optional choices unless a joint rule requires more.
fn minimum_pick(shape: &Shape) -> Result<Answer, String> {
    let answer = match shape {
        Shape::Pick { slots, rules } => greedy(slots, rules, |_, _| (vec![], 0)),
        Shape::Declare(problem) => problem.default_answer(),
        _ => return Err("unexpected decision shape".into()),
    };
    shape.check(&answer)?;
    Ok(answer)
}

/// Structurally valid answers to try, in a fixed order, after core refuses
/// a seat's own answer for a rule the shape cannot state (or the policy
/// offered none). Picks come stop-first (fewest picks, earliest candidates)
/// through core's prefix search; the list is bounded.
pub fn alternatives(decision: &Decision<Viewer>) -> Vec<Answer> {
    const LIMIT: usize = 16;
    let shape = &decision.shape;
    let answers = match shape {
        Shape::Pick { slots, rules } => {
            let mut out = vec![];
            let mut budget = 4096usize;
            let mut picks = vec![vec![]; slots.len()];
            pick_answers(slots, rules, &mut picks, 0, 0, &mut budget, &mut out, LIMIT);
            out
        }
        Shape::Declare(problem) => vec![problem.default_answer()],
        Shape::Number { min, max } => [Some(min.clone()), max.clone()]
            .into_iter()
            .flatten()
            .map(|value| Answer::Number { value })
            .collect(),
        Shape::Order { items, min, .. } => vec![
            Answer::Order {
                order: items.iter().take(*min as usize).copied().collect(),
            },
            Answer::Order {
                order: items.iter().rev().take(*min as usize).copied().collect(),
            },
        ],
        Shape::CombatDistribute {
            default_amounts, ..
        }
        | Shape::Distribute {
            default_amounts, ..
        } => vec![Answer::Distribute {
            amounts: default_amounts.clone(),
        }],
        // CR 601.2g-h: finishing with undo rewinds a payment that falls short.
        Shape::Pay {
            step: PayStep::Produce { .. },
            ..
        } => vec![Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        }],
        Shape::Pay {
            step: PayStep::Spend { .. },
            cost,
            pool,
            ..
        } => pool
            .spend(cost)
            .map(|pay| Answer::Pay { pay })
            .into_iter()
            .collect(),
    };
    let mut seen = vec![];
    for answer in answers {
        if shape.check(&answer).is_ok() && !seen.contains(&answer) {
            seen.push(answer);
        }
    }
    seen.truncate(LIMIT);
    // CR 734.1: a required pick may have nothing to pick. Always the last resort.
    seen.extend(decision.cancel.then_some(Answer::Cancel));
    seen
}
/// Depth-first over slot `i` from allowed position `from`: close the slot
/// when its picks so far can stand, then add one more candidate.
#[allow(clippy::too_many_arguments)]
fn pick_answers(
    slots: &[Slot],
    rules: &[JointRule],
    picks: &mut Vec<Vec<u32>>,
    i: usize,
    from: usize,
    budget: &mut usize,
    out: &mut Vec<Answer>,
    limit: usize,
) {
    if out.len() >= limit || *budget == 0 {
        return;
    }
    *budget -= 1;
    let Some(slot) = slots.get(i) else {
        out.push(Answer::Pick {
            picks: picks.clone(),
        });
        return;
    };
    if picks[i].len() >= slot.min as usize && mtg_core::pick_feasible(slots, rules, picks, i + 1) {
        pick_answers(slots, rules, picks, i + 1, 0, budget, out, limit);
    }
    if picks[i].len() >= slot.max as usize {
        return;
    }
    for (at, &id) in slot.allowed.iter().enumerate().skip(from) {
        if !mtg_core::pick_permits(rules, slot, picks, i, id) {
            continue;
        }
        picks[i].push(id);
        if mtg_core::pick_feasible(slots, rules, picks, i) {
            let next = if slot.repeat { at } else { at + 1 };
            pick_answers(slots, rules, picks, i, next, budget, out, limit);
        }
        picks[i].pop();
        if out.len() >= limit || *budget == 0 {
            return;
        }
    }
}

/// Slot by slot, the planned candidates in rank order up to the wanted count,
/// then any others the slot's minimum or the joint rules require. A decided
/// slot is frozen so later slots complete against it.
fn greedy(
    slots: &[Slot],
    rules: &[JointRule],
    mut plan: impl FnMut(usize, &[Vec<u32>]) -> (Vec<u32>, usize),
) -> Answer {
    let mut picks = vec![vec![]; slots.len()];
    for (i, slot) in slots.iter().enumerate() {
        let (ranked, want) = plan(i, &picks);
        let want = want.clamp(slot.min as usize, slot.max as usize);
        if !matches!(rules, [JointRule::WeightAtLeast { .. }]) {
            for id in ranked {
                if picks[i].len() >= want {
                    break;
                }
                if slot.allowed.contains(&id) && mtg_core::pick_permits(rules, slot, &picks, i, id)
                {
                    picks[i].push(id);
                    if !mtg_core::pick_feasible(slots, rules, &mut picks, i) {
                        picks[i].pop();
                    }
                }
            }
        }
        if !mtg_core::first_legal_pick(slots, rules, &mut picks, i) {
            break;
        }
    }
    Answer::Pick { picks }
}

/// CR 508.1: each creature with power attacks the lowest-life opponent it
/// may, unless an untapped creature there would kill it and survive. First,
/// just enough of them attack each planeswalker they can remove.
fn attack(table: &Table<'_>, d: &Decision<Viewer>, problem: &Declare) -> Answer {
    let v = table.v();
    let defenders = |i: usize| {
        let Some(attacker) = table.candidate_object(d, problem.rows[i].subject) else {
            return vec![];
        };
        let (power, toughness) = (stat(attacker, true), stat(attacker, false));
        if power < 1 {
            return vec![];
        }
        let mut defenders = hostile_first(table, d, &problem.rows[i].allowed);
        defenders.retain(|&c| {
            let defender = match d.candidates.get(c as usize) {
                Some(Candidate::Player { player }) => *player,
                Some(Candidate::Object { object }) => match table.object(object) {
                    Some(o) => o.controller,
                    None => return false,
                },
                _ => return false,
            };
            defender != v.viewer
                && !v.objects.iter().any(|b| {
                    b.controller == defender
                        && b.zone == Zone::Battlefield
                        && !b.tapped
                        && is_creature(b)
                        && stat(b, true) >= toughness
                        && stat(b, false) > power
                })
        });
        defenders
    };
    let mut plan: Vec<_> = (0..problem.rows.len()).map(defenders).collect();
    for (i, walker) in planeswalker_attacks(table, d, problem, &plan) {
        plan[i].insert(0, walker);
    }
    declare_first(problem, &plan)
}

/// Each creature at the first candidate of its plan with room, made legal.
fn declare_first(problem: &Declare, plan: &[Vec<u32>]) -> Answer {
    let mut draft = vec![vec![]; plan.len()];
    for (row, ranked) in plan.iter().enumerate() {
        let first = (ranked.iter()).find(|c| declare::room(problem, &draft, row, **c));
        draft[row].extend(first);
    }
    declare::reinforce(problem, &mut draft);
    Answer::Pick {
        picks: declare::repair(problem, &draft),
    }
}

/// CR 306.8: the attacks, as slot and planeswalker, that remove opponents'
/// planeswalkers, most valuable first, from the defenders each slot would
/// attack. None while those attackers could kill the lowest-life opponent.
fn planeswalker_attacks(
    table: &Table<'_>,
    d: &Decision<Viewer>,
    problem: &Declare,
    defenders: &[Vec<u32>],
) -> Vec<(usize, u32)> {
    let power = |i: usize| {
        let attacker = table.candidate_object(d, problem.rows[i].subject);
        attacker.map_or(0, |o| stat(o, true))
    };
    let attackers = |c: u32| (0..defenders.len()).filter(move |&i| defenders[i].contains(&c));
    let mut offered: Vec<u32> = (problem.rows.iter())
        .flat_map(|r| r.allowed.clone())
        .collect();
    offered.sort_unstable();
    offered.dedup();
    let ranked = hostile_first(table, d, &offered);
    if let Some(&first) = ranked.first()
        && let Some(Candidate::Player { player }) = d.candidates.get(first as usize)
        && let Some(lowest) = table.v().players.iter().find(|p| p.player == *player)
        && attackers(first).map(power).sum::<i64>() >= num(&lowest.life)
    {
        return vec![];
    }
    let mut sent: Vec<(usize, u32)> = vec![];
    for walker in ranked {
        let Some(object) = table.candidate_object(d, walker).filter(|o| {
            let c = o.characteristics.as_ref();
            c.is_some_and(|c| c.has_type(CardKind::Planeswalker))
        }) else {
            continue;
        };
        let mut left = num(&object.loyalty_counters);
        let mut free: Vec<usize> = attackers(walker)
            .filter(|i| sent.iter().all(|(used, _)| used != i))
            .collect();
        free.sort_by_key(|&i| power(i));
        if free.iter().map(|&i| power(i)).sum::<i64>() < left {
            continue;
        }
        // The smallest attacker that finishes it, else the biggest and again.
        while left > 0 {
            let finisher = free.iter().position(|&i| power(i) >= left);
            let i = free.remove(finisher.unwrap_or(free.len() - 1));
            left -= power(i);
            sent.push((i, walker));
        }
    }
    sent
}

/// CR 509.1: block where the blocker survives (killing the attacker first);
/// if the unblocked attackers would still be lethal, chump the biggest.
fn block(table: &Table<'_>, d: &Decision<Viewer>, problem: &Declare) -> Answer {
    let v = table.v();
    let life = v
        .players
        .iter()
        .find(|p| p.player == v.viewer)
        .map_or(0, |p| num(&p.life));
    let power = |c: u32| table.candidate_object(d, c).map_or(0, |o| stat(o, true));
    let mut attackers: Vec<u32> = (problem.rows.iter())
        .flat_map(|r| r.allowed.clone())
        .collect();
    attackers.sort_unstable();
    attackers.dedup();
    let mut plan: Vec<Option<u32>> = vec![None; problem.rows.len()];
    for (i, row) in problem.rows.iter().enumerate() {
        let Some(blocker) = table.candidate_object(d, row.subject) else {
            continue;
        };
        let (bp, bt) = (stat(blocker, true), stat(blocker, false));
        plan[i] = row
            .allowed
            .iter()
            .copied()
            .filter(|a| !plan.contains(&Some(*a)) && power(*a) < bt)
            .max_by_key(|&a| {
                let toughness = table.candidate_object(d, a).map_or(0, |o| stat(o, false));
                (bp >= toughness, power(a))
            });
    }
    let unblocked = |plan: &[Option<u32>]| -> i64 {
        attackers
            .iter()
            .filter(|a| !plan.contains(&Some(**a)))
            .map(|a| power(*a))
            .sum()
    };
    for (i, row) in problem.rows.iter().enumerate() {
        if unblocked(&plan) < life {
            break;
        }
        if plan[i].is_none() {
            plan[i] = row
                .allowed
                .iter()
                .copied()
                .filter(|a| !plan.contains(&Some(*a)))
                .max_by_key(|a| power(*a));
        }
    }
    let plan: Vec<_> = plan.into_iter().map(Vec::from_iter).collect();
    declare_first(problem, &plan)
}

/// Opponents' players (lowest life first) and objects (most valuable first),
/// then the seat's own objects, then itself.
fn hostile_first(table: &Table<'_>, d: &Decision<Viewer>, allowed: &[u32]) -> Vec<u32> {
    let v = table.v();
    let mut ranked = allowed.to_vec();
    ranked.sort_by_key(|&c| match d.candidates.get(c as usize) {
        Some(Candidate::Player { player }) if *player != v.viewer => (
            0,
            v.players
                .iter()
                .find(|p| p.player == *player)
                .map_or(0, |p| num(&p.life)),
        ),
        Some(Candidate::Object { object }) => match table.object(object) {
            Some(o) if o.controller != v.viewer => (1, -value(o)),
            Some(o) => (2, value(o)),
            None => (2, 0),
        },
        Some(Candidate::Stack { stack }) => {
            let theirs = v
                .stack
                .iter()
                .any(|e| e.handle.as_ref() == Some(stack) && e.controller != v.viewer);
            (if theirs { 1 } else { 2 }, 0)
        }
        _ => (3, 0),
    });
    ranked
}
/// CR 608.2c-d: a resolution choice by what happens to the picks: its own
/// permanents where that helps them, others' where it hurts, and as few as
/// allowed when the seat isn't told.
fn by_fate(
    table: &Table<'_>,
    d: &Decision<Viewer>,
    fate: Option<VisiblePickFate>,
    allowed: &[u32],
) -> (Vec<u32>, usize) {
    use VisiblePickFate::{Destroyed, Kept, Proliferated, Sacrificed, Tapped, Untapped};
    let wanted = |c: &u32| {
        table.candidate_object(d, *c).is_some_and(|o| {
            let own = o.controller == table.v().viewer;
            match fate {
                Some(Kept | Proliferated) => own,
                Some(Untapped) => own && o.tapped,
                Some(Tapped) => !own && !o.tapped,
                Some(Destroyed) => !own,
                Some(Sacrificed) | None => false,
            }
        })
    };
    let mut ranked = match fate {
        Some(Kept | Proliferated | Untapped) => by_value(table, d, allowed, true),
        _ => hostile_first(table, d, allowed),
    };
    ranked.sort_by_key(|c| !wanted(c));
    let want = ranked.iter().filter(|c| wanted(c)).count();
    (ranked, want)
}
fn by_value(table: &Table<'_>, d: &Decision<Viewer>, allowed: &[u32], best: bool) -> Vec<u32> {
    let mut ranked = allowed.to_vec();
    ranked.sort_by_key(|&c| {
        let worth = table.candidate_object(d, c).map_or(0, value);
        if best { -worth } else { worth }
    });
    ranked
}

struct Table<'a>(&'a PermittedView);
impl Table<'_> {
    fn v(&self) -> &PermittedView {
        self.0
    }
    fn object(&self, handle: &ObjectHandle) -> Option<&VisibleObject> {
        self.0.objects.iter().find(|o| &o.handle == handle)
    }
    fn candidate_object(&self, d: &Decision<Viewer>, index: u32) -> Option<&VisibleObject> {
        match d.candidates.get(index as usize)? {
            Candidate::Object { object } => self.object(object),
            _ => None,
        }
    }
    fn own(&self) -> impl Iterator<Item = &VisibleObject> {
        self.0
            .objects
            .iter()
            .filter(|o| o.controller == self.0.viewer)
    }
    /// The mana the seat could make now: its pool, plus one per offered mana
    /// source or untapped land.
    fn mana_budget(&self, d: &Decision<Viewer>) -> u64 {
        let (sources, pool) = self.mana(d);
        sources.len() as u64 + pool.values().sum::<i64>().max(0) as u64
    }
    /// Whether the budget covers the card's mana value and each colored
    /// symbol has a pool unit or a source that may make it (a source with no
    /// basic land type may make any color).
    fn affordable(&self, d: &Decision<Viewer>, card: &VisibleObject) -> bool {
        let Some(c) = &card.characteristics else {
            return false;
        };
        let (sources, pool) = self.mana(d);
        let colors: Vec<Vec<Color>> = sources.iter().map(|o| basic_colors(o)).collect();
        mana_value(card) <= self.mana_budget(d)
            && c.mana_cost.colored.iter().all(|color| {
                let pips = c.mana_cost.colored.iter().filter(|x| *x == color).count() as i64;
                let makers = colors
                    .iter()
                    .filter(|made| made.is_empty() || made.contains(color))
                    .count() as i64;
                pips <= makers + pool.get(color).copied().unwrap_or(0)
            })
    }
    /// The seat's offered mana sources and untapped lands, and its pool.
    fn mana(&self, d: &Decision<Viewer>) -> (Vec<&VisibleObject>, BTreeMap<Color, i64>) {
        let mut sources: Vec<&ObjectHandle> = d
            .candidates
            .iter()
            .filter_map(|c| match c {
                Candidate::Action {
                    action: Action::ActivateMana { object },
                } => Some(object),
                _ => None,
            })
            .collect();
        sources.extend(
            self.own()
                .filter(|o| o.zone == Zone::Battlefield && !o.tapped && is_land(o))
                .map(|o| &o.handle),
        );
        sources.sort();
        sources.dedup();
        let pool = self
            .0
            .players
            .iter()
            .find(|p| p.player == self.0.viewer)
            .map(|p| p.mana_total().iter().map(|(c, q)| (*c, num(q))).collect())
            .unwrap_or_default();
        (
            sources.into_iter().filter_map(|h| self.object(h)).collect(),
            pool,
        )
    }
}

fn num(q: &Quantity) -> i64 {
    q.to_u32().map_or(0, i64::from)
}
fn is_land(o: &VisibleObject) -> bool {
    o.characteristics
        .as_ref()
        .is_some_and(|c| c.has_type(CardKind::Land))
}
fn is_creature(o: &VisibleObject) -> bool {
    o.characteristics
        .as_ref()
        .is_some_and(|c| c.has_type(CardKind::Creature))
}
/// Power, or toughness less marked damage.
fn stat(o: &VisibleObject, power: bool) -> i64 {
    let Some(c) = &o.characteristics else {
        return 0;
    };
    if power {
        c.power.as_ref().map_or(0, num)
    } else {
        c.toughness.as_ref().map_or(0, num) - num(&o.marked_damage)
    }
}
fn mana_value(o: &VisibleObject) -> u64 {
    o.characteristics.as_ref().map_or(0, |c| {
        num(&c.mana_cost.generic).max(0) as u64
            + c.mana_cost.colored.len() as u64
            + c.hybrid_mana.len() as u64
    })
}
/// What losing or gaining the object is worth: tokens least, lands as two.
fn value(o: &VisibleObject) -> i64 {
    if o.token.is_some() {
        0
    } else if is_land(o) {
        2
    } else {
        mana_value(o) as i64
    }
}
/// CR 305.6: the colors a land's basic land types make.
fn basic_colors(o: &VisibleObject) -> Vec<Color> {
    o.characteristics
        .iter()
        .flat_map(|c| &c.subtypes)
        .filter_map(|s| match s.as_str() {
            "Plains" => Some(Color::W),
            "Island" => Some(Color::U),
            "Swamp" => Some(Color::B),
            "Mountain" => Some(Color::R),
            "Forest" => Some(Color::G),
            _ => None,
        })
        .collect()
}

/// Runs a policy that may block (a model, or a call to a local inference
/// service) on its own thread. `decide` waits until the deadline at most; a
/// late answer is dropped, so the seat falls back.
pub struct Threaded {
    requests: mpsc::Sender<(u64, u8, Box<Observation>, u64, Instant)>,
    answers: mpsc::Receiver<(u64, Result<Answer, String>)>,
    next: u64,
}
impl Threaded {
    pub fn spawn(mut policy: impl SeatPolicy + 'static) -> Self {
        let (requests, inbox) = mpsc::channel::<(u64, u8, Box<Observation>, u64, Instant)>();
        let (outbox, answers) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(mut request) = inbox.recv() {
                // Only the newest request can still be waited on.
                while let Ok(newer) = inbox.try_recv() {
                    request = newer;
                }
                let (id, seat, observation, seed, deadline) = request;
                if Instant::now() >= deadline {
                    continue;
                }
                let input = PolicyInput {
                    seat,
                    observation: &observation,
                    seed,
                    deadline,
                };
                if outbox.send((id, policy.decide(&input))).is_err() {
                    break;
                }
            }
        });
        Self {
            requests,
            answers,
            next: 0,
        }
    }
}
impl SeatPolicy for Threaded {
    fn decide(&mut self, input: &PolicyInput<'_>) -> Result<Answer, String> {
        self.next += 1;
        self.requests
            .send((
                self.next,
                input.seat,
                Box::new(input.observation.clone()),
                input.seed,
                input.deadline,
            ))
            .map_err(|_| "policy thread stopped")?;
        loop {
            let left = input.deadline.saturating_duration_since(Instant::now());
            match self.answers.recv_timeout(left) {
                Ok((id, answer)) if id == self.next => return answer,
                Ok(_) => {}
                Err(_) => return Err("policy budget exceeded".into()),
            }
        }
    }
}

/// Who answers for a seat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeatMode {
    #[default]
    Person,
    /// [`crate::practice::Practice`] in a hosted match.
    Bot,
    /// Does nothing: declines every offer it may, else answers with the
    /// [`fallback`]'s passes and required choices.
    Passive,
}
impl SeatMode {
    const ALL: [Self; 3] = [Self::Person, Self::Bot, Self::Passive];
    fn name(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Bot => "bot",
            Self::Passive => "passive",
        }
    }
}

/// Which seats the worker plays, and how. Host configuration, not match state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Automation {
    pub seats: [SeatMode; 4],
    /// Minimum wall time between automated decisions, for readability.
    pub pace: Duration,
}
impl Automation {
    /// The seats the worker answers for.
    pub fn automated(&self) -> [bool; 4] {
        self.seats.map(|mode| mode != SeatMode::Person)
    }
    /// `--worker` argument form: each seat's mode, then `@` pace in ms.
    pub fn arg(&self) -> String {
        let seats = self.seats.map(SeatMode::name).join(",");
        format!("{seats}@{}", self.pace.as_millis())
    }
    pub fn parse(text: &str) -> Result<Self, String> {
        let (seats, pace) = text.split_once('@').ok_or("invalid automation")?;
        let seats: Option<Vec<_>> = seats
            .split(',')
            .map(|name| SeatMode::ALL.into_iter().find(|mode| mode.name() == name))
            .collect();
        let automation = Self {
            seats: seats
                .and_then(|seats| seats.try_into().ok())
                .ok_or("invalid seat modes")?,
            pace: Duration::from_millis(pace.parse().map_err(|_| "invalid automation pace")?),
        };
        if automation.arg() != text || automation.pace > Duration::from_secs(10) {
            return Err("invalid automation".into());
        }
        Ok(automation)
    }
}

impl Scripted {
    /// Answers decisions that need no visible object rows directly from a
    /// `CommittedObservation`, returning `None` when full `Observation`
    /// materialization is required. Identical to `SeatPolicy::decide`.
    fn try_decide_committed(
        &mut self,
        seat: u8,
        committed: &CommittedObservation,
    ) -> Option<Result<Answer, String>> {
        let d = committed.decision.as_ref()?;
        if committed.viewer().0 != seat || d.player.0 != seat {
            return Some(Err("foreign observation".into()));
        }
        let fast = match (&d.reason, &d.shape) {
            (Reason::Priority, _) => {
                let main = committed.turn_owner() == committed.viewer()
                    && matches!(
                        committed.turn_step(),
                        TurnStep::PrecombatMain | TurnStep::PostcombatMain
                    )
                    && committed.stack_is_empty();
                let only_pass = d.candidates.iter().all(|c| {
                    matches!(
                        c,
                        Candidate::Action {
                            action: Action::Pass
                        }
                    )
                });
                if !main || only_pass {
                    self.finishes = 0;
                    if self.turn != committed.turn_number() {
                        self.turn = committed.turn_number();
                        self.tried.clear();
                    }
                    Some(d.pick_one(&Candidate::Action {
                        action: Action::Pass,
                    }))
                } else {
                    None
                }
            }
            (Reason::CommanderReturn { .. }, _) => Some(d.pick_one(&Candidate::Flag {
                flag: Flag::CommandZone,
            })),
            (Reason::OptionalEffect | Reason::OptionalResolution { .. }, _)
                if d.index(&Candidate::Flag { flag: Flag::Accept }).is_some() =>
            {
                Some(d.pick_one(&Candidate::Flag { flag: Flag::Accept }))
            }
            (Reason::Attackers | Reason::Blockers, _) if self.finishes >= PAY_FINISHES => {
                Some(minimum_pick(&d.shape))
            }
            (
                _,
                Shape::Pay {
                    cost, pool, step, ..
                },
            ) => {
                if self.finishes >= PAY_FINISHES && d.cancel {
                    Some(Ok(Answer::Cancel))
                } else {
                    let finish = Answer::Pay {
                        pay: PayAnswer::Finish {
                            undo_on_failure: true,
                        },
                    };
                    match step {
                        PayStep::Spend { .. } => Some(
                            pool.spend(cost)
                                .map(|pay| Answer::Pay { pay })
                                .ok_or_else(|| "pool cannot pay the cost".into()),
                        ),
                        PayStep::Produce { sources, .. } => {
                            if pool.spend(cost).is_some() || self.finishes >= PAY_FINISHES {
                                Some(Ok(finish))
                            } else if sources.is_empty() {
                                // `pay()` still updates `self.needed` before finding no sources;
                                // compute the exact same `self.needed` and bump `self.finishes`.
                                let mut available = pool.available();
                                self.needed = cost
                                    .colored
                                    .iter()
                                    .filter(|color| {
                                        let left = available.entry(**color).or_default();
                                        if *left > Quantity::zero() {
                                            left.subtract(&Quantity::from_u64(1));
                                            false
                                        } else {
                                            true
                                        }
                                    })
                                    .copied()
                                    .collect();
                                self.finishes += 1;
                                Some(Ok(finish))
                            } else {
                                None
                            }
                        }
                    }
                }
            }
            (Reason::OptionalResolution { .. }, Shape::Number { max: Some(max), .. }) => {
                Some(Ok(Answer::Number { value: max.clone() }))
            }
            (reason, Shape::Number { min, .. }) if !matches!(reason, Reason::AnnounceX) => {
                Some(Ok(Answer::Number { value: min.clone() }))
            }
            (_, Shape::Order { items, min, .. }) => Some(Ok(Answer::Order {
                order: items.iter().take(*min as usize).copied().collect(),
            })),
            (
                _,
                Shape::CombatDistribute {
                    default_amounts, ..
                }
                | Shape::Distribute {
                    default_amounts, ..
                },
            ) => Some(Ok(Answer::Distribute {
                amounts: default_amounts.clone(),
            })),
            _ => None,
        }?;
        match fast {
            Ok(answer) if d.check(&answer).is_ok() => Some(Ok(answer)),
            _ => None,
        }
    }
}

enum SeatRunner {
    /// The [`fallback`], after declining what it may.
    Passive,
    Scripted(Scripted),
    Custom(Box<dyn SeatPolicy>, Duration),
}

/// Every automated seat's policy, its per-decision budget and the
/// [`fallback`] used when the policy errs, overruns or offers an off-shape answer.
pub struct Seats {
    pub automation: Automation,
    policies: [Option<SeatRunner>; 4],
}
impl Seats {
    pub const BUDGET: Duration = Duration::from_millis(200);
    /// Each seat's own runner, [`Scripted`] for a bot.
    pub fn scripted(automation: Automation) -> Self {
        Self {
            automation,
            policies: automation.seats.map(|mode| match mode {
                SeatMode::Person => None,
                SeatMode::Bot => Some(SeatRunner::Scripted(Scripted::default())),
                SeatMode::Passive => Some(SeatRunner::Passive),
            }),
        }
    }
    /// Replace an automated seat's policy (a model, a local service).
    pub fn with_policy(mut self, seat: u8, policy: Box<dyn SeatPolicy>, budget: Duration) -> Self {
        if let Some(slot) = self.policies.get_mut(usize::from(seat))
            && slot.is_some()
        {
            *slot = Some(SeatRunner::Custom(policy, budget));
        }
        self
    }
    pub fn automated(&self, seat: u8) -> bool {
        self.policies
            .get(usize::from(seat))
            .is_some_and(Option::is_some)
    }
    pub fn decide_committed(
        &mut self,
        seat: u8,
        committed: &CommittedObservation,
        seed: u64,
    ) -> Result<Answer, String> {
        let slot = self
            .policies
            .get_mut(usize::from(seat))
            .and_then(Option::as_mut)
            .ok_or("seat is not automated")?;
        if let SeatRunner::Scripted(scripted) = slot {
            #[cfg(debug_assertions)]
            let before = scripted.clone();
            if let Some(result) = scripted.try_decide_committed(seat, committed) {
                #[cfg(debug_assertions)]
                {
                    let mut oracle = before;
                    let obs = committed.to_observation();
                    let input = PolicyInput {
                        seat,
                        observation: &obs,
                        seed,
                        deadline: Instant::now() + Self::BUDGET,
                    };
                    let expected = oracle.decide(&input).or_else(|_| fallback(&input));
                    debug_assert_eq!(result, expected, "Scripted committed fast path mismatch");
                    debug_assert_eq!(scripted.turn, oracle.turn);
                    debug_assert_eq!(scripted.tried, oracle.tried);
                    debug_assert_eq!(scripted.needed, oracle.needed);
                    debug_assert_eq!(scripted.finishes, oracle.finishes);
                }
                return result;
            }
        }
        let observation = committed.to_observation();
        self.decide(seat, &observation, seed)
    }
    pub fn decide(
        &mut self,
        seat: u8,
        observation: &Observation,
        seed: u64,
    ) -> Result<Answer, String> {
        let slot = self
            .policies
            .get_mut(usize::from(seat))
            .and_then(Option::as_mut)
            .ok_or("seat is not automated")?;
        let budget = match slot {
            SeatRunner::Passive | SeatRunner::Scripted(_) => Self::BUDGET,
            SeatRunner::Custom(_, budget) => *budget,
        };
        let input = PolicyInput {
            seat,
            observation,
            seed,
            deadline: Instant::now() + budget,
        };
        let decision = observation.decision.as_ref().ok_or("no pending decision")?;
        let result = match slot {
            SeatRunner::Passive => {
                let decline = Candidate::Flag {
                    flag: Flag::Decline,
                };
                return fallback(&input).map(|least| decision.pick_one(&decline).unwrap_or(least));
            }
            SeatRunner::Scripted(scripted) => scripted.decide(&input),
            SeatRunner::Custom(policy, _) => policy.decide(&input),
        };
        match result {
            Ok(answer) if Instant::now() <= input.deadline && decision.check(&answer).is_ok() => {
                Ok(answer)
            }
            _ => fallback(&input),
        }
    }
}
