use super::*;

impl RulesTxn {
    /// The once-each-turn key a pending intrinsic trigger would have
    /// recorded: its source incarnation, the face up as it triggered and its
    /// ability index. Only a limited ability ever records it.
    #[inline]
    pub(in crate::engine) fn trigger_use(trigger: &PendingTrigger) -> Option<TriggerUse> {
        trigger_use(trigger)
    }

    /// The turn ledger's spells are this turn's frozen casts by their row's
    /// seat; a limited trigger's use names a card of this game. Replay
    /// proves the counts and uses themselves.
    #[inline]
    pub(in crate::engine) fn validate_turn_history(&self) -> Result<(), String> {
        validate_turn_history(self)
    }

    /// CR 603.2h, 603.3a: the action allowance a trigger names as it
    /// triggers: its source incarnation and values then, its printed index
    /// and the controller it triggered for. None unless the ability limits
    /// its action to once each turn.
    #[inline]
    pub(in crate::engine) fn action_allowance(
        &self,
        source: Option<ObjectId>,
        key: Option<copiable_identity::ValuesKey>,
        ability: EffectiveTriggerAbility,
        player: PlayerId,
    ) -> Result<Option<ActionUse>, String> {
        action_allowance(self, source, key, ability, player)
    }

    #[inline]
    pub(in crate::engine) fn followup_event_binding(
        &self,
        witness: &TriggerEventWitness,
    ) -> Result<EventBinding, String> {
        followup_event_binding(self, witness)
    }

    #[inline]
    pub(in crate::engine) fn enqueue_trigger(
        &mut self,
        ability: (
            EffectiveTriggerAbility,
            Option<copiable_identity::ValuesKey>,
        ),
        controller: PlayerView,
        source_facts: Option<ObjectBefore>,
        grantor: Option<ObjectBefore>,
        death_controller: Option<PlayerId>,
        match_condition: Option<ConditionEvidence>,
        arg5: (TriggerOccurrenceId, TriggerEventWitness, EventBinding, u32),
    ) -> Result<TriggerId, String> {
        enqueue_trigger(
            self,
            ability,
            controller,
            source_facts,
            grantor,
            death_controller,
            match_condition,
            arg5,
        )
    }

    #[inline]
    pub(crate) fn preflight_trigger_emission(&mut self, additional: usize) -> Result<(), String> {
        preflight_trigger_emission(self, additional)
    }

    #[inline]
    pub(in crate::engine) fn preflight_stack_ids(&mut self, additional: u64) -> Result<(), String> {
        preflight_stack_ids(self, additional)
    }

    #[inline]
    pub(in crate::engine) fn apnap_seats(&self) -> impl Iterator<Item = PlayerId> {
        apnap_seats(self)
    }

    #[inline]
    pub(in crate::engine) fn apnap_players(&self) -> Vec<PlayerId> {
        apnap_players(self)
    }

    #[inline]
    pub(in crate::engine) fn frozen_cast_id(witness: &TriggerEventWitness) -> Option<StackId> {
        frozen_cast_id(witness)
    }

    #[inline]
    pub(in crate::engine) fn has_frozen_cast(&self, cast: StackId) -> bool {
        has_frozen_cast(self, cast)
    }

    #[inline]
    pub(in crate::engine) fn retire_frozen_cast(&mut self, cast: StackId) {
        retire_frozen_cast(self, cast)
    }

    #[inline]
    pub(super) fn remove_departed_pending_triggers(&mut self) {
        remove_departed_pending_triggers(self)
    }

    #[inline]
    pub(crate) fn begin_trigger_placement(
        &mut self,
        resume: Frame,
        cleanup: bool,
        changed: bool,
    ) -> Result<bool, String> {
        begin_trigger_placement(self, resume, cleanup, changed)
    }

    /// CR 603.3d: the trigger on top of the stack asks for its modes, then
    /// its targets. A count announced as zero has nothing to ask: the trigger
    /// is placed with no targets.
    #[inline]
    pub(in crate::engine) fn begin_trigger_targets(
        &mut self,
        placement: TriggerPlacement,
        stack_id: StackId,
    ) -> Result<(), String> {
        begin_trigger_targets(self, placement, stack_id)
    }

