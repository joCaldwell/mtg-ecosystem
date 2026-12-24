use super::*;

impl RulesTxn {
    /// CR 106.4, 106.6: credit `units` and retain the exact producer in the
    /// committed occurrences.
    #[inline]
    pub(in crate::engine) fn credit_mana_production(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        cause: BatchCause,
        units: ManaUnits,
        activation: Option<(
            ManaAbilityIdentity<ObjectId, crate::EffectKey>,
            Option<&ManaActivationReceipt>,
        )>,
    ) -> Result<Option<OccurrenceResult>, String> {
        credit_mana_production(self, player, source, cause, units, activation)
    }

    /// CR 106.3: what mana that `source` makes now remembers of it.
    pub(super) fn source_marks(&self, source: ObjectId) -> Result<SourceMarks, String> {
        Ok(SourceMarks::of(&*self.structural_characteristics(source)?))
    }

    #[inline]
    pub(super) fn produce_mana_units(
        &mut self,
        a: ManaActivation,
        units: Vec<(Color, Quantity)>,
    ) -> Result<(), String> {
        produce_mana_units(self, a, units)
    }

    #[inline]
    pub(super) fn finish_mana_ability(&mut self, a: ManaActivation) -> Result<(), String> {
        finish_mana_ability(self, a)
    }

    #[inline]
    pub(in crate::engine) fn resume_mana(
        &mut self,
        resume: Frame,
        receipts: Vec<ManaActivationReceipt>,
    ) -> Result<(), String> {
        resume_mana(self, resume, receipts)
    }

    /// CR 734.1: reverse each reversible receipt, newest first, and return
    /// the receipts that stay, in their original order.
    #[inline]
    pub(in crate::engine) fn undo_mana_receipts(
        &mut self,
        player: PlayerId,
        receipts: &[ManaActivationReceipt],
    ) -> Result<Vec<ManaActivationReceipt>, String> {
        undo_mana_receipts(self, player, None, receipts)
    }

    /// `undo_mana_receipts` for the activations made while casting `cast`.
    #[inline]
    pub(in crate::engine) fn undo_cast_mana(
        &mut self,
        player: PlayerId,
        cast: StackId,
        receipts: &[ManaActivationReceipt],
    ) -> Result<Vec<ManaActivationReceipt>, String> {
        undo_cast_mana(self, player, cast, receipts)
    }

    #[inline]
    pub(in crate::engine) fn reverse_mana_activation(
        &mut self,
        r: &ManaActivationReceipt,
    ) -> Result<EventFacts, String> {
        reverse_mana_activation(self, r)
    }

    #[inline]
    pub(in crate::engine) fn revalidate_mana_departure(&mut self) -> Result<(), String> {
        revalidate_mana_departure(self)
    }

    #[inline]
    pub(crate) fn validate_nested_mana_frame(&self, frame: &Frame) -> Result<(), String> {
        validate_nested_mana_frame(self, frame)
    }
}

/// CR 614.15: preview the same tap replacement as AddMana without
/// committing a replacement or attributing separate triggers to this tap.
pub(in crate::engine) fn tap_mana_amount(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    n: Quantity,
) -> Result<Option<Quantity>, String> {
    let member = replacement::QuantityMember::Mana {
        source,
        activator: player,
        recipient: player,
    };
    let applied = txn.replace_quantity(member, &n, false)?;
    Ok((applied.amount == n).then_some(n))
}

pub(super) fn activated_amount(
    txn: &RulesTxn,
    a: &ManaActivation,
    n: Quantity,
) -> Result<Option<Quantity>, String> {
    let paid = a.paid.as_deref().ok_or("unpaid mana ability")?;
    if paid.own_tap_facts.is_some() {
        tap_mana_amount(txn, a.player, a.source, n)
    } else {
        Ok(Some(n))
    }
}

