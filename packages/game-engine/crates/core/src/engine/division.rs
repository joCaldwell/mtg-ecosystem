//! CR 601.2c-d, 603.3d and 608.2b: announced target counts and divisions.
//! A program's divided amount is announced after its object or any-target
//! slots, at least one to each, and saved on the invocation; a share
//! announced for no target is zero.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl RulesTxn {
    #[inline]
    pub(super) fn announced_target_count_valid(
        &self,
        program: &SpellProgram,
        entry: &StackInstance,
    ) -> Result<bool, String> {
        announced_target_count_valid(self, program, entry)
    }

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

/// CR 601.2d: the program's fixed divided total and its bound target count.
fn division(
    txn: &RulesTxn,
    program: &SpellProgram,
    entry: &StackInstance,
) -> Result<Option<(Quantity, usize)>, String> {
    let Some(division) = &program.division else {
        return Ok(None);
    };
    let mtg_contracts::kir::Amount::Fixed { value } = &division.total else {
        return Err("divided total is not fixed".into());
    };
    Ok(Some((value.clone(), txn.bound_target_count(entry))))
}

/// CR 601.2d: save the only possible division, or report that the
/// controller announces one: all of it to a sole target, one to each of
/// as many targets as the total.
fn begin_division(txn: &mut RulesTxn, stack_id: StackId) -> Result<bool, String> {
    let entry = txn.entry(stack_id)?;
    let Some((total, count)) = division(txn, txn.program_for(entry)?, entry)? else {
        return Ok(false);
    };
    let shares = match count {
        0 => vec![],
        1 => vec![total],
        count if total == Quantity::from(count as i64) => vec![Quantity::from(1); count],
        _ => return Ok(true),
    };
    store_division(txn, stack_id, shares)
}

fn store_division(
    txn: &mut RulesTxn,
    stack_id: StackId,
    shares: Vec<Quantity>,
) -> Result<bool, String> {
    let entry = txn
        .rules_mut()
        .stack
        .iter_mut()
        .rfind(|entry| entry.id == stack_id)
        .ok_or("missing divided invocation")?;
    entry.declaration.divided = shares;
    Ok(false)
}

/// CR 601.2d: the target bound to a divided slot, on its object or entity
/// route.
fn divided_target(txn: &RulesTxn, entry: &StackInstance, slot: usize) -> Option<TargetEntity> {
    match txn.bound_damage_target(entry, slot) {
        Some(entity) => Some(*entity),
        None => txn
            .bound_object_target(entry, slot)
            .map(|object| TargetEntity::Object { object: *object }),
    }
}