    #[inline]
    pub(super) fn group_ids(&self, placement: &TriggerPlacement) -> Vec<TriggerId> {
        group_ids(self, placement)
    }

    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn trigger_order_ids(&self) -> Vec<TriggerId> {
        trigger_order_ids(self)
    }

    /// Discover the chooser before the publication assigns the aliases
    /// that order the request.
    #[inline]
    pub(in crate::engine) fn trigger_order_player(&self) -> Option<PlayerId> {
        trigger_order_player(self)
    }

    #[inline]
    pub(in crate::engine) fn trigger_order_options(&self, player: PlayerId) -> Vec<TriggerId> {
        trigger_order_options(self, player)
    }

    #[inline]
    pub(in crate::engine) fn trigger_request(&self) -> Result<Option<Decision<Rules>>, String> {
        trigger_request(self)
    }

    #[inline]
    pub(super) fn finish_trigger_placement(
        &mut self,
        placement: TriggerPlacement,
    ) -> Result<(), String> {
        finish_trigger_placement(self, placement)
    }

    // CR 117.5/603.3b-d: finish all SBAs first; place each controller's
    // triggers in their chosen bottom-to-top order, active player first.
    // Targets are chosen as each invocation is placed, with no priority or
    // mana window between placements. Then check SBAs/pending triggers again.
    #[inline]
    pub(in crate::engine) fn trigger_step(&mut self, frame: Frame) -> Result<(), String> {
        trigger_step(self, frame)
    }
}

#[cfg(feature = "testkit")]
fn trigger_order_ids(txn: &RulesTxn) -> Vec<TriggerId> {
    txn.trigger_order_player()
        .map(|player| txn.trigger_order_options(player))
        .unwrap_or_default()
}

fn trigger_order_player(txn: &RulesTxn) -> Option<PlayerId> {
    let Frame::TriggerOrder { placement } = &txn.state.rules.frame else {
        return None;
    };
    let &player = placement.remaining.first()?;
    if !placement.order.is_empty() {
        return None;
    }
    // CR 603.3b: an order among copies of one printed or granted ability
    // whose labels (source, read facts) its controller cannot tell apart is
    // no choice; they go in id order. A delayed, reflexive or rule trigger
    // carries facts its label omits, so its order is always asked.
    let group: Vec<_> = (txn.state.rules.pending_triggers.iter())
        .filter(|t| t.id.0 < placement.before && t.controller == player)
        .collect();
    let (first, rest) = group.split_first()?;
    if rest.is_empty() {
        return None;
    }
    let alike = matches!(
        first.ability,
        EffectiveTriggerAbility::Gained { .. }
            | EffectiveTriggerAbility::FaceDown { .. }
            | EffectiveTriggerAbility::Intrinsic { .. }
            | EffectiveTriggerAbility::Granted { .. }
    ) && rest
        .iter()
        .all(|t| t.ability == first.ability && t.source_key == first.source_key)
        && trigger_order_labels(txn, player)
            .windows(2)
            .all(|pair| pair[0].0 == pair[1].0);
    (!alike).then_some(player)
}

fn trigger_order_options(txn: &RulesTxn, player: PlayerId) -> Vec<TriggerId> {
    trigger_order_labels(txn, player)
        .into_iter()
        .map(|(_, id)| id)
        .collect()
}

/// A trigger's label as its controller sees it, with any grant's place.
// CR 603.3b: presentation refinements must never affect equivalence or index order.
type OrderLabel = (
    String,
    Option<DecisionSource>,
    Vec<TriggerEventRead>,
    Option<TriggerSourceRef>,
    Option<(u8, u32, u32)>,
);

