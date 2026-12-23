//! Discard choices and mill use the common evaluator's players and amount.
use super::*;

impl StepResult {
    pub(super) fn record_move(
        &mut self,
        player: PlayerId,
        movement: &MoveOutcome,
        public_card: Option<Box<ObjectBefore>>,
        last_known: Option<Box<ObjectBefore>>,
    ) {
        self.amount
            .as_mut()
            .expect("movement projection")
            .add(&1.into());
        self.objects.push(ResultObject {
            prior: movement.previous,
            successor: Some(movement.successor),
            controller_before: player,
            destination: Some(movement.destination),
            public_card,
            last_known,
            components: movement.components.clone(),
        });
        if !self.players.contains(&player) {
            self.players.push(player);
        }
    }
}

pub(super) fn hidden_zone(zone: Zone) -> bool {
    matches!(zone, Zone::Hand { .. } | Zone::Library { .. })
}

/// CR 608.2h: a moved object's last-known information, its facts just before
/// the event that moved it out of a public zone. A card that left a hidden
/// zone has none.
pub(super) fn departed_facts(
    movement: &MoveOutcome,
    batch: Option<&CommittedBatch>,
) -> Option<Box<ObjectBefore>> {
    if hidden_zone(movement.from) {
        return None;
    }
    batch?
        .before
        .objects
        .iter()
        .find(|fact| fact.object == movement.previous)
        .map(|fact| Box::new(fact.clone()))
}

impl RulesTxn {
    /// CR 400.7, 608.2h, 701.9c, 701.17c: the characteristics a later
    /// "this way" reader may test. A public destination supplies the
    /// successor and its known characteristics. An object that left a public
    /// zone for a hidden one keeps its last-known public characteristics
    /// from the event's pre-event facts; a card that was hidden in its origin
    /// and stays hidden has none, so no filter reads it.
    #[inline]
    pub fn public_move_characteristics(
        &self,
        movement: &MoveOutcome,
        batch: Option<&CommittedBatch>,
    ) -> Result<Option<Box<ObjectBefore>>, String> {
        public_move_characteristics(self, movement, batch)
    }