#[allow(clippy::too_many_arguments)]
/// CR 106.3, 106.6: `units` as `source` makes them: marked by what it is
/// now, or by `last`, what it last was, if it left.
pub(in crate::engine) fn units_made(
    txn: &RulesTxn,
    source: ObjectId,
    last: Option<&ObjectBefore>,
    rule: Option<Arc<ManaUnitRule>>,
    until: ManaUntil,
    units: Vec<(Color, Quantity)>,
) -> Result<ManaUnits, String> {
    let from = if txn.current(source).is_ok() {
        txn.source_marks(source)?
    } else {
        (last_known::departed(txn, source).or(last)).map_or(SourceMarks::NONE, |facts| {
            SourceMarks::of(&facts.characteristics)
        })
    };
    let kind = |color| ManaKind {
        rule: rule.clone(),
        color,
        from,
        until,
    };
    Ok((units.into_iter())
        .map(|(color, amount)| (kind(color), amount))
        .collect())
}

fn credit_mana_production(
    txn: &mut RulesTxn,
    player: PlayerId,
    source: ObjectId,
    cause: BatchCause,
    units: ManaUnits,
    activation: Option<(
        ManaAbilityIdentity<ObjectId, crate::EffectKey>,
        Option<&ManaActivationReceipt>,
    )>,
) -> Result<Option<OccurrenceResult>, String> {
    if units.is_empty() {
        return Ok(None);
    }
    let tap = activation
        .is_some_and(|(ability, _)| matches!(ability, ManaAbilityIdentity::Intrinsic { .. }));
    let evidence = activation.map(|(ability, paid)| ManaActivationEvidence {
        ability,
        source,
        activator: player,
        tap: if tap {
            Some(EventId {
                occurrence: OccurrenceId {
                    batch: txn.state.rules.next_batch_id,
                    path: vec![0],
                },
                member: 0,
            })
        } else {
            paid.and_then(|receipt| receipt.own_tap.clone())
        },
    });
    let production = EventGroup::Occurrence {
        proposed: ProposedEvent::AddMana {
            player,
            source,
            units,
            activation: evidence,
        },
    };
    let group = if tap {
        EventGroup::Ordered {
            children: vec![
                EventGroup::Occurrence {
                    proposed: ProposedEvent::Tap { object: source },
                },
                production,
            ],
        }
    } else {
        production
    };
    let mut batch = match activation {
        Some((_, paid)) => txn.commit_activated_mana(cause, group, paid)?,
        None if matches!(cause, BatchCause::TriggeredMana { .. }) => {
            txn.commit_activated_mana(cause, group, None)?
        }
        None => txn.commit_batch(cause, group)?,
    };
    batch
        .occurrences
        .pop()
        .map(Some)
        .ok_or_else(|| "mana production did not commit".into())
}

fn produce_mana_units(
    txn: &mut RulesTxn,
    mut a: ManaActivation,
    units: Vec<(Color, Quantity)>,
) -> Result<(), String> {
    let cause = a.cause();
    let receipt = a.paid.as_mut().ok_or("unpaid mana ability")?;
    // CR 113.7a: a sacrifice cost can move the source, but production
    // retains the incarnation that activated the ability.
    let source = a.source;
    let kind = match receipt.source.entry_selection {
        Some(EntrySelection::CreatureType { kind }) => Some(kind),
        _ => None,
    };
    let rule = a
        .ability
        .spend_restriction
        .clone()
        // CR 603.7e: the activated object is the delayed trigger's source.
        .map(|rule| {
            Arc::new(
                rule.bind_creature_type(kind)
                    .bind_origin(triggers::mana_origin(a.source)),
            )
        });
    let units = units_made(
        txn,
        source,
        Some(&receipt.source),
        rule,
        a.ability.until,
        units,
    )?;
    if let Some(occurrence) = txn.credit_mana_production(
        a.player,
        source,
        cause,
        units,
        Some((a.slot.identity(), Some(receipt))),
    )? {
        receipt.retain_production(&occurrence, None)?;
        a.children = txn.take_mana_children(&occurrence.id, receipt)?;
    }
    let Some(then) = &a.ability.then else {
        return txn.finish_mana_ability(a);
    };
    let last = &a.paid.as_deref().ok_or("unpaid mana ability")?.source;
    let origin = query::mana_origin(txn, last, a.slot)?;
    let body = replacement::body::of_mana_ability(txn, a.player, source, origin, then, last)?;
    replacement::body::queue(txn, [body])?;
    a.stage = ManaStage::Steps;
    txn.rules_mut().frame = Frame::ManaAbility {
        activation: Box::new(a),
    };
    Ok(())
}

