//! CR 608.2d, 706.1-706.2: a random choice settles by bounded draws on the
//! chooser's seeded seat stream, at most one word per engine step. An object
//! pick captures its pool at first read; a die draws until a word
//! lands among its sides. The binding, and a roll's public record, are
//! written only in the settling step, so no partial result is ever visible.
//! A coin keeps its one-step flip (CR 705; 4 divides 2^32).
use super::*;
use crate::engine::seat_sample::SeatSampleProgress;
use mtg_contracts::kir::{ChoiceBy, ChoiceDomain, ValueDomain};

/// What a suspended random choice draws from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::engine::kir::control) enum RandomPool {
    /// CR 608.2d: the objects a pick chooses among, captured at first read,
    /// in id order. No view shows those of a hand (CR 400.2).
    Objects(Vec<ObjectId>),
    /// CR 706.1a: one die's sides.
    Die { sides: u32 },
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir::control) fn begin_random_choice(
        &mut self,
        task: Task,
    ) -> Result<(), String> {
        begin_random_choice(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn step_random_choice(
        &mut self,
        task: Task,
    ) -> Result<(), String> {
        step_random_choice(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn validate_random_choice(
        &self,
        task: &Task,
    ) -> Result<(), String> {
        validate_random_choice(self, task)
    }

    #[inline]
    pub(in crate::engine) fn revalidate_random_choice_departure(
        &mut self,
        leaving: PlayerId,
    ) -> Result<(), String> {
        revalidate_random_choice_departure(self, leaving)
    }
}

/// The random `Choose` node at `task`: its chooser and domain.
fn random_node<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
) -> Result<(u32, &'txn PlayerExpr, &'txn ChoiceDomain), String> {
    match txn.node_at(task)?.0 {
        Node::Choose {
            var,
            chooser: ChoiceBy::Random { player },
            domain,
            ..
        } => Ok((*var, player, domain)),
        _ => Err("missing random choice node".into()),
    }
}

fn invocation_paid(txn: &RulesTxn) -> Result<bool, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    Ok(entry.payment.paid.as_ref() == Some(&entry.payment.total))
}

/// CR 608.2d: a pick takes this many, or every object when fewer remain.
fn pick_count(txn: &RulesTxn, task: &Task, maximum: &Amount) -> Result<Quantity, String> {
    let count = txn.control_amount(task, maximum)?;
    if count < Quantity::from(1) {
        return Err("random pick count".into());
    }
    Ok(count)
}

fn begin_random_choice(txn: &mut RulesTxn, task: Task) -> Result<(), String> {
    let (_, chooser, domain) = random_node(txn, &task)?;
    let Some(player) = txn.chooser(&task, chooser)? else {
        return txn.return_kernel(task.resume);
    };
    if txn.state.rules.match_state.is_none() {
        return Err("random choice requires a seeded match".into());
    }
    if !invocation_paid(txn)? {
        return Err("random choice requires a paid invocation".into());
    }
    let pool = match domain {
        ChoiceDomain::Value {
            kind: ValueDomain::Die { sides, .. },
        } => RandomPool::Die { sides: *sides },
        ChoiceDomain::Objects {
            set: SetExpr::Matching { zone, filter },
            ..
        } => {
            let mut objects = match txn.evaluated_set(&task, zone, filter)? {
                Resolved::Present(objects) => objects,
                Resolved::Absent(_) => Vec::new(),
            };
            // CR 111.7: a token is never a graveyard card to pick.
            if !matches!(zone, ZoneExpr::Battlefield) {
                objects.retain(|id| !txn.state.rules.tokens.contains_key(&id.card));
            }
            objects.sort();
            objects.dedup();
            RandomPool::Objects(objects)
        }
        _ => return Err("random choice outside its domain".into()),
    };
    advance_random_choice(txn, task, player, pool, None)
}

fn step_random_choice(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let Stage::Step(StepProgress::RandomChoice {
        player,
        pool,
        sampling,
    }) = std::mem::take(&mut task.stage)
    else {
        return Err("missing random choice progress".into());
    };
    // CR 800.4a: a chooser who left the game chooses nothing; its open
    // stream left with it.
    if !txn.is_live(player) {
        return txn.return_kernel(task.resume);
    }
    advance_random_choice(txn, task, player, pool, Some(sampling))
}

/// CR 706.2: the modifier is the size of the immutable snapshot.
/// A move made by the chosen row cannot change the recorded result.
pub(super) fn die_result(
    task: &Task,
    natural: u32,
    modifier: Option<&Amount>,
) -> Result<u32, String> {
    let Some(amount) = modifier else {
        return Ok(natural);
    };
    let Amount::Count {
        set: SetExpr::Pool {
            pool: Ref::BoundVar { id },
        },
    } = amount
    else {
        return Err("invalid die modifier".into());
    };
    let objects = task.objects(*id).ok_or("missing die modifier pool")?;
    u32::try_from(objects.len())
        .ok()
        .and_then(|n| natural.checked_add(n))
        .ok_or_else(|| "die result overflow".into())
}

fn advance_random_choice(
    txn: &mut RulesTxn,
    mut task: Task,
    player: PlayerId,
    pool: RandomPool,
    mut sampling: Option<SeatSampleProgress>,
) -> Result<(), String> {
    let (var, _, domain) = random_node(txn, &task)?;
    let binding = match (&pool, domain) {
        (
            RandomPool::Die { sides },
            ChoiceDomain::Value {
                kind: ValueDomain::Die { modifier, .. },
            },
        ) => {
            let modifier = modifier.clone();
            let sides = *sides;
            match txn.advance_die_roll(player, sides, &mut sampling)? {
                Some(natural) => {
                    txn.record_die_roll(player, mtg_view::RolledDie { sides, natural })?;
                    Some(Binding::Die {
                        natural,
                        value: die_result(&task, natural, modifier.as_ref())?,
                    })
                }
                None => None,
            }
        }
        (RandomPool::Objects(objects), ChoiceDomain::Objects { maximum, .. }) => {
            let count = pick_count(txn, &task, maximum)?;
            txn.advance_seat_sample(player, objects.clone(), &count, &mut sampling)?
                .map(|objects| {
                    Binding::answered(ChoiceAnswer {
                        by: None,
                        for_: player,
                        picked: Picked::things(objects),
                    })
                })
        }
        _ => return Err("random choice pool outside its domain".into()),
    };
    if let Some(binding) = binding {
        let mut child = task.child(0);
        child.bindings.insert(var, binding);
        txn.install_kernel(child);
        return Ok(());
    }
    task.stage = Stage::Step(StepProgress::RandomChoice {
        player,
        pool,
        sampling: sampling.ok_or("random choice paused without progress")?,
    });
    txn.install_kernel(task);
    Ok(())
}

fn validate_random_choice(txn: &RulesTxn, task: &Task) -> Result<(), String> {
    let Stage::Step(StepProgress::RandomChoice {
        player,
        pool,
        sampling,
    }) = &task.stage
    else {
        return Err("snapshot random choice missing progress".into());
    };
    let (_, chooser, domain) = random_node(txn, task)?;
    let frame = txn.kernel_root()?;
    if !invocation_paid(txn)?
        || txn.chooser(task, chooser)? != Some(*player)
        || (!frame.legal_targets.is_empty() && !frame.legal_targets.iter().any(|legal| *legal))
    {
        return Err("snapshot random choice invariant".into());
    }
    match (domain, pool) {
        (
            ChoiceDomain::Value {
                kind: ValueDomain::Die { sides, .. },
            },
            RandomPool::Die { sides: held },
        ) if sides == held => txn.validate_die_roll(*player, sampling),
        (ChoiceDomain::Objects { maximum, .. }, RandomPool::Objects(objects)) => {
            // An id that is still current lies in the zone the pick names.
            let hand = matches!(
                domain,
                ChoiceDomain::Objects {
                    set: SetExpr::Matching {
                        zone: ZoneExpr::Hand { .. },
                        ..
                    },
                    ..
                }
            );
            let named = objects.iter().all(|id| {
                txn.current(*id).map_or(true, |object| match object.zone {
                    Zone::Battlefield | Zone::Graveyard { .. } => !hand,
                    Zone::Hand { .. } => hand,
                    _ => false,
                })
            });
            if !named || !objects.windows(2).all(|pair| pair[0] < pair[1]) {
                return Err("snapshot random pick pool".into());
            }
            let count = pick_count(txn, task, maximum)?;
            txn.validate_seat_sample(*player, objects, &count, sampling)
        }
        _ => Err("snapshot random choice pool".into()),
    }
}

fn revalidate_random_choice_departure(txn: &mut RulesTxn, leaving: PlayerId) -> Result<(), String> {
    if let Frame::Kernel { task } = &txn.state.rules.frame
        && matches!(task.stage, Stage::Step(StepProgress::RandomChoice { player, .. }) if player == leaving)
    {
        // CR 800.4a: the seat's open stream left the game.
        txn.step_random_choice((**task).clone())?;
    }
    Ok(())
}
