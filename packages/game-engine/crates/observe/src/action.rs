//! Categorical prefixes of one permitted decision. A pointer is offered only
//! if its prefix extends to a structurally valid answer; an attack or block
//! declaration is made legal once finished.
use mtg_contracts::Quantity;
use mtg_view::*;
pub const STOP: usize = 128;
pub const FINISH_UNDO: usize = 129;
pub const FINISH_KEEP: usize = 130;
pub const MAXIMUM: usize = 63;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub pointer: [u8; 131],
    pub number: [u8; 64],
    pub numeric: bool,
    pub slot: usize,
    pub picked: usize,
    pub remaining: i32,
    pub(crate) candidate_offset: usize,
}
impl Choices {
    fn new(slot: usize, picked: usize) -> Self {
        Self {
            pointer: [0; 131],
            number: [0; 64],
            numeric: false,
            slot,
            picked,
            remaining: 0,
            candidate_offset: 0,
        }
    }
}
pub enum Step {
    Choose(Box<Choices>),
    Answer(Answer),
}
pub struct Composer;

pub(crate) fn paged_creature_types(d: &Decision<Viewer>) -> bool {
    d.candidates.len() > STOP
        && matches!(
            d.reason,
            Reason::ChooseValue {
                kind: mtg_view::ChooseValueKind::CreatureType,
            } | Reason::Replacement { .. }
        )
        && matches!(&d.shape, Shape::Pick { slots, rules }
            if rules.is_empty()
                && matches!(slots.as_slice(), [slot]
                    if (slot.min, slot.max) == (1, 1)
                        && slot.allowed.iter().copied().eq(0..d.candidates.len() as u32)))
        && d.candidates
            .iter()
            .all(|c| matches!(c, Candidate::CreatureType { .. }))
}

