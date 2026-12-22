use super::*;

impl RulesTxn {
    #[inline]
    pub(super) fn mana_count(
        &self,
        player: PlayerId,
        zone: &mtg_contracts::kir::ZoneExpr,
        filter: &mtg_contracts::kir::Pred,
    ) -> usize {
        mana_count(self, player, zone, filter)
    }

    /// CR 608.2h: the immediate route has a controller and a live source
    /// binding, but no resolving stack entry.
    #[inline]
    pub(in crate::engine) fn immediate_mana_count(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        operand: &Amount,
    ) -> Result<Quantity, String> {
        immediate_mana_count(self, player, source, operand)
    }

    /// CR 106.4, 608.2h: resolve a fixed or chosen production, reading a
    /// repeated count once in the binding context supplied by the caller.
    #[inline]
    pub(in crate::engine) fn mana_production_units(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        production: &ManaProduction,
        color: Option<Color>,
        read_count: impl FnOnce(&Amount) -> Result<Quantity, String>,
    ) -> Result<Vec<(Color, Quantity)>, String> {
        mana_production_units(self, player, source, production, color, read_count)
    }

    #[inline]
    pub(super) fn combination_split(
        &self,
        a: &ManaActivation,
    ) -> Result<Option<(Vec<Color>, Quantity)>, String> {
        combination_split(self, a)
    }

    #[inline]
    pub(super) fn resolve_mana_ability(
        &mut self,
        a: ManaActivation,
        choice: Option<&Candidate<Rules>>,
    ) -> Result<(), String> {
        resolve_mana_ability(self, a, choice)
    }

    /// CR 106.4, 106.6: credit actual units with their already bound rule
    /// and retention (`kept`, CR 500.5) and retain the exact producer in
    /// the committed occurrences.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(in crate::engine) fn credit_mana_production(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        restriction: Option<ManaUnitRule>,
        kept: bool,
        cause: BatchCause,
        units: Vec<(Color, Quantity)>,
        activation: Option<(
            ManaAbilityIdentity<ObjectId, crate::EffectKey>,
            Option<&ManaActivationReceipt>,
        )>,
    ) -> Result<Option<OccurrenceResult>, String> {
        credit_mana_production(
            self,
            player,
            source,
            restriction,
            kept,
            cause,
            units,
            activation,
        )
    }

    #[inline]
    pub(super) fn produce_mana_units(
        &mut self,
        a: ManaActivation,
        units: Vec<(Color, Quantity)>,
    ) -> Result<(), String> {
        produce_mana_units(self, a, units)
    }

    /// CR 605.3b, 608.2c: the riders, in printed order, after the mana is
    /// added. Damage runs through the ordinary damage transaction (CR 615,
    /// 616), whose continuation resumes here with the next rider.
    #[inline]
    pub(super) fn perform_mana_riders(&mut self, a: ManaActivation) -> Result<(), String> {
        perform_mana_riders(self, a)
    }

    /// CR 120.3a: the source deals the damage to its controller through the
    /// ordinary damage transaction, which the step dispatcher advances like
    /// any other: replacement and prevention effects apply (CR 615, 616) and
    /// the activation stays suspended in the transaction until it commits.
    #[inline]
    pub(super) fn begin_mana_rider_damage(
        &mut self,
        a: ManaActivation,
        amount: Quantity,
    ) -> Result<(), String> {
        begin_mana_rider_damage(self, a, amount)
    }

    /// The damage transaction committed: perform the remaining riders, or,
    /// if the payer or the payment it suspended departed meanwhile, keep the
    /// legal activation and return to the retained frame (CR 734.1, 800.4a).
    #[inline]
    pub(in crate::engine) fn resume_mana_riders(
        &mut self,
        a: ManaActivation,
    ) -> Result<(), String> {
        resume_mana_riders(self, a)
    }

    #[inline]
    pub(super) fn mana_rider_resume_available(&self, a: &ManaActivation) -> Result<bool, String> {
        mana_rider_resume_available(self, a)
    }

    /// The suspended rider damage is exactly the activation's current rider.
    #[inline]
    pub(in crate::engine) fn validate_mana_rider_damage(
        &self,
        tx: &effects::DamageGroup,
        cause: &BatchCause,
        a: &ManaActivation,
    ) -> Result<(), String> {
        validate_mana_rider_damage(self, tx, cause, a)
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

fn mana_count(
    txn: &RulesTxn,
    player: PlayerId,
    zone: &mtg_contracts::kir::ZoneExpr,
    filter: &mtg_contracts::kir::Pred,
) -> usize {
    mana_objects(txn, player, zone, filter).count()
}

/// The objects of `zone` an immediate mana amount reads.
fn mana_objects<'a>(
    txn: &'a RulesTxn,
    player: PlayerId,
    zone: &'a mtg_contracts::kir::ZoneExpr,
    filter: &'a mtg_contracts::kir::Pred,
) -> impl Iterator<Item = ObjectId> + 'a {
    txn.state
        .rules
        .objects
        .values()
        .filter(move |object| {
            crate::query::matches_zone_pred(&txn.object_facts(object), player, zone, filter)
                .is_yes()
        })
        .map(|object| object.id)
}

