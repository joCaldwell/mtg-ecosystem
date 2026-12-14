//! Prospective permanent and player counter placements. CR 101.4, 122.6, 601.2d, 608.2b, 704.4.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//! Freeze instruction allocations, then place all surviving amounts in one
//! batch. Resolving effects and bound payments share placement settlement.
use super::*;
use mtg_contracts::kir::{CounterKind, PlayerCounterKind, PlayerExpr};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterPlacementMember {
    pub object: ObjectId,
    pub counter: CounterKind,
    pub amount: Quantity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlayerCounterPlacement {
    player: PlayerId,
    poison: Quantity,
    energy: Quantity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterPlacementTransaction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<Box<CounterTransfer>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<Box<ActionBinding>>,
    pub members: Vec<CounterPlacementMember>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    players: Vec<PlayerCounterPlacement>,
    pub cause: BatchCause,
    pub frame: Box<Resolving>,
    /// The saved kernel task an evaluated placement resumes, whose resolving
    /// invocation `frame` copies for its cause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kernel: Option<FrameLink>,
}
impl CounterPlacementTransaction {
    pub(super) fn has_players(&self) -> bool {
        !self.players.is_empty()
    }
}

pub(super) struct SettledCounterPlacement {
    pub placer: Option<PlayerId>,
    pub application: replacement::QuantityApplication,
}

impl RulesTxn {
    #[inline]
    pub(super) fn place_counters(
        &mut self,
        object: ObjectId,
        counters: &[CounterAmount],
        effect: bool,
        prior: Option<&RulesTxn>,
    ) -> Result<(), String> {
        place_counters(self, object, counters, effect, prior)
    }

    #[inline]
    pub(super) fn settle_counter_placement(
        &mut self,
        object: ObjectId,
        placements: Vec<SettledCounterPlacement>,
        prior: Option<&RulesTxn>,
    ) -> Result<(), String> {
        settle_counter_placement(self, object, placements, prior)
    }

    #[inline]
    pub(super) fn counter_placement_application(
        &self,
        object: ObjectId,
        counter: &CounterAmount,
        effect: bool,
        damage_source: Option<ObjectId>,
    ) -> Result<replacement::QuantityApplication, RuleError> {
        counter_placement_application(self, object, counter, effect, damage_source)
    }

    #[inline]
    pub(super) fn settle_player_counter_placement(
        &mut self,
        player: PlayerId,
        poison: &Quantity,
        energy: &Quantity,
    ) -> Result<(), String> {
        settle_player_counter_placement(self, player, poison, energy)
    }

    /// CR 122.6: an evaluated kernel step's placement, which resumes `kernel`.
    #[inline]
    pub(super) fn begin_kernel_counter_placements(
        &mut self,
        frame: Resolving,
        members: Vec<CounterPlacementMember>,
        cause: BatchCause,
        kernel: FrameLink,
    ) -> Result<(), String> {
        begin_kernel_counter_placements(self, frame, members, cause, kernel)
    }

    #[inline]
    fn begin_counter_transaction(
        &mut self,
        frame: Resolving,
        members: Vec<CounterPlacementMember>,
        players: Vec<PlayerCounterPlacement>,
        cause: BatchCause,
        kernel: Option<FrameLink>,
    ) -> Result<(), String> {
        begin_counter_transaction(self, frame, members, players, cause, kernel)
    }

    #[inline]
    pub(super) fn has_object_counters(&self, object: ObjectId) -> bool {
        has_object_counters(self, object)
    }

    /// CR 122.1: counters of every kind go on any present permanent; the
    /// P/T and keyword kinds act only while it is a creature (CR 122.1a-b).
    #[inline]
    pub(super) fn counter_recipient(&self, object: ObjectId) -> bool {
        counter_recipient(self, object)
    }

    /// CR 701.34a, 701.10e: add a fixed amount or each kind's own count.
    #[inline]
    pub(super) fn existing_object_counters(
        &self,
        object: ObjectId,
        amount: Option<&Quantity>,
    ) -> Result<Vec<CounterPlacementMember>, String> {
        existing_object_counters(self, object, amount)
    }

    /// CR 122.3, 704.5q: the annihilation a permanent with both +1/+1 and
    /// -1/-1 counters undergoes at the next state-based check.
    #[inline]
    pub(super) fn annihilation(o: &Object) -> Option<ProposedEvent> {
        annihilation(o)
    }

    #[inline]
    pub(super) fn authorize_counter_removal(
        &self,
        cause: &BatchCause,
        group: &EventGroup,
    ) -> Result<(), String> {
        authorize_counter_removal(self, cause, group)
    }

    #[inline]
    pub(super) fn has_player_counters(&self, player: PlayerId) -> bool {
        has_player_counters(self, player)
    }

    #[inline]
    fn existing_player_counters(
        &self,
        player: PlayerId,
        amount: &Quantity,
    ) -> Option<PlayerCounterPlacement> {
        existing_player_counters(self, player, amount)
    }

    /// CR 701.34a, 701.10e: place the frozen amounts on all holders at once.
    #[inline]
    pub(super) fn begin_kernel_existing_counters(
        &mut self,
        frame: Resolving,
        members: Vec<CounterPlacementMember>,
        players: &[PlayerId],
        amount: Option<&Quantity>,
        cause: BatchCause,
        kernel: FrameLink,
    ) -> Result<(), String> {
        begin_kernel_existing_counters(self, frame, members, players, amount, cause, kernel)
    }

    /// The existing-counter allocation `tx` froze for `objects` and
    /// `players` (CR 701.34a). A holder that has since left keeps its
    /// frozen row; the placement skips it (CR 800.4a).
    #[inline]
    pub(super) fn validate_existing_allocation(
        &self,
        tx: &CounterPlacementTransaction,
        objects: &[ObjectId],
        players: &[PlayerId],
        amount: Option<&Quantity>,
    ) -> Result<(), String> {
        validate_existing_allocation(self, tx, objects, players, amount)
    }

    /// CR 122.1: the counters `player` has of `counter`, or of every kind.
    /// A player who has left the game has none (CR 800.4a).
    #[inline]
    pub(super) fn player_counter_total(
        &self,
        player: PlayerId,
        counter: Option<PlayerCounterKind>,
    ) -> Quantity {
        player_counter_total(self, player, counter)
    }

    #[inline]
    pub(super) fn give_counters(
        &mut self,
        frame: Resolving,
        player: &PlayerExpr,
        counter: PlayerCounterKind,
        amount: &mtg_contracts::kir::Amount,
        source_block: u32,
    ) -> Result<(), String> {
        give_counters(self, frame, player, counter, amount, source_block)
    }

    #[inline]
    fn player_counter_recipients(
        &self,
        frame: &Resolving,
        player: &PlayerExpr,
        counter: PlayerCounterKind,
        amount: &Quantity,
    ) -> Result<Vec<PlayerCounterPlacement>, String> {
        player_counter_recipients(self, frame, player, counter, amount)
    }

    #[inline]
    fn counter_instruction<'a>(&'a self, frame: &'a Resolving) -> Result<&'a Instruction, String> {
        counter_instruction(self, frame)
    }

    #[inline]
    fn validate_counter_allocations(&self, tx: &CounterPlacementTransaction) -> Result<(), String> {
        validate_counter_allocations(self, tx)
    }

    #[inline]
    fn counter_transaction(&self) -> Result<&CounterPlacementTransaction, String> {
        counter_transaction(self)
    }

    #[inline]
    fn counter_placement_group(
        &self,
        tx: &CounterPlacementTransaction,
    ) -> Result<Option<EventGroup>, String> {
        counter_placement_group(self, tx)
    }

    #[inline]
    pub(super) fn authorize_counter_batch(
        &self,
        cause: &BatchCause,
        group: &EventGroup,
    ) -> Result<(), String> {
        authorize_counter_batch(self, cause, group)
    }

    #[inline]
    pub(super) fn finish_counter_batch<'a>(
        &mut self,
        occurrences: &[OccurrenceResult],
        actuals: impl IntoIterator<Item = &'a Actual>,
    ) -> Result<(), String> {
        finish_counter_batch(self, occurrences, actuals)
    }

    #[inline]
    fn finish_counter_placement<'a>(
        &mut self,
        frame: Resolving,
        kernel: Option<FrameLink>,
        actuals: impl IntoIterator<Item = &'a Actual>,
    ) -> Result<(), String> {
        finish_counter_placement(self, frame, kernel, actuals)
    }

    #[inline]
    pub(super) fn counter_placement_step(&mut self) -> Result<(), String> {
        counter_placement_step(self)
    }

    #[inline]
    pub(super) fn validate_counter_placement_state(&self) -> Result<(), String> {
        validate_counter_placement_state(self)
    }

    #[inline]
    fn validate_counter_transaction(&self, tx: &CounterPlacementTransaction) -> Result<(), String> {
        validate_counter_transaction(self, tx)
    }

    #[inline]
    pub(super) fn counter_placement_charge(&self) -> usize {
        counter_placement_charge(self)
    }
}