/// CR 120.3a: the hit a step of `source` deals its controller, before any
/// replacement. `source_handles` is empty when an offer only reads it.
pub(super) fn mana_step_damage(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    amount: Quantity,
    source_handles: Vec<publish::StoredObjectHandle>,
) -> Result<effects::PreparedDamage, String> {
    Ok(effects::PreparedDamage {
        source_appearance: None,
        source_handles,
        id: DamageId(0),
        source: txn.object_before(source)?,
        controller: player,
        original_recipient: DamageRecipient::Player { player },
        recipient: DamageRecipient::Player { player },
        original_amount: amount.clone(),
        amount,
        applied: vec![],
    })
}

/// Returns to what a departure left of the payment `resume` made mana for.
pub(super) fn abandon_mana_resume(txn: &mut RulesTxn, resume: Frame) -> Result<(), String> {
    let priority = matches!(resume, Frame::Priority);
    txn.rules_mut().frame = resume;
    if priority {
        txn.rules_mut().passes.clear();
        txn.stabilize()?;
    }
    Ok(())
}

pub(super) fn mana_resume_available(
    txn: &RulesTxn,
    resume: &Frame,
    player: PlayerId,
) -> Result<bool, String> {
    Ok(txn.is_live(player)
        && txn.mana_resume_player(resume, player)
        && match txn.underlying_mana_frame(resume)? {
            Frame::Priority => txn.state.rules.priority == player,
            Frame::ResolutionPayment { payment, .. } => {
                payment.payer == player && payment.stage == ResolutionPaymentStage::Mana
            }
            Frame::SpecialAction { payment } => {
                payment.player == player && payment.stage == face_down::SpecialStage::Mana
            }
            Frame::DeclarationPayment { payment } => {
                payment.player == player
                    && payment.stage == declaration_cost::DeclarationPaymentStage::Mana
            }
            Frame::Mana { cast } => txn
                .top()
                .is_ok_and(|top| top.id == cast.stack_id && top.controller == player),
            _ => false,
        })
}

fn finish_mana_ability(txn: &mut RulesTxn, mut a: ManaActivation) -> Result<(), String> {
    let receipt = a.paid.take().ok_or("unpaid mana ability")?;
    txn.continue_mana_children(
        ManaChildren::new(*receipt, a.receipts, a.resume, a.children),
        None,
    )
}

/// Leaves the activations a payment has made with the payment `resume`, or
/// says that `resume` is none: the payment ended as its payer left.
fn retain_mana_receipts(
    txn: &mut RulesTxn,
    resume: &mut Frame,
    receipts: Vec<ManaActivationReceipt>,
) -> Result<bool, String> {
    let of_payment = match resume {
        Frame::ManaAbility { activation } => &mut activation.receipts,
        Frame::Mana { cast } => &mut cast.mana_activations,
        Frame::ResolutionPayment { payment, .. }
            if payment.stage == ResolutionPaymentStage::Mana =>
        {
            &mut payment.receipts
        }
        Frame::SpecialAction { payment } if payment.stage == face_down::SpecialStage::Mana => {
            &mut payment.receipts
        }
        Frame::DeclarationPayment { payment }
            if payment.stage == declaration_cost::DeclarationPaymentStage::Mana =>
        {
            &mut payment.receipts
        }
        Frame::Priority => {
            // CR 117.4: a mana activation interrupts the pass round.
            if !receipts.is_empty() {
                txn.rules_mut().passes.clear();
            }
            return Ok(true);
        }
        _ => return Ok(false),
    };
    of_payment.extend(receipts);
    Ok(true)
}