/// The player's pending triggers by their order label, sorted.
fn trigger_order_labels(txn: &RulesTxn, player: PlayerId) -> Vec<(OrderLabel, TriggerId)> {
    let Frame::TriggerOrder { placement } = &txn.state.rules.frame else {
        return Vec::new();
    };
    let mut options = txn
        .state
        .rules
        .pending_triggers
        .iter()
        .filter(|t| t.id.0 < placement.before && t.controller == player)
        .map(|trigger| {
            let mut label = txn.trigger_option_label(player, trigger);
            // A departure changes a join, not the bound identity or the
            // meaning of an index (CR 400.7, 603.3b).
            for read in &mut label.event_reads {
                match read {
                    TriggerEventRead::Object { gone, .. }
                    | TriggerEventRead::Stack { gone, .. } => *gone = false,
                    TriggerEventRead::Player { .. } | TriggerEventRead::Amount { .. } => {}
                }
            }
            if let Some(bearer) = &mut label.trigger_source {
                bearer.gone = false;
            }
            let printed_place = label
                .source
                .as_ref()
                .and_then(|_| trigger.ability.granted())
                .map(ability_layers::grant_place);
            (
                (
                    label.text,
                    label.source,
                    label.event_reads,
                    label.trigger_source,
                    printed_place,
                ),
                trigger.id,
            )
        })
        .collect::<Vec<_>>();
    options.sort_by(|(a, _), (b, _)| a.cmp(b));
    options
}

fn trigger_use(trigger: &PendingTrigger) -> Option<TriggerUse> {
    match trigger.ability {
        EffectiveTriggerAbility::Intrinsic { index } => Some(TriggerUse {
            source: trigger.source?,
            key: trigger.source_key?,
            ability: index,
        }),
        _ => None,
    }
}

fn validate_turn_history(txn: &RulesTxn) -> Result<(), String> {
    txn.validate_history()?;
    for (seat, uses) in txn.state.rules.play_permission_uses.iter().enumerate() {
        let casts = txn
            .state
            .rules
            .history
            .records
            .iter()
            .filter(|record| {
                record.turn == txn.state.rules.turn.number
                    && record.player.0 as usize == seat
                    && matches!(record.fact, HistoryFact::Cast { .. })
            })
            .count();
        if uses
            .windows(2)
            .any(|pair| pair[0].permission >= pair[1].permission)
            || uses.iter().map(|used| u64::from(used.count)).sum::<u64>() > casts as u64
            || !uses.iter().all(|used| {
                txn.play_permission_limit(&used.permission)
                    .is_some_and(|limit| {
                        used.count > 0
                            && used.count <= limit.maximum
                            && (!limit.only_your_turn
                                || seat == txn.state.rules.turn_owner.0 as usize)
                    })
            })
        {
            return Err("snapshot play permission use invariant".into());
        }
    }
    if txn.state.rules.trigger_uses.iter().any(|key| {
        txn.effective_trigger(
            Some(key.key),
            EffectiveTriggerAbility::Intrinsic { index: key.ability },
        )
        .map_or(true, |ability| !ability.condition.once_each_turn())
    }) {
        return Err("snapshot trigger use invariant".into());
    }
    if txn.state.rules.action_uses.iter().any(|used| {
        txn.action_allowance(
            Some(used.source),
            Some(used.key),
            EffectiveTriggerAbility::Intrinsic {
                index: used.ability,
            },
            used.player,
        )
        .ok()
        .flatten()
            != Some(*used)
    }) {
        return Err("snapshot action use invariant".into());
    }
    Ok(())
}

fn action_allowance(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
    player: PlayerId,
) -> Result<Option<ActionUse>, String> {
    match ability {
        // Only printed triggers can carry a per-turn action limit.
        EffectiveTriggerAbility::Intrinsic { index } if key.is_some() => {
            if !txn
                .effective_trigger(key, ability)?
                .condition
                .action_once_each_turn()
            {
                return Ok(None);
            }
            Ok(Some(ActionUse {
                source: source.ok_or("action limit without its source")?,
                key: key.ok_or("action limit without its values key")?,
                ability: index,
                player,
            }))
        }
        // Use rows are keyed by printed index; a granted trigger with a
        // limit is rejected before it is granted, and the witness refuses
        // any other limited trigger.
        EffectiveTriggerAbility::Gained { .. }
        | EffectiveTriggerAbility::FaceDown { .. }
        | EffectiveTriggerAbility::Intrinsic { .. }
        | EffectiveTriggerAbility::Granted { .. }
        | EffectiveTriggerAbility::Emblem { .. }
        | EffectiveTriggerAbility::Followup { .. }
        | EffectiveTriggerAbility::Rule { .. } => Ok(None),
    }
}