fn place_counters(
    txn: &mut RulesTxn,
    object: ObjectId,
    counters: &[CounterAmount],
    effect: bool,
    prior: Option<&RulesTxn>,
) -> Result<(), String> {
    if !txn.current(object)?.holds_counters()
        || counters.is_empty()
        || counters.iter().any(|row| row.amount <= Quantity::zero())
        || counters
            .windows(2)
            .any(|rows| rows[0].counter >= rows[1].counter)
    {
        return Err("invalid counter placement".into());
    }
    let mut placements = Vec::with_capacity(counters.len());
    for counter in counters {
        let application = prior
            .unwrap_or(txn)
            .counter_placement_application(object, counter, effect, None);
        placements.push(SettledCounterPlacement {
            placer: None,
            application: txn.defer_replacement(application)?,
        });
    }
    txn.settle_counter_placement(object, placements, prior)
}

fn counter_placement_application(
    txn: &RulesTxn,
    object: ObjectId,
    counter: &CounterAmount,
    effect: bool,
    damage_source: Option<ObjectId>,
) -> Result<replacement::QuantityApplication, RuleError> {
    let recipient = txn.current(object)?;
    txn.replace_quantity(
        replacement::QuantityMember::Counters {
            holder: object,
            controller: recipient
                .present_on_battlefield()
                .then_some(recipient.controller),
            creature: txn.is_battlefield_creature(object)?,
            counter: &counter.counter,
            shown: Some(object),
            damage_source,
        },
        &counter.amount,
        effect,
    )
}

