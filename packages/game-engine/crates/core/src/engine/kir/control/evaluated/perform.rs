//! Hand evaluated operands to the specialist authorities: the damage
//! transaction (CR 120), counter placement (CR 122.6) and the graveyard group
//! that performs a sacrifice (CR 701.21a). Each transaction resumes the saved
//! task with its actual result.
use super::hidden::any_number;
use super::*;
use mtg_contracts::kir::VerbSignature;

impl RulesTxn {
    #[inline]
    pub(super) fn perform_step(
        &mut self,
        task: Task,
        signature: &'static VerbSignature,
        operands: &Evaluated<'_>,
        amount: Quantity,
        block: u32,
        empty: InstructionOutcome,
    ) -> Result<(), String> {
        perform_step(self, task, signature, operands, amount, block, empty)
    }

    /// CR 120.1, 608.2h: the object that deals the damage, with its current
    /// facts or its last-known information once it has left, and its
    /// controller. A target illegal as resolution began deals no damage
    /// (CR 608.2b); one that left during resolution ("Destroy target
    /// artifact. That artifact deals damage ...") deals it as it most
    /// recently existed (CR 608.2h, last sentence), from the target facts
    /// refreshed on every step.
    #[inline]
    pub(in crate::engine::kir::control) fn damage_source_facts(
        &self,
        task: &Task,
        source: &Ref,
    ) -> Result<Option<(ObjectBefore, PlayerId)>, String> {
        damage_source_facts(self, task, source)
    }

    /// CR 120.1, 120.3, 608.2b: the players and permanents one hit deals
    /// damage to, each once, in written order. A player who has left or an
    /// object that is no longer a creature or planeswalker is skipped.
    #[inline]
    pub(in crate::engine::kir::control) fn evaluated_recipients(
        &self,
        task: &Task,
        to: &[DamageTo],
    ) -> Result<Vec<TargetEntity>, String> {
        evaluated_recipients(self, task, to)
    }

    #[inline]
    fn merged_damage(
        &self,
        task: &Task,
        hits: &[DamageHit],
        amounts: &[Quantity],
        members: (&[PlayerId], &[ObjectId]),
    ) -> Result<Vec<MergedDamage>, String> {
        merged_damage(self, task, hits, amounts, members)
    }

    #[inline]
    fn collect_recipients(
        &self,
        task: &Task,
        to: &DamageTo,
        out: &mut Vec<TargetEntity>,
    ) -> Result<(), String> {
        collect_recipients(self, task, to, out)
    }

    /// The handles every viewer saw for the damage source when the invocation
    /// began, or handles for another public object that deals the damage.
    #[inline]
    fn damage_source_handles(
        &mut self,
        source: &ObjectBefore,
    ) -> Result<Vec<publish::StoredObjectHandle>, String> {
        damage_source_handles(self, source)
    }

    #[inline]
    fn propose_evaluated_damage(
        &mut self,
        task: Task,
        sources: Vec<(ObjectBefore, PlayerId)>,
        rows: DamageRows,
        merged: Vec<MergedDamage>,
        block: u32,
    ) -> Result<(), String> {
        propose_evaluated_damage(self, task, sources, rows, merged, block)
    }

    /// CR 120.3, 120.4: record the damage actually dealt, after prevention.
    #[inline]
    pub(in crate::engine) fn complete_evaluated_damage(
        &mut self,
        resume: FrameLink,
        batch: &CommittedBatch,
        journal: &ActualJournal,
    ) -> Result<(), String> {
        complete_evaluated_damage(self, resume, batch, journal)
    }

    /// A damage transaction that resumes a task deals the damage its saved
    /// step read: the same source, amount and a subset of its recipients.
    #[inline]
    pub(in crate::engine) fn validate_evaluated_damage(
        &self,
        tx: &DamageGroup,
        cause: &BatchCause,
        resume: FrameLink,
    ) -> Result<(), String> {
        validate_evaluated_damage(self, tx, cause, resume)
    }

    /// CR 122.1, 122.6: the live permanents that can receive this kind now.
    #[inline]
    pub(in crate::engine::kir::control) fn counter_recipients(
        &self,
        task: &Task,
        on: &SetExpr,
    ) -> Result<Vec<ObjectId>, String> {
        counter_recipients(self, task, on)
    }

    #[inline]
    fn begin_kernel_counters(
        &mut self,
        task: Task,
        amounts: Vec<Quantity>,
        recipients: Vec<Vec<ObjectId>>,
        members: Vec<CounterPlacementMember>,
        block: u32,
    ) -> Result<(), String> {
        begin_kernel_counters(self, task, amounts, recipients, members, block)
    }

    /// CR 701.34a, 800.4a: of the chosen holders, the permanents still on
    /// the battlefield and the players still in the game that have a counter.
    #[inline]
    pub(in crate::engine::kir::control) fn existing_counter_holders(
        &self,
        task: &Task,
        on: &SetExpr,
        players: Option<&PlayerExpr>,
    ) -> Result<(Vec<ObjectId>, Vec<PlayerId>), String> {
        existing_counter_holders(self, task, on, players)
    }

    #[inline]
    fn begin_existing_counters(
        &mut self,
        task: Task,
        objects: Vec<ObjectId>,
        players: Vec<PlayerId>,
        amount: Option<Quantity>,
        block: u32,
    ) -> Result<(), String> {
        begin_existing_counters(self, task, objects, players, amount, block)
    }

    /// Whether the kernel step `resume` saved adds existing counters.
    #[inline]
    pub(in crate::engine) fn kernel_places_existing_counters(
        &self,
        resume: FrameLink,
    ) -> Result<bool, String> {
        kernel_places_existing_counters(self, resume)
    }

