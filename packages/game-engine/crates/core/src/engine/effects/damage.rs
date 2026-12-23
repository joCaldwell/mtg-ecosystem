use super::*;
use crate::engine::counter_placement::SettledCounterPlacement;
use crate::engine::kir::exchanged;
use mtg_contracts::kir::CounterKind;

impl RulesTxn {
    // CR 608.2b / 611.2c: creation rechecks current control; the captured
    // effect subsequently follows only the exact incarnation, never control.
    #[inline]
    pub(in crate::engine) fn validate_combat_player_members<'a>(
        members: impl Iterator<Item = (ObjectId, &'a DamageRecipient)>,
    ) -> Result<(), String> {
        validate_combat_player_members(members)
    }

    #[inline]
    pub(crate) fn prepare_combat_damage(
        &mut self,
        damage: Vec<DamageOccurrence>,
    ) -> Result<(), String> {
        prepare_combat_damage(self, damage)
    }

    #[inline]
    pub(in crate::engine) fn recipient_chooser(
        &self,
        recipient: &DamageRecipient,
    ) -> Result<Option<PlayerId>, String> {
        recipient_chooser(self, recipient)
    }

    /// CR 608.2h/609.7c/702.2e/702.15b-c: damage-time properties use the
    /// exact source's current public-zone appearance or its LKI when it has
    /// left or phased out (702.26b). Assignment facts preserve quantities and legality.
    #[inline]
    pub(in crate::engine) fn damage_source_appearance(
        &self,
        damage: &PreparedDamage,
    ) -> Result<ObjectBefore, String> {
        damage_source_appearance(self, damage)
    }

    // CR 500.4: as a step begins, every effect "until your next <step>"
    // whose controller owns this turn ends; the ended effects, in creation
    // order. CR 800.4j: the turn is its owner's even after they leave, so a
    // departed controller's step still begins and ends it.
    // CR 800.4m: at a turn change, if the controller left before their next
    // turn began, an effect lasting until that turn, until the end of it,
    // or until a step in it, ends at the boundary where their seat would
    // have taken a turn. One whose controller leaves during that turn ends
    // at its step or in its cleanup step instead (CR 800.4j, 514.2;
    // `survives_cleanup`).
    // Seat distance assumes turns pass only in seat order (`next_turn_state`
    // via `next_live`). Extra turns (CR 500.7) would end every departed
    // player's effect here; supporting them must first track, per
    // controller, whether their next turn has begun. The live controller's
    // step test does not use the distance and stays exact with extra turns.
    #[inline]
    pub(in crate::engine) fn expire_at_step_start(
        &mut self,
        previous: &TurnState,
        previous_owner: PlayerId,
    ) -> Vec<EffectId> {
        expire_at_step_start(self, previous, previous_owner)
    }

    /// CR 500.5a, 511.2, 725.2d: as the combat phase ends, every effect
    /// "until end of combat" ends. The ended effects, in creation order.
    #[inline]
    pub(in crate::engine) fn expire_end_of_combat(&mut self) -> Vec<EffectId> {
        expire_end_of_combat(self)
    }

    /// CR 611.2b: end each started "as long as" effect whose bound is false
    /// and start each pending one whose bound holds. Every bound is read from
    /// the same state, after an event batch and outside layer application,
    /// before any effect is removed or started, so one ending cannot reorder
    /// another. An ended effect is removed and never starts again. Whether
    /// anything ended or started.
    #[inline]
    pub(in crate::engine) fn end_durations(&mut self) -> Result<bool, String> {
        end_durations(self)
    }

    // CR 702.16e,g and 616.1: separate printed qualities have separate
    // candidate identities even when a multicolored source matches both.
    #[inline]
    pub(super) fn intrinsic_protection_keys(
        &self,
        recipient: &DamageRecipient,
    ) -> Result<Vec<EffectKey>, String> {
        intrinsic_protection_keys(self, recipient)
    }

    #[inline]
    pub(in crate::engine) fn damage_application(
        &self,
        tx: &DamageGroup,
        pair: &DamageEffectCandidate,
    ) -> Result<Option<DamageApplication>, String> {
        damage_application(self, tx, pair)
    }

    #[inline]
    pub(in crate::engine) fn damage_offer(
        &self,
        tx: &DamageGroup,
    ) -> Result<Option<(PlayerId, TargetEntity, Vec<DamageEffectCandidate>)>, String> {
        damage_offer(self, tx)
    }

    /// One effect, or only protections, apply without a choice, except that
    /// a CR 615.7 shield offered for several simultaneous events lets the
    /// recipient choose which damage it prevents.
    #[inline]
    pub(in crate::engine) fn automatic_damage_pair(&self, pairs: &[DamageEffectCandidate]) -> bool {
        automatic_damage_pair(self, pairs)
    }

    #[inline]
    pub(in crate::engine) fn reserve_effect_slot(&mut self) -> Result<(), String> {
        reserve_effect_slot(self)
    }

    #[inline]
    pub(in crate::engine) fn apply_effect_event(
        &mut self,
        event: &ProposedEvent,
        common: Option<&Self>,
    ) -> Result<EventFacts, String> {
        apply_effect_event(self, event, common, None)
    }

    #[inline]
    pub(in crate::engine) fn write_damage(
        &mut self,
        tx: &DamageGroup,
        before: &PreEventFacts,
    ) -> Result<EventFacts, String> {
        write_damage(self, tx, before)
    }
}

fn validate_combat_player_members<'a>(
    members: impl Iterator<Item = (ObjectId, &'a DamageRecipient)>,
) -> Result<(), String> {
    let mut pairs = BTreeSet::new();
    for (source, recipient) in members {
        if let DamageRecipient::Player { player } = recipient
            && !pairs.insert((source, *player))
        {
            return Err("duplicate combat source/player occurrence".into());
        }
    }
    Ok(())
}