fn resume_mana(
    txn: &mut RulesTxn,
    mut resume: Frame,
    receipts: Vec<ManaActivationReceipt>,
) -> Result<(), String> {
    if !retain_mana_receipts(txn, &mut resume, receipts)? {
        return Err("invalid mana continuation".into());
    }
    txn.rules_mut().frame = resume;
    if matches!(txn.state.rules.frame, Frame::Priority) {
        return Ok(txn.stabilize()?);
    }
    txn.revalidate_special_action_departure()?;
    txn.revalidate_declaration_payment_departure()?;
    txn.revalidate_resolution_payment_departure()
}

/// `undo_mana_receipts` for the activations made while casting `cast`.
fn undo_cast_mana(
    txn: &mut RulesTxn,
    player: PlayerId,
    cast: StackId,
    receipts: &[ManaActivationReceipt],
) -> Result<Vec<ManaActivationReceipt>, String> {
    undo_mana_receipts(txn, player, Some(cast), receipts)
}

fn undo_mana_receipts(
    txn: &mut RulesTxn,
    player: PlayerId,
    cast: Option<StackId>,
    receipts: &[ManaActivationReceipt],
) -> Result<Vec<ManaActivationReceipt>, String> {
    // CR 734.1: each legal mana ability may be reversed on its own unless
    // its mana was spent on a mana ability that stays. Newest first, the
    // mana each kept one spent stays owed, and an older producer of that
    // kind stays to pay it.
    let mut kept = Vec::new();
    let mut owed = ManaUnits::new();
    for r in receipts.iter().rev() {
        let mut feeds_kept = false;
        for unit in r.credits.iter().flat_map(|credit| &credit.units) {
            feeds_kept |= !owed.take(&unit.kind, &unit.amount).is_zero();
        }
        let keep = |owed: &mut ManaUnits, kept: &mut Vec<_>| {
            owed.add_all(&r.spent);
            kept.push(r.clone());
        };
        if r.kept || feeds_kept || !txn.is_live(player) {
            keep(&mut owed, &mut kept);
            continue;
        }
        let mut trial = txn.fork();
        trial.in_rule_step = true;
        let reversed = trial.commit(
            ProposedEvent::ReverseManaActivation {
                receipt: Box::new(r.clone()),
            },
            match cast {
                Some(stack_id) => BatchCause::CastReversal { stack_id, player },
                None => BatchCause::ManaActivation {
                    decision_id: txn.state.rules.revision,
                    player,
                    source: r.source.object,
                },
            },
        );
        match reversed {
            Ok(_) => txn.commit_staged_state(trial),
            Err(_) => keep(&mut owed, &mut kept),
        }
    }
    kept.reverse();
    Ok(kept)
}

/// CR 734.1: the inverse must recover the exact pre-cost rules. IDs and
/// charged journal space remain allocated when an action is reversed.
pub(super) fn has_exact_cost_inverse(
    prior: &RulesTxn,
    settled: &RulesTxn,
    receipt: &ManaActivationReceipt,
) -> bool {
    let mut trial = settled.fork();
    if apply_mana_reversal(&mut trial, receipt).is_err() {
        return false;
    }
    let before = &prior.state.rules;
    let after = trial.rules_mut();
    after.next_batch_id = before.next_batch_id;
    after.next_event_sequence = before.next_event_sequence;
    after.next_trigger_id = before.next_trigger_id;
    after.retained_auxiliary_charge = before.retained_auxiliary_charge;
    trial.state.rules == *before
}

fn reverse_mana_activation(
    txn: &mut RulesTxn,
    r: &ManaActivationReceipt,
) -> Result<EventFacts, String> {
    if r.sacrificed || r.chosen_sacrifice.is_some() {
        // Restoring a sacrificed permanent can reconcile control and emit a
        // further movement. Publish that inverse only if it all succeeds.
        let mut staged = txn.fork();
        staged.in_rule_step = txn.in_rule_step;
        let result = apply_mana_reversal(&mut staged, r)?;
        txn.commit_staged_state(staged);
        return Ok(result);
    }
    apply_mana_reversal(txn, r)
}