    /// CR 122.6: record the counters actually put on each permanent.
    #[inline]
    pub(in crate::engine) fn finish_kernel_counters<'a>(
        &mut self,
        resume: FrameLink,
        actuals: impl IntoIterator<Item = &'a Actual>,
    ) -> Result<(), String> {
        finish_kernel_counters(self, resume, actuals)
    }

    /// The counter placement a task saved is the one its step read.
    #[inline]
    pub(in crate::engine) fn validate_kernel_counters(
        &self,
        tx: &crate::engine::counter_placement::CounterPlacementTransaction,
        resume: FrameLink,
    ) -> Result<(), String> {
        validate_kernel_counters(self, tx, resume)
    }

    /// CR 701.21a: whether `player` can sacrifice `object` now.
    #[inline]
    pub(in crate::engine::kir::control) fn sacrificeable(
        &self,
        player: PlayerId,
        object: ObjectId,
    ) -> bool {
        sacrificeable(self, player, object)
    }

    /// CR 701.21a, 608.2h: the permanents `player` may choose to sacrifice:
    /// those they control that match the filter now, or only the ones with
    /// the greatest power among them, every tie included.
    #[inline]
    pub(in crate::engine::kir::control) fn kernel_sacrifice_candidates(
        &self,
        task: &Task,
        operands: &Evaluated<'_>,
        player: PlayerId,
    ) -> Result<Vec<ObjectId>, String> {
        kernel_sacrifice_candidates(self, task, operands, player)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn collect_request(
        &self,
        task: &Task,
    ) -> Result<Option<Decision<Rules>>, String> {
        collect_request(self, task)
    }

    #[inline]
    fn collection_candidates(
        &self,
        task: &Task,
        operands: &Evaluated<'_>,
        player: PlayerId,
    ) -> Result<Vec<ObjectId>, String> {
        collection_candidates(self, task, operands, player)
    }

    /// CR 101.4: collect each player's choice, then commit the live
    /// selected objects in one event.
    #[inline]
    pub(in crate::engine::kir::control) fn step_collect(
        &mut self,
        task: Task,
    ) -> Result<(), String> {
        step_collect(self, task)
    }

    #[inline]
    pub(super) fn commit_kernel_moves(
        &mut self,
        task: Task,
        chosen: Vec<(PlayerId, ObjectId)>,
        block: u32,
    ) -> Result<(), String> {
        commit_kernel_moves(self, task, chosen, block)
    }

    #[inline]
    fn propose_kernel_move(
        verb: &Verb,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<ProposedEvent, String> {
        propose_kernel_move(verb, player, object)
    }

    /// CR 400.7, 701.9, 701.21: a committed movement supplies its exact prior
    /// and succeeding incarnations. Public decisions never read this result.
    #[inline]
    fn finish_moves(&mut self, task: &Task, batch: Option<&CommittedBatch>) -> Result<(), String> {
        finish_moves(self, task, batch)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn validate_collect(
        &self,
        task: &Task,
        progress: &StepProgress,
    ) -> Result<(), String> {
        validate_collect(self, task, progress)
    }
}

fn perform_step(
    txn: &mut RulesTxn,
    task: Task,
    signature: &'static VerbSignature,
    operands: &Evaluated<'_>,
    amount: Quantity,
    block: u32,
    empty: InstructionOutcome,
) -> Result<(), String> {
    let performed = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    match (signature.distribution, *operands) {
        (Distribution::EachSimultaneous, Evaluated::Damage { source, hits }) => {
            // CR 608.2h: each hit's amount is read once, before the source.
            let quantity = signature
                .slots
                .iter()
                .find(|slot| slot.quantity.is_some())
                .ok_or("invalid evaluated signature")?;
            // CR 608.2c: an amount that reads the player member is read for
            // each live member, hit-major, all before any damage is dealt;
            // a member's absent amount deals it nothing, and a group with
            // no live member is dealt nothing at all.
            let members = match txn.player_action_members(&task)? {
                Some(members) if hits.iter().any(|hit| hit.amount.as_fixed().is_none()) => {
                    if members.is_empty() {
                        return txn.complete_evaluated(&task, Some(performed), [empty]);
                    }
                    members
                }
                _ => vec![],
            };
            // CR 120.3, 608.2h: each object member is a source of its own,
            // its amounts read for it before any damage is dealt.
            let sources = match txn.object_action_members(&task)? {
                Some(sources) if sources.is_empty() => {
                    return txn.complete_evaluated(&task, Some(performed), [empty]);
                }
                Some(sources) => sources,
                None => vec![],
            };
            let readers: Vec<&Task> = members
                .iter()
                .map(|(_, member)| member)
                .chain(sources.iter().map(|(_, member)| member))
                .collect();
            let mut amounts = Vec::with_capacity(hits.len() * readers.len().max(1));
            for hit in hits {
                if readers.is_empty() {
                    let read = txn.evaluated_amount(&task, &hit.amount)?;
                    let Some(amount) = RulesTxn::present_operand(quantity, read)? else {
                        return txn.complete_evaluated(&task, None, [empty]);
                    };
                    amounts.push(amount.max(Quantity::zero()));
                }
                for member in &readers {
                    let read = txn.evaluated_amount(member, &hit.amount)?;
                    let amount = RulesTxn::present_operand(quantity, read)?.unwrap_or_default();
                    amounts.push(amount.max(Quantity::zero()));
                }
            }
            // CR 120.3: each member's lifelink, deathtouch and infect are
            // its own, read from that member.
            let facts = if sources.is_empty() {
                let Some(facts) = txn.damage_source_facts(&task, source)? else {
                    return txn.complete_evaluated(&task, None, [empty]);
                };
                vec![facts]
            } else {
                let mut facts = Vec::with_capacity(sources.len());
                for (_, member) in &sources {
                    facts.push(
                        txn.damage_source_facts(member, source)?
                            .ok_or("object member is not a damage source")?,
                    );
                }
                facts
            };
            let members: Vec<PlayerId> = members.into_iter().map(|(player, _)| player).collect();
            let sources: Vec<ObjectId> = sources.into_iter().map(|(object, _)| object).collect();
            let merged = txn.merged_damage(&task, hits, &amounts, (&members, &sources))?;
            if merged.is_empty() {
                return txn.complete_evaluated(&task, Some(performed), [empty]);
            }
            let rows = DamageRows {
                amounts,
                members,
                sources,
            };
            txn.propose_evaluated_damage(task, facts, rows, merged, block)
        }
        (Distribution::EachSimultaneous, Evaluated::Counters { parts }) => {
            // CR 608.2c, 608.2h: each part's amount and recipients are read
            // once, before the one placement.
            let quantity = signature
                .slots
                .iter()
                .find(|slot| slot.quantity.is_some())
                .ok_or("invalid evaluated signature")?;
            let mut amounts = Vec::with_capacity(parts.len());
            let mut recipients = Vec::with_capacity(parts.len());
            for part in parts {
                let objects = txn.counter_recipients(&task, &part.on)?;
                if part.amount.reads_per_recipient(&part.counter) {
                    for &object in &objects {
                        amounts.push(recipient_amount(txn, &task, part, object)?);
                    }
                    recipients.push(objects);
                    continue;
                }
                let read = txn.evaluated_amount(&task, &part.amount)?;
                let Some(amount) = RulesTxn::present_operand(quantity, read)? else {
                    return txn.complete_evaluated(&task, None, [empty]);
                };
                amounts.push(amount.max(Quantity::zero()));
                recipients.push(objects);
            }
            let members = counter_members(parts, &amounts, &recipients)?;
            if members.is_empty() {
                return txn.complete_evaluated(&task, Some(performed), [empty]);
            }
            txn.begin_kernel_counters(task, amounts, recipients, members, block)
        }
        (Distribution::EachSimultaneous, Evaluated::ExistingCounters { on, players, .. }) => {
            let (objects, players) = txn.existing_counter_holders(&task, on, players)?;
            // CR 701.10e: doubling has a separate amount for each member.
            let amount = operands.amount().map(|_| amount);
            if amount.as_ref().is_some_and(|n| *n == Quantity::zero())
                || (objects.is_empty() && players.is_empty())
            {
                return txn.complete_evaluated(&task, Some(performed), [empty]);
            }
            txn.begin_existing_counters(task, objects, players, amount, block)
        }
        // CR 701.9a-b, 609.3: the named cards still in the player's own
        // hand are discarded in one event, without a choice.
        (
            Distribution::CollectThenSimultaneous,
            Evaluated::Discard {
                player,
                amount,
                random,
                what: Some(what),
                ..
            },
        ) => {
            if amount.is_some() || random {
                return Err("named discard with a count or random selection".into());
            }
            let Resolved::Present(players) = txn.evaluated_players(&task, player)? else {
                return txn.complete_evaluated(&task, None, [empty]);
            };
            let Resolved::Present(objects) = txn.evaluated_objects(&task, what)? else {
                return txn.complete_evaluated(&task, None, [empty]);
            };
            let mut chosen = vec![];
            for object in objects {
                let Ok(current) = txn.current(object) else {
                    continue;
                };
                if let Zone::Hand { owner } = current.zone
                    && players.contains(&owner)
                    && txn.is_live(owner)
                {
                    chosen.push((owner, object));
                }
            }
            txn.commit_kernel_moves(task, chosen, block)
        }
        (
            Distribution::CollectThenSimultaneous,
            Evaluated::Discard {
                player,
                amount: mode,
                up_to,
                random,
                what: None,
            },
        ) => {
            let Some(players) = RulesTxn::present_operand(
                &signature.slots[0],
                txn.evaluated_players(&task, player)?,
            )?
            else {
                return txn.complete_evaluated(&task, None, [empty]);
            };
            let most = match mode {
                None if up_to => Some(any_number()),
                mode => mode.map(|_| amount),
            };
            txn.begin_discard(task, players, most, random, block)
        }
        (Distribution::CollectThenSimultaneous, Evaluated::Sacrifice { player, up_to, .. }) => {
            let recipient = &signature.slots[0];
            let Some(players) =
                RulesTxn::present_operand(recipient, txn.evaluated_players(&task, player)?)?
            else {
                return txn.complete_evaluated(&task, None, [empty]);
            };
            let amount = match operands.amount() {
                None if up_to => any_number(),
                _ => amount,
            };
            if operands.amount().is_none() && !up_to {
                // CR 701.21a: "sacrifices all ... they control": every
                // qualifying permanent each player controls, without a
                // choice, in one event.
                let mut chosen = vec![];
                for player in players {
                    for object in txn.kernel_sacrifice_candidates(&task, operands, player)? {
                        chosen.push((player, object));
                    }
                }
                return txn.commit_kernel_moves(task, chosen, block);
            }
            if amount == Quantity::zero() || players.is_empty() {
                return txn.complete_evaluated(&task, Some(performed), [empty]);
            }
            if let Some(object) = operands.designated() {
                // CR 701.21a: a player sacrifices only a permanent they
                // control; a new incarnation is not "it" (CR 400.7).
                let Resolved::Present(object) = txn.evaluated_object(&task, object)? else {
                    return txn.complete_evaluated(&task, Some(performed), [empty]);
                };
                let chosen: Vec<_> = players
                    .into_iter()
                    .filter(|p| txn.sacrificeable(*p, object))
                    .take(1)
                    .map(|p| (p, object))
                    .collect();
                return txn.commit_kernel_moves(task, chosen, block);
            }
            let mut task = task;
            task.stage = Stage::Step(StepProgress::Collect {
                remaining: players,
                chosen: vec![],
                count: amount,
                shown: Some(mtg_contracts::PickFate::Sacrificed),
            });
            txn.install_kernel(task);
            Ok(())
        }
        _ => Err("unsupported evaluated distribution".into()),
    }
}
/// CR 111.1, 608.2h: positive proposals and their player-action ordinals,
/// evaluated together before any entry changes the battlefield.
pub(super) struct TokenCreations {
    pub(super) events: Vec<ProposedEvent>,
    members: Vec<u32>,
}

pub(super) fn token_creations(
    txn: &RulesTxn,
    task: &Task,
    operands: Evaluated<'_>,
) -> Result<Option<TokenCreations>, String> {
    let Evaluated::Tokens {
        controller,
        parts,
        tapped,
        attacking,
    } = operands
    else {
        return Err("expected token creation operands".into());
    };
    let source = txn.entry(txn.kernel_root()?.stack_id)?.source_id()?;
    let members = txn.player_action_members(task)?;
    let mut wave = TokenCreations {
        events: vec![],
        members: vec![],
    };
    let mut read = |reader: &Task, distributed: bool| -> Result<bool, String> {
        let Resolved::Present(creators) = txn.evaluated_players(reader, controller)? else {
            return Ok(false);
        };
        let attack = txn.evaluated_entry_attack(reader, attacking)?;
        let mut recipes = Vec::new();
        for part in parts {
            let Resolved::Present(count) = txn.evaluated_amount(reader, &part.count)? else {
                continue;
            };
            if count <= Quantity::zero() {
                continue;
            }
            let Some(spec) = token_spec(txn, reader, &part.token)? else {
                return Ok(false);
            };
            recipes.push((count.to_u32().unwrap_or(u32::MAX), spec));
        }
        for controller in creators {
            for (count, spec) in &recipes {
                if distributed && matches!(spec, TokenCreationSpec::Copy { .. }) {
                    wave.members
                        .push(*reader.iterations.last().ok_or("missing creation member")?);
                }
                wave.events.push(ProposedEvent::CreateTokens {
                    controller,
                    source,
                    count: *count,
                    spec: spec.clone(),
                    tapped,
                    attacking: attack,
                });
            }
        }
        Ok(true)
    };
    if let Some(members) = members {
        for (_, member) in &members {
            read(member, true)?;
        }
    } else if let Some(members) = txn.object_action_members(task)? {
        // CR 608.2f, 707.2: each object member's copy joins the one event;
        // a member that has left is copied by nobody.
        for (_, member) in &members {
            read(member, false)?;
        }
    } else if !read(task, false)? {
        return Ok(None);
    }
    Ok(Some(wave))
}

impl RulesTxn {
    /// CR 608.2c: bind the entire ordered creation to the performing node.
    #[inline]
    pub(in crate::engine) fn validate_token_group(
        &self,
        task: &Task,
        cause: &BatchCause,
        group: &EventGroup,
    ) -> Result<(), String> {
        validate_token_group(self, task, cause, group)
    }
}

fn validate_token_group(
    txn: &RulesTxn,
    task: &Task,
    cause: &BatchCause,
    group: &EventGroup,
) -> Result<(), String> {
    let (Node::Do(verb), block) = txn.node_at(task)? else {
        return Err("missing creation verb".into());
    };
    let (_, operands) = verb.evaluated().ok_or("missing creation operands")?;
    let frame = txn.kernel_root()?;
    let payer = txn.entry(frame.stack_id)?.controller;
    let wave = token_creations(txn, task, operands)?.ok_or("absent creation operands")?;
    // CR 119.4, 614.12a: only a copy's entry payment can precede the group.
    let group = if let EventGroup::Ordered { children } = group {
        let (last, payments) = children.split_last().ok_or("empty copy payment")?;
        let copy = matches!(verb, Verb::CreateTokens { parts, .. } if kir::TokenPart::sole_copy(parts).is_some());
        let paid = |g: &EventGroup| {
            matches!(g, EventGroup::Occurrence {
            proposed: ProposedEvent::LoseLife { player, .. }
        } if *player == payer)
        };
        if !copy || payments.is_empty() || !payments.iter().all(paid) {
            return Err("invalid token entry payment".into());
        }
        last
    } else {
        group
    };
    if *cause != txn.instruction_cause(frame, block)?
        || !matches!(group, EventGroup::Simultaneous { occurrences } if *occurrences == wave.events)
    {
        return Err("token creation differs from its step".into());
    }
    Ok(())
}

fn token_spec(
    txn: &RulesTxn,
    task: &Task,
    token: &kir::TokenSpec,
) -> Result<Option<TokenCreationSpec>, String> {
    // CR 111.1, 608.2b, 707.2: a copy reads its original as the step is
    // performed; a target or chosen original that left, or a target that
    // became illegal, is not copied. CR 608.2h, 400.7: an original a
    // reference names (the source, its host, the trigger event's object) is
    // copied as it last existed on the battlefield once it has left, even if
    // it returned as a new object (`token_copy_view`); with no such facts
    // nothing is copied. The checker admits a copy for its one controller
    // only.
    let spec = match token {
        mtg_contracts::kir::TokenSpec::Copy {
            original,
            exceptions,
        } => {
            use mtg_contracts::kir::Ref;
            let object = match original {
                // CR 113.7a, 608.2h: an activation that exiled its source
                // still copies the card as it last existed in its graveyard.
                Ref::Source => Some(
                    txn.source_facts(txn.entry(txn.kernel_root()?.stack_id)?)?
                        .object,
                ),
                Ref::EventObject { role } => txn
                    .entry(txn.kernel_root()?.stack_id)?
                    .kind
                    .event_binding()?
                    .captured_object_at_match(*role)?,
                _ => match txn.evaluated_object(task, original)? {
                    Resolved::Present(object) => Some(object),
                    Resolved::Absent(_) => None,
                },
            };
            match object {
                Some(object)
                    if txn.is_battlefield_object(object)
                        || matches!(
                            original,
                            Ref::Source | Ref::AttachedTo | Ref::EventObject { .. }
                        ) && txn.token_copy_view(object).is_ok() =>
                {
                    TokenCreationSpec::Copy {
                        original: object,
                        exceptions: exceptions.clone(),
                    }
                }
                _ => return Ok(None),
            }
        }
        // CR 608.2h: a computed power or toughness is determined once, as
        // the tokens are created; CR 107.2: a number that can't be
        // determined is 0.
        mtg_contracts::kir::TokenSpec::Recipe(recipe) if !recipe.evaluated() => {
            let stat = |amount: &Option<Amount>| -> Result<Quantity, String> {
                Ok(match amount {
                    Some(amount) => match txn.evaluated_amount(task, amount)? {
                        Resolved::Present(value) => value,
                        Resolved::Absent(_) => Quantity::zero(),
                    },
                    None => Quantity::zero(),
                })
            };
            let (power, toughness) = (stat(&recipe.power)?, stat(&recipe.toughness)?);
            TokenCreationSpec::Recipe {
                token: Box::new(recipe.with_stats(power, toughness)),
            }
        }
        mtg_contracts::kir::TokenSpec::Recipe(recipe) => TokenCreationSpec::Recipe {
            token: Box::new(recipe.clone()),
        },
    };
    Ok(Some(spec))
}

pub(super) fn perform_tokens(
    txn: &mut RulesTxn,
    task: &Task,
    operands: Evaluated<'_>,
    block: u32,
) -> Result<(), String> {
    let empty = InstructionOutcome::Effect { actual: None };
    let Some(TokenCreations { events, members }) = token_creations(txn, task, operands)? else {
        return txn.complete_evaluated(task, None, [empty]);
    };
    let performed = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    if events.is_empty() {
        return txn.complete_evaluated(task, Some(performed), [empty]);
    }
    let distributed = !members.is_empty();
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let actuals = txn.create_evaluated_tokens(events, (cause, task))?;
    // CR 111.1, 614.1: the step's objects are the tokens it
    // created, however many a replacement made, and its events are their
    // creations (CR 603.12: "When you do" reads the first).
    let mut result = performed;
    for (occurrence, actual) in &actuals {
        let Some(creation) = crate::engine::resolution_triggers::created_by(actual) else {
            continue;
        };
        // CR 614.16: the final path component indexes the simultaneous
        // proposals, even when an ordered payment precedes the group.
        if !result.events.contains(occurrence) {
            result.events.push(occurrence.clone());
        }
        result
            .amount
            .as_mut()
            .expect("token count")
            .add(&Quantity::from(creation.objects.len() as i64));
        result
            .objects
            .extend(creation.objects.iter().copied().map(|object| ResultObject {
                components: Vec::new(),
                prior: object,
                successor: None,
                controller_before: creation.controller,
                destination: None,
                public_card: None,
                last_known: None,
            }));
        if distributed {
            let index = *occurrence
                .path
                .last()
                .ok_or("missing creation occurrence")? as usize;
            let ordinal = *members.get(index).ok_or("missing creation member")?;
            let mut member = task.clone();
            member.iterations.push(ordinal);
            txn.record_result(&member, result)?;
            result = StepResult {
                amount: Some(Quantity::zero()),
                ..StepResult::default()
            };
        }
    }
    if actuals.is_empty() {
        return txn.complete_evaluated(task, Some(result), [empty]);
    }
    txn.complete_evaluated(
        task,
        (!distributed).then_some(result),
        actuals
            .into_iter()
            .map(|(_, actual)| InstructionOutcome::Effect {
                actual: Some(actual),
            }),
    )
}
/// CR 707.12: the controller creates `count` copies of each card `what`
/// still finds, each in that card's zone (exile), with that card's printed
/// values. No object moves and no token is created; the step's objects are
/// the copies, which a later play of this instruction may cast. An uncast
/// copy ceases to exist at the next check (CR 704.5e).
pub(super) fn perform_card_copies(
    txn: &mut RulesTxn,
    task: &Task,
    what: &SetExpr,
    count: &Amount,
    block: u32,
) -> Result<(), String> {
    let empty = InstructionOutcome::Effect { actual: None };
    let mut result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    let (Resolved::Present(originals), Resolved::Present(count)) = (
        txn.evaluated_objects(task, what)?,
        txn.evaluated_amount(task, count)?,
    ) else {
        return txn.complete_evaluated(task, Some(result), [empty]);
    };
    let originals: Vec<_> = originals
        .into_iter()
        .filter(|&id| {
            !txn.state.rules.tokens.contains_key(&id.card)
                && txn.current(id).is_ok_and(|o| o.zone == Zone::Exile)
        })
        .collect();
    let each = count.to_u32().unwrap_or(u32::MAX);
    let total = each.saturating_mul(originals.len() as u32);
    if total == 0 {
        return txn.complete_evaluated(task, Some(result), [empty]);
    }
    txn.check_token_capacity(total)?;
    let BatchCause::Instruction {
        source: Some(source),
        stack_id,
        cursor,
        player: controller,
        ..
    } = txn.instruction_cause(txn.kernel_root()?, block)?
    else {
        return Err("card copy outside an instruction".into());
    };
    let program_key = txn.entry(stack_id)?.program_key()?;
    for original in originals {
        let card_oracle_id = txn
            .state
            .rules
            .cards
            .get(&original.card)
            .ok_or("card copy original has no card")?
            .oracle_id
            .clone();
        let printed = txn.physical_definition(original.card)?.clone();
        for _ in 0..each {
            let card = txn.next_token_card()?;
            txn.insert_token_definition(
                card,
                controller,
                tokens::TokenIdentity {
                    source,
                    origin: Some(tokens::TokenOrigin {
                        stack_id,
                        key: program_key,
                        instruction: cursor,
                        path: task.path.clone(),
                    }),
                    replaced_by: None,
                    spec: tokens::TokenTemplate::CardCopy {
                        original,
                        card_oracle_id: card_oracle_id.clone(),
                    },
                    definition: Some(tokens::token_copy_definition(&printed, card)),
                },
            );
            let id = ObjectId {
                card,
                face: CardFace::Front,
                incarnation: 0,
            };
            let object =
                txn.new_zone_object(id, controller, Zone::Exile, None, None, &Default::default());
            txn.rules_mut().objects.insert(card, object);
            result.objects.push(ResultObject {
                components: Vec::new(),
                prior: id,
                successor: None,
                controller_before: controller,
                destination: None,
                public_card: None,
                last_known: None,
            });
        }
    }
    result
        .amount
        .as_mut()
        .expect("copy count")
        .add(&Quantity::from(i64::from(total)));
    txn.complete_evaluated(task, Some(result), [empty])
}
fn damage_source_facts(
    txn: &RulesTxn,
    task: &Task,
    source: &Ref,
) -> Result<Option<(ObjectBefore, PlayerId)>, String> {
    let frame = txn.kernel_root()?;
    let entry = txn.entry(frame.stack_id)?;
    Ok(Some(match source {
        Ref::Source => (txn.source_facts(entry)?, entry.controller),
        Ref::EventObject { role } => {
            let Some(facts) = entry.kind.event_binding()?.measured_object(txn, *role)? else {
                return Ok(None);
            };
            let controller = facts.controller;
            (facts, controller)
        }
        Ref::Target { .. } | Ref::BoundVar { .. } => {
            let Resolved::Present(object) = txn.evaluated_object(task, source)? else {
                return Ok(None);
            };
            let facts = if txn
                .current(object)
                .is_ok_and(|o| o.id == object && o.present_on_battlefield())
            {
                txn.object_before(object)?
            } else if let Ref::Target { slot } = source {
                let Some(last) = txn.kernel_target_facts(frame, *slot)?.object() else {
                    return Ok(None);
                };
                last.clone()
            } else {
                return Ok(None);
            };
            let controller = facts.controller;
            (facts, controller)
        }
        // CR 608.2h: the permanent an earlier step left, or as it last was.
        Ref::Past {
            of: Past::Kept { .. },
            role: StepRole::Objects,
            ..
        } => {
            let Some(facts) = super::operands::measured_object(txn, frame, Some(task), source)?
            else {
                return Ok(None);
            };
            let controller = facts.controller;
            (facts, controller)
        }
        _ => return Err("unsupported damage source".into()),
    }))
}
/// The live recipients of one hit, each once (CR 120.2).
fn evaluated_recipients(
    txn: &RulesTxn,
    task: &Task,
    to: &[DamageTo],
) -> Result<Vec<TargetEntity>, String> {
    let mut out = Vec::new();
    if let Some(members) = txn.player_action_members(task)? {
        for (_, member) in members {
            for part in to {
                txn.collect_recipients(&member, part, &mut out)?;
            }
        }
    } else {
        for part in to {
            txn.collect_recipients(task, part, &mut out)?;
        }
    }
    Ok(out)
}
/// One merged recipient of one source: the sum it is dealt and the hits
/// naming it. `source` indexes the step's source members, 0 when the step
/// has one source.
pub(in crate::engine::kir::control) struct MergedDamage {
    source: usize,
    recipient: TargetEntity,
    sum: Quantity,
    hits: Vec<u32>,
}

/// A damage step's saved rows: each hit's amount per reader, and the
/// player or source members it was read for (see [`StepProgress::Damage`]).
pub(in crate::engine::kir::control) struct DamageRows {
    amounts: Vec<Quantity>,
    members: Vec<PlayerId>,
    sources: Vec<ObjectId>,
}

/// CR 608.2c, 608.2h: the reader of each saved member row: one per player
/// member, one per source member, or none when every row is the step's own.
fn damage_readers(
    txn: &RulesTxn,
    task: &Task,
    (members, sources): (&[PlayerId], &[ObjectId]),
) -> Result<Option<Vec<Task>>, String> {
    Ok(match (members, sources) {
        ([], []) => None,
        (members, []) => Some(txn.saved_member_tasks(task, members)?),
        ([], sources) => Some(txn.saved_source_tasks(task, sources)?),
        _ => return Err("damage rows read both player and object members".into()),
    })
}

/// CR 120.4, 615.10, 702.64b: one source's damage to one recipient at one
/// time is one event. Each distinct recipient of each source is dealt the
/// sum of every hit naming it, in first-seen order; a hit dealing 0 names
/// no one. The one author of both the batch entries and the saved rows.
fn merged_damage(
    txn: &RulesTxn,
    task: &Task,
    hits: &[DamageHit],
    amounts: &[Quantity],
    members: (&[PlayerId], &[ObjectId]),
) -> Result<Vec<MergedDamage>, String> {
    // CR 608.2c: a member row deals its amount to that member's recipients;
    // a source member's row is dealt by that member (CR 120.3).
    let readers = damage_readers(txn, task, members)?;
    let width = readers.as_ref().map_or(1, Vec::len);
    let per_source = !members.1.is_empty();
    let mut out: Vec<MergedDamage> = Vec::new();
    for (index, amount) in (0u32..).zip(amounts) {
        if *amount <= Quantity::zero() {
            continue;
        }
        let row = index as usize;
        let hit = hits.get(row / width).ok_or("damage row has no hit")?;
        let recipients = match &readers {
            None => txn.evaluated_recipients(task, &hit.to)?,
            Some(readers) => {
                let mut recipients = Vec::new();
                for part in &hit.to {
                    txn.collect_recipients(&readers[row % width], part, &mut recipients)?;
                }
                recipients
            }
        };
        let source = if per_source { row % width } else { 0 };
        for recipient in recipients {
            match out
                .iter_mut()
                .find(|each| each.recipient == recipient && each.source == source)
            {
                Some(each) => {
                    each.sum.add(amount);
                    if each.hits.last() != Some(&index) {
                        each.hits.push(index);
                    }
                }
                None => out.push(MergedDamage {
                    source,
                    recipient,
                    sum: amount.clone(),
                    hits: vec![index],
                }),
            }
        }
    }
    Ok(out)
}
fn collect_recipients(
    txn: &RulesTxn,
    task: &Task,
    to: &DamageTo,
    out: &mut Vec<TargetEntity>,
) -> Result<(), String> {
    let frame = txn.kernel_root()?;
    let entry = txn.entry(frame.stack_id)?;
    let push = |recipient: TargetEntity, out: &mut Vec<TargetEntity>| {
        let legal = match recipient {
            TargetEntity::Player { player } => txn.is_live(player),
            TargetEntity::Object { object } => txn.is_permanent_damage_recipient(object)?,
        };
        if legal && !out.contains(&recipient) {
            out.push(recipient);
        }
        Ok::<(), String>(())
    };
    match to {
        DamageTo::Attacked { attacker } => {
            // CR 506.4, 506.4c, 608.2h. Even a phased-out attacker still
            // has its incarnation. Only departure permits a saved destination.
            let Some(facts) = super::operands::measured_object(txn, frame, Some(task), attacker)?
            else {
                return Ok(());
            };
            let destination = if txn.current(facts.object).is_ok() {
                txn.state
                    .rules
                    .combat
                    .iter()
                    .find(|row| row.attacker == facts.object)
                    .and_then(Attacker::destination)
            } else {
                facts.attacked
            };
            match destination {
                Some(DamageRecipient::Player { player }) => {
                    push(TargetEntity::Player { player }, out)?
                }
                Some(DamageRecipient::Permanent { object })
                    if txn.is_battlefield_object(object)
                        && txn
                            .characteristics(object)?
                            .has_type(CardKind::Planeswalker) =>
                {
                    push(TargetEntity::Object { object }, out)?
                }
                Some(DamageRecipient::Permanent { .. }) | None => {}
            }
        }
        DamageTo::Ref {
            who: Ref::Target { slot },
        } => {
            if frame.legal_targets.get(*slot as usize) == Some(&true) {
                let target = txn.directed_damage_target(entry, *slot)?;
                if txn.entity_legal(target)? {
                    push(target, out)?;
                }
            }
        }
        DamageTo::Ref {
            who:
                who @ (Ref::Controller { .. }
                | Ref::EventPlayer { .. }
                | Ref::Past {
                    role: StepRole::Player,
                    ..
                }),
        } => {
            if let Resolved::Present(players) =
                txn.evaluated_players(task, &PlayerExpr::Is { who: *who })?
            {
                for player in players {
                    push(TargetEntity::Player { player }, out)?;
                }
            }
        }
        DamageTo::Ref {
            who: Ref::BoundVar { id },
        } if matches!(task.bindings.get(id), Some(Binding::Players(_))) => {
            let Some(Binding::Players(players)) = task.bindings.get(id) else {
                unreachable!("bound player");
            };
            for &player in players {
                push(TargetEntity::Player { player }, out)?;
            }
        }
        DamageTo::Ref { who } => {
            if let Resolved::Present(object) = txn.evaluated_object(task, who)?
                && txn.current(object).is_ok_and(|o| o.id == object)
            {
                push(TargetEntity::Object { object }, out)?;
            }
        }
        DamageTo::Players { players } => {
            if let Resolved::Present(players) = txn.evaluated_players(task, players)? {
                for player in players {
                    push(TargetEntity::Player { player }, out)?;
                }
            }
        }
        // CR 115.4, 608.2b: the members of a variable "any target" occurrence
        // still legal, players and permanents alike.
        DamageTo::Objects {
            set: SetExpr::Targets { .. },
        } if !entry.entity_targets.is_empty()
            && txn.program_for(entry)?.variable_target_count().is_some() =>
        {
            for (&target, legal) in entry.entity_targets.iter().zip(&frame.legal_targets) {
                if *legal {
                    push(target, out)?;
                }
            }
        }
        DamageTo::Objects { set } => {
            // "each A and each B" folds into one filter whose whole predicate
            // is the printed alternatives. Recipients follow printed place:
            // each alternative's members in battlefield order, an object
            // both name where it is first named.
            let parts: Vec<Resolved<Vec<ObjectId>>> = match set {
                SetExpr::Matching { zone, filter } => match filter.0.as_slice() {
                    [Atom::AnyOf { alternatives }] => alternatives
                        .iter()
                        .map(|alternative| txn.evaluated_set(task, zone, alternative))
                        .collect::<Result<_, _>>()?,
                    _ => vec![txn.evaluated_objects(task, set)?],
                },
                _ => vec![txn.evaluated_objects(task, set)?],
            };
            for part in parts {
                if let Resolved::Present(objects) = part {
                    for object in objects {
                        if txn.current(object).is_ok_and(|o| o.id == object) {
                            push(TargetEntity::Object { object }, out)?;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
fn damage_source_handles(
    txn: &mut RulesTxn,
    source: &ObjectBefore,
) -> Result<Vec<publish::StoredObjectHandle>, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    if source.object == entry.source_id()? {
        match &entry.kind {
            StackKind::Activated { source_handles, .. }
            | StackKind::Triggered { source_handles, .. } => return Ok(source_handles.clone()),
            StackKind::Spell => return Ok(entry.effect_source_handles.clone()),
            StackKind::Replacement { .. } => {}
        }
    }
    if let StackKind::Triggered { binding, .. } = &entry.kind
        && let Some(handles) = binding.handles(source.object)
    {
        return Ok(handles.to_vec());
    }
    txn.capture_trigger_source_handles(source.object)
}
fn propose_evaluated_damage(
    txn: &mut RulesTxn,
    mut task: Task,
    sources: Vec<(ObjectBefore, PlayerId)>,
    rows: DamageRows,
    merged: Vec<MergedDamage>,
    block: u32,
) -> Result<(), String> {
    let DamageRows {
        amounts,
        members,
        sources: source_members,
    } = rows;
    let mut handles = Vec::with_capacity(sources.len());
    for (source, _) in &sources {
        handles.push(txn.damage_source_handles(source)?);
    }
    let entries = merged
        .iter()
        .enumerate()
        .map(|(n, each)| {
            let amount = &each.sum;
            let recipient = match each.recipient {
                TargetEntity::Player { player } => DamageRecipient::Player { player },
                TargetEntity::Object { object } => DamageRecipient::Permanent { object },
            };
            let (source, controller) = &sources[each.source];
            effects::PreparedDamage {
                source_appearance: None,
                source_handles: handles[each.source].clone(),
                id: DamageId(n as u32),
                source: source.clone(),
                controller: *controller,
                original_recipient: recipient,
                recipient,
                original_amount: amount.clone(),
                amount: amount.clone(),
                applied: vec![],
            }
        })
        .collect();
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let recipients = merged
        .into_iter()
        .map(|each| DamageRow {
            recipient: each.recipient,
            hits: each.hits,
        })
        .collect();
    task.stage = Stage::Step(StepProgress::Damage {
        amounts,
        members,
        sources: source_members,
        recipients,
    });
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    });
    txn.propose_damage(
        DamageKind::Noncombat,
        entries,
        cause,
        BatchCompletion::Evaluated { resume },
    )
}
fn complete_evaluated_damage(
    txn: &mut RulesTxn,
    resume: FrameLink,
    batch: &CommittedBatch,
    journal: &ActualJournal,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
        return Err("missing kernel damage task".into());
    };
    let [receipt] = batch.occurrences.as_slice() else {
        return Err("unexpected kernel damage receipt".into());
    };
    let mut result = StepResult {
        events: vec![receipt.id.clone()],
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    for hit in &journal.actuals {
        let Some(Facet::Damage { hit: damage, .. }) = hit.facet(FacetKind::Damage) else {
            continue;
        };
        result
            .amount
            .as_mut()
            .expect("damage projection")
            .add(&damage.amount);
        match damage.recipient {
            DamageRecipient::Player { player } => {
                if !result.players.contains(&player) {
                    result.players.push(player);
                }
            }
            DamageRecipient::Permanent { object } => {
                if !result.objects.iter().any(|o| o.prior == object) {
                    result.objects.push(ResultObject {
                        components: Vec::new(),
                        prior: object,
                        successor: None,
                        controller_before: txn.current(object)?.controller,
                        destination: None,
                        public_card: None,
                        last_known: None,
                    });
                }
            }
        }
    }
    let outcome = InstructionOutcome::Damage {
        actual: Some(receipt.actual.clone()),
    };
    txn.complete_evaluated(&task, Some(result), [outcome])
}
fn validate_evaluated_damage(
    txn: &RulesTxn,
    tx: &DamageGroup,
    cause: &BatchCause,
    resume: FrameLink,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)? else {
        return Err("missing kernel damage task".into());
    };
    let Stage::Step(StepProgress::Damage {
        amounts,
        members,
        sources,
        recipients,
    }) = &task.stage
    else {
        return Err("kernel damage task is not dealing damage".into());
    };
    let (node, block) = txn.node_at(task)?;
    let Some((_, Evaluated::Damage { source, hits })) = node.verb().and_then(Verb::evaluated)
    else {
        return Err("kernel damage task does not name damage".into());
    };
    let frame = txn.kernel_root()?;
    // CR 608.2c: member rows exactly when a hit's amount reads the member.
    let member_rows = txn.player_action_scope(task)?.is_some()
        && hits.iter().any(|hit| hit.amount.as_fixed().is_none());
    // CR 120.3, 608.2h: source rows exactly for an object-distributed step,
    // one per source member it read; never both kinds.
    let source_rows = txn.object_action_scope(task)?.is_some();
    let width = members.len().max(sources.len()).max(1);
    // The source member index of a saved row, from its first hit.
    let row_source = |row: &DamageRow| match row.hits.first() {
        Some(hit) if source_rows => *hit as usize % width,
        _ => 0,
    };
    if tx.kind != DamageKind::Noncombat
        || *cause != txn.instruction_cause(frame, block)?
        || member_rows == members.is_empty()
        || source_rows == sources.is_empty()
        || !(members.is_empty() || sources.is_empty())
        || amounts.len() != hits.len() * width
        || amounts.iter().any(|amount| *amount < Quantity::zero())
        || recipients.is_empty()
        || recipients.len() > txn.damage_limit()
        || recipients
            .iter()
            .map(|row| (row_source(row), row.recipient))
            .collect::<BTreeSet<_>>()
            .len()
            != recipients.len()
        || recipients.iter().any(|row| {
            row.hits
                .iter()
                .any(|hit| source_rows && *hit as usize % width != row_source(row))
        })
        || tx.entries.len() != recipients.len()
    {
        return Err("invalid kernel damage transaction".into());
    }
    let invocation = txn.entry(frame.stack_id)?;
    let (source_id, controller) = match source {
        // Each source member's own row names it below.
        _ if source_rows => (None, None),
        Ref::Source => (invocation.source, Some(invocation.controller)),
        // CR 608.2h: a departed participant can still deal the damage.
        // Check its original identity through the same read used to deal it.
        Ref::EventObject { .. } | Ref::Past { .. } => (
            txn.damage_source_facts(task, source)?
                .map(|(facts, _)| facts.object),
            None,
        ),
        _ => (
            match txn.evaluated_object(task, source)? {
                Resolved::Present(object) => Some(object),
                Resolved::Absent(_) => None,
            },
            None,
        ),
    };
    // CR 120.4: each entry's original amount is the sum of the saved hits
    // naming its original recipient, whether that recipient is still in the
    // game or not (CR 800.4a), and compared with the original recipient so
    // it holds after a redirect moved the entry (CR 615). A live recipient's
    // hits are read again from the saved per-hit amounts.
    let merged = txn.merged_damage(task, hits, amounts, (members, sources))?;
    for (n, (entry, row)) in tx.entries.iter().zip(recipients).enumerate() {
        // CR 120.3: a source member's row is dealt by that member.
        let source_id = match sources.get(row_source(row)) {
            Some(object) if source_rows => Some(*object),
            _ => source_id,
        };
        let mut sum = Quantity::zero();
        for (i, hit) in row.hits.iter().enumerate() {
            let Some(amount) = amounts.get(*hit as usize) else {
                return Err("kernel damage entry differs from its step".into());
            };
            if *amount <= Quantity::zero() || (i > 0 && row.hits[i - 1] >= *hit) {
                return Err("kernel damage entry differs from its step".into());
            }
            sum.add(amount);
        }
        let live = merged
            .iter()
            .find(|each| each.recipient == row.recipient && each.source == row_source(row));
        if entry.id != DamageId(n as u32)
            || Some(entry.source.object) != source_id
            || entry.controller != controller.unwrap_or(entry.source.controller)
            || row.hits.is_empty()
            || entry.original_amount != sum
            || live.is_some_and(|live| live.hits != row.hits)
            || entry.original_recipient.entity() != row.recipient
        {
            return Err("kernel damage entry differs from its step".into());
        }
    }
    // CR 800.4a: removed seats and incarnations may still occur in the
    // proposal. The live portion must still agree with the step's scope.
    let mut surviving = vec![];
    for row in recipients {
        if match row.recipient {
            TargetEntity::Player { player } => txn.is_live(player),
            TargetEntity::Object { object } => txn.is_permanent_damage_recipient(object)?,
        } {
            surviving.push((row_source(row), row.recipient));
        }
    }
    if !surviving
        .into_iter()
        .eq(merged.into_iter().map(|each| (each.source, each.recipient)))
    {
        return Err("kernel damage recipient differs from its step".into());
    }
    let departure = txn
        .state
        .rules
        .original_seating
        .iter()
        .any(|p| !txn.is_live(*p));
    let readers =
        damage_readers(txn, task, (members, sources))?.unwrap_or_else(|| vec![Task::clone(task)]);
    for (row, amount) in amounts.iter().enumerate() {
        let (expression, reader) = (
            &hits[row / readers.len()].amount,
            &readers[row % readers.len()],
        );
        if departure && expression.is_resolution_count() {
            if crate::engine::kir::resolution_count_bound(expression)
                .is_some_and(|bound| *amount > bound)
            {
                return Err("kernel damage amount exceeds its step's bound".into());
            }
        } else if matches!(expression, Amount::Fixed { .. } | Amount::Var { .. })
            && txn.evaluated_amount(reader, expression)? != Resolved::Present(amount.clone())
        {
            return Err("kernel damage amount differs from its step".into());
        }
    }
    Ok(())
}
fn counter_recipients(txn: &RulesTxn, task: &Task, on: &SetExpr) -> Result<Vec<ObjectId>, String> {
    let Resolved::Present(objects) = txn.evaluated_objects(task, on)? else {
        return Ok(vec![]);
    };
    let mut out = Vec::new();
    for object in objects {
        if txn.current(object).is_ok_and(|o| o.id == object)
            && txn.counter_recipient(object)
            && !out.contains(&object)
        {
            out.push(object);
        }
    }
    Ok(out)
}
/// CR 122.1, 608.2d: a per-recipient amount: the recipient's own balance
/// of the kind, or the share its division gave it.
pub(super) fn recipient_amount(
    txn: &RulesTxn,
    task: &Task,
    part: &kir::CounterPart,
    object: ObjectId,
) -> Result<Quantity, String> {
    match part.amount {
        kir::Amount::Share { var } => super::super::bound_share(task, var, object),
        _ => Ok(txn.current(object)?.counter_count(&part.counter)),
    }
}
/// CR 122.6, 608.2c: the folded members of a placement whose parts read
/// one amount per part or, for a balance, one per recipient in part order.
fn counter_members(
    parts: &[kir::CounterPart],
    amounts: &[Quantity],
    recipients: &[Vec<ObjectId>],
) -> Result<Vec<CounterPlacementMember>, String> {
    let mut amounts = amounts.iter();
    let mut rows = vec![];
    for (part, objects) in parts.iter().zip(recipients) {
        if part.amount.reads_per_recipient(&part.counter) {
            for object in objects {
                rows.push((
                    &part.counter,
                    amounts.next().ok_or("missing recipient balance")?,
                    std::slice::from_ref(object),
                ));
            }
        } else {
            rows.push((
                &part.counter,
                amounts.next().ok_or("missing placement amount")?,
                objects.as_slice(),
            ));
        }
    }
    if amounts.next().is_some() {
        return Err("surplus counter amounts".into());
    }
    Ok(crate::engine::counter_placement::folded_counter_members(
        rows,
    ))
}

impl Task {
    /// CR 107.1b, 608.2f/h: read one award before placing any counters.
    pub(in crate::engine::kir::control) fn give_counters(
        mut self,
        txn: &mut RulesTxn,
        player: &PlayerExpr,
        counter: kir::PlayerCounterKind,
        amount: &Amount,
        block: u32,
    ) -> Result<(), String> {
        let Resolved::Present(players) = txn.evaluated_players(&self, player)? else {
            return txn.return_kernel(self.resume);
        };
        let Resolved::Present(n) = txn.evaluated_amount(&self, amount)? else {
            return txn.return_kernel(self.resume);
        };
        if players.is_empty() || n <= Quantity::zero() {
            return txn.return_kernel(self.resume);
        }
        let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
        self.stage = Stage::Step(StepProgress::Counters {
            action: self.action_parent(txn)?.cloned().map(Box::new),
            amounts: vec![n.clone()],
            recipients: vec![],
            players: players.clone(),
        });
        let resume = txn.save_frame(Frame::Kernel {
            task: Box::new(self),
        });
        txn.give_counters(&players, counter, &n, cause, resume)
    }

    /// CR 122.1, 608.2h, 729.1: the counters this step removes from its one
    /// player, no more than they have; `None` when that is none.
    pub(in crate::engine) fn player_counter_removal(
        &self,
        txn: &RulesTxn,
        player: &PlayerExpr,
        counter: kir::PlayerCounterKind,
        amount: &Amount,
    ) -> Result<Option<EventGroup>, String> {
        let Resolved::Present(player) = txn.measured_player(self, player)? else {
            return Ok(None);
        };
        let Resolved::Present(amount) = txn.evaluated_amount(self, amount)? else {
            return Ok(None);
        };
        let amount = amount.min(txn.player_counter_total(player, Some(counter)));
        Ok(amount.is_positive().then_some(EventGroup::Occurrence {
            proposed: ProposedEvent::RemovePlayerCounters {
                player,
                counter,
                amount,
            },
        }))
    }
}

fn begin_kernel_counters(
    txn: &mut RulesTxn,
    mut task: Task,
    amounts: Vec<Quantity>,
    recipients: Vec<Vec<ObjectId>>,
    members: Vec<CounterPlacementMember>,
    block: u32,
) -> Result<(), String> {
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    task.stage = Stage::Step(StepProgress::Counters {
        action: task.action_parent(txn)?.cloned().map(Box::new),
        amounts,
        recipients,
        players: vec![],
    });
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    });
    let frame = txn.kernel_root()?.clone();
    txn.begin_kernel_counter_placements(frame, members, cause, resume)
}
fn existing_counter_holders(
    txn: &RulesTxn,
    task: &Task,
    on: &SetExpr,
    players: Option<&PlayerExpr>,
) -> Result<(Vec<ObjectId>, Vec<PlayerId>), String> {
    let mut objects = Vec::new();
    if let Resolved::Present(chosen) = txn.evaluated_objects(task, on)? {
        for object in chosen {
            if txn.current(object).is_ok_and(|o| o.id == object)
                && txn.has_object_counters(object)
                && !objects.contains(&object)
            {
                objects.push(object);
            }
        }
    }
    let mut holders = Vec::new();
    if let Some(players) = players
        && let Resolved::Present(chosen) = txn.evaluated_players(task, players)?
    {
        for player in chosen {
            if txn.has_player_counters(player) && !holders.contains(&player) {
                holders.push(player);
            }
        }
    }
    Ok((objects, holders))
}
fn begin_existing_counters(
    txn: &mut RulesTxn,
    mut task: Task,
    objects: Vec<ObjectId>,
    players: Vec<PlayerId>,
    amount: Option<Quantity>,
    block: u32,
) -> Result<(), String> {
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    // CR 608.2h: save the very amounts that enter the placement transaction.
    let mut members = Vec::new();
    for &object in &objects {
        members.extend(txn.existing_object_counters(object, amount.as_ref())?);
    }
    let amounts = match &amount {
        Some(n) => vec![n.clone()],
        None => members.iter().map(|m| m.amount.clone()).collect(),
    };
    task.stage = Stage::Step(StepProgress::Counters {
        action: None,
        amounts,
        recipients: vec![objects],
        players: players.clone(),
    });
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    });
    let frame = txn.kernel_root()?.clone();
    txn.begin_kernel_existing_counters(frame, members, &players, amount.as_ref(), cause, resume)
}
fn kernel_places_existing_counters(txn: &RulesTxn, resume: FrameLink) -> Result<bool, String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)? else {
        return Err("missing kernel counter task".into());
    };
    Ok(matches!(
        txn.node_at(task)?.0.verb().and_then(Verb::evaluated),
        Some((_, Evaluated::ExistingCounters { .. }))
    ))
}
fn finish_kernel_counters<'a>(
    txn: &mut RulesTxn,
    resume: FrameLink,
    actuals: impl IntoIterator<Item = &'a Actual>,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
        return Err("missing kernel counter task".into());
    };
    // Only a producer records a result for later steps. Giving player
    // counters has no projection, and proliferating projects no objects.
    let signature = txn
        .node_at(&task)?
        .0
        .verb()
        .and_then(kir::producer_signature);
    let projects_objects =
        signature.is_some_and(|signature| signature.projections.contains(&StepRole::Objects));
    let mut result = StepResult::default();
    let mut amount = Quantity::zero();
    let mut events = vec![];
    for actual in actuals {
        let Some(change) = actual.counters() else {
            return Err("counter step received a non-counter actual".into());
        };
        let delta = change.delta();
        if delta <= Quantity::zero() {
            return Err("counter step received a non-placement".into());
        }
        amount.add(&delta);
        events.push(actual.id.clone());
        if result.events.last() != Some(&actual.id.occurrence) {
            result.events.push(actual.id.occurrence.clone());
        }
        let (object, controller) = match change.holder {
            CounterHolder::Object { object, controller } => (object, controller),
            CounterHolder::Player { player } => {
                if !result.players.contains(&player) {
                    result.players.push(player);
                }
                continue;
            }
        };
        if projects_objects && !result.objects.iter().any(|o| o.prior == object) {
            result.objects.push(ResultObject {
                components: Vec::new(),
                prior: object,
                successor: None,
                controller_before: controller,
                destination: None,
                public_card: None,
                last_known: None,
            });
        }
    }
    result.amount = Some(amount);
    txn.complete_evaluated(
        &task,
        signature.map(|_| result),
        [InstructionOutcome::CounterPlacements { events }],
    )
}
fn validate_kernel_counters(
    txn: &RulesTxn,
    tx: &crate::engine::counter_placement::CounterPlacementTransaction,
    resume: FrameLink,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)? else {
        return Err("missing kernel counter task".into());
    };
    let Stage::Step(StepProgress::Counters {
        action,
        amounts,
        recipients,
        players,
    }) = &task.stage
    else {
        return Err("kernel counter task is not placing counters".into());
    };
    let (node, block) = txn.node_at(task)?;
    if tx.cause != txn.instruction_cause(txn.kernel_root()?, block)?
        || amounts.iter().any(|amount| *amount < Quantity::zero())
    {
        return Err("kernel counter placement differs from its step".into());
    }
    if tx.action != *action
        || action.as_deref() != task.action_parent(txn)?
        || action.as_ref().is_some_and(|binding| {
            tx.members
                .iter()
                .any(|m| m.object != binding.participant.object)
        })
    {
        return Err("counter placement participant mismatch".into());
    }
    if let Some(Verb::GiveCounters {
        player,
        counter,
        amount,
    }) = node.verb()
    {
        // CR 104.3a, 608.2h, 800.4a: a concession can change a count.
        // Check every recipient against the one amount frozen at application.
        let [award] = amounts.as_slice() else {
            return Err("missing common counter award".into());
        };
        if !recipients.is_empty()
            || players.is_empty()
            || *award <= Quantity::zero()
            || amount.as_fixed().is_some_and(|n| n != award)
            || !matches!(txn.evaluated_players(task, player)?, Resolved::Present(live) if live == *players)
            || !tx.matches_award(players, *counter, award)
        {
            return Err("player counter allocation mismatch".into());
        }
        return Ok(());
    }
    let parts = match node.verb().and_then(Verb::evaluated) {
        Some((_, Evaluated::Counters { parts }))
            if players.is_empty() && parts.len() == recipients.len() =>
        {
            parts
        }
        Some((_, Evaluated::ExistingCounters { amount, .. })) => {
            let [objects] = recipients.as_slice() else {
                return Err("kernel counter placement differs from its step".into());
            };
            let fixed = amount.as_fixed();
            let matches_step = match fixed {
                Some(n) => *n > Quantity::zero() && amounts.as_slice() == std::slice::from_ref(n),
                None => {
                    amount.reads_held_kind() && tx.members.iter().map(|m| &m.amount).eq(amounts)
                }
            };
            if !matches_step {
                return Err("kernel counter placement differs from its step".into());
            }
            return txn.validate_existing_allocation(tx, objects, players, fixed);
        }
        _ => return Err("kernel counter task does not name counters".into()),
    };
    // CR 122.6, 608.2c: the members are exactly the fold of the parts as
    // read; a holder's same-kind contributions arrive as one member.
    if tx.has_players() || tx.members != counter_members(parts, amounts, recipients)? {
        return Err("kernel counter placement differs from its step".into());
    }
    Ok(())
}
fn sacrificeable(txn: &RulesTxn, player: PlayerId, object: ObjectId) -> bool {
    txn.is_live(player)
        && txn
            .current(object)
            .is_ok_and(|o| o.id == object && o.present_on_battlefield() && o.controller == player)
}
fn kernel_sacrifice_candidates(
    txn: &RulesTxn,
    task: &Task,
    operands: &Evaluated<'_>,
    player: PlayerId,
) -> Result<Vec<ObjectId>, String> {
    let bound;
    let task = if let Some(members) = txn.player_action_members(task)? {
        let Some((_, member)) = members.into_iter().find(|(seat, _)| *seat == player) else {
            return Ok(vec![]);
        };
        bound = member;
        &bound
    } else {
        task
    };
    let Evaluated::Sacrifice { what, .. } = *operands else {
        return Err("sacrifice candidates outside a sacrifice".into());
    };
    if !txn.is_live(player) {
        return Ok(vec![]);
    }
    let Resolved::Present(objects) = txn.evaluated_objects(task, what)? else {
        return Ok(vec![]);
    };
    Ok(objects
        .into_iter()
        .filter(|object| txn.sacrificeable(player, *object))
        .collect())
}
fn collect_request(txn: &RulesTxn, task: &Task) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Step(StepProgress::Collect {
        remaining, count, ..
    }) = &task.stage
    else {
        return Ok(None);
    };
    let Some(&player) = remaining.first().filter(|p| txn.is_live(**p)) else {
        return Ok(None);
    };
    let (node, _) = txn.node_at(task)?;
    let (_, operands) = node
        .verb()
        .and_then(Verb::evaluated)
        .ok_or("missing collection signature")?;
    let options = txn.collection_candidates(task, &operands, player)?;
    let count = (count.to_u32().unwrap_or(u32::MAX) as usize).min(options.len());
    let reason = match operands {
        Evaluated::Discard { .. } => Reason::ResolveDiscard,
        Evaluated::Sacrifice { player, .. }
            if player.is_group() || txn.player_action_scope(task)?.is_some() =>
        {
            Reason::ForcedSacrifice
        }
        _ => Reason::Sacrifice,
    };
    // CR 608.2d: a player with exactly as many legal objects as the count
    // has no choice to make; `step_collect` takes them all.
    if operands.up_to() {
        return Ok((count != 0).then(|| {
            let candidates = options
                .into_iter()
                .map(|object| Candidate::Object { object });
            txn.pick(player, reason, candidates.collect(), 0, count as u32)
        }));
    }
    Ok((count != 0 && count < options.len())
        .then(|| txn.pick_objects(player, reason, options, count)))
}
fn collection_candidates(
    txn: &RulesTxn,
    task: &Task,
    operands: &Evaluated<'_>,
    player: PlayerId,
) -> Result<Vec<ObjectId>, String> {
    match operands {
        Evaluated::Discard { .. } => Ok(if txn.is_live(player) {
            txn.action_hand(player)
        } else {
            vec![]
        }),
        Evaluated::Sacrifice { .. } => txn.kernel_sacrifice_candidates(task, operands, player),
        _ => Err("unsupported collection operands".into()),
    }
}
fn step_collect(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let (node, block) = txn.node_at(&task)?;
    let node = node.clone();
    let (_, operands) = node
        .verb()
        .and_then(Verb::evaluated)
        .ok_or("missing collection signature")?;
    let Stage::Step(StepProgress::Collect {
        mut remaining,
        mut chosen,
        count,
        shown,
    }) = task.stage.clone()
    else {
        return Err("missing sacrifice collection".into());
    };
    let Some(player) = remaining.first().copied() else {
        chosen.retain(|(player, object)| {
            if shown.is_none() {
                txn.is_live(*player) && txn.zone(*object) == Some(Zone::Hand { owner: *player })
            } else {
                txn.sacrificeable(*player, *object)
            }
        });
        return txn.commit_kernel_moves(task, chosen, block);
    };
    let input = txn.rules_mut().pending.take();
    let options = txn.collection_candidates(&task, &operands, player)?;
    if !options.is_empty() {
        let wanted = (count.to_u32().unwrap_or(u32::MAX) as usize).min(options.len());
        let objects = match input {
            None if wanted == options.len() && !operands.up_to() => options.clone(),
            input => input.ok_or("missing object choice")?.objects()?,
        };
        if objects.len() > wanted
            || objects.len() != wanted && !operands.up_to()
            || objects.iter().any(|o| !options.contains(o))
            || objects.iter().collect::<BTreeSet<_>>().len() != objects.len()
        {
            return Err("ineligible object choice".into());
        }
        chosen.extend(objects.into_iter().map(|object| (player, object)));
    }
    remaining.remove(0);
    task.stage = Stage::Step(StepProgress::Collect {
        remaining,
        chosen,
        count,
        shown,
    });
    txn.install_kernel(task);
    Ok(())
}
fn commit_kernel_moves(
    txn: &mut RulesTxn,
    task: Task,
    chosen: Vec<(PlayerId, ObjectId)>,
    block: u32,
) -> Result<(), String> {
    if chosen.is_empty() {
        return txn.finish_moves(&task, None);
    }
    let verb = txn
        .node_at(&task)?
        .0
        .verb()
        .ok_or("missing movement verb")?;
    let mut occurrences: Vec<_> = chosen
        .iter()
        .map(|&(player, object)| RulesTxn::propose_kernel_move(verb, player, object))
        .collect::<Result<_, _>>()?;
    let group = if occurrences.len() == 1 && matches!(verb, Verb::Sacrifice { .. }) {
        EventGroup::Occurrence {
            proposed: occurrences.remove(0),
        }
    } else {
        EventGroup::Simultaneous { occurrences }
    };
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let batch = txn.commit_batch(cause, group)?;
    txn.finish_moves(&task, Some(&batch))
}
fn propose_kernel_move(
    verb: &Verb,
    player: PlayerId,
    object: ObjectId,
) -> Result<ProposedEvent, String> {
    match verb {
        Verb::Discard { .. } => Ok(ProposedEvent::DiscardCard { player, object }),
        Verb::Sacrifice { .. } => Ok(ProposedEvent::Sacrifice { player, object }),
        _ => Err("unexpected kernel movement verb".into()),
    }
}
fn finish_moves(
    txn: &mut RulesTxn,
    task: &Task,
    batch: Option<&CommittedBatch>,
) -> Result<(), String> {
    let discard = matches!(txn.node_at(task)?.0.verb(), Some(Verb::Discard { .. }));
    let mut members = if discard {
        txn.player_action_members(task)?.map(|members| {
            members
                .into_iter()
                .map(|(player, task)| {
                    let result = StepResult {
                        amount: Some(Quantity::zero()),
                        ..StepResult::default()
                    };
                    (player, (task, result))
                })
                .collect::<BTreeMap<_, _>>()
        })
    } else {
        None
    };
    let mut result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    let mut outcomes = Vec::new();
    let mut discarded = Vec::new();
    for receipt in batch.into_iter().flat_map(|batch| &batch.occurrences) {
        let EventFacts {
            movements,
            action: Some(action),
            ..
        } = &receipt.actual
        else {
            return Err("unexpected kernel movement receipt".into());
        };
        let [movement] = movements.as_slice() else {
            return Err("unexpected kernel movement cardinality".into());
        };
        let (player, facts) = match action {
            ZoneAction::Sacrifice { player } => {
                outcomes.push(InstructionOutcome::Sacrificed {
                    player: *player,
                    movement: Some(movement.clone()),
                });
                (*player, None)
            }
            ZoneAction::Discard { player, .. } => {
                discarded.push(movement.clone());
                (*player, txn.public_move_characteristics(movement, batch)?)
            }
            ZoneAction::Mill { .. } => return Err("unexpected kernel movement action".into()),
        };
        let actual = match &mut members {
            Some(members) => &mut members.get_mut(&player).ok_or("unbound discard actor")?.1,
            None => &mut result,
        };
        actual.events.push(receipt.id.clone());
        actual.record_move(player, movement, facts, departed_facts(movement, batch));
    }
    if let Some(members) = members {
        for (_, (task, result)) in members {
            txn.record_result(&task, result)?;
        }
        return txn.complete_evaluated(task, None, [InstructionOutcome::Effect { actual: None }]);
    }
    if let Some(Verb::Discard { player, .. }) = txn.node_at(task)?.0.verb()
        && !player.is_group()
        && let Resolved::Present(players) = txn.evaluated_players(task, player)?
        && let [player] = players.as_slice()
    {
        outcomes.push(InstructionOutcome::Discarded {
            player: *player,
            movements: discarded,
        });
    }
    if outcomes.is_empty() {
        outcomes.push(InstructionOutcome::Effect { actual: None });
    }
    txn.complete_evaluated(task, Some(result), outcomes)
}
fn validate_collect(txn: &RulesTxn, task: &Task, progress: &StepProgress) -> Result<(), String> {
    let StepProgress::Collect {
        remaining,
        chosen,
        count,
        shown,
    } = progress
    else {
        return Err("missing sacrifice collection".into());
    };
    let (node, _) = txn.node_at(task)?;
    let (_, operands) = node
        .verb()
        .and_then(Verb::evaluated)
        .ok_or("missing collection signature")?;
    let player = match operands {
        Evaluated::Sacrifice { player, .. }
            if *shown == Some(mtg_contracts::PickFate::Sacrificed) =>
        {
            player
        }
        Evaluated::Discard {
            player,
            amount,
            up_to,
            random: false,
            what: None,
        } if shown.is_none() && (amount.is_some() || up_to) => {
            let bound = (amount, up_to);
            return txn.validate_private_choices(task, player, remaining, chosen, count, bound);
        }
        _ => return Err("invalid object collection mode".into()),
    };
    let seating = &txn.state.rules.original_seating;
    let order = txn.apnap_seats().collect::<Vec<_>>();
    let position = |p: &PlayerId| order.iter().position(|q| q == p);
    let per_player = count.to_u32().unwrap_or(u32::MAX) as usize;
    if *count <= Quantity::zero()
        || operands.designated().is_some()
        || remaining
            .iter()
            .chain(chosen.iter().map(|(p, _)| p))
            .any(|p| !seating.contains(p))
        || remaining
            .windows(2)
            .any(|w| position(&w[0]) >= position(&w[1]))
        || chosen.iter().any(|(p, _)| remaining.contains(p))
        || chosen
            .chunk_by(|a, b| a.0 == b.0)
            .any(|group| group.len() > per_player)
        || chosen.iter().map(|(_, o)| o).collect::<BTreeSet<_>>().len() != chosen.len()
        || chosen
            .iter()
            .any(|(_, o)| !txn.state.rules.cards.contains_key(&o.card))
    {
        return Err("invalid object collection".into());
    }
    if let Resolved::Present(players) = txn.evaluated_players(task, player)?
        && remaining
            .iter()
            .any(|p| !players.contains(p) && txn.is_live(*p))
    {
        return Err("object collection names another player".into());
    }
    Ok(())
}