fn followup_event_binding(
    txn: &RulesTxn,
    witness: &TriggerEventWitness,
) -> Result<EventBinding, String> {
    EventBinding::from_witness(witness, None, txn, txn, &[])
}

fn enqueue_trigger(
    txn: &mut RulesTxn,
    (ability, source_key): (
        EffectiveTriggerAbility,
        Option<copiable_identity::ValuesKey>,
    ),
    PlayerView {
        you: controller,
        enchanted_player,
    }: PlayerView,
    source_facts: Option<ObjectBefore>,
    grantor: Option<ObjectBefore>,
    death_controller: Option<PlayerId>,
    match_condition: Option<ConditionEvidence>,
    (occurrence, witness, binding, repeat): (
        TriggerOccurrenceId,
        TriggerEventWitness,
        EventBinding,
        u32,
    ),
) -> Result<TriggerId, String> {
    // CR 113.7a, 113.10a: exactly a static's granted trigger records its
    // grantor; an effect's records none.
    if ability.granted().and_then(|grant| grant.grantor().copied())
        != grantor.as_ref().map(|facts| facts.object)
    {
        return Err("granted trigger grantor mismatch".into());
    }
    // CR 603.3a: a triggered ability is controlled by whoever controlled its
    // source when it triggered, unless it is a delayed triggered ability,
    // whose controller CR 603.7d-f set instead.
    let controlled_by_source = match ability {
        // A delayed (CR 603.7a) or reflexive (CR 603.12) trigger a resolving
        // spell or ability creates is a resolution row, controlled by that
        // spell's or ability's controller (CR 603.7d-e), whoever controls
        // the row's source now.
        EffectiveTriggerAbility::Followup { .. } => false,
        // A mana ability doesn't use the stack (CR 605.3b), so it creates no
        // resolution row: its "when that mana is spent" rider is the one
        // delayed trigger carried as a printed ability (CR 106.6a). The
        // player who controlled the mana ability controls it (CR 603.7e).
        EffectiveTriggerAbility::Gained { .. }
        | EffectiveTriggerAbility::FaceDown { .. }
        | EffectiveTriggerAbility::Intrinsic { .. }
        | EffectiveTriggerAbility::Granted { .. } => {
            !matches!(occurrence, TriggerOccurrenceId::ManaSpent(_))
        }
        // A rule or emblem trigger has no card or permanent source. An
        // emblem's owner controls it (CR 109.4c).
        EffectiveTriggerAbility::Rule { .. } | EffectiveTriggerAbility::Emblem { .. } => false,
    };
    if controlled_by_source
        && source_facts
            .as_ref()
            .is_some_and(|fact| fact.controller != controller)
    {
        return Err("trigger controller is not its source's controller".into());
    }
    txn.preflight_trigger_emission(1)?;
    let id = TriggerId(txn.state.rules.next_trigger_id);
    txn.rules_mut().next_trigger_id += 1;
    let source = source_facts.as_ref().map(|fact| fact.object);
    let order_reads = order_reads::OrderReads::capture(
        txn,
        (ability, source, source_key),
        (&occurrence, &witness, &binding),
    )?;
    let source_handles = source
        .map(|source| txn.capture_trigger_source_handles(source))
        .transpose()?
        .unwrap_or_default();
    let grantor = match (ability.granted(), grantor) {
        (Some(grant @ ability_layers::GrantKey::Effect { .. }), _) => {
            Some(Box::new(ability_layers::capture_grant(txn, grant)?))
        }
        (_, Some(facts)) => Some(Box::new(actions::GrantorFacts::Object {
            handles: txn.capture_trigger_source_handles(facts.object)?,
            facts,
        })),
        (_, None) => None,
    };
    if let TriggerEventWitness::SpellCast { cast } = &witness
        && let Some(announcement) = &cast.announcement
    {
        let digest = mtg_contracts::digest(announcement)?;
        let receipt = txn
            .rules_mut()
            .history
            .cast_mut(cast.stack_id)
            .ok_or("missing cast for a frozen announcement")?;
        if receipt
            .announcement_sha256
            .as_ref()
            .is_some_and(|stored| stored != &digest)
        {
            return Err("inconsistent frozen cast announcement".into());
        }
        receipt.announcement_sha256 = Some(digest);
    }
    txn.rules_mut().pending_triggers.push(PendingTrigger {
        grantor,
        enchanted_player,
        source_key,
        death_controller,
        match_condition,
        id,
        source,
        controller,
        ability,
        source_facts: source_facts.clone(),
        source_handles,
        event: occurrence.clone(),
        witness: witness.clone(),
        binding,
        order_reads,
        repeat,
    });
    txn.record_event(Event::TriggerCollected {
        trigger_id: id,
        source,
        player: controller,
        ability,
        occurrence,
        witness,
        source_facts: source_facts.map(Box::new),
    })?;
    Ok(id)
}