/// CR 601.2d: each bound target receives at least one.
fn division_decision(txn: &RulesTxn) -> Result<Decision<Rules>, String> {
    let entry = txn.top()?;
    let (total, count) =
        division(txn, txn.program_for(entry)?, entry)?.ok_or("missing division")?;
    let candidates = (0..count)
        .map(|slot| match divided_target(txn, entry, slot) {
            Some(TargetEntity::Player { player }) => Ok(Candidate::Player { player }),
            Some(TargetEntity::Object { object }) => Ok(Candidate::Object { object }),
            None => Err("missing divided target".to_string()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(txn.divide_among(entry.controller, candidates, total, Quantity::from(1)))
}

impl RulesTxn {
    /// CR 601.2d, 608.2d: `player` divides `total` among `candidates`,
    /// each receiving at least `minimum`: one for an announced target, zero
    /// for a resolution candidate left unchosen.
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
    let buckets = (0..candidates.len() as u32)
        .map(|candidate| Bucket {
            candidate,
            min: minimum.clone(),
            max: most.clone(),
        })
        .collect();
    txn.decision(
        player,
        Reason::Divide,
        candidates,
        Shape::distribution(total, buckets, vec![], &[]),
    )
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
    let count = txn.bound_target_count(entry);
    let mut shares = vec![None; count];
    for (candidate, amount) in input.allocations()? {
        let entity = match candidate {
            Candidate::Player { player } => TargetEntity::Player { player: *player },
            Candidate::Object { object } => TargetEntity::Object { object: *object },
            _ => return Err("divided candidate is not a target".into()),
        };
        let slot = (0..count)
            .find(|&slot| divided_target(txn, entry, slot) == Some(entity))
            .ok_or("divided candidate is not bound")?;
        shares[slot] = Some(amount);
    }
    let shares = shares
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or("missing divided share")?;
    store_division(txn, stack_id, shares)?;
    Ok(())
}

/// CR 601.2d: a saved division gives each bound target at least one and
/// sums to the total; an undivided program saves none, and a divided one
/// saves none only until its targets are announced and divided.
fn division_valid(
    txn: &RulesTxn,
    program: &SpellProgram,
    entry: &StackInstance,
) -> Result<bool, String> {
    let Some((total, count)) = division(txn, program, entry)? else {
        return Ok(entry.declaration.divided.is_empty());
    };
    let dividing = match &txn.state.rules.frame {
        Frame::Divide { cast } => cast.stack_id == entry.id,
        Frame::TriggerDivide { stack_id, .. } => *stack_id == entry.id,
        _ => false,
    };
    if entry.declaration.divided.is_empty() {
        return Ok(count == 0 || dividing);
    }
    let one = Quantity::from(1);
    let mut sum = Quantity::zero();
    for share in &entry.declaration.divided {
        sum.add(share);
    }
    Ok(entry.declaration.divided.len() == count
        && entry.declaration.divided.iter().all(|share| *share >= one)
        && sum == total)
}

/// CR 601.2b-c, 107.1b: the number a computed occurrence of `entry` reads
/// now, from the payments announced so far.
pub(super) fn computed_target_count(
    txn: &RulesTxn,
    program: &SpellProgram,
    entry: &StackInstance,
) -> Result<Option<u32>, String> {
    let Some(mtg_contracts::kir::VariableTargetCount::Computed { count }) =
        program.variable_target_count()
    else {
        return Ok(None);
    };
    let count = txn.announcement_amount(entry, count)?;
    let most = if count.is_negative() { 0 } else { u32::MAX };
    Ok(Some(count.to_u32().unwrap_or(most)))
}

/// [`computed_target_count`] for a required occurrence, which announces
/// exactly that many. It reads only the entry's payments, so it never changes
/// once they are announced.
pub(super) fn exact_target_count(
    txn: &RulesTxn,
    program: &SpellProgram,
    entry: &StackInstance,
) -> Result<Option<u32>, String> {
    if program.has_optional_targets() {
        return Ok(None);
    }
    computed_target_count(txn, program, entry)
}

fn announced_target_count_valid(
    txn: &RulesTxn,
    program: &SpellProgram,
    entry: &StackInstance,
) -> Result<bool, String> {
    let count = txn.bound_target_count(entry);
    // A trigger's X is its entering object's history read (CR 107.3m); a
    // missing record is an invariant breach, not "no X".
    let announced = match program.variable_target_count() {
        Some(_) => txn.announced_x(entry)?,
        None => None,
    };
    if !program
        .target_count_bounds(u32::MAX, announced.as_ref())
        .is_some_and(|(min, max)| (min as usize..=max as usize).contains(&count))
    {
        return Ok(false);
    }
    if exact_target_count(txn, program, entry)?.is_some_and(|exact| exact as usize != count) {
        return Ok(false);
    }
    let original = (!txn.is_spell_copy(entry)).then_some(entry.copy_of.unwrap_or(entry.controller));
    if !valid_target_players(program, count, &entry.declaration.target_players, original) {
        return Ok(false);
    }
    let distinct = entry.targets.iter().collect::<BTreeSet<_>>().len()
        + entry.entity_targets.iter().collect::<BTreeSet<_>>().len();
    if program.variable_target_count().is_some() {
        return Ok(distinct == count);
    }
    // CR 115.3: one counted occurrence names each object and player once.
    // Independent slots require distinct objects or players only where
    // their announcement says so; a distinct pair shares one route, read
    // from whichever column binds each slot.
    let mut bound = BTreeMap::new();
    for (spec, column, index) in choices::target_bindings(program, count)? {
        let pick = match column {
            TargetRoute::Object => entry
                .targets
                .get(index)
                .map(|&object| TargetEntity::Object { object }),
            TargetRoute::Player => entry
                .player_targets
                .get(index)
                .map(|&player| TargetEntity::Player { player }),
            TargetRoute::Entity => entry.entity_targets.get(index).copied(),
            TargetRoute::Stack | TargetRoute::StackOrBattlefield => None,
        };
        let Some(pick) = pick else { continue };
        if spec
            .announcement
            .distinct_from
            .iter()
            .any(|prior| bound.get(prior) == Some(&pick))
        {
            return Ok(false);
        }
        bound.insert(spec.slot, pick);
    }
    Ok(program.target_group().is_none()
        || distinct == entry.targets.len() + entry.entity_targets.len())
}

/// CR 601.2c, 800.4a: keep one distinct seat per pick, even after departure.
/// Ability copies keep the original controller. A spell copy keeps the
/// original targets but may have a different controller (CR 707.10, 707.10c).
/// Without the original caster only seat range, length and distinctness
/// can be checked, not membership or order.
pub(super) fn valid_target_players(
    program: &SpellProgram,
    count: usize,
    picks: &[PlayerId],
    original: Option<PlayerId>,
) -> bool {
    let Some(players) = program.per_player_targets() else {
        return picks.is_empty();
    };
    if picks.len() != count || picks.len() > 4 {
        return false;
    }
    let mut last = None;
    for (i, &player) in picks.iter().enumerate() {
        if player.0 >= 4 || picks[..i].contains(&player) {
            return false;
        }
        if let Some(controller) = original {
            let Ok(Some(rank)) = staples::per_player_rank(controller, players, player) else {
                return false;
            };
            if last.is_some_and(|previous| previous >= rank) {
                return false;
            }
            last = Some(rank);
        }
    }
    true
}