/// CR 107.1b, 118.11, 613.7c, 614.16: a zeroed placement leaves the
/// balance and timestamp alone and still retains its replacement evidence.
fn settle_counter_placement(
    txn: &mut RulesTxn,
    object: ObjectId,
    placements: Vec<SettledCounterPlacement>,
    prior: Option<&RulesTxn>,
) -> Result<(), String> {
    if !txn.current(object)?.holds_counters()
        || placements.is_empty()
        || placements.iter().any(|row| {
            let application = &row.application;
            application.holder != Some(object)
                || application.counter.is_none()
                || application.original <= Quantity::zero()
                || application.amount.is_negative()
        })
        || !placements
            .iter()
            .is_sorted_by_key(|row| (&row.application.counter, row.placer))
    {
        return Err("invalid counter placement".into());
    }
    let timestamp = if placements.iter().any(|row| {
        row.application.counter != Some(CounterKind::Loyalty)
            && row.application.amount > Quantity::zero()
    }) {
        txn.allocate_timestamp(prior)?
    } else {
        0
    };
    let recipient = txn
        .rules_mut()
        .objects
        .get_mut(&object.card)
        .ok_or("missing counter recipient")?;
    for row in &placements {
        let application = &row.application;
        let counter = application.counter.as_ref().ok_or("missing counter kind")?;
        recipient.add_counters(counter, &application.amount, timestamp);
    }
    for row in placements {
        txn.record_quantity(row.application);
    }
    Ok(())
}