fn preflight_trigger_emission(txn: &mut RulesTxn, additional: usize) -> Result<(), String> {
    txn.check_stack_capacity(additional)?;
    let additional = u64::try_from(additional).map_err(|_| "trigger ID resource limit")?;
    if txn
        .state
        .rules
        .next_trigger_id
        .checked_add(additional)
        .is_none()
    {
        return Err(txn.capacity_error(RuleFault::TriggerIdCapacityExceeded {
            next: txn.state.rules.next_trigger_id,
            additional,
        }));
    }
    txn.preflight_stack_ids(additional)
}

fn preflight_stack_ids(txn: &mut RulesTxn, additional: u64) -> Result<(), String> {
    // One stack ID per pending trigger, plus any new entries.
    let pending = u64::try_from(txn.state.rules.pending_triggers.len())
        .map_err(|_| "stack ID resource limit")?;
    let requested = pending
        .checked_add(additional)
        .ok_or("stack ID resource limit")?;
    if u64::from(txn.state.rules.next_stack_id)
        .checked_add(requested)
        .is_none_or(|end| end > u64::from(u32::MAX))
    {
        return Err(txn.capacity_error(RuleFault::StackIdCapacityExceeded {
            next: txn.state.rules.next_stack_id,
            additional: requested,
        }));
    }
    Ok(())
}

fn apnap_seats(txn: &RulesTxn) -> impl Iterator<Item = PlayerId> {
    let anchor = txn.state.rules.turn_owner.0;
    (0..4).map(move |offset| PlayerId((anchor + offset) % 4))
}

fn apnap_players(txn: &RulesTxn) -> Vec<PlayerId> {
    txn.apnap_seats().filter(|p| txn.is_live(*p)).collect()
}

fn frozen_cast_id(witness: &TriggerEventWitness) -> Option<StackId> {
    match witness {
        TriggerEventWitness::SpellCast { cast } if cast.announcement.is_some() => {
            Some(cast.stack_id)
        }
        _ => None,
    }
}

fn has_frozen_cast(txn: &RulesTxn, cast: StackId) -> bool {
    let rules = &txn.state.rules;
    rules
        .pending_triggers
        .iter()
        .any(|trigger| RulesTxn::frozen_cast_id(&trigger.witness) == Some(cast))
        || rules
            .stack
            .iter()
            .chain(rules.detached.values())
            .any(|entry| entry.kind.frozen_cast() == Some(cast))
}

fn retire_frozen_cast(txn: &mut RulesTxn, cast: StackId) {
    if !txn.has_frozen_cast(cast)
        && let Some(receipt) = txn.rules_mut().history.cast_mut(cast)
    {
        receipt.announcement_sha256 = None;
    }
}