fn apply_mana_reversal(
    txn: &mut RulesTxn,
    r: &ManaActivationReceipt,
) -> Result<EventFacts, String> {
    if r.kept || !txn.is_live(r.player) {
        return Err("mana activation cannot be reversed".into());
    }
    txn.validate_mana_condition_receipt(r.player, r.source.object, r)?;
    if txn
        .state
        .rules
        .pending_triggers
        .iter()
        .any(|trigger| r.affects_trigger(trigger) != r.pending_triggers.contains(&trigger.id))
    {
        return Err("mana reversal pending triggers changed".into());
    }
    let mut accounts = BTreeMap::new();
    for credit in r.credits.iter().rev() {
        if !txn.is_live(credit.player) {
            continue;
        }
        let player = accounts
            .entry(credit.player)
            .or_insert_with(|| txn.state.rules.players[credit.player.0 as usize].clone());
        player.mana = (player.mana)
            .without(&credit.units)
            .ok_or("produced mana already spent")?;
    }
    let payer = accounts
        .entry(r.player)
        .or_insert_with(|| txn.state.rules.players[r.player.0 as usize].clone());
    // CR 734.1. Undo runs in reverse, so a later sacrifice has already
    // been undone. Restore the payer's balance without a placement event.
    if let Some(paid) = &r.energy_payment {
        payer
            .counters
            .entry(mtg_contracts::kir::PlayerCounterKind::Energy)
            .or_default()
            .add(&paid.amount);
    }
    payer.mana.add_all(&r.spent);

    // CR 400.7, 734.1: a reversal can untap only the paid incarnation.
    let mut members = Vec::new();
    for tap in &r.written_taps {
        if tap.object != r.source.object
            && let Ok(object) = txn.current(tap.object)
            && object.zone == Zone::Battlefield
        {
            if !object.tapped {
                return Err("mana reversal chosen permanent changed".into());
            }
            members.push(tap.object.card);
        }
    }
    let mut restore_source = None;
    let mut sacrifice = None;
    if txn.is_live(r.source.owner) {
        let now = txn.state.rules.objects.get(&r.source.object.card);
        if let Some(destination) = r.sacrifice_destination()? {
            let now = now.ok_or("missing sacrificed source")?;
            if now.id.incarnation
                != r.source
                    .object
                    .incarnation
                    .checked_add(1)
                    .ok_or("incarnation overflow")?
                || now.id.face != CardFace::Front
                || now.zone != destination
            {
                return Err("sacrificed mana source changed".into());
            }
            sacrifice = Some((now.id, destination));
        } else {
            let now = now.ok_or("missing surviving mana source")?;
            if now.id == r.source.object {
                let source_must_be_tapped = r.own_tap.is_some()
                    || r.written_taps
                        .iter()
                        .any(|tap| tap.object == r.source.object);
                if now.zone != Zone::Battlefield || (source_must_be_tapped && !now.tapped) {
                    return Err("mana reversal source changed".into());
                }
                let mut restored = now.clone();
                if source_must_be_tapped {
                    restored.tapped = r.source.tapped;
                }
                // CR 734: exact restoration bypasses placement/replacement.
                restored.plus_one_counters = r.source.plus_one_counters.clone();
                restored.counters = r.source.counters.clone();
                restore_source = Some(restored);
            }
        }
    }
    let rules = txn.rules_mut();
    for (player, account) in accounts {
        let current = &mut rules.players[player.0 as usize];
        current.counters = account.counters;
        current.mana = account.mana;
    }
    for member in members {
        rules
            .objects
            .get_mut(&member)
            .expect("checked reversal member")
            .tapped = false;
    }
    if let Some(restored) = restore_source {
        rules.objects.insert(restored.id.card, restored);
    }
    if let Some((successor, destination)) = sacrifice {
        // CR 734.1/800.4c: restore the exact source row, then derive
        // control from surviving exact-incarnation effects.
        txn.remove_graveyard_member(successor, destination)?;
        txn.rules_mut()
            .objects
            .insert(successor.card, r.source.restored_object());
        txn.reconcile_controllers()?;
    }
    if let Some(paid) = &r.chosen_sacrifice {
        paid.restore_departure(txn, r)?;
    }
    if let Some(object) = r.sacrificed_object() {
        last_known::forget_undone(txn.rules_mut(), object);
    }
    if let Some(handles) = &r.sacrifice_handles
        && let Some(object) = r.sacrificed_object()
        && txn
            .current(object)
            .is_ok_and(|row| row.zone == Zone::Battlefield)
    {
        txn.restore_issued_object_handles(object, handles)?;
    }
    // The ledger inverse was checked by validate_mana_condition_receipt.
    r.ledger.revert(&mut txn.rules_mut().history)?;
    if let Some(k) = r.ability_use {
        txn.rules_mut().mana_ability_uses.remove(&k);
    }
    // A reversed cost's triggers never triggered, so their once-each-turn
    // uses are released with them (CR 734.1). Undo synthesizes nothing.
    let released = txn
        .state
        .rules
        .pending_triggers
        .iter()
        .filter(|t| r.pending_triggers.contains(&t.id))
        .filter_map(RulesTxn::trigger_use)
        .collect::<Vec<_>>();
    for key in released.into_iter().chain(r.child_uses.iter().copied()) {
        txn.rules_mut().trigger_uses.remove(&key);
    }
    txn.rules_mut()
        .pending_triggers
        .retain(|t| !r.pending_triggers.contains(&t.id));
    Ok(EventFacts {
        player: Some(r.player),
        object: Some(r.source.object),
        ..Default::default()
    })
}