/// CR 120.3b, 122.1, 800.4a: the current player-counter vocabulary has no
/// player placement replacements. Both procedures settle on a live seat.
fn settle_player_counter_placement(
    txn: &mut RulesTxn,
    player: PlayerId,
    poison: &Quantity,
    energy: &Quantity,
) -> Result<(), String> {
    if !txn.is_live(player) || poison.is_negative() || energy.is_negative() {
        return Err("invalid player counter placement".into());
    }
    let recipient = &mut txn.rules_mut().players[player.0 as usize];
    recipient.poison_counters.add(poison);
    recipient.energy_counters.add(energy);
    Ok(())
}

fn begin_kernel_counter_placements(
    txn: &mut RulesTxn,
    frame: Resolving,
    members: Vec<CounterPlacementMember>,
    cause: BatchCause,
    kernel: FrameLink,
) -> Result<(), String> {
    txn.begin_counter_transaction(frame, members, vec![], cause, Some(kernel))
}

/// CR 122.6, 608.2c: the members of one multi-part placement. Each
/// holder gets one member per kind, its amount summed over every part that
/// names the holder with that kind; holders keep first-seen order and kinds
/// ascend within a holder, the order of the holder's one event.
pub(super) fn folded_counter_members<'a>(
    parts: impl IntoIterator<Item = (&'a CounterKind, &'a Quantity, &'a [ObjectId])>,
) -> Vec<CounterPlacementMember> {
    let mut holders: Vec<(ObjectId, Vec<(CounterKind, Quantity)>)> = vec![];
    for (counter, amount, recipients) in parts {
        if *amount <= Quantity::zero() {
            continue;
        }
        for &object in recipients {
            let kinds = match holders.iter().position(|(holder, _)| *holder == object) {
                Some(index) => &mut holders[index].1,
                None => {
                    holders.push((object, vec![]));
                    &mut holders.last_mut().expect("pushed holder").1
                }
            };
            match kinds.binary_search_by(|(kind, _)| kind.cmp(counter)) {
                Ok(index) => kinds[index].1.add(amount),
                Err(index) => kinds.insert(index, (counter.clone(), amount.clone())),
            }
        }
    }
    holders
        .into_iter()
        .flat_map(|(object, kinds)| {
            kinds
                .into_iter()
                .map(move |(counter, amount)| CounterPlacementMember {
                    object,
                    counter,
                    amount,
                })
        })
        .collect()
}
fn begin_counter_transaction(
    txn: &mut RulesTxn,
    frame: Resolving,
    members: Vec<CounterPlacementMember>,
    players: Vec<PlayerCounterPlacement>,
    cause: BatchCause,
    kernel: Option<FrameLink>,
) -> Result<(), String> {
    let action = match kernel.map(|k| txn.saved_frame(k)).transpose()? {
        Some(Frame::Kernel { task }) => task.placement_action().cloned().map(Box::new),
        _ => None,
    };
    let transfer = match kernel.map(|k| txn.saved_frame(k)).transpose()? {
        Some(Frame::Kernel { task }) => task.pending_transfer().cloned().map(Box::new),
        _ => None,
    };
    let transaction = CounterPlacementTransaction {
        transfer,
        action,
        members,
        players,
        cause,
        frame: Box::new(frame),
        kernel,
    };
    txn.validate_counter_allocations(&transaction)?;
    if transaction.members.is_empty() && transaction.players.is_empty() {
        return txn.finish_counter_placement(*transaction.frame, kernel, std::iter::empty());
    }
    txn.rules_mut().frame = Frame::CounterPlacement { transaction };
    txn.counter_placement_step()
}
fn has_object_counters(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.current(object)
        .is_ok_and(|o| o.present_on_battlefield() && o.counter_kinds().next().is_some())
}
fn counter_recipient(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.current(object).is_ok_and(Object::holds_counters)
}
fn existing_object_counters(
    txn: &RulesTxn,
    object: ObjectId,
    amount: Option<&Quantity>,
) -> Result<Vec<CounterPlacementMember>, String> {
    let holder = txn.current(object)?;
    let members: Vec<_> = holder
        .counter_kinds()
        .map(|counter| CounterPlacementMember {
            object,
            amount: amount
                .cloned()
                .unwrap_or_else(|| holder.counter_count(&counter)),
            counter,
        })
        .collect();
    if !holder.present_on_battlefield() || members.is_empty() {
        return Err("counter addition selected a permanent without counters".into());
    }
    Ok(members)
}
fn annihilation(o: &Object) -> Option<ProposedEvent> {
    let amount = std::cmp::min(
        o.plus_one_counters.clone(),
        o.counter_count(&CounterKind::MinusOneMinusOne),
    );
    (o.present_on_battlefield() && amount > Quantity::zero()).then_some(
        ProposedEvent::RemoveCounters {
            object: o.id,
            counters: vec![
                CounterAmount {
                    counter: CounterKind::PlusOnePlusOne,
                    amount: amount.clone(),
                },
                CounterAmount {
                    counter: CounterKind::MinusOneMinusOne,
                    amount,
                },
            ],
        },
    )
}
/// CR 400.7, 608.2b, 609.3: remove as many as possible from the exact
/// source, legal target or bound object while that incarnation exists
/// on the battlefield or in exile (CR 701.56a, 702.62a). `None` kind is
/// every kind and `None` amount is all; several objects are one
/// simultaneous event.
pub(super) fn counter_removal(
    txn: &RulesTxn,
    task: &kir::Task,
    from: &mtg_contracts::kir::SetExpr,
    counter: Option<&CounterKind>,
    amount: Option<&Quantity>,
) -> Result<Option<EventGroup>, String> {
    let ids = txn.control_objects(task, from)?;
    if amount.is_some() && ids.len() > 1 {
        return Err("counter removal needs one object".into());
    }
    let mut occurrences = Vec::new();
    for object in ids {
        let Some(row) = txn.current(object).ok().filter(|row| row.holds_counters()) else {
            continue;
        };
        let kinds: Vec<CounterKind> = match counter {
            Some(kind) => vec![kind.clone()],
            None => row.counter_kinds().collect(),
        };
        let counters: Vec<CounterAmount> = kinds
            .into_iter()
            .filter_map(|kind| {
                let have = row.counter_count(&kind);
                let take = match amount {
                    Some(amount) => std::cmp::min(have, amount.clone()),
                    None => have,
                };
                (take > Quantity::zero()).then_some(CounterAmount {
                    counter: kind,
                    amount: take,
                })
            })
            .collect();
        if !counters.is_empty() {
            occurrences.push(ProposedEvent::RemoveCounters {
                object: row.id,
                counters,
            });
        }
    }
    Ok(match occurrences.len() {
        0 => None,
        1 => Some(EventGroup::Occurrence {
            proposed: occurrences.remove(0),
        }),
        _ => Some(EventGroup::Simultaneous { occurrences }),
    })
}
fn authorize_counter_removal(
    txn: &RulesTxn,
    cause: &BatchCause,
    group: &EventGroup,
) -> Result<(), String> {
    use mtg_contracts::kir::{Node, Verb};
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return Err("counter removal requires a resolving instruction".into());
    };
    let (frame, node, block) = txn.active_kernel_node()?;
    let Node::Do(Verb::RemoveCounters {
        from,
        counter,
        amount,
    }) = node
    else {
        return Err("missing counter removal instruction".into());
    };
    if *cause != txn.instruction_cause(frame, block)?
        || counter_removal(txn, task, from, counter.as_ref(), amount.as_ref())?.as_ref()
            != Some(group)
    {
        return Err("counter removal must match its recipient and instruction".into());
    }
    Ok(())
}
fn has_player_counters(txn: &RulesTxn, player: PlayerId) -> bool {
    txn.existing_player_counters(player, &Quantity::from(1))
        .is_some()
}
fn existing_player_counters(
    txn: &RulesTxn,
    player: PlayerId,
    amount: &Quantity,
) -> Option<PlayerCounterPlacement> {
    if !txn.is_live(player) {
        return None;
    }
    let row = &txn.state.rules.players[player.0 as usize];
    let poison = row.poison_counters > Quantity::zero();
    let energy = row.energy_counters > Quantity::zero();
    (poison || energy).then(|| PlayerCounterPlacement {
        player,
        poison: if poison {
            amount.clone()
        } else {
            Quantity::zero()
        },
        energy: if energy {
            amount.clone()
        } else {
            Quantity::zero()
        },
    })
}
fn begin_kernel_existing_counters(
    txn: &mut RulesTxn,
    frame: Resolving,
    members: Vec<CounterPlacementMember>,
    players: &[PlayerId],
    amount: Option<&Quantity>,
    cause: BatchCause,
    kernel: FrameLink,
) -> Result<(), String> {
    let players = match amount {
        Some(amount) => players
            .iter()
            .map(|player| {
                txn.existing_player_counters(*player, amount)
                    .ok_or("counter addition selected a player without counters")
            })
            .collect::<Result<_, _>>()?,
        None if players.is_empty() => vec![],
        None => return Err("counter doubling cannot name players".into()),
    };
    txn.begin_counter_transaction(frame, members, players, cause, Some(kernel))
}
fn validate_existing_allocation(
    txn: &RulesTxn,
    tx: &CounterPlacementTransaction,
    objects: &[ObjectId],
    players: &[PlayerId],
    amount: Option<&Quantity>,
) -> Result<(), String> {
    // CR 701.10e, 701.34a: one contiguous run per holder in recipient
    // order, with exactly the kinds and counts present before placement.
    let mut runs = tx.members.chunk_by(|a, b| a.object == b.object);
    for (i, &object) in objects.iter().enumerate() {
        let Some(run) = runs.next() else {
            return Err("missing existing counter holder".into());
        };
        if run[0].object != object
            || objects[..i].contains(&object)
            || (txn.is_battlefield_object(object)
                && txn.existing_object_counters(object, amount)? != run)
            || amount.is_some_and(|n| run.iter().any(|m| m.amount != *n))
        {
            return Err("invalid existing counter selection".into());
        }
    }
    if runs.next().is_some() {
        return Err("unexpected existing counter holder".into());
    }
    let Some(amount) = amount else {
        return if players.is_empty() && !tx.has_players() {
            Ok(())
        } else {
            Err("counter doubling cannot name players".into())
        };
    };
    let players_match = tx.players.len() == players.len()
        && tx.players.iter().zip(players).all(|(row, player)| {
            row.player == *player
                && match txn.existing_player_counters(*player, amount) {
                    Some(expected) => *row == expected,
                    None => {
                        !txn.is_live(*player)
                            && [&row.poison, &row.energy]
                                .iter()
                                .all(|n| **n == Quantity::zero() || *n == amount)
                            && (row.poison > Quantity::zero() || row.energy > Quantity::zero())
                    }
                }
        });
    if !players_match {
        return Err("invalid existing counter selection".into());
    }
    Ok(())
}
fn player_counter_total(
    txn: &RulesTxn,
    player: PlayerId,
    counter: Option<PlayerCounterKind>,
) -> Quantity {
    if !txn.is_live(player) {
        return Quantity::zero();
    }
    let row = &txn.state.rules.players[player.0 as usize];
    match counter {
        Some(PlayerCounterKind::Poison) => row.poison_counters.clone(),
        Some(PlayerCounterKind::Energy) => row.energy_counters.clone(),
        None => {
            let mut total = row.poison_counters.clone();
            total.add(&row.energy_counters);
            total
        }
    }
}
fn give_counters(
    txn: &mut RulesTxn,
    frame: Resolving,
    player: &PlayerExpr,
    counter: PlayerCounterKind,
    amount: &mtg_contracts::kir::Amount,
    source_block: u32,
) -> Result<(), String> {
    let players = txn.player_counter_recipients(
        &frame,
        player,
        counter,
        amount.as_fixed().ok_or("missing fixed player counters")?,
    )?;
    let cause = txn.instruction_cause(&frame, source_block)?;
    txn.begin_counter_transaction(frame, vec![], players, cause, None)
}
fn player_counter_recipients(
    txn: &RulesTxn,
    frame: &Resolving,
    player: &PlayerExpr,
    counter: PlayerCounterKind,
    amount: &Quantity,
) -> Result<Vec<PlayerCounterPlacement>, String> {
    let denoted = txn.kernel_players(frame, player)?;
    let players = txn
        .live_players()
        .into_iter()
        .filter(|p| denoted.contains(p));
    Ok(players
        .into_iter()
        .map(|player| {
            let (poison, energy) = match counter {
                PlayerCounterKind::Poison => (amount.clone(), Quantity::zero()),
                PlayerCounterKind::Energy => (Quantity::zero(), amount.clone()),
            };
            PlayerCounterPlacement {
                player,
                poison,
                energy,
            }
        })
        .collect())
}
fn counter_instruction<'a>(
    txn: &'a RulesTxn,
    frame: &'a Resolving,
) -> Result<&'a Instruction, String> {
    txn.program_for(txn.entry(frame.stack_id)?)?
        .instructions
        .get(frame.cursor as usize)
        .ok_or_else(|| "missing counter placement instruction".into())
}
fn validate_counter_allocations(
    txn: &RulesTxn,
    tx: &CounterPlacementTransaction,
) -> Result<(), String> {
    let frame = &tx.frame;
    let CounterPlacementTransaction {
        members,
        players,
        cause,
        ..
    } = tx;
    if members.iter().any(|m| m.amount <= Quantity::zero()) {
        return Err("invalid counter placement members".into());
    }
    if let Some(kernel) = tx.kernel {
        if **frame != *txn.kernel_root()? {
            return Err("kernel counter placement outside its invocation".into());
        }
        if let Frame::Kernel { task } = txn.saved_frame(kernel)?
            && (task.pending_transfer().is_some() || tx.transfer.is_some())
        {
            return task.validate_transfer(txn, tx);
        }
        return txn.validate_kernel_counters(tx, kernel);
    }
    if tx.action.is_some() || tx.transfer.is_some() {
        return Err("action placement outside kernel".into());
    }
    let block = match txn.counter_instruction(frame)? {
        kernel!(GiveCounters { player, counter, amount: fixed!(amount) } @ source_block) => {
            if !members.is_empty()
                || *players != txn.player_counter_recipients(frame, player, *counter, amount)?
            {
                return Err("fixed player counter allocation mismatch".into());
            }
            source_block
        }
        _ => return Err("counter placement instruction origin".into()),
    };
    if *cause != txn.instruction_cause(frame, *block)? {
        return Err("counter placement cause".into());
    }
    Ok(())
}
fn counter_transaction(txn: &RulesTxn) -> Result<&CounterPlacementTransaction, String> {
    let Frame::CounterPlacement { transaction } = &txn.state.rules.frame else {
        return Err("no counter placement transaction".into());
    };
    Ok(transaction)
}
fn counter_placement_group(
    txn: &RulesTxn,
    tx: &CounterPlacementTransaction,
) -> Result<Option<EventGroup>, String> {
    if let Some(transfer) = &tx.transfer {
        return Ok(Some(EventGroup::Simultaneous {
            occurrences: transfer.leaves().into(),
        }));
    }
    let uses_existing_counters = match tx.kernel {
        Some(kernel) => txn.kernel_places_existing_counters(kernel)?,
        None => false,
    };
    // CR 701.34a: one atomic placement per permanent carries every kind
    // it receives; members are grouped by object in allocation order.
    let mut leaves: Vec<ProposedEvent> = vec![];
    for m in &tx.members {
        let receives = if uses_existing_counters {
            txn.has_object_counters(m.object)
        } else {
            txn.counter_recipient(m.object)
        };
        if !receives {
            continue;
        }
        let amount = CounterAmount {
            counter: m.counter.clone(),
            amount: m.amount.clone(),
        };
        match leaves.last_mut() {
            Some(ProposedEvent::PutCounters { object, counters }) if *object == m.object => {
                counters.push(amount);
            }
            _ => leaves.push(ProposedEvent::PutCounters {
                object: m.object,
                counters: vec![amount],
            }),
        }
    }
    // CR 800.4a: a player who has left the game receives nothing.
    leaves.extend(
        tx.players
            .iter()
            .filter(|m| txn.is_live(m.player))
            .map(|m| ProposedEvent::GivePlayerCounters {
                player: m.player,
                poison: m.poison.clone(),
                energy: m.energy.clone(),
            }),
    );
    Ok(match leaves.len() {
        0 => None,
        1 => Some(EventGroup::Occurrence {
            proposed: leaves.remove(0),
        }),
        _ => Some(EventGroup::Simultaneous {
            occurrences: leaves,
        }),
    })
}
fn authorize_counter_batch(
    txn: &RulesTxn,
    cause: &BatchCause,
    group: &EventGroup,
) -> Result<(), String> {
    let tx = txn.counter_transaction()?;
    txn.validate_counter_transaction(tx)?;
    if &tx.cause != cause {
        return Err("counter placement batch cause".into());
    }
    if txn.counter_placement_group(tx)?.as_ref() != Some(group) {
        return Err("counter placement batch does not match fully staged recipients".into());
    }
    Ok(())
}
fn finish_counter_batch<'a>(
    txn: &mut RulesTxn,
    occurrences: &[OccurrenceResult],
    actuals: impl IntoIterator<Item = &'a Actual>,
) -> Result<(), String> {
    let tx = txn.counter_transaction()?;
    let frame = tx.frame.as_ref().clone();
    let kernel = tx.kernel;
    if let Some(transfer) = tx.transfer.clone() {
        let Some(resume) = kernel else {
            return Err("transfer requires kernel".into());
        };
        let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
            return Err("missing transfer task".into());
        };
        return task.finish_transfer(txn, *transfer, occurrences, actuals.into_iter());
    }
    txn.finish_counter_placement(frame, kernel, actuals)
}
fn finish_counter_placement<'a>(
    txn: &mut RulesTxn,
    frame: Resolving,
    kernel: Option<FrameLink>,
    actuals: impl IntoIterator<Item = &'a Actual>,
) -> Result<(), String> {
    match kernel {
        Some(resume) => txn.finish_kernel_counters(resume, actuals),
        None => txn.finish_instruction(
            frame,
            InstructionOutcome::CounterPlacements {
                events: actuals
                    .into_iter()
                    .map(|actual| actual.id.clone())
                    .collect(),
            },
        ),
    }
}
fn counter_placement_step(txn: &mut RulesTxn) -> Result<(), String> {
    // A recipient may have departed; never recreate a departed incarnation.
    let tx = txn.counter_transaction()?;
    if let Some(group) = txn.counter_placement_group(tx)? {
        txn.commit_batch(tx.cause.clone(), group)?;
        Ok(())
    } else {
        txn.finish_counter_batch(&[], std::iter::empty())
    }
}
fn validate_counter_placement_state(txn: &RulesTxn) -> Result<(), String> {
    let Frame::CounterPlacement { transaction: tx } = &txn.state.rules.frame else {
        return Ok(());
    };
    txn.validate_resolving(&tx.frame)?;
    txn.validate_counter_transaction(tx)
}
fn validate_counter_transaction(
    txn: &RulesTxn,
    tx: &CounterPlacementTransaction,
) -> Result<(), String> {
    if tx.members.is_empty() && tx.players.is_empty() {
        return Err("counter placement transaction size".into());
    }
    txn.validate_counter_allocations(tx)
}
fn counter_placement_charge(txn: &RulesTxn) -> usize {
    let frame = frame::retained_effect_frame(&txn.state.rules.frames, &txn.state.rules.frame);
    if !matches!(frame, Frame::CounterPlacement { .. }) {
        return 0;
    }
    // The frame names its invocation; the invocation's owner is charged
    // for its cost lock and grant payload.
    stored_history::payload_charge(frame)
}