impl Composer {
    /// The bound comes exclusively from the acting player's view and catalog.
    pub fn compose(
        d: &Decision<Viewer>,
        actions: &[usize],
        bound: Option<&Quantity>,
    ) -> Result<Step, String> {
        let paged = paged_creature_types(d);
        if d.candidates.len() > STOP && !paged {
            return Err("decision exceeds candidate capacity".into());
        }
        let mut actions = actions.iter().copied();
        let mut ask = |choices: Choices| -> Result<Result<usize, Step>, String> {
            let mask: &[u8] = if choices.numeric {
                &choices.number
            } else {
                &choices.pointer
            };
            if !mask.contains(&1) {
                return Err("decision has no encodable completion".into());
            }
            match actions.next() {
                Some(a) if mask.get(a) == Some(&1) => Ok(Ok(a)),
                Some(_) => Err("masked micro-action".into()),
                None => Ok(Err(Step::Choose(Box::new(choices)))),
            }
        };
        macro_rules! select {
            ($choices:expr) => {
                match ask($choices)? {
                    Ok(a) => a,
                    Err(step) => return Ok(step),
                }
            };
        }
        let answer = match &d.shape {
            Shape::Pick { .. } if paged => {
                let mut offset = 0;
                let pick = loop {
                    let remaining = d.candidates.len() - offset;
                    let mut choices = Choices::new(0, 0);
                    choices.candidate_offset = offset;
                    choices.pointer[..remaining.min(STOP)].fill(1);
                    choices.pointer[STOP] = (remaining > STOP) as u8;
                    let action = select!(choices);
                    if action != STOP {
                        break offset + action;
                    }
                    offset += STOP;
                };
                Answer::Pick {
                    picks: vec![vec![pick as u32]],
                }
            }
            Shape::Pick { slots, rules } => {
                let mut picks = vec![vec![]; slots.len()];
                // CR 701.23a: a search with no matching card still looks at
                // the library; the observation shows it and stop finds nothing.
                if matches!(d.reason, Reason::SearchLibrary) && slots.iter().all(|s| s.max == 0) {
                    let mut choices = Choices::new(0, 0);
                    choices.pointer[STOP] = 1;
                    select!(choices);
                }
                for (i, slot) in slots.iter().enumerate() {
                    while picks[i].len() < slot.max as usize {
                        let mut choices = Choices::new(i, picks.iter().map(Vec::len).sum());
                        if picks[i].len() >= slot.min as usize
                            && pick_feasible(slots, rules, &mut picks, i + 1)
                        {
                            choices.pointer[STOP] = 1;
                        }
                        for &id in &slot.allowed {
                            let idx = pointer(d, id)?;
                            if pick_permits(rules, slot, &picks, i, id) {
                                picks[i].push(id);
                                choices.pointer[idx] =
                                    pick_feasible(slots, rules, &mut picks, i) as u8;
                                picks[i].pop();
                            }
                        }
                        let a = select!(choices);
                        if a == STOP {
                            break;
                        }
                        picks[i].push(a as u32);
                    }
                }
                Answer::Pick { picks }
            }
            // The masks hold only the row, end and limit maximums; `repair`
            // makes the finished draft legal. A trainer must record the steps
            // of the answer returned here, not the ones taken.
            Shape::Declare(problem) => {
                let mut picks = vec![vec![]; problem.rows.len()];
                for (i, row) in problem.rows.iter().enumerate() {
                    while picks[i].len() < row.most as usize {
                        let mut choices = Choices::new(i, picks.iter().map(Vec::len).sum());
                        choices.pointer[STOP] = 1;
                        for &id in &row.allowed {
                            choices.pointer[pointer(d, id)?] =
                                declare::room(problem, &picks, i, id) as u8;
                        }
                        let a = select!(choices);
                        if a == STOP {
                            break;
                        }
                        picks[i].push(a as u32);
                    }
                }
                Answer::Pick {
                    picks: declare::repair(problem, &picks),
                }
            }
            Shape::Order { items, min, max } => {
                let mut order = vec![];
                while order.len() < *max as usize {
                    let mut c = Choices::new(0, order.len());
                    for &id in items {
                        if !order.contains(&id) {
                            c.pointer[pointer(d, id)?] = 1;
                        }
                    }
                    c.pointer[STOP] = (order.len() >= *min as usize) as u8;
                    let a = select!(c);
                    if a == STOP {
                        break;
                    }
                    order.push(a as u32);
                }
                Answer::Order { order }
            }
            Shape::Number { min, max } => {
                // An unbounded rules decision and unknown public supply have no
                // finite rules maximum. Use the numeric tensor's representable ceiling.
                // The supply estimate never removes the rules minimum (CR 601.2b-c):
                // a target filter can require more X than visible mana.
                let upper = max
                    .as_ref()
                    .into_iter()
                    .chain(bound)
                    .min()
                    .cloned()
                    .unwrap_or_else(|| Quantity::from(i64::from(i32::MAX)))
                    .max(min.clone());
                let mut c = Choices::new(0, 0);
                numbers(&mut c, min, &upper);
                let action = select!(c);
                Answer::Number {
                    value: decode_number(action, &upper),
                }
            }
            // No action of the policy says a name.
            Shape::Name { fallback, .. } => Answer::Name {
                name: fallback.clone(),
            },
            Shape::CombatDistribute {
                default_amounts, ..
            } => Answer::Distribute {
                amounts: default_amounts.clone(),
            },
            Shape::Distribute {
                total,
                buckets,
                gates,
                ..
            } => {
                let mut amounts = vec![];
                let mut remaining = total.clone();
                for i in 0..buckets.len() {
                    if i + 1 == buckets.len() {
                        amounts.push(remaining);
                        break;
                    }
                    let mut c = Choices::new(i, i);
                    c.remaining = crate::int(&remaining);
                    let bounds: Vec<_> = buckets
                        .iter()
                        .enumerate()
                        .map(|(j, b)| match amounts.get(j) {
                            Some(q) => (q.clone(), q.clone()),
                            None => (b.min.clone(), b.max.clone()),
                        })
                        .collect();
                    let mut upper = None;
                    allocation_ranges(total, gates, bounds, i, &mut |low, high| {
                        numbers(&mut c, &low, &high);
                        if upper.as_ref().is_none_or(|n| &high > n) {
                            upper = Some(high);
                        }
                    })?;
                    let a = select!(c);
                    let value = decode_number(a, &upper.ok_or("no allocation")?);
                    remaining.subtract(&value);
                    amounts.push(value);
                }
                Answer::Distribute { amounts }
            }
            Shape::Pay {
                step: PayStep::Produce { sources, .. },
                ..
            } => {
                let mut c = Choices::new(0, 0);
                for source in sources {
                    c.pointer[pointer(d, source.candidate)?] = 1;
                }
                c.pointer[FINISH_UNDO..].fill(1);
                let a = select!(c);
                let pay = if a >= FINISH_UNDO {
                    PayAnswer::Finish {
                        undo_on_failure: a == FINISH_UNDO,
                    }
                } else {
                    PayAnswer::activate(a as u32)
                };
                Answer::Pay { pay }
            }
            Shape::Pay {
                step: PayStep::Spend { .. },
                cost,
                pool,
                ..
            } => Answer::Pay {
                pay: pool.spend(cost).ok_or("insufficient mana")?,
            },
        };
        if actions.next().is_some() {
            return Err("micro-actions after completion".into());
        }
        d.shape.check(&answer)?;
        Ok(Step::Answer(answer))
    }
}
fn pointer(d: &Decision<Viewer>, id: u32) -> Result<usize, String> {
    d.candidate(id).map(|_| id as usize)
}
fn numbers(c: &mut Choices, min: &Quantity, max: &Quantity) {
    c.numeric = true;
    if min > max {
        return;
    }
    for (i, flag) in c.number[..MAXIMUM].iter_mut().enumerate() {
        let n = Quantity::from(i as i64);
        *flag |= (min <= &n && &n <= max) as u8;
    }
    c.number[MAXIMUM] = 1;
}
fn decode_number(i: usize, max: &Quantity) -> Quantity {
    if i == MAXIMUM {
        max.clone()
    } else {
        (i as i64).into()
    }
}
type Range = (Quantity, Quantity);
// A gate is a disjunction: zero in its bucket, or all its prerequisites.
// For each feasible conjunction, projecting a bounded integer sum onto a
// single bucket produces a closed interval, even with exact large quantities.
fn allocation_ranges(
    total: &Quantity,
    gates: &[Gate],
    mut bounds: Vec<Range>,
    i: usize,
    emit: &mut impl FnMut(Quantity, Quantity),
) -> Result<(), String> {
    if bounds.iter().any(|(a, b)| a > b) {
        return Ok(());
    }
    if let Some((gate, rest)) = gates.split_first() {
        let at = gate.bucket as usize;
        let (lo, hi) = bounds.get(at).ok_or("invalid gated bucket")?;
        if lo <= &Quantity::zero() {
            let mut off = bounds.clone();
            off[at].1 = Quantity::zero();
            allocation_ranges(total, rest, off, i, emit)?;
        }
        if hi > &Quantity::zero() {
            for (j, needed) in &gate.requires {
                let (min, _) = bounds
                    .get_mut(*j as usize)
                    .ok_or("invalid gate requirement")?;
                if &*min < needed {
                    *min = needed.clone();
                }
            }
            allocation_ranges(total, rest, bounds, i, emit)?;
        }
    } else {
        let mut low = total.clone();
        let mut high = total.clone();
        for (j, (a, b)) in bounds.iter().enumerate() {
            if j != i {
                low.subtract(b);
                high.subtract(a);
            }
        }
        let low = low.max(bounds[i].0.clone());
        let high = high.min(bounds[i].1.clone());
        if low <= high {
            emit(low, high);
        }
    }
    Ok(())
}