    /// CR 701.8a, 608.2c: finish a destruction with what actually moved.
    #[inline]
    pub(in crate::engine) fn finish_destruction(
        &mut self,
        frame: Resolving,
        batch: Option<&CommittedBatch>,
    ) -> Result<(), String> {
        finish_destruction(self, frame, batch)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn result_cards(
        &self,
        task: &Task,
        step: u32,
        filter: &Pred,
        destination: Option<&ZoneExpr>,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        result_cards(self, task, step, filter, destination)
    }

    /// CR 608.2h: the facts of each object [`Self::result_cards`] finds: a
    /// permanent as it last was, a card as it is, or as it was seen.
    #[inline]
    pub(super) fn result_facts(
        &self,
        task: &Task,
        step: u32,
        filter: &Pred,
        destination: Option<&ZoneExpr>,
    ) -> Result<Resolved<Vec<ObjectBefore>>, String> {
        result_facts(self, task, step, filter, destination)
    }

    #[inline]
    pub(super) fn begin_discard(
        &mut self,
        task: Task,
        players: Vec<PlayerId>,
        amount: Option<Quantity>,
        random: bool,
        block: u32,
    ) -> Result<(), String> {
        begin_discard(self, task, players, amount, random, block)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn step_sample(
        &mut self,
        task: Task,
    ) -> Result<(), String> {
        step_sample(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn validate_sample(
        &self,
        task: &Task,
        state: &StepProgress,
    ) -> Result<(), String> {
        validate_sample(self, task, state)
    }

    #[inline]
    pub(super) fn validate_private_choices(
        &self,
        task: &Task,
        player: &PlayerExpr,
        remaining: &[PlayerId],
        chosen: &[(PlayerId, ObjectId)],
        count: &Quantity,
        amount: (Option<&Amount>, bool),
    ) -> Result<(), String> {
        validate_private_choices(self, task, player, remaining, chosen, count, amount)
    }

    /// CR 401.2, 406.3, 608.2c: each affected library's actual prefix moves
    /// to exile face up in one simultaneous event. A shorter library exiles
    /// every card it has. Each public successor is the step's result.
    #[inline]
    pub(super) fn perform_library_exile(
        &mut self,
        task: &Task,
        players: Vec<PlayerId>,
        amount: &Quantity,
        block: u32,
    ) -> Result<(), String> {
        perform_library_exile(self, task, players, amount, block)
    }

    /// CR 701.57a, 702.85a: each top card is exiled before the next one is
    /// reached, and is tested as it is in exile. The process ends after
    /// `amount` exiled cards match, or when a library has no card left.
    #[inline]
    fn perform_library_exile_until(
        &mut self,
        task: &Task,
        players: Vec<PlayerId>,
        amount: &Quantity,
        until: &Pred,
        block: u32,
    ) -> Result<(), String> {
        perform_library_exile_until(self, task, players, amount, until, block)
    }

    /// CR 701.17a-b and 608.2c: compute each affected library's actual
    /// prefix before committing any member of the simultaneous event.
    #[inline]
    pub(super) fn perform_mill(
        &mut self,
        task: &Task,
        players: Vec<PlayerId>,
        amount: &Quantity,
        block: u32,
    ) -> Result<(), String> {
        perform_mill(self, task, players, amount, block)
    }
}

#[inline]
fn result_cards(
    txn: &RulesTxn,
    task: &Task,
    step: u32,
    filter: &Pred,
    destination: Option<&ZoneExpr>,
) -> Result<Resolved<Vec<ObjectId>>, String> {
    Ok(
        match result_members(txn, task, step, filter, destination, false)? {
            Resolved::Present(found) => {
                Resolved::Present(found.into_iter().map(|(id, _)| id).collect())
            }
            Resolved::Absent(reason) => Resolved::Absent(reason),
        },
    )
}
#[inline]
fn result_facts(
    txn: &RulesTxn,
    task: &Task,
    step: u32,
    filter: &Pred,
    destination: Option<&ZoneExpr>,
) -> Result<Resolved<Vec<ObjectBefore>>, String> {
    Ok(
        match result_members(txn, task, step, filter, destination, true)? {
            Resolved::Present(found) => {
                Resolved::Present(found.into_iter().filter_map(|(_, facts)| facts).collect())
            }
            Resolved::Absent(reason) => Resolved::Absent(reason),
        },
    )
}

fn public_move_characteristics(
    txn: &RulesTxn,
    movement: &MoveOutcome,
    batch: Option<&CommittedBatch>,
) -> Result<Option<Box<ObjectBefore>>, String> {
    // CR 406.3: a card exiled face down is as hidden as a hidden zone.
    let face_down = txn
        .current(movement.successor)
        .is_ok_and(|o| o.exiled_face_down.is_some());
    if !hidden_zone(movement.destination) && !face_down {
        return Ok(Some(Box::new(txn.object_before(movement.successor)?)));
    }
    if hidden_zone(movement.from) {
        return Ok(None);
    }
    // CR 406.3a: a face-down exile card has no recorded facts.
    Ok(batch
        .and_then(|batch| {
            batch
                .before
                .objects
                .iter()
                .find(|fact| fact.object == movement.previous)
        })
        .map(|fact| Box::new(fact.clone())))
}
/// CR 701.8a, 608.2c, 608.2h: a destruction's result is every permanent it
/// moved off the battlefield, under its last-known controller. Wherever it
/// went counts: Kaya's Wrath ruling (2019-01-25), "If a creature you control
/// is destroyed but put into a zone other than a graveyard, you will gain
/// life for it." A regenerated (CR 701.19a) or indestructible (CR 702.12b)
/// permanent did not move, so it is not one.
fn finish_destruction(
    txn: &mut RulesTxn,
    frame: Resolving,
    batch: Option<&CommittedBatch>,
) -> Result<(), String> {
    let mut result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    let mut movements = vec![];
    for receipt in batch.into_iter().flat_map(|batch| &batch.occurrences) {
        let Some(movement) = &receipt.actual.movement else {
            continue;
        };
        movements.push(movement.clone());
        if movement.from != Zone::Battlefield {
            continue;
        }
        let last_known = departed_facts(movement, batch)
            .ok_or("destroyed permanent without last-known facts")?;
        result.events.push(receipt.id.clone());
        let facts = txn.public_move_characteristics(movement, batch)?;
        result.record_move(last_known.controller, movement, facts, Some(last_known));
    }
    let link = frame.procedure.ok_or("destruction outside its step")?;
    let task = txn.procedure_task(link)?.clone();
    txn.record_result(&task, result)?;
    txn.finish_evaluated_procedure(frame, InstructionOutcome::SetMoved { movements })
}

/// The members of the step `id` that `filter` and `destination` admit, with
/// their facts when `measured`.
#[allow(clippy::type_complexity)]
fn result_members(
    txn: &RulesTxn,
    task: &Task,
    id: u32,
    filter: &Pred,
    destination: Option<&ZoneExpr>,
    measured: bool,
) -> Result<Resolved<Vec<(ObjectId, Option<ObjectBefore>)>>, String> {
    let Some(result) = txn.kept_result(task, id)? else {
        return Ok(Resolved::Absent(AbsentReason::NotPerformed));
    };
    let verb = txn
        .kept_verb(task, id)?
        .ok_or("numeric step has no result set")?;
    // CR 109.4, 608.2h: a destroy or sacrifice result counts permanents as
    // they last existed, and so does a move's whose filter names their
    // controller or tokens, which a card in its new zone no longer tells. Any other
    // reader counts the card in its new zone (CR 400.7).
    let names_controller = filter.0.iter().any(|atom| {
        matches!(
            atom,
            Atom::ControlledBy { .. } | Atom::Token | Atom::NotToken
        )
    });
    let to_hand = matches!(destination, Some(ZoneExpr::Hand { .. }));
    let read_last_known = matches!(verb, Verb::Destroy { .. } | Verb::Sacrifice { .. })
        || matches!(verb, Verb::Move { .. }) && names_controller && !to_hand;
    let any_graveyard = matches!(destination, Some(ZoneExpr::Graveyards));
    let destination = match destination {
        None | Some(ZoneExpr::Graveyards) => None,
        Some(ZoneExpr::Graveyard { of }) => match txn.measured_player(task, of)? {
            Resolved::Present(owner) => Some(Zone::Graveyard { owner }),
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        Some(ZoneExpr::Hand { of }) => match txn.measured_player(task, of)? {
            Resolved::Present(owner) => Some(Zone::Hand { owner }),
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        // CR 614.6: a member a replacement put elsewhere instead is
        // not one. A commander exiled is in exile until the next
        // state-based check (CR 903.9a), so it is one.
        Some(fixed) => Some(super::operands::result_zone(fixed)?),
    };
    // CR 109.5: "you" is the resolving controller; any other controller
    // term names the players it denotes now.
    let you = txn.entry(txn.kernel_root()?.stack_id)?.controller;
    let mut controllers: Option<Vec<PlayerId>> = None;
    let mut printed = Pred::default();
    for atom in &filter.0 {
        let Atom::ControlledBy { player } = atom else {
            printed.0.push(atom.clone());
            continue;
        };
        let players = match txn.evaluated_players(task, player)? {
            Resolved::Present(players) => players,
            Resolved::Absent(_) => vec![],
        };
        controllers = Some(match controllers {
            None => players,
            Some(known) => known.into_iter().filter(|p| players.contains(p)).collect(),
        });
    }
    let mut matching = vec![];
    // CR 731.3a: a merged permanent counts once as the permanent it was, and
    // otherwise as each card it became.
    let parts = result.objects.iter().flat_map(|member| {
        let permanent = (member.last_known.as_ref())
            .filter(|facts| read_last_known && facts.zone == Zone::Battlefield);
        let own = (member.prior, member.successor, member.destination);
        let whole = member.components.is_empty() || permanent.is_some();
        let cards = member.components.iter().filter(move |_| !whole);
        whole
            .then_some(own)
            .into_iter()
            .chain(cards.map(|part| (part.previous, Some(part.successor), Some(part.destination))))
            .map(move |part| (member, permanent, part))
    });
    for (member, permanent, (prior, successor, reached)) in parts {
        if any_graveyard && !matches!(reached, Some(Zone::Graveyard { .. }))
            || destination.is_some() && reached != destination
        {
            continue;
        }
        // CR 111.7: a token is still in the hand it was put into until
        // state-based actions are next checked.
        if to_hand {
            let object = successor.ok_or("missing result card successor")?;
            if printed.0.is_empty() || !txn.state.rules.tokens.contains_key(&object.card) {
                matching.push((object, None));
            }
            continue;
        }
        let known = |facts: &ObjectBefore| measured.then(|| facts.clone());
        if filter.0.is_empty() && !measured {
            matching.push((prior, None));
        } else if let Some(facts) = permanent {
            // CR 608.2h: a permanent that left the battlefield is read as it
            // last existed there, under its last-known controller, never as
            // the card it became (Kaya's Wrath with a stolen creature).
            if controllers
                .as_ref()
                .is_none_or(|players| players.contains(&facts.controller))
                && txn.damage_fact_matches(&printed, you, None, facts)
            {
                let successor = successor.ok_or("missing result card successor")?;
                matching.push((successor, known(facts)));
            }
        } else if let Some(facts) = &member.public_card {
            let object = successor.ok_or("missing result card successor")?;
            // A successor now in a hidden zone is read only through
            // its recorded last-known public facts.
            let current = txn
                .current(object)
                .ok()
                .filter(|current| !hidden_zone(current.zone))
                .map(|_| txn.object_before(object))
                .transpose()?;
            if current.is_none() && !member.components.is_empty() {
                // Only the permanent's facts are recorded, not each card's.
                return Err("a merged permanent's card read in a hidden zone".into());
            }
            let facts = current.as_ref().unwrap_or(facts);
            // CR 108.4a: a card that isn't a permanent is controlled by
            // its owner, so a discarded card by the player who discarded it.
            if controllers
                .as_ref()
                .is_none_or(|players| players.contains(&facts.controller))
                && txn.damage_fact_matches(&printed, you, None, facts)
            {
                matching.push((object, known(facts)));
            }
        }
    }
    Ok(Resolved::Present(matching))
}
/// CR 107.1c: no bound beyond what the player has.
pub(super) fn any_number() -> Quantity {
    i64::from(u32::MAX).into()
}

fn begin_discard(
    txn: &mut RulesTxn,
    mut task: Task,
    players: Vec<PlayerId>,
    amount: Option<Quantity>,
    random: bool,
    block: u32,
) -> Result<(), String> {
    let Some(count) = amount else {
        let chosen = players
            .into_iter()
            .flat_map(|p| txn.action_hand(p).into_iter().map(move |o| (p, o)))
            .collect();
        return txn.commit_kernel_moves(task, chosen, block);
    };
    if players.is_empty() || count == Quantity::zero() {
        return txn.commit_kernel_moves(task, vec![], block);
    }
    task.stage = Stage::Step(if random {
        if txn.state.rules.match_state.is_none() {
            return Err("random discard requires a seeded match".into());
        }
        StepProgress::Sample {
            remaining: players,
            chosen: vec![],
            count,
            sampling: None,
        }
    } else {
        StepProgress::Collect {
            remaining: players,
            chosen: vec![],
            count,
            shown: None,
        }
    });
    txn.install_kernel(task);
    Ok(())
}
fn step_sample(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let (_, block) = txn.node_at(&task)?;
    let Stage::Step(StepProgress::Sample {
        remaining,
        chosen,
        count,
        sampling: progress,
    }) = &mut task.stage
    else {
        return Err("missing sample progress".into());
    };
    let Some(player) = remaining.first().copied() else {
        let chosen = std::mem::take(chosen)
            .into_iter()
            .filter(|(p, _)| txn.is_live(*p))
            .collect();
        return txn.commit_kernel_moves(task, chosen, block);
    };
    if txn.is_live(player) {
        let hand = txn.action_hand(player);
        if let Some(cards) = txn.advance_seat_sample(player, hand, count, progress)? {
            chosen.extend(cards.into_iter().map(|object| (player, object)));
            remaining.remove(0);
        }
    } else {
        *progress = None;
        remaining.remove(0);
    }
    txn.install_kernel(task);
    Ok(())
}
fn validate_sample(txn: &RulesTxn, task: &Task, state: &StepProgress) -> Result<(), String> {
    let StepProgress::Sample {
        remaining,
        chosen,
        count,
        sampling: progress,
    } = state
    else {
        return Err("missing sample progress".into());
    };
    let Some((
        _,
        Evaluated::Discard {
            player,
            amount: Some(amount),
            up_to: false,
            random: true,
            what: None,
        },
    )) = txn.node_at(task)?.0.verb().and_then(Verb::evaluated)
    else {
        return Err("missing random discard signature".into());
    };
    txn.validate_private_choices(
        task,
        player,
        remaining,
        chosen,
        count,
        (Some(amount), false),
    )?;
    if let Some(progress) = progress {
        let p = *remaining.first().ok_or("random selection without a seat")?;
        if txn.is_live(p) {
            txn.validate_seat_sample(p, &txn.action_hand(p), count, progress)?;
        }
    }
    Ok(())
}
fn validate_private_choices(
    txn: &RulesTxn,
    task: &Task,
    player: &PlayerExpr,
    remaining: &[PlayerId],
    chosen: &[(PlayerId, ObjectId)],
    count: &Quantity,
    (amount, up_to): (Option<&Amount>, bool),
) -> Result<(), String> {
    let live_remaining: Vec<_> = remaining
        .iter()
        .copied()
        .filter(|p| txn.is_live(*p))
        .collect();
    let Resolved::Present(players) = txn.evaluated_players(task, player)? else {
        if live_remaining.is_empty() && chosen.iter().all(|(p, _)| !txn.is_live(*p)) {
            return Ok(());
        }
        return Err("hidden choices without a live recipient".into());
    };
    if !players.ends_with(&live_remaining)
        || *count <= Quantity::zero()
        || match amount {
            Some(
                amount @ (Amount::Fixed { .. }
                | Amount::Var {
                    of: Ref::AnnouncedX,
                }),
            ) => txn.evaluated_amount(task, amount)? != Resolved::Present(count.clone()),
            Some(_) => false,
            None => *count != any_number(),
        }
    {
        return Err("invalid hidden choice progress".into());
    }
    let processed = &players[..players.len() - live_remaining.len()];
    let most = count.to_u32().unwrap_or(u32::MAX) as usize;
    let took = |p: PlayerId| chosen.iter().filter(|(q, _)| *q == p).count();
    let expected = processed.iter().copied().flat_map(|p| {
        let wanted = txn.action_hand(p).len().min(most);
        std::iter::repeat_n(p, if up_to { took(p).min(wanted) } else { wanted })
    });
    if !chosen
        .iter()
        .filter(|(p, _)| txn.is_live(*p))
        .map(|(p, _)| *p)
        .eq(expected)
        || chosen
            .iter()
            .any(|(p, o)| txn.is_live(*p) && txn.zone(*o) != Some(Zone::Hand { owner: *p }))
        || chosen.iter().map(|(_, o)| o).collect::<BTreeSet<_>>().len() != chosen.len()
    {
        return Err("invalid hidden selection".into());
    }
    Ok(())
}
fn perform_library_exile(
    txn: &mut RulesTxn,
    task: &Task,
    players: Vec<PlayerId>,
    amount: &Quantity,
    block: u32,
) -> Result<(), String> {
    let (node, _) = txn.node_at(task)?;
    let Some(kir::Verb::ExileLibraryTop { until, .. }) = node.verb() else {
        return Err("missing library exile".into());
    };
    if let Some(until) = until.clone() {
        return txn.perform_library_exile_until(task, players, amount, &until, block);
    }
    let mut occurrences = Vec::new();
    let mut owners = BTreeMap::new();
    for player in players {
        for object in txn.library_prefix(player, amount)? {
            owners.insert(object, player);
            occurrences.push(ProposedEvent::Move {
                object,
                destination: Zone::Exile,
            });
        }
    }
    let mut result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    if occurrences.is_empty() {
        return txn.complete_evaluated(
            task,
            Some(result),
            [InstructionOutcome::SetMoved { movements: vec![] }],
        );
    }
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let batch = txn.commit_batch(cause, EventGroup::Simultaneous { occurrences })?;
    let mut movements = Vec::new();
    for receipt in &batch.occurrences {
        let Some(movement) = &receipt.actual.movement else {
            return Err("unexpected library exile receipt".into());
        };
        let player = *owners
            .get(&movement.previous)
            .ok_or("library exile movement invariant")?;
        result.events.push(receipt.id.clone());
        result.record_move(
            player,
            movement,
            txn.public_move_characteristics(movement, Some(&batch))?,
            departed_facts(movement, Some(&batch)),
        );
        movements.push(movement.clone());
    }
    link_library_exile(txn, task, &batch)?;
    txn.complete_evaluated(
        task,
        Some(result),
        [InstructionOutcome::SetMoved { movements }],
    )
}
/// CR 607.2a: the cards a linked library exile just put into exile are
/// exiled with the ability's source.
fn link_library_exile(
    txn: &mut RulesTxn,
    task: &Task,
    batch: &CommittedBatch,
) -> Result<(), String> {
    let (node, _) = txn.node_at(task)?;
    if !matches!(
        node.verb(),
        Some(kir::Verb::ExileLibraryTop { linked: true, .. })
    ) {
        return Ok(());
    }
    txn.link_exiled_batch(batch)
}
fn perform_library_exile_until(
    txn: &mut RulesTxn,
    task: &Task,
    players: Vec<PlayerId>,
    amount: &Quantity,
    until: &Pred,
    block: u32,
) -> Result<(), String> {
    let mut result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    let mut movements = Vec::new();
    if let Resolved::Present(until) = txn.measured_filter(task, until)? {
        let you = txn.entry(txn.kernel_root()?.stack_id)?.controller;
        for player in players {
            let mut found = Quantity::zero();
            // Each card is exiled at most once: a replacement that keeps
            // a card in the library cannot repeat the process forever.
            let mut cards = txn.state.rules.libraries.get(&player).map_or(0, Vec::len);
            while found < *amount && cards > 0 {
                cards -= 1;
                let [object] = txn.library_prefix(player, &Quantity::from(1))?[..] else {
                    break;
                };
                let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
                let batch = txn.commit_batch(
                    cause,
                    EventGroup::Simultaneous {
                        occurrences: vec![ProposedEvent::Move {
                            object,
                            destination: Zone::Exile,
                        }],
                    },
                )?;
                link_library_exile(txn, task, &batch)?;
                let mut moved = false;
                for receipt in &batch.occurrences {
                    let Some(movement) = &receipt.actual.movement else {
                        return Err("unexpected library exile receipt".into());
                    };
                    moved = true;
                    result.events.push(receipt.id.clone());
                    result.record_move(
                        player,
                        movement,
                        txn.public_move_characteristics(movement, Some(&batch))?,
                        departed_facts(movement, Some(&batch)),
                    );
                    movements.push(movement.clone());
                    if movement.destination == Zone::Exile
                        && txn.current(movement.successor).is_ok_and(|exiled| {
                            exiled.zone == Zone::Exile
                                && crate::query::matches_pred(
                                    &txn.object_facts(exiled),
                                    you,
                                    &until,
                                )
                                .is_yes()
                        })
                    {
                        found.add(&1.into());
                    }
                }
                // A card that stayed in place ends the process.
                if !moved {
                    break;
                }
            }
        }
    }
    txn.complete_evaluated(
        task,
        Some(result),
        [InstructionOutcome::SetMoved { movements }],
    )
}
fn perform_mill(
    txn: &mut RulesTxn,
    task: &Task,
    players: Vec<PlayerId>,
    amount: &Quantity,
    block: u32,
) -> Result<(), String> {
    let mut occurrences = players
        .into_iter()
        .map(|player| {
            // CR 614.6: the event names each card its replaced count takes.
            let member = replacement::QuantityMember::Mill { player };
            let settled = txn.replace_quantity(member, amount, true);
            let settled = txn.defer_replacement(settled)?;
            Ok(ProposedEvent::Mill {
                player,
                count: amount.clone(),
                cards: txn.library_prefix(player, &settled.amount)?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let group = if occurrences.len() == 1 {
        EventGroup::Occurrence {
            proposed: occurrences.remove(0),
        }
    } else {
        EventGroup::Simultaneous { occurrences }
    };
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let batch = txn.commit_batch(cause, group)?;
    let mut result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    let mut outcomes = Vec::new();
    for receipt in &batch.occurrences {
        let EventFacts {
            movements,
            action: Some(ZoneAction::Mill { player }),
            ..
        } = &receipt.actual
        else {
            return Err("unexpected mill receipt".into());
        };
        result.events.push(receipt.id.clone());
        for movement in movements {
            result.record_move(
                *player,
                movement,
                txn.public_move_characteristics(movement, Some(&batch))?,
                departed_facts(movement, Some(&batch)),
            );
        }
        outcomes.push(InstructionOutcome::Effect {
            actual: Some(receipt.actual.clone()),
        });
    }
    txn.complete_evaluated(task, Some(result), outcomes)
}
