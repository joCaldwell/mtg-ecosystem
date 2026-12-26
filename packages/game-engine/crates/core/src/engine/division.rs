//! CR 601.2d, 603.3d and 608.2b: the division of an amount among targets.
//! A program's divided amount is announced after its object or any-target
//! group, at least one to each, and each share is saved with its pick.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl RulesTxn {
    #[inline]
    pub(super) fn begin_division(&mut self, stack_id: StackId) -> Result<bool, String> {
        begin_division(self, stack_id)
    }

    #[inline]
    pub(super) fn division_decision(&self) -> Result<Decision<Rules>, String> {
        division_decision(self)
    }

    #[inline]
    pub(super) fn bind_division(&mut self, stack_id: StackId) -> Result<(), String> {
        bind_division(self, stack_id)
    }

    #[inline]
    pub(super) fn division_valid(
        &self,
        program: &SpellProgram,
        entry: &StackInstance,
    ) -> Result<bool, String> {
        division_valid(self, program, entry)
    }
}

/// CR 601.2d: the total `entry` divides, as it is announced, and the group
/// it is divided among.
fn divided<'a>(
    txn: &RulesTxn,
    program: &'a SpellProgram,
    entry: &StackInstance,
) -> Result<Option<(&'a TargetSpec, Quantity)>, String> {
    let Some(division) = &program.division else {
        return Ok(None);
    };
    let group = program.divided_group().ok_or("missing divided group")?;
    let total = txn.announcement_amount(entry, &division.total)?;
    Ok(Some((group, total)))
}

/// CR 601.2d: save the only possible division, or report that the
/// controller announces one: all of it to a sole target, one to each of
/// as many targets as the total.
fn begin_division(txn: &mut RulesTxn, stack_id: StackId) -> Result<bool, String> {
    let entry = txn.entry(stack_id)?;
    let Some((group, total)) = divided(txn, txn.program_for(entry)?, entry)? else {
        return Ok(false);
    };
    let slot = group.slot;
    let shares = match entry.targets.group(slot).len() {
        0 => return Ok(false),
        1 => vec![total],
        count if total == Quantity::from(count as i64) => vec![Quantity::from(1); count],
        _ => return Ok(true),
    };
    store_division(txn, stack_id, slot, shares)?;
    Ok(false)
}

fn store_division(
    txn: &mut RulesTxn,
    stack_id: StackId,
    slot: u32,
    shares: Vec<Quantity>,
) -> Result<(), String> {
    let entry = txn
        .rules_mut()
        .stack
        .iter_mut()
        .rfind(|entry| entry.id == stack_id)
        .ok_or("missing divided invocation")?;
    entry.targets.set_shares(slot, shares);
    Ok(())
}

/// CR 601.2d: each bound target receives at least one.
fn division_decision(txn: &RulesTxn) -> Result<Decision<Rules>, String> {
    let entry = txn.top()?;
    let (group, total) = divided(txn, txn.program_for(entry)?, entry)?.ok_or("missing division")?;
    let candidates = (entry.targets.group(group.slot).iter())
        .map(|pick| pick.target.candidate())
        .collect();
    Ok(txn.divide_among(entry.controller, candidates, total, Quantity::from(1)))
}

impl RulesTxn {
    /// CR 608.2d: `player` divides `total` among candidates that can each
    /// have so many, and may be left unchosen.
    pub(super) fn divide_within(
        &self,
        player: PlayerId,
        reason: Reason<Rules>,
        rooms: Vec<(Candidate<Rules>, Quantity)>,
        total: Quantity,
    ) -> Decision<Rules> {
        divide(self, (player, reason), rooms, total, &Quantity::zero())
    }

    /// CR 601.2d: `player` divides `total` among `candidates`, each
    /// receiving at least `minimum`.
    #[inline]
    pub(super) fn divide_among(
        &self,
        player: PlayerId,
        candidates: Vec<Candidate<Rules>>,
        total: Quantity,
        minimum: Quantity,
    ) -> Decision<Rules> {
        divide_among(self, player, candidates, total, minimum)
    }
}

fn divide_among(
    txn: &RulesTxn,
    player: PlayerId,
    candidates: Vec<Candidate<Rules>>,
    total: Quantity,
    minimum: Quantity,
) -> Decision<Rules> {
    let mut most = total.clone();
    for _ in 1..candidates.len() {
        most.subtract(&minimum);
    }
    let rooms = candidates.into_iter().map(|member| (member, most.clone()));
    let asked = (player, Reason::Divide);
    divide(txn, asked, rooms.collect(), total, &minimum)
}

fn divide(
    txn: &RulesTxn,
    (player, reason): (PlayerId, Reason<Rules>),
    rooms: Vec<(Candidate<Rules>, Quantity)>,
    total: Quantity,
    minimum: &Quantity,
) -> Decision<Rules> {
    let (candidates, rooms): (Vec<_>, Vec<_>) = rooms.into_iter().unzip();
    let buckets = (0..).zip(rooms).map(|(candidate, max)| Bucket {
        candidate,
        min: minimum.clone(),
        max,
    });
    let shape = Shape::distribution(total, buckets.collect(), vec![], &[]);
    txn.decision(player, reason, candidates, shape)
}

/// CR 601.2d, 608.2d: save the announced share of each bound target.
fn bind_division(txn: &mut RulesTxn, stack_id: StackId) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing division input")?;
    txn.validate_pending(&input)?;
    let entry = txn.entry(stack_id)?;
    let slot = (txn.program_for(entry)?.divided_group())
        .ok_or("missing divided group")?
        .slot;
    let allocations = input.allocations()?;
    // The answer names them in the order they were offered in.
    let shares = (entry.targets.group(slot).iter())
        .map(|pick| {
            let target = pick.target.candidate();
            let share = allocations.iter().find(|(named, _)| **named == target);
            share.map(|(_, share)| share.clone())
        })
        .collect::<Option<Vec<_>>>()
        .filter(|shares| shares.len() == allocations.len())
        .ok_or("divided candidate is not a target")?;
    store_division(txn, stack_id, slot, shares)
}

/// CR 601.2d: a saved division gives each bound target at least one and
/// sums to the total; an undivided program saves none, and a divided one
/// saves none only until its targets are announced and divided. A total read
/// from the game may have changed since, so only a printed or announced one is
/// compared.
fn division_valid(
    txn: &RulesTxn,
    program: &SpellProgram,
    entry: &StackInstance,
) -> Result<bool, String> {
    let shares = entry.targets.shares();
    let Some(division) = &program.division else {
        return Ok(shares.is_empty());
    };
    let group = program.divided_group().ok_or("missing divided group")?;
    let count = entry.targets.group(group.slot).len();
    if shares.is_empty() {
        let dividing = match &txn.state.rules.frame {
            Frame::Divide { cast } => cast.stack_id == entry.id,
            Frame::TriggerDivide { stack_id, .. } => *stack_id == entry.id,
            _ => false,
        };
        return Ok(count == 0 || dividing);
    }
    let one = Quantity::from(1);
    let mut sum = Quantity::zero();
    for share in &shares {
        sum.add(share);
    }
    let total = &division.total;
    let exact = total.as_fixed().is_some() || total.is_announced_x();
    Ok(shares.len() == count
        && (entry.targets.group(group.slot).iter()).all(|pick| pick.share.is_some())
        && shares.iter().all(|share| *share >= one)
        && (!exact || sum == txn.announcement_amount(entry, total)?))
}