fn revalidate_mana_departure(txn: &mut RulesTxn) -> Result<(), String> {
    if let Frame::ManaSourceChoice {
        player,
        source,
        scope,
        resume: _,
    } = &txn.state.rules.frame
    {
        // Copies, so the choice can be discarded while they are in use.
        let (player, source, scope) = (*player, *source, *scope);
        let (player, source, scope) = (&player, &source, &scope);
        let invalid = if *scope == ManaSourceScope::Mixed {
            match txn.mixed_mana_choices(*player, *source) {
                Err(_) => true,
                Ok(choices) => {
                    let selected =
                        txn.state
                            .rules
                            .pending
                            .as_ref()
                            .and_then(|input| match input.one() {
                                Ok(Candidate::ManaAbility { ability }) => Some(*ability),
                                _ => None,
                            });
                    if let Some(ability) = selected
                        && choices.contains(&ability)
                    {
                        false
                    } else {
                        txn.rules_mut().pending = None;
                        // CR 605.3a: the choice stands while the source
                        // still offers one and a payable ability remains.
                        !txn.mana_ability_selection(*source).unwrap_or(false)
                    }
                }
            }
        } else {
            txn.mana_source_colors(*player, *source, *scope).is_err()
        };
        if invalid && let Frame::ManaSourceChoice { resume, .. } = &txn.state.rules.frame {
            let resume = txn.saved_frame(*resume)?.clone();
            let rules = txn.rules_mut();
            rules.pending = None;
            rules.frame = resume;
        }
    }
    let mut f = &txn.state.rules.frame;
    if let Frame::ManaSourceChoice { resume, .. } = f {
        f = txn.saved_frame(*resume)?;
    }
    let mut invalid = false;
    while let Frame::ManaAbility { activation: a } = f {
        invalid |= !txn.is_live(a.player)
            || (a.paid.is_none()
                && txn
                    .validate_permanent_mana_costs(a.player, a.source, a.slot())
                    .is_err())
            || a.order.as_ref().is_some_and(|order| {
                txn.bound_mana_payment(a, order)
                    .map_or(true, |payment| payment.orders(txn).is_empty())
            });
        f = txn.saved_frame(a.resume)?;
    }
    if let Frame::Mana { cast } = f {
        invalid |= match txn.state.rules.stack.last() {
            None => true,
            Some(top) => {
                top.id != cast.stack_id || (txn.target_legality(top)?.iter().flatten()).any(|v| !v)
            }
        };
    }
    if invalid {
        if let Frame::ManaSourceChoice { resume, .. } = &txn.state.rules.frame {
            let resume = txn.saved_frame(*resume)?.clone();
            txn.rules_mut().frame = resume;
        }
        while let Frame::ManaAbility { activation } = &txn.state.rules.frame {
            let mut a = ManaActivation::clone(activation);
            if let Some(mut receipt) = a.paid.take() {
                receipt.retain_pending(&txn.state.rules.pending_triggers);
                a.receipts.push(*receipt);
            }
            let kept = txn.undo_mana_receipts(a.player, &a.receipts)?;
            let mut resume = txn.saved_frame(a.resume)?.clone();
            retain_mana_receipts(txn, &mut resume, kept)?;
            txn.rules_mut().frame = resume;
        }
        txn.rules_mut().pending = None;
    }
    if let Frame::ManaAbility { activation } = &txn.state.rules.frame
        && let Some(selection) = &activation.order
    {
        let payment = txn.bound_mana_payment(activation, selection)?;
        let mut selection = selection.clone();
        if refresh_order(&payment.orders(txn), &mut selection.order) {
            let mut activation = ManaActivation::clone(activation);
            activation.order = Some(selection);
            let rules = txn.rules_mut();
            rules.pending = None;
            rules.frame = Frame::ManaAbility {
                activation: Box::new(activation),
            };
        }
    }
    // CR 800.4a: a departed permanent no longer pays the written tap
    // cost. Ask again unless the whole answer still stands.
    if let Frame::ManaAbility { activation } = &txn.state.rules.frame
        && activation.stage == ManaStage::TapObject
    {
        let pending = txn.state.rules.pending.as_ref();
        if pending.is_some_and(|input| txn.mana_cost_picks(activation, input).is_err()) {
            txn.rules_mut().pending = None;
        }
    }
    // CR 106.7: a departure can remove a land that defined a "could
    // produce" type. The paid ability then has less to choose from, or adds
    // no mana.
    if let Frame::ManaAbility { activation } = &txn.state.rules.frame
        && activation.stage == ManaStage::Color
        && txn.is_live(activation.player)
        && let ManaQuestion::Nothing { units } = txn.activation_question(activation)?
    {
        let a = ManaActivation::clone(activation);
        txn.rules_mut().pending = None;
        return txn.produce_mana_units(a, units);
    }
    if let Frame::ManaTrigger { mana } = &txn.state.rules.frame
        && txn.mana_child_departed(mana)?
    {
        let mana = mana.as_ref().clone();
        txn.rules_mut().pending = None;
        return txn.continue_mana_children(mana, None);
    }
    txn.revalidate_resolution_payment_departure()
}