fn remove_departed_pending_triggers(txn: &mut RulesTxn) {
    let live = txn.live_players();
    let mut frozen_casts = Vec::new();
    txn.rules_mut().pending_triggers.retain(|trigger| {
        if live.contains(&trigger.controller) {
            return true;
        }
        frozen_casts.extend(RulesTxn::frozen_cast_id(&trigger.witness));
        false
    });
    for cast in frozen_casts {
        txn.retire_frozen_cast(cast);
    }
}

fn begin_trigger_placement(
    txn: &mut RulesTxn,
    resume: Frame,
    cleanup: bool,
    changed: bool,
) -> Result<bool, String> {
    if txn.state.rules.pending_triggers.is_empty() {
        return Ok(false);
    }
    txn.remove_departed_pending_triggers();
    if txn.state.rules.pending_triggers.is_empty() {
        return Ok(false);
    }
    txn.rules_mut().frame = Frame::TriggerOrder {
        placement: TriggerPlacement {
            resume: txn.save_frame(resume),
            cleanup,
            changed,
            remaining: txn.apnap_players(),
            before: txn.state.rules.next_trigger_id,
            order: vec![],
        },
    };
    // CR 117.5, 800.4a: an input accepted for the resumed decision before a
    // departure's stabilization (a pass, say) is stale once triggers are put
    // on the stack first; its player decides again afterwards.
    if txn
        .state
        .rules
        .pending
        .as_ref()
        .is_some_and(|p| txn.validate_pending(p).is_err())
    {
        txn.rules_mut().pending = None;
    }
    Ok(true)
}

fn begin_trigger_targets(
    txn: &mut RulesTxn,
    placement: TriggerPlacement,
    stack_id: StackId,
) -> Result<(), String> {
    if !txn.unbound_modes(txn.top()?)? && stack_costs::announces_zero_targets(txn)? {
        return txn.place_entity_trigger(placement, stack_id);
    }
    txn.rules_mut().frame = Frame::TriggerTargets {
        placement,
        stack_id,
    };
    Ok(())
}

fn group_ids(txn: &RulesTxn, placement: &TriggerPlacement) -> Vec<TriggerId> {
    let Some(player) = placement.remaining.first() else {
        return vec![];
    };
    txn.state
        .rules
        .pending_triggers
        .iter()
        .filter(|t| t.id.0 < placement.before && t.controller == *player)
        .map(|t| t.id)
        .collect()
}

fn trigger_request(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    let Some(player) = txn.trigger_order_player() else {
        return Ok(None);
    };
    let ids = txn.trigger_order_options(player);
    let count = ids.len() as u32;
    Ok(Some(
        txn.order(
            player,
            Reason::OrderTriggers,
            ids.into_iter()
                .map(|trigger| Candidate::Trigger { trigger })
                .collect(),
            count,
        ),
    ))
}

fn finish_trigger_placement(txn: &mut RulesTxn, placement: TriggerPlacement) -> Result<(), String> {
    txn.rules_mut().frame = Frame::Stabilize {
        resume: placement.resume,
        cleanup: placement.cleanup,
        changed: placement.changed,
    };
    Ok(())
}