fn prepare_combat_damage(txn: &mut RulesTxn, damage: Vec<DamageOccurrence>) -> Result<(), String> {
    // Keep the existing typed capacity fault ahead of semantic validation,
    // including oversized vectors that also contain duplicate player edges.
    if damage.len() > txn.damage_limit() {
        return Err(txn.capacity_error(RuleFault::DamageCapacityExceeded {
            capacity: txn.damage_limit(),
            requested: damage.len(),
        }));
    }
    // CR 510.1b-c/510.2/603.2c: one player edge per source incarnation
    // in this combat damage step. Arbitrary vector splitting must not mint
    // extra occurrences. First/double strike use separate transactions.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    RulesTxn::validate_combat_player_members(damage.iter().map(|d| (d.source, &d.recipient)))?;
    let sources = damage.iter().map(|d| d.source).collect::<BTreeSet<_>>();
    let mut toughness_sources = BTreeSet::new();
    for source in sources {
        if txn.assigns_with_toughness(source)? {
            toughness_sources.insert(source);
        }
    }
    let entries = damage
        .into_iter()
        .enumerate()
        .map(|(i, d)| {
            Ok(PreparedDamage {
                source_appearance: None,
                source_handles: txn.capture_trigger_source_handles(d.source)?,
                id: DamageId(i as u32),
                source: txn.object_before(d.source)?,
                controller: d.controller,
                original_recipient: d.recipient,
                recipient: d.recipient,
                original_amount: d.amount.clone(),
                amount: d.amount,
                applied: vec![],
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    txn.clear_damage_choices();
    txn.propose_damage(
        DamageKind::Combat,
        entries,
        BatchCause::Combat,
        BatchCompletion::Combat { toughness_sources },
    )
}

fn recipient_chooser(
    txn: &RulesTxn,
    recipient: &DamageRecipient,
) -> Result<Option<PlayerId>, String> {
    Ok(match recipient {
        DamageRecipient::Player { player } => txn.is_live(*player).then_some(*player),
        DamageRecipient::Permanent { object } => txn
            .is_permanent_damage_recipient(*object)?
            .then(|| txn.current(*object).ok().map(|o| o.controller))
            .flatten(),
    })
}

fn damage_source_appearance(
    txn: &RulesTxn,
    damage: &PreparedDamage,
) -> Result<ObjectBefore, String> {
    let appearance = if let Ok(current) = txn.current_source_facts(damage.source.object)
        && current.zone == damage.source.zone
    {
        current
    } else {
        damage
            .source_appearance
            .as_deref()
            .unwrap_or(&damage.source)
            .clone()
    };
    if appearance.controller.0 >= 4 {
        return Err("invalid damage-time source controller".into());
    }
    Ok(appearance)
}

fn expire_end_of_combat(txn: &mut RulesTxn) -> Vec<EffectId> {
    let ended = txn
        .state
        .rules
        .effects
        .iter()
        .filter(|e| e.duration.until == Until::EndOfCombat)
        .map(|e| e.id)
        .collect();
    txn.rules_mut()
        .effects
        .retain(|e| e.duration.until != Until::EndOfCombat);
    ended
}

/// Reads the turn state after the transition: `txn.state.rules.turn` and
/// `turn_owner` are the step that begins.
fn expire_at_step_start(
    txn: &mut RulesTxn,
    previous: &TurnState,
    previous_owner: PlayerId,
) -> Vec<EffectId> {
    let (next, owner) = (&txn.state.rules.turn, txn.state.rules.turn_owner);
    let new_turn = next.number != previous.number;
    // CR 514.3a: another cleanup step does begin, but no bound names
    // cleanup (`BeginningStep` has none), so a repeated cleanup never ends
    // one here.
    let next_turn = next.clone();
    let seats = txn.state.rules.players.len() as u8;
    let distance = |p: PlayerId| (p.0 + seats - previous_owner.0 + seats - 1) % seats;
    let boundary = distance(owner);
    // CR 701.15a, 800.4m: each dated goad ends at its own next turn,
    // even while phased out or if that turn would have been skipped.
    if new_turn {
        let goaded: Vec<CardId> = txn
            .state
            .rules
            .objects
            .iter()
            .filter_map(|(card, o)| {
                (!o.designations.goaders.is_empty()
                    && o.designations
                        .goaders
                        .iter()
                        .any(|p| distance(*p) <= boundary))
                .then_some(card)
            })
            .collect();
        if !goaded.is_empty() {
            let objects = &mut txn.rules_mut().objects;
            for card in goaded {
                if let Some(o) = objects.get_mut(&card) {
                    o.designations.goaders.retain(|p| distance(*p) > boundary);
                }
            }
        }
    }
    if txn.state.rules.effects.is_empty() {
        return vec![];
    }
    let live: [bool; 4] = std::array::from_fn(|p| txn.is_live(PlayerId(p as u8)));
    let expires = |effect: &ResolvedEffect| -> (bool, bool) {
        let controller = effect.origin.controller;
        // CR 500.4, 800.4j: the step begins in a turn its controller owns.
        if let Until::ControllerNextStep { step: bound } = effect.duration.until
            && owner == controller
            && crate::engine::triggers::step_begins(bound, &next_turn)
        {
            return (true, true);
        }
        if !new_turn {
            return (false, false);
        }
        let passed_over = match effect.duration.until {
            Until::ControllerNextTurn => true,
            // A live controller is never passed over: they take that turn,
            // and its step or its cleanup step ends the effect, even if they
            // leave during it (CR 800.4j, 514.2; `survives_cleanup`).
            Until::EndOfControllerNextTurn | Until::ControllerNextStep { .. } => {
                !live[controller.0 as usize]
            }
            _ => false,
        };
        (passed_over && distance(controller) <= boundary, false)
    };
    if !txn
        .state
        .rules
        .effects
        .iter()
        .any(|effect| expires(effect).0)
    {
        return vec![];
    }
    let mut ended = vec![];
    txn.rules_mut().effects.retain(|effect| {
        let (remove, record) = expires(effect);
        if record {
            ended.push(effect.id);
        }
        !remove
    });
    ended
}

fn end_durations(txn: &mut RulesTxn) -> Result<bool, String> {
    let holds = |effect: &ResolvedEffect| -> Result<Option<bool>, String> {
        let Until::AsLongAs { cond } = &effect.duration.until else {
            return Ok(None);
        };
        txn.evaluate_condition(&CondCtx::duration(effect), cond)
            .map(Some)
    };
    let mut ended = BTreeSet::new();
    for effect in txn.state.rules.effects.iter() {
        if holds(effect)? == Some(false) {
            ended.insert(effect.id);
        }
    }
    let mut started = BTreeSet::new();
    for effect in &txn.state.rules.pending_effects {
        match holds(effect)? {
            Some(true) => {
                started.insert(effect.id);
            }
            Some(false) => {}
            None => return Err("pending effect without a bound".into()),
        }
    }
    if ended.is_empty() && started.is_empty() {
        return Ok(false);
    }
    let rules = txn.rules_mut();
    rules.effects.retain(|effect| !ended.contains(&effect.id));
    let (starting, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut rules.pending_effects)
        .into_iter()
        .partition(|effect| started.contains(&effect.id));
    rules.pending_effects = waiting;
    for effect in starting {
        // Effects stay in creation order (CR 613.7).
        let at = rules.effects.partition_point(|e| e.id < effect.id);
        rules.effects.insert(at, effect);
    }
    Ok(true)
}

fn intrinsic_protection_keys(
    txn: &RulesTxn,
    recipient: &DamageRecipient,
) -> Result<Vec<EffectKey>, String> {
    let DamageRecipient::Permanent { object } = *recipient else {
        return Ok(vec![]);
    };
    if !txn
        .current(object)
        .is_ok_and(|o| o.present_on_battlefield())
    {
        return Ok(vec![]);
    }
    let held = attachments::current_abilities(txn, object, None)?;
    let mut keys: Vec<_> = held
        .keywords
        .into_iter()
        .filter_map(KeywordAbility::fixed_protection_color)
        .map(|color| EffectKey::IntrinsicProtectionFromColor {
            source: object,
            color,
        })
        .collect();
    if !held.qualities.is_empty() {
        keys.push(EffectKey::IntrinsicProtectionFromQuality { source: object });
    }
    if txn.printed_protection_from_everything(object)? {
        keys.push(EffectKey::IntrinsicProtectionFromEverything { source: object });
    }
    if txn.current(object)?.counter_count(&CounterKind::Shield) > Quantity::zero() {
        keys.push(EffectKey::ShieldCounter { object });
    }
    Ok(keys)
}

/// What `pair`'s effect makes of its hit; None when it doesn't apply. A
/// matching effect this engine cannot carry out is an error, never skipped.
fn damage_application(
    txn: &RulesTxn,
    tx: &DamageGroup,
    pair: &DamageEffectCandidate,
) -> Result<Option<DamageApplication>, String> {
    let d = tx
        .entries
        .iter()
        .find(|d| d.id == pair.damage)
        .ok_or("unknown original damage occurrence")?;
    if d.amount <= Quantity::zero()
        || d.applied.contains(&pair.effect)
        || txn.recipient_chooser(&d.recipient)?.is_none()
    {
        return Ok(None);
    }
    let mut qualification = None;
    let mut recipient_after = None;
    let (after, prevented) = match &pair.effect {
        EffectKey::Delayed { .. } => return Err("non-damage effect in choice".into()),
        EffectKey::IntrinsicProtectionFromEverything { source } => {
            if d.recipient != (DamageRecipient::Permanent { object: *source })
                || !txn
                    .current(*source)
                    .is_ok_and(|o| o.present_on_battlefield())
                || !txn.printed_protection_from_everything(*source)?
            {
                return Ok(None);
            }
            // CR 615, 702.16e: the protector as it prevented the damage is
            // kept, so a later read never asks the recipient as it is now.
            qualification = Some(Box::new(DamageReplacementQualification {
                quality: None,
                effect_source: txn.object_before(*source)?,
                damage_source: txn.damage_source_appearance(d)?,
            }));
            (Quantity::zero(), d.amount.clone())
        }
        EffectKey::IntrinsicProtectionFromQuality { source } => {
            if d.recipient != (DamageRecipient::Permanent { object: *source })
                || !txn
                    .current(*source)
                    .is_ok_and(|o| o.present_on_battlefield())
            {
                return Ok(None);
            }
            // CR 702.16e,g: multiple matching qualities prevent the same damage.
            let damage_source = txn.damage_source_appearance(d)?;
            let Some(quality) = attachments::current_abilities(txn, *source, None)?
                .qualities
                .into_iter()
                .find(|q| q.matches_characteristics(&damage_source.characteristics) == Some(true))
            else {
                return Ok(None);
            };
            qualification = Some(Box::new(DamageReplacementQualification {
                quality: Some(quality),
                effect_source: txn.object_before(*source)?,
                damage_source,
            }));
            (Quantity::zero(), d.amount.clone())
        }
        EffectKey::IntrinsicProtectionFromColor { source, color } => {
            if d.recipient != (DamageRecipient::Permanent { object: *source })
                || !txn
                    .current(*source)
                    .is_ok_and(|o| o.present_on_battlefield())
                || !txn
                    .effective_protection_colors(*source)?
                    .any(|printed| printed == *color)
            {
                return Ok(None);
            }
            let damage_source = txn.damage_source_appearance(d)?;
            if !damage_source.characteristics.colors.contains(color) {
                return Ok(None);
            }
            qualification = Some(Box::new(DamageReplacementQualification {
                quality: None,
                effect_source: txn.object_before(*source)?,
                damage_source,
            }));
            (Quantity::zero(), d.amount.clone())
        }
        EffectKey::Resolved { id } => {
            let effect = txn
                .state
                .rules
                .effects
                .iter()
                .find(|e| e.id == *id)
                .ok_or("missing resolved effect")?;
            match &effect.kind {
                ResolvedEffectKind::Replacement { .. } => {
                    let Some((after, prevented, recipient)) =
                        txn.installed_damage_application(tx, d, effect)?
                    else {
                        return Ok(None);
                    };
                    recipient_after = recipient;
                    (after, prevented)
                }

                kind if kind.protects_player(&d.recipient) => (Quantity::zero(), d.amount.clone()),
                _ => return Ok(None),
            }
        }
        EffectKey::ShieldCounter { object } => {
            if d.recipient != (DamageRecipient::Permanent { object: *object })
                || !txn
                    .current(*object)
                    .is_ok_and(|o| o.present_on_battlefield())
                || txn.current(*object)?.counter_count(&CounterKind::Shield) <= Quantity::zero()
            {
                return Ok(None);
            }
            qualification = Some(Box::new(DamageReplacementQualification {
                quality: None,
                effect_source: txn.object_before(*object)?,
                damage_source: txn.damage_source_appearance(d)?,
            }));
            // CR 615.12: unpreventable damage still applies the effect,
            // which prevents nothing but still removes its counter.
            if txn.damage_unpreventable(tx.kind, d)? {
                (d.amount.clone(), Quantity::zero())
            } else {
                (Quantity::zero(), d.amount.clone())
            }
        }
        EffectKey::StaticAbility { source, ability } => {
            qualification = Some(Box::new(DamageReplacementQualification {
                quality: None,
                effect_source: txn.object_before(*source)?,
                damage_source: txn.damage_source_appearance(d)?,
            }));
            let Some((after, prevented, recipient)) =
                txn.static_damage_application(tx.kind, d, *source, *ability)?
            else {
                return Ok(None);
            };
            recipient_after = recipient;
            (after, prevented)
        }
    };
    // CR 615.12: no prevention effect, protection included, prevents
    // damage that can't be prevented; replacements still apply.
    if prevented > Quantity::zero() && txn.damage_unpreventable(tx.kind, d)? {
        return Ok(None);
    }
    Ok(Some(DamageApplication {
        qualification,
        damage: d.id,
        effect: pair.effect,
        before: d.amount.clone(),
        after,
        prevented,
        recipient_after,
    }))
}

fn damage_offer(
    txn: &RulesTxn,
    tx: &DamageGroup,
) -> Result<Option<(PlayerId, TargetEntity, Vec<DamageEffectCandidate>)>, String> {
    let mut order = txn.state.rules.original_seating.clone();
    let anchor = order
        .iter()
        .position(|p| *p == txn.state.rules.turn_owner)
        .ok_or("missing APNAP anchor")?;
    order.rotate_left(anchor);
    // CR 616.1f, 616.2: finish the choices for the affected recipient
    // that just applied an effect before selecting another in APNAP order.
    // A redirect can expose a new shield (CR 615.7) while other simultaneous
    // hits still need the original recipient's choices. The application
    // prefix identifies that recipient even after its hit has moved.
    let continuing = tx.applications.split_last().and_then(|(last, prior)| {
        let hit = tx.entries.get(last.damage.0 as usize)?;
        Some(
            prior
                .iter()
                .rev()
                .filter(|application| application.damage == last.damage)
                .find_map(|application| application.recipient_after)
                .unwrap_or(hit.original_recipient),
        )
    });
    let mut recipients: Vec<_> = vec![];
    for d in &tx.entries {
        if let Some(p) = txn.recipient_chooser(&d.recipient)? {
            recipients.push((p, d.recipient));
        }
    }
    recipients.sort_by_key(|(p, r)| {
        (
            continuing != Some(*r),
            order.iter().position(|q| q == p).unwrap_or(4),
            match r {
                DamageRecipient::Player { player } => (0, u32::from(player.0), 0),
                DamageRecipient::Permanent { object } => (1, object.card.0, object.incarnation),
            },
        )
    });
    recipients.dedup();
    let mut keys = txn.live_effect_keys();
    keys.extend(txn.static_damage_keys()?);
    for (player, recipient) in recipients {
        let intrinsic = txn.intrinsic_protection_keys(&recipient)?;
        let mut pairs = vec![];
        for d in tx.entries.iter().filter(|d| d.recipient == recipient) {
            for effect in keys.iter().chain(&intrinsic) {
                let pair = DamageEffectCandidate {
                    effect: *effect,
                    damage: d.id,
                };
                if txn.damage_application(tx, &pair)?.is_some() {
                    pairs.push(pair);
                }
            }
        }
        if !pairs.is_empty() {
            return Ok(Some((player, recipient.entity(), pairs)));
        }
    }
    Ok(None)
}

fn automatic_damage_pair(txn: &RulesTxn, pairs: &[DamageEffectCandidate]) -> bool {
    let Some(first) = pairs.first() else {
        return false;
    };
    // CR 616.1, 702.16e: when every offered effect is a protection, each
    // prevents the same whole hit, so the order changes nothing; the first
    // in offer order applies. An offered pair already matches its hit.
    let protection = |pair: &DamageEffectCandidate| match pair.effect {
        EffectKey::IntrinsicProtectionFromColor { .. }
        | EffectKey::IntrinsicProtectionFromQuality { .. }
        | EffectKey::IntrinsicProtectionFromEverything { .. } => true,
        EffectKey::Resolved { id } => txn
            .state
            .rules
            .effects
            .iter()
            .any(|e| e.id == id && matches!(e.kind, ResolvedEffectKind::PlayerKeywords { .. })),
        _ => false,
    };
    if pairs.iter().all(protection) {
        return true;
    }
    let shield = match first.effect {
        EffectKey::Resolved { id } => txn.state.rules.effects.iter().any(|e| {
            e.id == id
                && matches!(
                    e.kind,
                    ResolvedEffectKind::Replacement {
                        remaining: Some(_),
                        ..
                    }
                )
        }),
        _ => false,
    };
    pairs.iter().all(|pair| pair.effect == first.effect) && (pairs.len() == 1 || !shield)
}

fn reserve_effect_slot(txn: &mut RulesTxn) -> Result<(), String> {
    let requested = txn.state.rules.effects.len() + 1;
    let capacity = txn.effect_limit();
    if requested > capacity {
        return Err(txn.capacity_error(RuleFault::EffectCapacityExceeded {
            capacity,
            requested,
        }));
    }
    Ok(())
}

pub(super) fn install_entry_effect(
    txn: &mut RulesTxn,
    effect: ResolvedEffect,
    successor: ObjectId,
) -> Result<Box<ResolvedEffect>, String> {
    let event = ProposedEvent::CreateEffect {
        effect: Box::new(effect),
    };
    apply_effect_event(txn, &event, None, Some(successor))?
        .effect
        .ok_or_else(|| "missing entrant effect".into())
}

fn apply_effect_event(
    txn: &mut RulesTxn,
    event: &ProposedEvent,
    common: Option<&RulesTxn>,
    entrant: Option<ObjectId>,
) -> Result<EventFacts, String> {
    match event {
        ProposedEvent::CreateEffect { effect } => {
            txn.reserve_effect_slot()?;
            let timestamp = common.unwrap_or(txn).state.rules.timestamps.next();
            if effect.id != EffectId(txn.state.rules.next_effect_id)
                || effect.timestamp != timestamp
                || effect.duration.turn != txn.state.rules.turn.number
                || effect.origin.controller.0 >= 4
                || effect.origin.source_handles.len() != 4
            {
                return Err("invalid effect creation identity".into());
            }
            // CR 611.2: an effect a kernel task performs is created from
            // the node at the task's address, which its origin records;
            // a top-level instruction's effect has the empty address.
            let (frame, nested, member) = match &txn.state.rules.frame {
                Frame::Resolve { frame } => (frame, None, None),
                Frame::Kernel { task } => (
                    txn.kernel_root()?,
                    Some(txn.node_at(task)?),
                    Some(task.as_ref()),
                ),
                _ => return Err("effect outside resolving instruction".into()),
            };
            if effect.origin.path != member.map_or(&[][..], |task| task.path()) {
                return Err("unbound continuous effect".into());
            }
            let entry = txn.entry(frame.stack_id)?;
            if entry.kind.activated() != effect.origin.activated_ability
                || entry.source_id()? != effect.origin.source
                || entry.program_key()? != effect.origin.source_key
                || frame.stack_id != effect.origin.stack_id
                || entry.controller != effect.origin.controller
                || frame.cursor != effect.origin.cursor
            {
                return Err("unbound continuous effect".into());
            }
            let instruction = txn
                .program_for(entry)?
                .instructions
                .get(frame.cursor as usize)
                .ok_or("effect instruction absent")?;
            let nested = nested.map(|(node, source_block)| Instruction::Kernel {
                node: node.clone(),
                source_block,
            });
            let instruction = nested.as_ref().unwrap_or(instruction);
            if effect.duration.until != instruction_until(instruction) {
                return Err("invalid continuous effect facts".into());
            }
            let produced = matches!(instruction,
                Instruction::Kernel { node: Node::Do(verb), .. } if effect.kind.produced_by(verb));
            let valid = match (instruction, &effect.kind) {
                (
                    Instruction::Kernel {
                        node: Node::Do(verb @ Verb::Move { .. }),
                        source_block,
                    },
                    kind,
                ) => {
                    if let (Some(id), Some(changes)) = (entrant, verb.entry_changes()) {
                        *source_block == effect.origin.source_block
                            && effect.origin.path.is_empty()
                            && txn.current(id)?.zone == Zone::Battlefield
                            && characteristics::entry_kind(changes, id)? == *kind
                    } else {
                        false
                    }
                }
                (kernel!(ExchangeLife { player, object, stat } @ source_block), kind) => {
                    *source_block == effect.origin.source_block
                        && exchanged(txn, frame, player, object, *stat)?
                            .is_some_and(|(exchange, _)| exchange == *kind)
                }
                (
                    Instruction::Kernel {
                        node: Node::Do(verb),
                        source_block,
                    },
                    kind
                    @ (ResolvedEffectKind::Continuous { .. } | ResolvedEffectKind::Copy { .. }),
                ) if let Some(task) = member => {
                    verb.continuous_admits_until() == Some(true)
                        && *source_block == effect.origin.source_block
                        && txn.nested_continuous_kind(task, verb)?.as_ref() == Some(kind)
                }
                (
                    kernel!(InstallReplacement { replacement: rule, .. } @ source_block),
                    kind @ ResolvedEffectKind::Replacement { .. },
                ) => {
                    *source_block == effect.origin.source_block
                        && replacement::installed(txn, frame, member, rule)?.contains(kind)
                }
                (
                    Instruction::Kernel {
                        node: Node::Do(verb),
                        source_block,
                    },
                    kind
                    @ (ResolvedEffectKind::Continuous { .. } | ResolvedEffectKind::Copy { .. }),
                ) => {
                    verb.continuous_admits_until() == Some(true)
                        && *source_block == effect.origin.source_block
                        && txn.continuous_kind(frame, verb)?.as_ref() == Some(kind)
                }
                (
                    kernel!(GrantPlay { what, action, cost, spend, until } @ source_block),
                    ResolvedEffectKind::PlayPermission {
                        action: granted, ..
                    },
                ) => {
                    txn.is_live(effect.origin.controller)
                        && *source_block == effect.origin.source_block
                        && action == granted
                        && *until == effect.duration.until
                        && txn.valid_play_scope(
                            what,
                            effect.origin.controller,
                            &effect.kind,
                            cost.as_ref(),
                            *spend,
                            true,
                        )
                }
                (
                    kernel!(AdditionalLandPlays { amount, .. } @ source_block),
                    ResolvedEffectKind::AdditionalLandPlays { count },
                ) => {
                    txn.is_live(effect.origin.controller)
                        && *source_block == effect.origin.source_block
                        && amount.as_fixed() == Some(count)
                        && *count > Quantity::zero()
                }
                (
                    kernel!(SetCombatRules { affects, rules, .. } @ source_block),
                    kind @ ResolvedEffectKind::Combat { .. },
                ) => {
                    *source_block == effect.origin.source_block
                        && txn
                            .combat_rule_kinds(frame, member, affects, rules)?
                            .contains(kind)
                }
                (
                    kernel!(InstallRule { rule, until } @ source_block),
                    kind @ (ResolvedEffectKind::PlayerRestriction { .. }
                    | ResolvedEffectKind::PlayerKeywords { .. }
                    | ResolvedEffectKind::MaximumHandSize { .. }
                    | ResolvedEffectKind::DamageCantBePrevented { .. }
                    | ResolvedEffectKind::ActivationProhibition { .. }
                    | ResolvedEffectKind::UntapSkip { .. }
                    | ResolvedEffectKind::CantBeReplaced { .. }
                    | ResolvedEffectKind::SpellRule { .. }),
                ) => {
                    rule.admits_until(until)
                        && *source_block == effect.origin.source_block
                        && txn
                            .installed_rule_kinds(frame, member, rule)?
                            .contains(kind)
                }
                _ => false,
            };
            let valid_handles = match &txn.entry(frame.stack_id)?.kind {
                StackKind::Activated { source_handles, .. }
                | StackKind::Triggered { source_handles, .. } => {
                    *source_handles == effect.origin.source_handles
                }
                StackKind::Spell => {
                    txn.entry(frame.stack_id)?.effect_source_handles == effect.origin.source_handles
                }
                StackKind::Replacement { .. } => false,
            };
            let targets = effect.kind.bound_objects();
            let valid_target_handles = targets.len() <= txn.event_group_limit()
                && effect.target_handles.len() == targets.len() * 4
                && targets.iter().enumerate().all(|(i, o)| {
                    (0..4).all(|v| {
                        txn.object_handle_id(PlayerId(v), *o)
                            == Ok(&effect.target_handles[i * 4 + v as usize])
                    })
                });
            if !produced || !valid || !valid_handles || !valid_target_handles {
                return Err("invalid continuous effect facts".into());
            }
            txn.rules_mut().next_effect_id = txn
                .state
                .rules
                .next_effect_id
                .checked_add(1)
                .ok_or("effect identity limit")?;
            txn.allocate_timestamp(common)?;
            // CR 611.2b: an "as long as" effect waits until the end of
            // this batch reads its bound (`end_durations`).
            if let Until::AsLongAs { .. } = effect.duration.until {
                txn.rules_mut().pending_effects.push(*effect.clone());
            } else {
                txn.rules_mut().effects.push(*effect.clone());
            }
            Ok(EventFacts {
                effect: Some(effect.clone()),
                ..Default::default()
            })
        }
        ProposedEvent::CleanupEffects => {
            let (owner, turn) = (txn.state.rules.turn_owner, txn.state.rules.turn.number);
            let expired: Vec<_> = txn
                .state
                .rules
                .effects
                .iter()
                .filter(|e| !e.survives_cleanup(owner, turn) || spent(txn, e))
                .map(|e| e.id)
                .collect();
            if !expired.is_empty() {
                txn.rules_mut().effects.retain(|e| !expired.contains(&e.id));
            }
            // CR 514.2, 611.2a, 613.7: an entry copy made "until end of
            // turn" ends; the copy it covered is in effect again.
            if txn
                .state
                .rules
                .objects
                .values()
                .any(|o| o.copy_ends.is_some())
            {
                txn.rules_mut().objects.mutate_where(
                    |o| o.copy_ends.is_some(),
                    |object| {
                        if let Some(CopyEnd { then }) = object.copy_ends.take() {
                            let merges = object.merged.len().saturating_sub(1);
                            object.copy = CopiedValues::rebased(object.copy.take(), merges, then);
                        }
                    },
                );
            }
            let mut previous = Vec::new();
            if txn
                .state
                .rules
                .objects
                .values()
                .any(|o| o.marked_damage.is_positive() || o.deathtouch_damage)
            {
                txn.rules_mut().objects.mutate_where(
                    |o| o.marked_damage.is_positive() || o.deathtouch_damage,
                    |o| {
                        if let Some(amount) = o.clear_damage(true) {
                            previous.push((o.id, amount));
                        }
                    },
                );
            }
            Ok(EventFacts {
                expired_effects: expired,
                cleared_damage: previous,
                ..Default::default()
            })
        }
        _ => Err("not an effects event".into()),
    }
}

/// CR 400.7: whether the effect replaces only how named permanents leave the
/// battlefield, and each has left. CR 702.26d: phasing out isn't leaving.
fn spent(txn: &RulesTxn, effect: &ResolvedEffect) -> bool {
    let ResolvedEffectKind::Replacement {
        replacement, bound, ..
    } = &effect.kind
    else {
        return false;
    };
    let objects = bound.objects();
    matches!(replacement.event, ReplacedEvent::Move { .. })
        && !objects.is_empty()
        && !objects
            .iter()
            .any(|id| txn.zone(*id) == Some(Zone::Battlefield))
}

#[derive(Default)]
struct DamageTotals {
    total: Quantity,
    ordinary: Quantity,
    creature: bool,
}

struct CounterGroup {
    chooser: PlayerId,
    witness: DamagePlacement,
    amount: Quantity,
}

fn write_damage(
    txn: &mut RulesTxn,
    tx: &DamageGroup,
    before: &PreEventFacts,
) -> Result<EventFacts, String> {
    let mut hits = vec![];
    let mut cancelled = vec![];
    let mut totals: BTreeMap<DamageRecipient, DamageTotals> = BTreeMap::new();
    let mut commanders: BTreeMap<(CardId, PlayerId), Quantity> = BTreeMap::new();
    let mut counter_groups = BTreeMap::new();
    let mut gains: BTreeMap<(ObjectId, PlayerId), Quantity> = BTreeMap::new();
    let mut deathtouch = BTreeSet::new();
    for d in &tx.entries {
        if d.amount.is_negative() || d.original_amount <= Quantity::zero() {
            return Err("invalid final damage quantity".into());
        }
        let Some(chooser) = txn.recipient_chooser(&d.recipient)? else {
            cancelled.push(d.id);
            continue;
        };
        if d.amount == Quantity::zero() {
            continue;
        }

        // CR 608.2h, 702.2e, 702.15c, 702.80b, 702.90d: all damage
        // keywords and the placer use the same current or last-known source.
        let appearance = before
            .damage_sources
            .get(d.id.0 as usize)
            .ok_or("missing damage-time source appearance")?;
        txn.validate_fact_identity(appearance)?;
        if appearance.object != d.source.object
            || appearance.owner != d.source.owner
            || appearance.default_controller != d.source.default_controller
            || appearance.zone != d.source.zone
            || appearance.controller.0 >= 4
            || appearance.default_controller.0 >= 4
            || appearance.marked_damage.is_negative()
            || txn
                .state
                .rules
                .cards
                .get(&appearance.object.card)
                .is_none_or(|card| card.owner != appearance.owner)
        {
            return Err("invalid damage-time source appearance".into());
        }

        let mut infect = false;
        let mut wither = false;
        let mut has_lifelink = false;
        let mut has_deathtouch = false;
        for keyword in &appearance.keywords {
            match keyword {
                KeywordAbility::Infect => infect = true,
                KeywordAbility::Wither => wither = true,
                KeywordAbility::Lifelink => has_lifelink = true,
                KeywordAbility::Deathtouch => has_deathtouch = true,
                _ => {}
            }
        }

        let total = match totals.entry(d.recipient) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => entry.insert(DamageTotals {
                creature: match d.recipient {
                    DamageRecipient::Permanent { object } => txn.is_battlefield_creature(object)?,
                    DamageRecipient::Player { .. } => false,
                },
                ..Default::default()
            }),
        };
        total.total.add(&d.amount);

        // CR 120.3a–f: choose the life/mark/counter result for each hit.
        // Loyalty, lifelink, deathtouch and commander damage read the full hit.
        let places_counters = match d.recipient {
            DamageRecipient::Player { player } => {
                if tx.kind == DamageKind::Combat {
                    for card in txn.commander_cards(d.source.components()) {
                        commanders.entry((card, player)).or_default().add(&d.amount);
                    }
                }
                infect
            }
            DamageRecipient::Permanent { object } => {
                if total.creature && has_deathtouch {
                    deathtouch.insert(object);
                }
                total.creature && (wither || infect)
            }
        };
        if places_counters {
            let group = counter_groups
                .entry((d.recipient, d.source.object))
                .or_insert_with(|| CounterGroup {
                    chooser,
                    witness: DamagePlacement {
                        hits: vec![],
                        placer: appearance.controller,
                    },
                    amount: Quantity::zero(),
                });
            if group.witness.placer != appearance.controller {
                return Err("inconsistent damage-time source controller".into());
            }
            group.witness.hits.push(d.id);
            group.amount.add(&d.amount);
        } else {
            total.ordinary.add(&d.amount);
        }
        if has_lifelink && txn.is_live(appearance.controller) {
            gains
                .entry((d.source.object, appearance.controller))
                .or_default()
                .add(&d.amount);
        }
        hits.push(ActualDamage {
            id: d.id,
            source: d.source.clone(),
            controller: d.controller,
            recipient: d.recipient,
            amount: d.amount.clone(),
        });
    }

    // CR 120.4c: replacements for results share the state before any result.
    let prior = txn.fork();
    let rank: BTreeMap<_, _> = prior
        .apnap_seats()
        .enumerate()
        .map(|(i, p)| (p, i))
        .collect();
    let placements = settle_damage_placements(txn, &prior, counter_groups, &rank)?;
    // CR 120.3a, 616.1: each player's damage is one loss of life. Ask about
    // simultaneous losses in APNAP order.
    let mut losses: Vec<_> = (totals.iter())
        .filter_map(|(recipient, total)| match recipient {
            DamageRecipient::Player { player } => Some((*player, total.ordinary.clone())),
            DamageRecipient::Permanent { .. } => None,
        })
        .collect();
    losses.sort_by_key(|(player, _)| rank[player]);
    let mut lost = BTreeMap::new();
    for (player, amount) in losses {
        let settled = txn.defer_replacement(prior.replace_life_loss(player, &amount))?;
        lost.insert(player, txn.apply_life_loss(settled)?);
    }
    let mut results = vec![];
    for (recipient, total) in totals {
        match recipient {
            DamageRecipient::Player { player } => {
                let change = lost.remove(&player).ok_or("missing life loss")?;
                results.push(DamageResult {
                    recipient,
                    previous: change.previous,
                    current: change.current,
                });
            }
            DamageRecipient::Permanent { object } => {
                if let Some(result) = txn.apply_permanent_damage(
                    object,
                    prior
                        .is_battlefield_planeswalker(object)
                        .then_some(&total.total),
                    total.creature.then_some(&total.ordinary),
                )? {
                    results.push(result);
                }
            }
        }
    }

    for object in deathtouch {
        txn.rules_mut()
            .objects
            .get_mut(&object.card)
            .ok_or("missing deathtouch recipient")?
            .deathtouch_damage = true;
    }
    // CR 702.15e: one life gain per source, including a source that hits
    // several recipients at the same time.
    let mut life_gains = vec![];
    // CR 101.4, 616.1: ask simultaneous gain choices in APNAP
    // order, retaining source order within one player's gains.
    let mut gains: Vec<_> = gains.into_iter().collect();
    gains.sort_by_key(|((_, player), _)| rank[player]);
    for ((source, player), amount) in gains {
        let application = prior.replace_life_gain(player, Some(source), &amount);
        let application = txn.defer_replacement(application)?;
        let change = txn.apply_life_gain(application)?;
        life_gains.push(LifelinkGain {
            source,
            player,
            amount: change.amount(),
            previous: change.previous,
            current: change.current,
        });
    }
    // Freeze the balances for the native trace. Publication writes the
    // commander ledger from the same positive combat damage members.
    let mut commander_damage = vec![];
    for ((commander, recipient), amount) in commanders {
        let previous = txn
            .state
            .rules
            .commanders
            .history(commander)
            .and_then(|h| h.combat_damage.get(&recipient))
            .cloned()
            .unwrap_or_default();
        let mut current = previous.clone();
        current.add(&amount);
        commander_damage.push(CommanderDamageResult {
            commander,
            recipient,
            amount,
            previous,
            current,
        });
    }
    txn.consume_prevention_shields(tx)?;
    Ok(EventFacts {
        damage: Some(DamageSettlement {
            transaction: tx.id,
            hits,
            results,
            commander_damage,
            cancelled,
            life_gains,
            placements,
        }),
        ..Default::default()
    })
}

fn settle_damage_placements(
    txn: &mut RulesTxn,
    prior: &RulesTxn,
    groups: BTreeMap<(DamageRecipient, ObjectId), CounterGroup>,
    rank: &BTreeMap<PlayerId, usize>,
) -> Result<Vec<DamagePlacement>, String> {
    // CR 616.1: ask affected controllers in APNAP order. For one chooser,
    // visit individual sources in order, even across different holders.
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|((recipient, source), group)| (rank[&group.chooser], *source, *recipient));

    let mut permanents = BTreeMap::<ObjectId, Vec<_>>::new();
    let mut placements = Vec::with_capacity(groups.len());
    for ((recipient, source), group) in groups {
        match recipient {
            DamageRecipient::Permanent { object } => {
                let counter = CounterAmount {
                    counter: CounterKind::MinusOneMinusOne,
                    amount: group.amount,
                };
                // CR 120.4c, 614.16: damage itself produces the placement.
                // A replacement can then make effect-only rules eligible.
                let application = prior.counter_placement_application(
                    TargetEntity::Object { object },
                    &counter,
                    false,
                    Some(group.witness.placer),
                    Some(source),
                );
                let application = txn.defer_replacement(application)?;
                permanents
                    .entry(object)
                    .or_default()
                    .push((group.witness, application));
            }
            DamageRecipient::Player { player } => {
                let counter = CounterAmount {
                    counter: recipient.damage_counter(),
                    amount: group.amount,
                };
                let application = prior.counter_placement_application(
                    TargetEntity::Player { player },
                    &counter,
                    false,
                    Some(group.witness.placer),
                    Some(source),
                );
                let application = txn.defer_replacement(application)?;
                txn.settle_player_counter_placement(application)?;
                placements.push(group.witness);
            }
        }
    }
    for (object, mut group) in permanents {
        // Stable ordering keeps exact-source applications in order for
        // placements by the same player on this holder.
        group.sort_by_key(|(placement, _)| placement.placer);
        let rows = group
            .into_iter()
            .map(|(placement, application)| {
                let placer = Some(placement.placer);
                placements.push(placement);
                SettledCounterPlacement {
                    placer,
                    application,
                }
            })
            .collect();
        txn.settle_counter_placement(object, rows, Some(prior))?;
    }
    Ok(placements)
}