fn validate_nested_mana_frame(txn: &RulesTxn, frame: &Frame) -> Result<(), String> {
    let mut f = txn.activation_settlement_frame(frame)?;
    if let Frame::ManaTrigger { mana } = f {
        txn.validate_mana_children_choice(mana)?;
        f = txn.saved_frame(mana.resume)?;
    }
    let mut open = Vec::new();
    if let Frame::ManaSourceChoice {
        player,
        source,
        scope,
        resume,
    } = f
    {
        if match scope {
            ManaSourceScope::Mixed => txn.mixed_mana_choices(*player, *source)?.is_empty(),
            ManaSourceScope::Intrinsic => {
                txn.mana_source_colors(*player, *source, *scope)?.len() < 2
            }
        } || !txn.mana_resume_player(txn.saved_frame(*resume)?, *player)
        {
            return Err("mana source choice snapshot invariant".into());
        }
        f = txn.saved_frame(*resume)?;
    }
    while let Frame::ManaAbility { activation: a } = f {
        if !txn.is_live(a.player)
            || open.contains(&(a.source, a.slot))
            || !txn.activation_matches(a)?
            || !txn.mana_resume_player(txn.saved_frame(a.resume)?, a.player)
            || matches!(a.stage, ManaStage::Color | ManaStage::Steps) != a.paid.is_some()
            || a.stage == ManaStage::Steps && a.ability.then.is_none()
            || a.stage != ManaStage::Steps && !a.children.is_empty()
            || a.stage != ManaStage::TapObject && !a.spending.is_empty()
            || !a.hybrid_bound()
            // A lock belongs only to a priced ability and carries no tax
            // or life (a mana ability's life is printed).
            || (a.cost_lock.is_some() && a.payment_cost()?.is_none())
            || a.cost_lock.as_ref().is_some_and(|lock| lock.life().is_some())
            || (a.stage == ManaStage::Order) != a.order.is_some()
            // CR 601.2b, 601.2g-h: the count is announced first, then a mana
            // cost (if any) is paid in the ability's own window.
            || (a.counter_count.is_some()
                != (a.ability.costs.chosen_counter_removal().is_some()
                    && a.stage != ManaStage::CounterCount))
            || (a.ability.costs.chosen_counter_removal().is_some()
                && (!matches!(
                    a.stage,
                    ManaStage::CounterCount
                        | ManaStage::Order
                        | ManaStage::Color
                        | ManaStage::Steps
                ) && !(a.payment_cost()?.is_some()
                    && matches!(a.stage, ManaStage::Payment | ManaStage::Spend))
                    || (!a.receipts.is_empty()
                        && (a.stage == ManaStage::CounterCount || a.payment_cost()?.is_none()))))
            || (a.stage == ManaStage::CounterCount && txn.permanent_mana_request(a)?.is_none())
            // CR 601.2h: they are picked once the mana for the cost is.
            || a.stage == ManaStage::TapObject && a.asks().is_none()
            || a.stage == ManaStage::Payment && !a.owes_mana()?
            || (a.stage == ManaStage::TapObject && txn.mana_cost_request(a)?.is_none())
            || (a.stage == ManaStage::Hybrid && !a.receipts.is_empty())
            || a.receipts.iter().any(|r| r.player != a.player)
        {
            return Err("nested mana snapshot invariant".into());
        }
        open.push((a.source, a.slot));
        txn.validate_mana_receipt_conditions(&a.receipts)?;
        if a.paid.is_none()
            && let Some(amount) = a.ability.costs.energy()
        {
            activate::check_energy_budget(txn, txn.saved_frame(a.resume)?, a.player, amount)?;
        }
        if let Some(selection) = &a.order {
            let payment = txn.bound_mana_payment(a, selection)?;
            validate_order_representative(&payment.orders(txn), selection.order.as_deref())?;
        }
        // The suspended ability's own receipt names this exact printed
        // ability: it carries evidence exactly when that ability has a
        // condition.
        if let Some(paid) = &a.paid {
            if paid.ability != a.slot().identity()
                || paid.energy_payment.as_ref().map(|p| &p.amount) != a.ability.costs.energy()
                || !txn.mana_receipt_tap_matches(&a.ability, paid)
                || paid.kept != paid.keeps_payment(&a.ability)
            {
                return Err("snapshot mana tap evidence invariant".into());
            }
            if a.ability.condition.is_some()
                != paid
                    .condition
                    .as_ref()
                    .is_some_and(|e| Some(e.index) == a.printed_index())
            {
                return Err("snapshot activation condition evidence invariant".into());
            }
            txn.validate_mana_condition_receipt(a.player, a.source, paid)?;
        }
        f = txn.saved_frame(a.resume)?;
    }
    if matches!(f, Frame::ManaSourceChoice { .. }) {
        return Err("buried mana source choice continuation".into());
    }
    Ok(())
}