fn trigger_step(txn: &mut RulesTxn, frame: Frame) -> Result<(), String> {
    match frame {
        Frame::TriggerOrder { mut placement } => {
            if !placement.order.is_empty() {
                let id = placement.order.remove(0);
                let index = txn
                    .state
                    .rules
                    .pending_triggers
                    .iter()
                    .position(|t| t.id == id)
                    .ok_or("missing ordered trigger")?;
                let trigger = txn.rules_mut().pending_triggers.remove(index);
                trigger
                    .instance()
                    .validate_binding(txn, trigger.enchanted_player)?;
                txn.validate_match_condition(
                    &trigger.instance(),
                    trigger.match_condition.as_ref(),
                )?;
                if !txn.is_live(trigger.controller) {
                    if let Some(cast) = RulesTxn::frozen_cast_id(&trigger.witness) {
                        txn.retire_frozen_cast(cast);
                    }
                    txn.rules_mut().frame = Frame::TriggerOrder { placement };
                    return Ok(());
                }
                let stack_id = StackId(txn.state.rules.next_stack_id);
                txn.rules_mut().next_stack_id = txn
                    .state
                    .rules
                    .next_stack_id
                    .checked_add(1)
                    .ok_or("stack ID resource limit")?;
                // CR 603.3a: the controller and values as it triggered.
                let action_use = txn.action_allowance(
                    trigger.source,
                    trigger.source_key,
                    trigger.ability,
                    trigger.controller,
                )?;
                let targeted = match trigger.ability {
                    EffectiveTriggerAbility::Gained { .. }
                    | EffectiveTriggerAbility::FaceDown { .. }
                    | EffectiveTriggerAbility::Intrinsic { .. }
                    | EffectiveTriggerAbility::Granted { .. }
                    | EffectiveTriggerAbility::Emblem { .. } => {
                        let ability = txn.effective_trigger(trigger.source_key, trigger.ability)?;
                        !ability.program.targets.is_empty() || ability.modal.is_some()
                    }
                    EffectiveTriggerAbility::Followup { creator, cursor } => !txn
                        .resolution_trigger_program(ResolutionTriggerKey { creator, cursor })?
                        .targets
                        .is_empty(),
                    EffectiveTriggerAbility::Rule { .. } => false,
                };
                let zero = ManaCost {
                    generic: Quantity::zero(),
                    colored: vec![],
                };
                // CR 701.27g: the transform count as an ability is put on
                // the stack, or as a delayed trigger was created.
                let source_transforms = match trigger.ability {
                    EffectiveTriggerAbility::Followup { creator, cursor } => {
                        txn.resolution_trigger_transforms(ResolutionTriggerKey { creator, cursor })?
                    }
                    EffectiveTriggerAbility::Gained { .. }
                    | EffectiveTriggerAbility::FaceDown { .. }
                    | EffectiveTriggerAbility::Intrinsic { .. }
                    | EffectiveTriggerAbility::Granted { .. } => {
                        txn.current(trigger.source_id()?).map_or_else(
                            |_| trigger.source_facts.as_ref().map_or(0, |f| f.transforms),
                            |o| o.transforms,
                        )
                    }
                    EffectiveTriggerAbility::Rule { .. }
                    | EffectiveTriggerAbility::Emblem { .. } => 0,
                };
                let bound = trigger.order_reads.into_stack_bound(txn, id);
                txn.rules_mut().stack.push(StackInstance {
                    target_update: None,
                    target_triggers: vec![],
                    mode_mask: None,
                    mode_condition: None,
                    alternative_condition: None,
                    hybrid_colors: vec![],
                    cost_lock: None,
                    selected_additional_costs: None,

                    x: None,
                    divided: vec![],
                    counter_removal: None,
                    death_controller: trigger.death_controller,
                    chosen_payment: vec![],
                    bound,
                    paid_costs: None,
                    convoked_by: vec![],
                    effect_source_handles: vec![],
                    source_facts: trigger.source_facts.clone(),
                    entity_targets: vec![],
                    announced_entity_targets: vec![],
                    stack_targets: vec![],
                    announced_stack_targets: vec![],
                    source_key: trigger.source_key,
                    source_transforms,
                    kind: StackKind::Triggered {
                        match_condition: trigger.match_condition,
                        ability: trigger.ability,
                        grantor: trigger.grantor,
                        enchanted_player: trigger.enchanted_player,
                        source_handles: trigger.source_handles,
                        trigger_id: id,
                        event: trigger.event,
                        witness: trigger.witness,
                        binding: trigger.binding,
                        repeat: trigger.repeat,
                        action_use,
                    },
                    player_targets: vec![],
                    target_players: vec![],
                    id: stack_id,
                    source: trigger.source,
                    controller: trigger.controller,
                    copy_of: None,
                    targets: vec![],
                    announced_targets: vec![vec![]; 4],
                    paid: (!targeted).then_some(zero.clone()),
                    mana_uncounterable: false,
                    mana_entry_counters: Vec::new(),
                    play_cost: PlayCost::Printed,
                    cast_children: vec![],
                    departure: StackDeparture::Unchanged,
                    total_cost: zero,
                    play_permission: None,
                    cast_from: trigger
                        .source_facts
                        .as_ref()
                        .map_or(Zone::Stack, |f| f.zone),
                });
                placement.changed |= placement.cleanup;
                if let Some(events) = &mut txn.table_events {
                    events.push(publish::table_events::Beat::Push(stack_id));
                }
                txn.rules_mut().passes.clear();
                if targeted {
                    txn.begin_trigger_targets(placement, stack_id)?;
                } else {
                    txn.record_event(Event::TriggerPlaced {
                        trigger_id: id,
                        stack_id,
                        player: trigger.controller,
                    })?;
                    txn.rules_mut().frame = Frame::TriggerOrder { placement };
                }
            } else if txn.trigger_request()?.is_some() {
                let input = txn
                    .rules_mut()
                    .pending
                    .take()
                    .ok_or("missing trigger ordering input")?;
                let order = input.triggers()?;
                txn.record_event(Event::TriggersOrdered {
                    player: input.player,
                    order: order.clone(),
                })?;
                placement.order = order;
                txn.rules_mut().frame = Frame::TriggerOrder { placement };
            } else if placement.remaining.is_empty() {
                txn.finish_trigger_placement(placement)?;
            } else {
                let candidates = txn.group_ids(&placement);
                if candidates.is_empty() {
                    placement.remaining.remove(0);
                } else {
                    placement.order = candidates;
                }
                txn.rules_mut().frame = Frame::TriggerOrder { placement };
            }
        }
        Frame::TriggerTargets {
            placement,
            stack_id,
        } => {
            if !txn.top_has_target_domain()? {
                txn.rules_mut().pending = None;
                return txn.reject_trigger_placement(
                    placement,
                    stack_id,
                    TriggerPlacementFailure::NoLegalTargets,
                );
            }
            if txn.unbound_modes(txn.top()?)? {
                return txn.bind_trigger_modes(placement, stack_id);
            }
            let mixed_stack = txn
                .program()?
                .targets
                .first()
                .is_some_and(|t| t.domain == TargetDomain::StackOrBattlefield)
                && matches!(
                    txn.state
                        .rules
                        .pending
                        .as_ref()
                        .ok_or("missing trigger target input")?
                        .one()?,
                    Candidate::Stack { .. }
                );
            let program = txn.program()?;
            let route = program.targets.first().and_then(TargetSpec::route);
            if program.uses_mixed_entity_targets() || route == Some(TargetRoute::Entity) {
                return txn.bind_trigger_entity_targets(placement, stack_id);
            }
            if !mixed_stack
                && matches!(
                    route,
                    Some(TargetRoute::Object | TargetRoute::StackOrBattlefield)
                )
            {
                return txn.bind_trigger_object_targets(placement, stack_id);
            }
            let input = txn
                .rules_mut()
                .pending
                .take()
                .ok_or("missing trigger target input")?;
            let stack_slots = route == Some(TargetRoute::Stack);
            let players = if stack_slots || mixed_stack {
                txn.store_stack_targets(stack_id, input.stack_targets()?)?;
                Vec::new()
            } else {
                input.players()?
            };
            let top = txn
                .rules_mut()
                .stack
                .last_mut()
                .ok_or("missing targeted trigger")?;
            if top.id != stack_id {
                return Err("targeted trigger identity invariant".into());
            }
            let StackKind::Triggered { trigger_id, .. } = top.kind else {
                return Err("targeted trigger kind invariant".into());
            };
            top.player_targets = players;
            top.paid = Some(top.total_cost.clone());
            let controller = top.controller;
            txn.record_event(Event::TriggerPlaced {
                trigger_id,
                stack_id,
                player: controller,
            })?;
            txn.rules_mut().frame = Frame::TriggerOrder { placement };
        }
        Frame::TriggerDivide {
            placement,
            stack_id,
        } => {
            txn.bind_division(stack_id)?;
            txn.place_entity_trigger(placement, stack_id)?;
        }
        _ => return Err("trigger placement frame invariant".into()),
    }
    Ok(())
}