enum ManaCountSource<'a> {
    Live(Option<ObjectId>),
    Settled(&'a ManaActivationReceipt),
}

/// CR 106.1a, 608.2h: a combination's listed colors and its count, read
/// once the costs are paid; none for any other production.
fn combination_split(
    txn: &RulesTxn,
    a: &ManaActivation,
) -> Result<Option<(Vec<Color>, Quantity)>, String> {
    let active = txn.active_mana_production(a.player, Some(a.source), &a.ability.production)?;
    let ManaProduction::Combination { colors, count } = active.as_ref() else {
        return Ok(None);
    };
    let count = match count.as_fixed() {
        Some(count) => count.clone(),
        None => {
            let receipt = a.paid.as_deref().ok_or("unpaid mana ability")?;
            let source = ManaCountSource::Settled(receipt);
            read_immediate_mana_count(txn, a.player, source, count)?
        }
    };
    Ok(Some((colors.clone(), count)))
}

/// Sum the actual units for each offered output. Empty production is zero,
/// and a colour-dependent count has no single amount to advertise.
pub(super) fn common_amount<T>(
    candidates: &[T],
    units: impl Fn(&T) -> Result<Vec<(Color, Quantity)>, String>,
) -> Result<Option<Quantity>, String> {
    let mut common = None;
    for candidate in candidates {
        let mut total = Quantity::zero();
        for (_, n) in units(candidate)? {
            total.add(&n);
        }
        if common.as_ref().is_some_and(|n| *n != total) {
            return Ok(None);
        }
        common = Some(total);
    }
    Ok(common)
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

fn immediate_mana_count(
    txn: &RulesTxn,
    player: PlayerId,
    source: Option<ObjectId>,
    operand: &Amount,
) -> Result<Quantity, String> {
    read_immediate_mana_count(txn, player, ManaCountSource::Live(source), operand)
}

fn read_immediate_mana_count(
    txn: &RulesTxn,
    player: PlayerId,
    source: ManaCountSource<'_>,
    operand: &Amount,
) -> Result<Quantity, String> {
    match operand {
        Amount::Count {
            set: SetExpr::Matching { zone, filter },
        } => {
            let count = txn.mana_count(player, zone, filter);
            Ok(Quantity::from(
                i64::try_from(count).map_err(|_| "mana count exceeds object limit")?,
            ))
        }
        // CR 107.1b, 208.1, 608.2h: the greatest current stat, zero when
        // nothing matches or it is negative. "Other" leaves the source out.
        greatest @ Amount::Greatest { .. }
            if let Some((SetExpr::Matching { zone, filter }, stat)) = greatest.greatest_stat() =>
        {
            let source = match source {
                ManaCountSource::Settled(receipt) => Some(receipt.source.object),
                ManaCountSource::Live(source) => source,
            };
            let other = mtg_contracts::kir::Atom::IsNot {
                object: Ref::Source,
            };
            let mut rest = filter.clone();
            rest.0.retain(|atom| *atom != other);
            let excluded = if rest.0.len() < filter.0.len() {
                Some(source.ok_or("\"other\" mana requires its source")?)
            } else {
                None
            };
            let objects = mana_objects(txn, player, zone, &rest)
                .filter(|object| Some(*object) != excluded)
                .collect();
            let greatest =
                txn.extreme_stat(objects, stat, mtg_contracts::kir::Extremum::Greatest)?;
            Ok(greatest.max(Quantity::zero()))
        }
        Amount::CountersOn {
            object: Ref::Source,
            counter: Some(counter),
        } => {
            match source {
                // CR 400.7, 608.2h: the receipt froze the source before its
                // costs, which change no counters: last known information.
                ManaCountSource::Settled(receipt) => {
                    Ok(receipt.source.counter_balance(Some(counter)))
                }
                ManaCountSource::Live(source) => {
                    let source = source.ok_or("source-counter mana requires its source")?;
                    Ok(txn.current(source)?.counter_count(counter))
                }
            }
        }
        Amount::Var {
            of:
                Ref::CostResult {
                    role: mtg_contracts::kir::StepRole::Amount,
                },
        } => match source {
            ManaCountSource::Settled(receipt) => receipt.counter_removal.as_ref(),
            ManaCountSource::Live(_) => None,
        }
        .map(|removal| removal.count.clone())
        .ok_or("missing settled mana counter removal".into()),
        Amount::Times { factor, of } => {
            let mut count = read_immediate_mana_count(txn, player, source, of)?;
            count.multiply(factor);
            Ok(count)
        }
        // CR 903.4f: read only as an activation's locked life cost.
        Amount::CommanderIdentityColors { .. } => {
            Err("commander identity colors outside an activation's life cost".into())
        }
        _ => Err("unaudited mana amount".into()),
    }
}

fn mana_production_units(
    txn: &RulesTxn,
    player: PlayerId,
    source: Option<ObjectId>,
    production: &ManaProduction,
    color: Option<Color>,
    read_count: impl FnOnce(&Amount) -> Result<Quantity, String>,
) -> Result<Vec<(Color, Quantity)>, String> {
    Ok(
        match txn
            .active_mana_production(player, source, production)?
            .as_ref()
        {
            ManaProduction::Fixed { symbols } => symbols
                .iter()
                .map(|color| (*color, Quantity::from(1)))
                .collect(),
            ManaProduction::Repeated { symbols, count } => {
                let count = read_count(count)?;
                let mut units: Vec<(Color, Quantity)> = vec![];
                if count > Quantity::zero() {
                    for &color in symbols {
                        if let Some((_, amount)) = units.iter_mut().find(|(kind, _)| *kind == color)
                        {
                            amount.add(&count);
                        } else {
                            units.push((color, count.clone()));
                        }
                    }
                }
                units
            }
            ManaProduction::ChooseDevotion {} => {
                let color = color.ok_or("devotion mana requires a chosen color")?;
                let amount = txn.devotion(player, &[color])?;
                if amount == Quantity::zero() {
                    vec![]
                } else {
                    vec![(color, amount)]
                }
            }
            // CR 106.1a: N mana of the one chosen color.
            ManaProduction::Choose { amount, .. } => {
                let amount = match amount.as_fixed() {
                    Some(amount) => amount.clone(),
                    None => read_count(amount)?,
                };
                match color {
                    Some(color) if amount > Quantity::zero() => vec![(color, amount)],
                    _ => vec![],
                }
            }
            ManaProduction::Instead { .. } => return Err("nested mana replacement".into()),
            ManaProduction::EventProducedType {} => {
                return Err("unbound event mana production".into());
            }
            // CR 106.1a: only a combination that counts zero needs no split.
            ManaProduction::Combination { count, .. } => match count.as_fixed() {
                None if read_count(count)? == Quantity::zero() => vec![],
                _ => return Err("unsplit mana combination".into()),
            },
            _ => color.into_iter().map(|c| (c, Quantity::from(1))).collect(),
        },
    )
}

/// CR 605.3b, 608.2h: no priority passes between offering a colour and
/// resolving it. Both use live counts and the same paid source evidence.
pub(super) fn activation_units(
    txn: &RulesTxn,
    a: &ManaActivation,
    choice: Option<&Candidate<Rules>>,
) -> Result<Vec<(Color, Quantity)>, String> {
    let receipt = a.paid.as_deref().ok_or("unpaid mana ability")?;
    let (production, color) = match choice {
        None => (&a.ability.production, None),
        Some(Candidate::Color { color }) => (&a.ability.production, Some(*color)),
        Some(Candidate::ManaBundle { symbols }) => (
            &ManaProduction::Fixed {
                symbols: symbols.clone(),
            },
            None,
        ),
        _ => return Err("invalid mana production choice".into()),
    };
    txn.mana_production_units(a.player, Some(a.source), production, color, |count| {
        read_immediate_mana_count(txn, a.player, ManaCountSource::Settled(receipt), count)
    })
}

fn resolve_mana_ability(
    txn: &mut RulesTxn,
    a: ManaActivation,
    choice: Option<&Candidate<Rules>>,
) -> Result<(), String> {
    let units = activation_units(txn, &a, choice)?;
    txn.produce_mana_units(a, units)
}

#[allow(clippy::too_many_arguments)]
fn credit_mana_production(
    txn: &mut RulesTxn,
    player: PlayerId,
    source: ObjectId,
    restriction: Option<ManaUnitRule>,
    kept: bool,
    cause: BatchCause,
    units: Vec<(Color, Quantity)>,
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
    let mut amounts = BTreeMap::<Color, Quantity>::new();
    for (color, amount) in units {
        amounts.entry(color).or_default().add(&amount);
    }
    let production = EventGroup::Occurrence {
        proposed: ProposedEvent::AddMana {
            player,
            source,
            buckets: amounts
                .into_iter()
                .map(|(color, amount)| ManaBucket {
                    color,
                    amount,
                    restriction: restriction.clone(),
                    kept,
                })
                .collect(),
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
    let restriction = a
        .ability
        .spend_restriction
        .clone()
        // CR 603.7e: the activated object is the delayed trigger's source.
        .map(|rule| {
            rule.bind_creature_type(kind)
                .bind_origin(triggers::mana_origin(a.source))
        });
    if let Some(occurrence) = txn.credit_mana_production(
        a.player,
        source,
        restriction,
        false,
        cause,
        units,
        Some((a.slot.identity(), Some(receipt))),
    )? {
        receipt.retain_production(&occurrence, None)?;
        a.children = txn.take_mana_children(&occurrence.id, receipt)?;
    }
    txn.perform_mana_riders(a)
}

fn perform_mana_riders(txn: &mut RulesTxn, mut a: ManaActivation) -> Result<(), String> {
    while let Some(node) = a.ability.riders.get(a.rider as usize).cloned() {
        a.rider += 1;
        let amount = |amount: &mtg_contracts::kir::Amount| {
            amount
                .as_fixed()
                .cloned()
                .ok_or_else(|| "unaudited mana rider amount".to_string())
        };
        match &node {
            Node::Do(Verb::GainLife { amount: n, .. }) => {
                txn.commit(
                    ProposedEvent::GainLife {
                        player: a.player,
                        amount: amount(n)?,
                    },
                    a.cause(),
                )?;
            }
            // CR 605.1a: the checked rider is one hit to its controller.
            Node::Do(Verb::Damage { hits, .. }) => {
                let [hit] = hits.as_slice() else {
                    return Err("unaudited mana rider".into());
                };
                let amount = amount(&hit.amount)?;
                return txn.begin_mana_rider_damage(a, amount);
            }
            _ => return Err("unaudited mana rider".into()),
        }
    }
    txn.finish_mana_ability(a)
}

/// CR 120.3a: the hit a rider of `source` deals its controller, before any
/// replacement. `source_handles` is empty when an offer only reads it.
pub(super) fn mana_rider_damage(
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

fn begin_mana_rider_damage(
    txn: &mut RulesTxn,
    a: ManaActivation,
    amount: Quantity,
) -> Result<(), String> {
    let handles = txn.capture_trigger_source_handles(a.source)?;
    let damage = mana_rider_damage(txn, a.player, a.source, amount, handles)?;
    let cause = a.cause();
    txn.propose_damage(
        DamageKind::Noncombat,
        vec![damage],
        cause,
        BatchCompletion::Mana {
            activation: Box::new(a),
        },
    )
}

fn resume_mana_riders(txn: &mut RulesTxn, a: ManaActivation) -> Result<(), String> {
    if txn.is_live(a.player) {
        txn.perform_mana_riders(a)
    } else {
        // A departed player cannot receive further riders. The matches
        // already frozen at the production still take their normal path.
        txn.finish_mana_ability(a)
    }
}

pub(super) fn abandon_mana_resume(txn: &mut RulesTxn, resume: &Frame) -> Result<(), String> {
    if let frame @ Frame::ResolutionPayment { .. } =
        frame::retained_effect_frame(&txn.state.rules.frames, resume)
    {
        txn.rules_mut().frame = frame.clone();
        return txn.revalidate_resolution_payment_departure();
    }
    if let frame @ Frame::SpecialAction { .. } = txn.underlying_mana_frame(resume)? {
        txn.rules_mut().frame = frame.clone();
        return txn.revalidate_special_action_departure();
    }
    if let frame @ Frame::DeclarationPayment { .. } = txn.underlying_mana_frame(resume)? {
        txn.rules_mut().frame = frame.clone();
        return txn.revalidate_declaration_payment_departure();
    }
    txn.rules_mut().passes.clear();
    txn.rules_mut().frame = Frame::Priority;
    Ok(txn.stabilize()?)
}

fn mana_rider_resume_available(txn: &RulesTxn, a: &ManaActivation) -> Result<bool, String> {
    mana_resume_available(txn, txn.saved_frame(a.resume)?, a.player)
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

fn validate_mana_rider_damage(
    txn: &RulesTxn,
    tx: &effects::DamageGroup,
    cause: &BatchCause,
    a: &ManaActivation,
) -> Result<(), String> {
    let [damage] = tx.entries.as_slice() else {
        return Err("invalid mana rider damage group".into());
    };
    let rider = a
        .rider
        .checked_sub(1)
        .and_then(|i| a.ability.riders.get(i as usize));
    let Some(Node::Do(Verb::Damage { hits, .. })) = rider else {
        return Err("unbound mana rider damage".into());
    };
    let [mtg_contracts::kir::DamageHit { amount, .. }] = hits.as_slice() else {
        return Err("unbound mana rider damage".into());
    };
    if a.paid.is_none()
        || !txn.activation_matches(a)?
        || amount.as_fixed() != Some(&damage.original_amount)
        || *cause != a.cause()
        || damage.original_recipient != (DamageRecipient::Player { player: a.player })
        || damage.controller != a.player
        || damage.source.object != a.source
    {
        return Err("unbound mana rider damage".into());
    }
    if txn.mana_rider_resume_available(a)? {
        txn.validate_nested_mana_frame(txn.saved_frame(a.resume)?)?;
    }
    Ok(())
}

fn finish_mana_ability(txn: &mut RulesTxn, mut a: ManaActivation) -> Result<(), String> {
    let receipt = a.paid.take().ok_or("unpaid mana ability")?;
    txn.continue_mana_children(
        ManaChildren::new(*receipt, a.receipts, a.resume, a.children),
        None,
    )
}

fn resume_mana(
    txn: &mut RulesTxn,
    mut resume: Frame,
    receipts: Vec<ManaActivationReceipt>,
) -> Result<(), String> {
    let retained = !receipts.is_empty();
    match &mut resume {
        Frame::ManaAbility { activation } => activation.receipts.extend(receipts),
        Frame::Mana { cast } => cast.mana_activations.extend(receipts),
        Frame::ResolutionPayment { payment, .. }
            if payment.stage == ResolutionPaymentStage::Mana =>
        {
            payment.receipts.extend(receipts)
        }
        Frame::SpecialAction { payment } if payment.stage == face_down::SpecialStage::Mana => {
            payment.receipts.extend(receipts)
        }
        Frame::DeclarationPayment { payment }
            if payment.stage == declaration_cost::DeclarationPaymentStage::Mana =>
        {
            payment.receipts.extend(receipts)
        }
        Frame::Priority => {
            if retained {
                txn.rules_mut().passes.clear();
            }
        }
        _ => return Err("invalid mana continuation".into()),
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
    // colour stays to pay it.
    let mut kept = Vec::new();
    let mut owed = BTreeMap::<Color, Quantity>::new();
    for r in receipts.iter().rev() {
        let mut feeds_kept = false;
        for bucket in r.credits.iter().flat_map(|c| &c.buckets) {
            if let Some(due) = owed
                .get_mut(&bucket.color)
                .filter(|q| **q > Quantity::zero())
            {
                feeds_kept = true;
                let paid = if bucket.amount < *due {
                    bucket.amount.clone()
                } else {
                    due.clone()
                };
                due.subtract(&paid);
            }
        }
        let keep = |owed: &mut BTreeMap<Color, Quantity>, kept: &mut Vec<_>| {
            for (color, amount) in r
                .spent
                .iter()
                .chain(r.spent_restricted.iter().map(|u| (&u.color, &u.amount)))
            {
                owed.entry(*color).or_default().add(amount);
            }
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
        for bucket in &credit.buckets {
            if let Some(rule) = &bucket.restriction {
                let spent = RestrictedMana {
                    restriction: rule.clone(),
                    color: bucket.color,
                    amount: bucket.amount.clone(),
                };
                player.restricted_mana =
                    mtg_view::subtract_restricted_mana(player.restricted_mana.clone(), &[spent])?;
            } else {
                let value = player
                    .mana
                    .get_mut(&bucket.color)
                    .ok_or("missing produced mana")?;
                // CR 106.4: a mana ability's credit is never kept, and
                // unmarked units are spent first, so a credit whose units
                // would reach below the kept mark was spent.
                let mut floor = bucket.amount.clone();
                floor.add(
                    &player
                        .kept_mana
                        .get(&bucket.color)
                        .cloned()
                        .unwrap_or_default(),
                );
                if bucket.kept || *value < floor {
                    return Err("produced mana already spent".into());
                }
                value.subtract(&bucket.amount);
                if *value == Quantity::zero() && credit.absent.contains(&bucket.color) {
                    player.mana.remove(&bucket.color);
                }
            }
        }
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
    for unit in &r.spent_restricted {
        restricted_mana::credit(&mut payer.restricted_mana, unit);
    }
    for (color, amount) in &r.spent {
        payer.mana.entry(*color).or_default().add(amount);
    }
    for (color, amount) in &r.spent_kept {
        payer.kept_mana.entry(*color).or_default().add(amount);
    }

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
        current.kept_mana = account.kept_mana;
        current.restricted_mana = account.restricted_mana;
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
        if r.previously_used {
            txn.rules_mut().mana_ability_uses.insert(k);
        }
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
                top.id != cast.stack_id || txn.announced_target_legality(top)?.iter().any(|v| !*v)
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
            a.receipts = txn.undo_mana_receipts(a.player, &a.receipts)?;
            match txn.saved_frame_mut(a.resume)? {
                Frame::Mana { cast } => cast.mana_activations.append(&mut a.receipts),
                Frame::ManaAbility { activation } => activation.receipts.append(&mut a.receipts),
                Frame::Priority if !a.receipts.is_empty() => txn.rules_mut().passes.clear(),
                _ => {}
            }
            txn.rules_mut().frame = txn.saved_frame(a.resume)?.clone();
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
    // cost. Ask again when another eligible permanent remains.
    if let Frame::ManaAbility { activation } = &txn.state.rules.frame
        && activation.stage == ManaStage::TapObject
    {
        let choices = txn.next_mana_cost_objects(activation)?;
        if choices.is_empty() {
            let mut activation = ManaActivation::clone(activation);
            activation.chosen_prefix.clear();
            let rules = txn.rules_mut();
            rules.pending = None;
            rules.frame = Frame::ManaAbility { activation: Box::new(activation) };
        } else if txn.state.rules.pending.as_ref().is_some_and(|input| {
            !matches!(input.one(), Ok(Candidate::Object { object }) if choices.contains(object))
        }) {
            txn.rules_mut().pending = None;
        }
    }
    // CR 106.7: a departure can remove the last land that defined a
    // "could produce" type. The paid ability then adds no mana.
    if let Frame::ManaAbility { activation } = &txn.state.rules.frame
        && activation.stage == ManaStage::Color
        && txn.is_live(activation.player)
        && txn
            .mana_colors(
                activation.player,
                &activation.ability.production,
                Some(activation.source),
            )?
            .is_empty()
    {
        let a = ManaActivation::clone(activation);
        txn.rules_mut().pending = None;
        return txn.resolve_mana_ability(a, None);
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
    let mut sources = BTreeSet::new();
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
        sources.insert(*source);
        f = txn.saved_frame(*resume)?;
    }
    while let Frame::ManaAbility { activation: a } = f {
        if !txn.is_live(a.player)
            || !sources.insert(a.source)
            || !txn.activation_matches(a)?
            || !txn.mana_resume_player(txn.saved_frame(a.resume)?, a.player)
            || (a.stage == ManaStage::Color) != a.paid.is_some()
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
                    ManaStage::CounterCount | ManaStage::Order | ManaStage::Color
                ) && !(a.payment_cost()?.is_some()
                    && matches!(a.stage, ManaStage::Payment | ManaStage::Spend))
                    || (!a.receipts.is_empty()
                        && (a.stage == ManaStage::CounterCount || a.payment_cost()?.is_none()))))
            || (a.stage == ManaStage::CounterCount && txn.permanent_mana_request(a)?.is_none())
            || (a.stage == ManaStage::TapObject)
                != (a.ability.costs.chosen().is_some() && a.paid.is_none() && a.order.is_none())
            || (a.stage != ManaStage::TapObject && !a.chosen_prefix.is_empty())
            || (a.stage == ManaStage::TapObject && txn.next_mana_cost_objects(a)?.is_empty())
            || (a.stage == ManaStage::Hybrid && !a.receipts.is_empty())
            || a.receipts.iter().any(|r| r.player != a.player)
        {
            return Err("nested mana snapshot invariant".into());
        }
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
