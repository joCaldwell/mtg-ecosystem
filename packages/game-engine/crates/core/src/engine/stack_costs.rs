use super::*;
use history_query::{HistoryFact, HistoryId};
use mtg_contracts::kir::{Cond as KirCond, CondSite, check_cond};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnouncementOrigin {
    #[default]
    Spell,
    Activated,
}
impl AnnouncementOrigin {
    pub(super) fn is_spell(&self) -> bool {
        matches!(self, Self::Spell)
    }
}

/// CR 602.5b-c, 400.7: a turn limit follows the ability slot of this
/// incarnation through control changes. A zone change creates a new object;
/// a transformed permanent's other face has its own abilities (CR 712.15).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivationUse {
    pub source: ObjectId,
    /// CR 113.7a: the values the ability was activated from.
    pub key: copiable_identity::ValuesKey,
    pub ability: u32,
    /// CR 602.5b: the zero-based use this turn of a limited ability.
    #[serde(default, skip_serializing_if = "is_zero_use")]
    pub nth: u32,
}

fn is_zero_use(n: &u32) -> bool {
    *n == 0
}

impl RulesTxn {
    #[inline]
    pub(super) fn counter_removal_decision(
        &self,
        cast: &Casting,
    ) -> Result<Decision<Rules>, String> {
        counter_removal_decision(self, cast)
    }

    #[inline]
    pub(super) fn bind_counter_removal(&mut self, cast: Casting) -> Result<(), String> {
        bind_counter_removal(self, cast)
    }

    /// CR 602.1b, 602.5, 605.3a: the one eligibility measurement shared by
    /// "is this activation offered" and "may this activation begin" for
    /// stack and mana abilities. The activation keeps what the condition
    /// read as evidence; the condition is never read again. An unaudited
    /// condition never holds.
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn activation_condition_check(
        &self,
        player: PlayerId,
        source: ObjectId,
        condition: &KirCond,
    ) -> Result<ConditionEvidence, String> {
        activation_condition_check(self, player, source, condition)
    }

    /// Snapshot validation: an activation of an ability with a condition
    /// carries passing evidence the condition could have read; any other
    /// ability carries none.
    #[inline]
    pub(super) fn validate_activation_condition_check(
        &self,
        player: PlayerId,
        source: ObjectId,
        condition: Option<&KirCond>,
        check: Option<&ConditionEvidence>,
    ) -> Result<(), String> {
        validate_activation_condition_check(self, player, source, condition, check)
    }

    /// The condition of stack ability `ability`, read from the values
    /// `defining` keys: its source's for a printed ability, its grantor's
    /// for a granted one (CR 113.7a: as it was activated).
    #[inline]
    pub(super) fn activated_condition(
        &self,
        defining: copiable_identity::ValuesKey,
        ability: ability_layers::ActivatedKey,
    ) -> Result<Option<KirCond>, String> {
        activated_condition(self, defining, ability)
    }

    #[inline]
    pub(super) fn activation_restriction_allows(
        &self,
        player: PlayerId,
        source: ObjectId,
        ability: ability_layers::ActivatedKey,
        restriction: &ActivationRestriction,
    ) -> bool {
        activation_restriction_allows(self, player, source, ability, restriction)
    }

    /// CR 602.5b: completed activations this turn of one ability of this
    /// incarnation's values.
    #[inline]
    fn activation_use_count(
        &self,
        source: ObjectId,
        key: copiable_identity::ValuesKey,
        ability: u32,
    ) -> u32 {
        activation_use_count(self, source, key, ability)
    }

    #[inline]
    pub(super) fn validate_activation_uses(&self) -> Result<(), String> {
        validate_activation_uses(self)
    }

    #[inline]
    pub(super) fn activation_limit(
        &self,
        source: copiable_identity::ValuesKey,
        ability: u32,
    ) -> Result<Option<u32>, String> {
        activation_limit(self, source, ability)
    }

    /// CR 601.2i, 602.2b, 602.5b: only a successfully completed activation
    /// uses the limit. A reversed announcement never used that ability.
    #[inline]
    pub(super) fn record_ability_activated(
        &mut self,
        stack_id: StackId,
        source: ObjectId,
        player: PlayerId,
        ability: ability_layers::ActivatedKey,
    ) -> Result<(), String> {
        record_ability_activated(self, stack_id, source, player, ability)
    }

    /// CR 602.2a, 113.6j: a graveyard card's activated ability is
    /// activated by that card's owner, from that owner's own graveyard.
    #[inline]
    pub(super) fn graveyard_activation_source_payable(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> bool {
        graveyard_activation_source_payable(self, player, source)
    }

    /// The off-battlefield source still sits where its cost moves it from.
    #[inline]
    pub(super) fn zone_source_payable(
        &self,
        zone: FunctioningZone,
        player: PlayerId,
        source: ObjectId,
    ) -> bool {
        zone_source_payable(self, zone, player, source)
    }

    // CR602.2/702.29a: a hand card's owner activates it. A stale battlefield
    // controller never supplies (or removes) permission outside battlefield.
    #[inline]
    pub(super) fn hand_activation_source_payable(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> bool {
        hand_activation_source_payable(self, player, source)
    }

    // CR 606.3–4: track the permanent incarnation, across its abilities
    // and control changes. This payment never opens a mana window.
    #[inline]
    pub(super) fn loyalty_after_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        change: &Quantity,
    ) -> Result<Quantity, String> {
        loyalty_after_cost(self, player, object, change)
    }

    /// CR 606.4: put `change` loyalty counters on the source or remove
    /// exactly `-change`. Zero changes no balance.
    #[inline]
    pub(super) fn pay_loyalty_counters(
        &mut self,
        object: ObjectId,
        change: &Quantity,
    ) -> Result<(), String> {
        pay_loyalty_counters(self, object, change)
    }

    /// CR 606.3: the activation-use half of a loyalty cost, paid even when
    /// the cost changes no counter.
    #[inline]
    pub(super) fn stamp_loyalty_use(&mut self, object: ObjectId) -> Result<(), String> {
        stamp_loyalty_use(self, object)
    }

    #[inline]
    pub(crate) fn announce_ability(
        &mut self,
        player: PlayerId,
        _decision_id: u64,
        object: ObjectId,
        ability: ability_layers::ActivatedKey,
    ) -> Result<(), String> {
        announce_ability(self, player, _decision_id, object, ability)
    }

    /// CR 107.3a, 107.4e-f, 601.2f, 602.2b: the next announcement stage of
    /// an activation whose cost has hybrid symbols or X, then its targets or
    /// mana window. The total cost always includes what is announced; with
    /// no mana left to pay (2 life for every Phyrexian symbol, X of 0) there
    /// is no mana window and the remaining costs are paid at once (CR
    /// 601.2g-h).
    #[inline]
    fn activated_announcement(&mut self, cast: Casting) -> Result<(), String> {
        activated_announcement(self, cast)
    }

    /// The spell or activation announcement stage after a hybrid or X
    /// choice.
    #[inline]
    pub(super) fn continue_announcement(&mut self, cast: Casting) -> Result<(), String> {
        continue_announcement(self, cast)
    }

    #[inline]
    pub(super) fn validate_activated_entry(
        &self,
        entry: &StackInstance,
        ability: ability_layers::ActivatedKey,
        source_handles: &[publish::StoredObjectHandle],
    ) -> Result<(), String> {
        validate_activated_entry(self, entry, ability, source_handles)
    }

    #[inline]
    pub(super) fn validate_stack_bindings(&self, entry: &StackInstance) -> Result<(), String> {
        validate_stack_bindings(self, entry)
    }

    // CR 101.2/101.3, 113.6 and 608.2b: protection applies when countering
    // the source spell. Its stack target legality is evaluated separately.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn spell_cannot_be_countered(&self, entry: &StackInstance) -> Result<bool, String> {
        spell_cannot_be_countered(self, entry)
    }
}

fn activation_condition_check(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    condition: &KirCond,
) -> Result<ConditionEvidence, String> {
    check_cond(CondSite::Activation { source: true }, condition).map_err(|e| e.to_string())?;
    let ctx = CondCtx::Activation {
        player,
        source: Some(source),
    };
    let evidence = txn.condition_evidence(&ctx, condition)?;
    if !evidence.passed {
        return Err("activation condition is not met".into());
    }
    Ok(evidence)
}
fn validate_activation_condition_check(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    condition: Option<&KirCond>,
    check: Option<&ConditionEvidence>,
) -> Result<(), String> {
    let invalid = || "snapshot activation condition evidence invariant".to_string();
    let (condition, check) = match (condition, check) {
        (None, None) => return Ok(()),
        (Some(condition), Some(check)) => (condition, check),
        _ => return Err(invalid()),
    };
    check_cond(CondSite::Activation { source: true }, condition).map_err(|_| invalid())?;
    let ctx = CondCtx::Activation {
        player,
        source: Some(source),
    };
    if !check.passed
        || txn
            .validate_condition_evidence(&ctx, condition, check)
            .is_err()
    {
        return Err(invalid());
    }
    Ok(())
}
fn activated_condition(
    txn: &RulesTxn,
    defining: copiable_identity::ValuesKey,
    ability: ability_layers::ActivatedKey,
) -> Result<Option<KirCond>, String> {
    let defined = match ability {
        ActivatedAbilityIdentity::Printed { index } => txn
            .face_definition(defining)?
            .activated
            .get(index as usize)
            .ok_or("missing activated ability")?,
        ActivatedAbilityIdentity::Granted { grant } => {
            ability_layers::granted_activated(txn.face_definition(defining)?, grant)?
        }
        ActivatedAbilityIdentity::Gained { .. } => {
            return Err("a gained ability's condition is read as printed".into());
        }
    };
    Ok(defined
        .restriction
        .as_ref()
        .and_then(|r| r.condition.clone()))
}
fn activation_restriction_allows(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    ability: ability_layers::ActivatedKey,
    restriction: &ActivationRestriction,
) -> bool {
    let own_turn = txn.state.rules.active == Some(player);
    let step = txn.state.rules.turn.step;
    let in_window = match restriction.window {
        None => true,
        Some(ActivationWindow::YourTurn) => own_turn,
        Some(ActivationWindow::YourUpkeep) => own_turn && step == TurnStep::Upkeep,
        Some(ActivationWindow::Combat) => step.phase() == Phase::Combat,
        Some(ActivationWindow::EndOfCombat) => step == TurnStep::EndCombat,
        Some(ActivationWindow::NotYourTurn) => txn.state.rules.active.is_some() && !own_turn,
        // CR 500.8: an earlier combat phase this turn declared attackers.
        Some(ActivationWindow::YourTurnBeforeAttackers) => {
            own_turn
                && txn.state.rules.turn.schedule.combats()
                    <= usize::from(step.phase() == Phase::Combat)
                && matches!(
                    step,
                    TurnStep::Upkeep
                        | TurnStep::Draw
                        | TurnStep::PrecombatMain
                        | TurnStep::BeginningCombat
                )
        }
    };
    in_window
        && restriction
            .condition
            .as_ref()
            .is_none_or(|c| txn.activation_condition_check(player, source, c).is_ok())
        && restriction.each_turn_limit().is_none_or(|limit| {
            // Use rows are keyed by the defining values and printed index
            // (CR 602.5b, 707.9a).
            txn.activated_origin(source, ability)
                .is_ok_and(|(key, stacked)| {
                    stacked
                        .printed_index()
                        .is_some_and(|index| txn.activation_use_count(source, key, index) < limit)
                })
        })
}
fn activation_use_count(
    txn: &RulesTxn,
    source: ObjectId,
    key: copiable_identity::ValuesKey,
    ability: u32,
) -> u32 {
    let uses = txn
        .state
        .rules
        .activation_uses
        .iter()
        .filter(|k| k.source == source && k.key == key && k.ability == ability)
        .count();
    u32::try_from(uses).unwrap_or(u32::MAX)
}
fn validate_activation_uses(txn: &RulesTxn) -> Result<(), String> {
    for key in &txn.state.rules.activation_uses {
        // Uses are numbered from zero without gaps, below the limit.
        let earlier = key.nth.checked_sub(1).is_none_or(|nth| {
            txn.state
                .rules
                .activation_uses
                .contains(&ActivationUse { nth, ..*key })
        });
        if txn.current(key.source)?.zone != Zone::Battlefield
            || !earlier
            || txn
                .activation_limit(key.key, key.ability)?
                .is_none_or(|limit| key.nth >= limit)
        {
            return Err("snapshot activation use invariant".into());
        }
    }
    Ok(())
}
pub(super) fn activation_limit(
    txn: &RulesTxn,
    source: copiable_identity::ValuesKey,
    ability: u32,
) -> Result<Option<u32>, String> {
    Ok(txn
        .face_definition(source)?
        .activated
        .get(ability as usize)
        .ok_or("missing limited activation slot")?
        .restriction
        .as_ref()
        .and_then(ActivationRestriction::each_turn_limit))
}
fn record_ability_activated(
    txn: &mut RulesTxn,
    stack_id: StackId,
    source: ObjectId,
    player: PlayerId,
    ability: ability_layers::ActivatedKey,
) -> Result<(), String> {
    // The activated values, fixed as the ability was put on the stack.
    let entry = txn.entry(stack_id)?;
    let key = entry.program_key()?;
    let from = entry.cast_from;
    let payment = chosen_cost::contribution::record(txn, entry, ability)?;
    if let Some(index) = ability.printed_index()
        && let Some(limit) = txn.activation_limit(key, index)?
        && txn.current(source).is_ok()
    {
        let nth = txn.activation_use_count(source, key, index);
        if nth >= limit
            || !txn.rules_mut().activation_uses.insert(ActivationUse {
                source,
                key,
                ability: index,
                nth,
            })
        {
            return Err("activation limit already used".into());
        }
    }
    // CR 602.2b: count completed activations, even if a cost moved the
    // card out of the graveyard. The announcement pins the original zone.
    let record = txn.history_record(
        HistoryId::Activation(stack_id),
        player,
        HistoryFact::Activated { from, payment },
    );
    txn.rules_mut().history.push(record);
    txn.record_event(Event::AbilityActivated {
        stack_id,
        source,
        player,
        ability,
    })?;
    txn.collect_activation_triggers(stack_id, player)?;
    txn.finish_target_triggers(stack_id)
}
fn graveyard_activation_source_payable(txn: &RulesTxn, player: PlayerId, source: ObjectId) -> bool {
    txn.is_live(player)
        && txn
            .current(source)
            .is_ok_and(|o| o.zone == (Zone::Graveyard { owner: player }))
        && txn
            .state
            .rules
            .cards
            .get(&source.card)
            .is_some_and(|c| c.owner == player)
}
fn zone_source_payable(
    txn: &RulesTxn,
    zone: FunctioningZone,
    player: PlayerId,
    source: ObjectId,
) -> bool {
    match zone {
        FunctioningZone::Hand => txn.hand_activation_source_payable(player, source),
        FunctioningZone::Graveyard => txn.graveyard_activation_source_payable(player, source),
        FunctioningZone::Battlefield
        | FunctioningZone::Stack
        | FunctioningZone::Exile
        | FunctioningZone::Any
        | FunctioningZone::Command => false,
    }
}
fn hand_activation_source_payable(txn: &RulesTxn, player: PlayerId, source: ObjectId) -> bool {
    txn.is_live(player)
        && txn
            .current(source)
            .is_ok_and(|o| o.zone == (Zone::Hand { owner: player }))
        && txn
            .state
            .rules
            .cards
            .get(&source.card)
            .is_some_and(|c| c.owner == player)
}
/// CR 601.2c, 602.2b: casts and activations use the selected program's routes.
pub(super) fn target_frame(program: &SpellProgram, cast: Casting) -> Result<Frame, String> {
    if program.uses_mixed_entity_targets() {
        return Ok(Frame::EntityTargets { cast });
    }
    Ok(match program.targets.first().and_then(TargetSpec::route) {
        Some(TargetRoute::Player) => Frame::PlayerTargets { cast },
        Some(TargetRoute::Stack) => Frame::StackTargets { cast },
        Some(TargetRoute::Object | TargetRoute::StackOrBattlefield) => Frame::Targets { cast },
        Some(TargetRoute::Entity) => Frame::EntityTargets { cast },
        None => return Err("missing independent announcement route".into()),
    })
}
fn loyalty_after_cost(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    change: &Quantity,
) -> Result<Quantity, String> {
    let source = txn.current(object)?;
    let mut remaining = source.loyalty_counters.clone();
    remaining.add(change);
    if !source.present_on_battlefield()
        || source.controller != player
        || source.loyalty_used_turn == Some(txn.state.rules.turn.number)
        || remaining.is_negative()
    {
        return Err("unpayable loyalty activation cost".into());
    }
    Ok(remaining)
}
fn pay_loyalty_counters(
    txn: &mut RulesTxn,
    object: ObjectId,
    change: &Quantity,
) -> Result<(), String> {
    let zero = Quantity::zero();
    if *change == zero {
        return Ok(());
    }
    let counter = mtg_contracts::kir::CounterKind::Loyalty;
    if *change > zero {
        txn.place_counters(
            object,
            &[CounterAmount {
                counter,
                amount: change.clone(),
            }],
            false,
            None,
        )
    } else {
        let mut removed = zero;
        removed.subtract(change);
        txn.rules_mut()
            .objects
            .get_mut(&object.card)
            .ok_or("missing loyalty source")?
            .pay_counters(&counter, &removed)
            .map(|_| ())
    }
}

fn stamp_loyalty_use(txn: &mut RulesTxn, object: ObjectId) -> Result<(), String> {
    let turn = txn.state.rules.turn.number;
    txn.rules_mut()
        .objects
        .get_mut(&object.card)
        .ok_or("missing loyalty source")?
        .loyalty_used_turn = Some(turn);
    Ok(())
}
fn announce_ability(
    txn: &mut RulesTxn,
    player: PlayerId,
    _decision_id: u64,
    object: ObjectId,
    ability: ability_layers::ActivatedKey,
) -> Result<(), String> {
    // CR602.2a/701.20a: reveal only after the ordinary priority authority
    // and exact source/ability permission have succeeded. This precedes
    // every opponent handle allocation; action queries allocate nothing.
    if !matches!(txn.state.rules.frame, Frame::Priority) || txn.state.rules.priority != player {
        return Err("ability proposal requires its ordinary priority owner".into());
    }
    txn.validate_activation(player, object, ability)?;
    // CR 602.5: the condition is read once, as the activation begins,
    // from the values that define the ability (CR 113.7a, 707.9a).
    let (defining, stacked) = txn.activated_origin(object, ability)?;
    let condition = txn
        .activated_condition(defining, stacked)?
        .map(|c| txn.activation_condition_check(player, object, &c))
        .transpose()?;
    let cost = txn.object_activated(object, ability)?.cost.clone();
    let cast_from = txn.current(object)?.zone;
    let source_handles = txn.capture_trigger_source_handles(object)?;
    // CR 113.7a: a granted ability keeps its grantor's face and facts.
    let grantor = match ability.granted() {
        Some(grant) => Some(Box::new(actions::GrantorRecord {
            key: ability_layers::grant_face_key(txn, *grant)?,
            grantor: ability_layers::capture_grant(txn, *grant)?,
        })),
        None => None,
    };
    let id = StackId(txn.state.rules.next_stack_id);
    txn.rules_mut().next_stack_id = txn
        .state
        .rules
        .next_stack_id
        .checked_add(1)
        .ok_or("stack ID resource limit")?;
    // CR 601.2f, 602.2b: the total locks once targets are chosen.
    let cost_lock = None;
    let total_cost = cost.fixed_mana();
    let activated = txn.object_activated(object, ability)?;
    // CR 107.3a, 107.4e-f, 602.2b: hybrid symbols, then X, are announced
    // before targets and the mana window.
    let announces = activated.announces_x()
        || !activated.hybrid_mana.is_empty()
        || activated.cost.chosen_counter_removal().is_some();
    // CR 602.2b, 700.2a: modes are chosen first, then their targets.
    let targeted = !activated.program.targets.is_empty() || activated.modal.is_some();
    let source_facts = txn.object_before(object)?;
    // CR 602.2a, 113.7a: the activated values, fixed as it is put on the
    // stack (CR 701.27g): a face-down holder has none (CR 708.2a), and a
    // granted ability runs its grantor's (CR 113.10a); a gained ability's
    // are the face it is printed on (CR 707.9a).
    let source_key = match ability {
        ActivatedAbilityIdentity::Gained { .. } => Some(defining),
        _ => txn.fact_key(&source_facts)?,
    };
    let entry = StackInstance {
        target_update: None,
        target_triggers: vec![],
        mode_mask: None,
        mode_condition: None,
        alternative_condition: None,
        hybrid_colors: vec![],
        cost_lock,
        selected_additional_costs: None,

        x: None,
        divided: vec![],
        counter_removal: None,
        death_controller: None,
        chosen_payment: vec![],
        bound: None,
        paid_costs: None,
        effect_source_handles: vec![],
        source_facts: Some(source_facts),
        entity_targets: vec![],
        announced_entity_targets: vec![],
        kind: StackKind::Activated {
            ability: stacked,
            grantor,
            source_handles,
            condition,
        },
        source_key,
        source_transforms: txn.current(object)?.transforms,
        stack_targets: vec![],
        announced_stack_targets: vec![],
        player_targets: vec![],
        target_players: vec![],
        id,
        source: Some(object),
        controller: player,
        copy_of: None,
        targets: vec![],
        announced_targets: vec![vec![]; 4],
        paid: None,
        mana_uncounterable: false,
        mana_entry_counters: Vec::new(),
        play_cost: PlayCost::Printed,
        cast_children: vec![],
        departure: StackDeparture::Unchanged,
        total_cost,
        play_permission: None,
        cast_from,
    };
    txn.rules_mut().stack.push(entry);
    if let Some(events) = &mut txn.table_events {
        events.push(publish::table_events::Beat::Push(id));
    }
    let cast = Casting {
        look_tops: txn.look_tops(None)?,
        sacrifices: vec![],
        origin: AnnouncementOrigin::Activated,
        spending: None,
        delve: None,
        tap_payment: None,
        spending_restricted: vec![],
        stack_id: id,
        original_object: object,
        graveyard_slot: None,
        prior_passes: txn.state.rules.passes.clone(),
        mana_activations: vec![],
        undo_mana: false,
        revealed_hand_consumed: false,
        resume: None,
    };
    txn.rules_mut().passes.clear();
    if announces || targeted {
        txn.activated_announcement(cast)?;
    } else {
        txn.continue_activation_after_targets(cast)?;
    }
    Ok(())
}
fn activated_announcement(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let entry = txn.top()?;
    if entry.kind.activated().is_none()
        || entry.id != cast.stack_id
        || cast.origin != AnnouncementOrigin::Activated
    {
        return Err("activation announcement binding invariant".into());
    }
    let activated = txn.entry_activated(entry)?.clone();
    if !entry.hybrid_colors.is_empty() {
        validate_hybrid_choice(&activated.hybrid_mana, &entry.hybrid_colors)?;
    }
    if entry.x.as_ref().is_some_and(Quantity::is_negative) {
        return Err("negative announced X".into());
    }
    let total = costs::locked_activation_total(
        activated.announced_cost(&entry.hybrid_colors, entry.x.as_ref()),
        entry.cost_lock.as_ref(),
    )?;
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing announced activation")?
        .total_cost = total;
    let entry = txn.top()?;
    txn.rules_mut().frame = if activated.modal.is_some() && entry.mode_mask.is_none() {
        Frame::ChooseModes { cast }
    } else if activated.announces_x() && entry.x.is_none() {
        // CR 601.2b, 602.2b: X before the hybrid symbols' payments.
        Frame::AnnounceX { cast }
    } else if !activated.hybrid_mana.is_empty() && entry.hybrid_colors.is_empty() {
        Frame::HybridCost { cast }
    } else if activated.cost.chosen_counter_removal().is_some() && entry.counter_removal.is_none() {
        Frame::AnnounceCounterRemoval { cast }
    } else if !txn.program_for(entry)?.targets.is_empty() {
        stack_costs::target_frame(txn.program_for(entry)?, cast)?
    } else {
        return txn.continue_activation_after_targets(cast);
    };
    Ok(())
}
/// CR 601.2b, 602.2b: announce any payable count before choosing targets.
fn counter_removal_decision(txn: &RulesTxn, cast: &Casting) -> Result<Decision<Rules>, String> {
    let entry = txn.top()?;
    if cast.stack_id != entry.id
        || cast.origin != AnnouncementOrigin::Activated
        || cast.original_object != entry.source_id()?
        || entry.paid.is_some()
        || entry.counter_removal.is_some()
    {
        return Err("counter removal announcement invariant".into());
    }
    let cost = txn
        .entry_activated(entry)?
        .cost
        .chosen_counter_removal()
        .ok_or("missing chosen counter removal cost")?;
    activation_payment::counter_removal_offer(txn, entry.controller, entry.source_id()?, cost)
}

fn bind_counter_removal(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing counter removal input")?;
    txn.validate_pending(&input)?;
    let Answer::Number { value } = &input.answer else {
        return Err("counter removal answer is not a number".into());
    };
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing counter removal invocation")?
        .counter_removal = Some(CounterRemoval {
        count: value.clone(),
        paid: None,
    });
    txn.continue_announcement(cast)
}

fn continue_announcement(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    if cast.origin == AnnouncementOrigin::Activated {
        txn.activated_announcement(cast)
    } else {
        txn.rules_mut().frame = txn.spell_announcement_frame(cast)?;
        Ok(())
    }
}
fn validate_activated_entry(
    txn: &RulesTxn,
    entry: &StackInstance,
    ability: ability_layers::ActivatedKey,
    source_handles: &[publish::StoredObjectHandle],
) -> Result<(), String> {
    // CR 113.7a: exactly a granted ability records its grantor.
    let record = match &entry.kind {
        StackKind::Activated { grantor, .. } => grantor.as_deref().map(|r| &r.grantor),
        _ => None,
    };
    if !ability_layers::valid_grant_record(txn, ability.granted().copied(), record) {
        return Err("snapshot granted activation grantor invariant".into());
    }
    let activated = txn.entry_activated(entry)?;
    // CR 707.10: a copy was not activated; it pays nothing and uses nothing,
    // and its activating player is the original's.
    let copy = entry.copy_of.is_some();
    let activator = entry.copy_of.unwrap_or(entry.controller);
    // CR 606.3: payment consumes the turn's activation for this incarnation.
    if entry.paid.is_some()
        && !copy
        && activated.cost.loyalty().is_some()
        && txn.current(entry.source_id()?).is_ok_and(|source| {
            source.zone == Zone::Battlefield
                && source.loyalty_used_turn != Some(txn.state.rules.turn.number)
        })
    {
        return Err("snapshot paid loyalty activation lacks its turn marker".into());
    }
    let expected = if copy {
        zero_mana_cost()
    } else {
        costs::locked_activation_total(
            activated.announced_cost(&entry.hybrid_colors, entry.x.as_ref()),
            entry.cost_lock.as_ref(),
        )?
    };
    let program = txn.program_for(entry)?;
    // CR 602.5b: a paid activation recorded its use; an unpaid one may
    // still begin, and a once-each-turn ability has no other use.
    if let Some(limit) = activated
        .restriction
        .as_ref()
        .filter(|_| !copy)
        .and_then(ActivationRestriction::each_turn_limit)
        && txn.current(entry.source_id()?).is_ok()
    {
        let source = entry.source_id()?;
        let key = entry.program_key()?;
        let uses = ability
            .printed_index()
            .map_or(0, |index| txn.activation_use_count(source, key, index));
        // Every paid activation of this ability still on the stack
        // recorded one use; resolved ones may account for the rest.
        let paid_waiting = txn
            .state
            .rules
            .stack
            .iter()
            .filter(|e| {
                e.paid.is_some()
                    && e.copy_of.is_none()
                    && e.source == entry.source
                    && e.source_key == entry.source_key
                    && e.kind.activated() == Some(ability)
            })
            .count();
        let paid_waiting = u32::try_from(paid_waiting).unwrap_or(u32::MAX);
        let consistent = match (limit, entry.paid.is_some()) {
            (1, paid) => uses == u32::from(paid),
            (_, true) => uses >= paid_waiting,
            (_, false) => uses < limit,
        };
        if !consistent {
            return Err("snapshot activation payment/use invariant".into());
        }
    }
    let stage = txn.underlying_mana_frame(&txn.state.rules.frame)?;
    let announcing = match stage {
        Frame::HybridCost { cast } | Frame::AnnounceX { cast }
            if cast.stack_id == entry.id
                && !activated.announces_x()
                && activated.hybrid_mana.is_empty() =>
        {
            return Err("snapshot activation announcement invariant".into());
        }
        Frame::ChooseModes { cast }
        | Frame::HybridCost { cast }
        | Frame::AnnounceX { cast }
        | Frame::AnnounceCounterRemoval { cast }
        | Frame::Targets { cast }
        | Frame::PlayerTargets { cast }
        | Frame::EntityTargets { cast }
        | Frame::Divide { cast }
        | Frame::StackTargets { cast }
        | Frame::Mana { cast }
        | Frame::SacrificeCost { cast }
        | Frame::ChosenObjectCost { cast, .. }
        | Frame::SpendMana { cast }
        | Frame::Payment { cast, .. } => {
            cast.stack_id == entry.id && cast.origin == AnnouncementOrigin::Activated
        }
        _ => matches!(
            txn.state.rules.frame,
            Frame::Fault { .. } | Frame::Finished { .. }
        ),
    };
    let player_target_domain = !program.uses_mixed_entity_targets()
        && program.targets.first().is_some_and(|t| {
            matches!(
                t.domain,
                TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer
            )
        });
    if source_handles.len() != 4
        || (!entry.targets.is_empty()
            && program.targets.first().is_none_or(|t| {
                !matches!(
                    t.domain,
                    TargetDomain::ControlledBattlefieldPermanent
                        | TargetDomain::BattlefieldPermanent
                        | TargetDomain::GraveyardCard { .. }
                        | TargetDomain::OwnGraveyardCard
                        | TargetDomain::OwnGraveyardCreatureCard
                        | TargetDomain::StackOrBattlefield
                )
            }))
        || (!entry.player_targets.is_empty()
            && (!player_target_domain
                || !matches!(entry.player_targets.as_slice(), [p] if p.0 < 4)))
        || (entry.paid.is_some() && player_target_domain && entry.player_targets.len() != 1)
        || (!entry.stack_targets.is_empty()
            && program.targets.first().is_none_or(|t| {
                !matches!(
                    t.domain,
                    TargetDomain::Stack { .. } | TargetDomain::StackOrBattlefield
                )
            }))
        || entry.total_cost != expected
        || entry.cast_from
            != match activated.functioning_zone {
                FunctioningZone::Hand => Zone::Hand { owner: activator },
                FunctioningZone::Graveyard => Zone::Graveyard { owner: activator },
                FunctioningZone::Battlefield => Zone::Battlefield,
                FunctioningZone::Stack
                | FunctioningZone::Exile
                | FunctioningZone::Any
                | FunctioningZone::Command => {
                    return Err("invalid activation functioning zone".into());
                }
            }
        || match &entry.paid {
            Some(paid) => *paid != expected,
            None => !announcing,
        }
    {
        return Err("snapshot activated invocation invariant".into());
    }
    if activated
        .cost
        .has_source_object_cost(ChosenCostAction::EXILE_FROM_BATTLEFIELD)
    {
        validate_source_exile(txn, entry, activator, &activated.cost)?;
    }
    if matches!(
        activated.functioning_zone,
        FunctioningZone::Hand | FunctioningZone::Graveyard
    ) {
        let fact = entry
            .source_facts
            .as_ref()
            .ok_or("missing hand activation source facts")?;
        // CR 602.2b, 601.2h: the source card is the cost, so an unpaid
        // entry keeps it in place and a paid entry has moved it away; a
        // revealed one (CR 701.20b, 702.49a) stays in hand.
        let reveals = activated
            .cost
            .has_source_object_cost(ChosenCostAction::Reveal);
        let shape = if activated
            .cost
            .has_source_object_cost(ChosenCostAction::EXILE_FROM_GRAVEYARD)
        {
            activated.functioning_zone == FunctioningZone::Graveyard
        } else if reveals
            || activated
                .cost
                .has_source_object_cost(ChosenCostAction::Discard)
        {
            activated.functioning_zone == FunctioningZone::Hand
        } else {
            // CR 113.6m, 702.84a: a graveyard or hand move of its own card
            // pays mana; the card stays until resolution.
            activated.moves_own_zone_card()
        };
        if !shape
            || fact.object != entry.source_id()?
            || fact.owner != activator
            || fact.zone != entry.cast_from
            || (entry.paid.is_none()
                && !txn.zone_source_payable(
                    activated.functioning_zone,
                    entry.controller,
                    entry.source_id()?,
                ))
            || (entry.paid.is_some()
                && !activated.moves_own_zone_card()
                && !reveals
                && txn.current(entry.source_id()?).is_ok())
        {
            return Err("snapshot hand activation cost/source invariant".into());
        }
    }
    Ok(())
}

/// CR 602.2b, 601.2h–i, 707.10: a copy keeps the source and original
/// payer. Of these terms only the departure writes history, immediately
/// before the completed activation. Its successor may since have moved.
fn validate_source_exile(
    txn: &RulesTxn,
    entry: &StackInstance,
    activator: PlayerId,
    terms: &ActivationCost,
) -> Result<(), String> {
    let source = entry.source_id()?;
    let fact = entry
        .source_facts
        .as_ref()
        .ok_or("missing permanent activation source facts")?;
    let rules = &txn.state.rules;
    txn.validate_fact_identity(fact)?;
    if fact.object != source
        || fact.zone != Zone::Battlefield
        || fact.controller != activator
        || fact.phased_out.is_some()
        || txn.fact_key(fact)? != entry.source_key
        || rules
            .cards
            .get(&source.card)
            .is_none_or(|card| card.owner != fact.owner)
    {
        return Err("snapshot battlefield exile source invariant".into());
    }
    if entry.paid.is_none() {
        return txn.check_activation_source_terms(activator, source, terms);
    }

    let before = history_query::HistoryAppearance::from(fact);
    let paid = rules.history.records.windows(2).rev().any(|rows| {
        let (movement, activation) = (&rows[0], &rows[1]);
        let HistoryId::Activation(id) = activation.id else {
            return false;
        };
        let original = if entry.copy_of.is_some() {
            id < entry.id
        } else {
            id == entry.id
        };
        let HistoryFact::Moved {
            from: Some(Zone::Battlefield),
            to: Some(Zone::Exile),
            appearance,
            exiling_instruction: None,
            ..
        } = &movement.fact
        else {
            return false;
        };
        original
            && activation.player == activator
            && activation.turn == rules.turn.number
            && matches!(
                activation.fact,
                HistoryFact::Activated {
                    from: Zone::Battlefield,
                    payment: None,
                }
            )
            && movement.turn == activation.turn
            && movement.player == activator
            && **appearance == before
    });
    let departed = match rules.objects.get(&source.card) {
        Some(live) => {
            live.id.incarnation > source.incarnation
                && (source.incarnation.checked_add(1) != Some(live.id.incarnation)
                    || live.zone == Zone::Exile)
        }
        None => !txn.is_live(fact.owner) || rules.tokens.contains_key(&source.card),
    };
    if !paid || !departed || (terms.taps_source() && !fact.tapped) {
        return Err("snapshot battlefield exile payment invariant".into());
    }
    Ok(())
}

fn validate_counter_removal_binding(
    txn: &RulesTxn,
    entry: &StackInstance,
    before_x: bool,
    unfinished: bool,
) -> Result<(), String> {
    let cost = if entry.kind.activated().is_some() {
        txn.entry_activated(entry)?.cost.chosen_counter_removal()
    } else {
        None
    };
    let stage = txn.underlying_mana_frame(&txn.state.rules.frame)?;
    let announcing =
        matches!(stage, Frame::AnnounceCounterRemoval { cast } if cast.stack_id == entry.id);
    if announcing && cost.is_none() {
        return Err("counter removal frame requires a chosen removal cost".into());
    }
    match (cost, &entry.counter_removal) {
        (None, None) => Ok(()),
        (Some(_), None) if before_x || announcing || unfinished => Ok(()),
        (Some(cost), Some(removal))
            if !before_x && !announcing && removal.count >= *cost.amount.minimum() =>
        {
            match (&entry.paid, &removal.paid) {
                (None, None) => Ok(()),
                (Some(_), None) if removal.count == Quantity::zero() => Ok(()),
                (Some(_), Some(fact))
                    if removal.count > Quantity::zero()
                        && fact.object == entry.source_id()?
                        && fact.controller == entry.copy_of.unwrap_or(entry.controller)
                        && fact.zone == Zone::Battlefield
                        && fact.counter_balance(Some(&cost.kind)) >= removal.count =>
                {
                    txn.validate_fact_identity(fact)
                }
                _ => Err("snapshot counter removal payment evidence invariant".into()),
            }
        }
        _ => Err("snapshot counter removal announcement binding invariant".into()),
    }
}

/// Check the payment facts retained by a live or detached invocation.
pub(super) fn validate_payment_receipt(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<(), String> {
    // CR 707.10. Copies can retain announced choices, but paid nothing.
    if entry.paid.is_none()
        || entry.copy_of.is_some()
        || txn.is_spell_copy(entry)
        || matches!(entry.kind, StackKind::Triggered { .. })
    {
        return if entry.paid_costs.is_none() {
            Ok(())
        } else {
            Err("unexpected stack payment receipt".into())
        };
    }
    let returned = chosen_cost::returned_permanents(txn, entry)?;
    let Some(costs) = &entry.paid_costs else {
        return if returned.is_empty() {
            Ok(())
        } else {
            Err("missing returned payment subjects".into())
        };
    };
    if costs.returned.len() != returned.len()
        || costs
            .returned
            .iter()
            .any(|row| !returned.contains(&row.object))
    {
        return Err("invalid returned payment subjects".into());
    }
    if costs.is_empty()
        // CR 702.51c: only a spell is convoked. Its convoke may be gone by
        // now (a grantor left); the 601.2h payment checked it.
        || (!costs.convoked_by.is_empty() && !entry.kind.is_spell())
    {
        return Err("invalid stack payment receipt".into());
    }
    let source_sacrifice = txn
        .stack_cost_terms(entry)
        .is_some_and(|cost| cost.has_source_object_cost(ChosenCostAction::Sacrifice));
    let chosen = txn
        .invocation_sacrifice(entry)
        .map_or(0, |(_, count, _)| count as usize);
    if costs.sacrificed.len() != chosen + usize::from(source_sacrifice)
        || source_sacrifice
            && !costs
                .sacrificed
                .iter()
                .any(|row| Some(row.object) == entry.source)
    {
        return Err("invalid sacrificed payment subjects".into());
    }
    for rows in [&costs.convoked_by, &costs.sacrificed, &costs.returned] {
        let mut seen = BTreeSet::new();
        for row in rows {
            if !seen.insert(row.object) || row.handles.iter().any(Option::is_none) {
                return Err("invalid paid permanent".into());
            }
            txn.check_issued_object_handles(row.object, &row.handles)
                .map_err(|_| "invalid paid permanent handle")?;
        }
    }
    Ok(())
}

fn validate_stack_bindings(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let retargeted = spell_copy::validate_live_target_update(txn, entry)?;
    if (entry.mana_uncounterable || !entry.mana_entry_counters.is_empty())
        && (!entry.kind.is_spell() || entry.paid.is_none() || txn.is_spell_copy(entry))
    {
        return Err("spending rider requires a paid spell".into());
    }
    // CR 106.6a, 614.12: an unevaluated rider amount of an admitted shape,
    // for at least one unit.
    if entry
        .mana_entry_counters
        .iter()
        .any(|row| row.units <= Quantity::zero() || !ManaUnitRule::entry_amount(&row.amount))
    {
        return Err("snapshot entry-counter rider invariant".into());
    }
    txn.validate_paid_chosen_cost(entry)?;
    validate_payment_receipt(txn, entry)?;
    // CR 601.2a, 702.34a, 903.8: a spell is cast by its owner from that
    // owner's own hand, from the command zone as that owner's commander,
    // or from that owner's own graveyard with a supported permission. No other
    // origin exists for a cast spell (a copy is never cast).
    let resolution_cast = matches!(
        entry.play_permission,
        Some(casting::PlayPermissionId::Resolution(_))
    );
    if entry.kind.is_spell() && !txn.is_spell_copy(entry) {
        let owner = txn
            .state
            .rules
            .cards
            .get(&entry.source_id()?.card)
            .ok_or("missing spell physical card")?
            .owner;
        let transformed_back = entry.source_id()?.face == CardFace::Back
            && txn
                .physical_definition(entry.source_id()?.card)?
                .transformed_cast_cost()
                .is_some();
        // CR 608.2g: an effect cast it while resolving, under that
        // effect's permission, from the zone the effect named.
        let d = txn.stack_definition(entry)?;
        let consistent = if resolution_cast {
            !transformed_back && txn.valid_stack_play_permission(entry)?
        } else {
            entry.controller == owner
                && (!transformed_back || matches!(entry.cast_from, Zone::Graveyard { .. }))
                && match entry.cast_from {
                    Zone::Hand { owner: from } => from == owner,
                    Zone::Command { owner: from } => {
                        from == owner
                            && txn
                                .state
                                .rules
                                .commanders
                                .history(entry.source_id()?.card)
                                .is_some()
                    }
                    Zone::Graveyard { owner: from } => {
                        from == owner && {
                            if entry.play_permission.is_some() {
                                !transformed_back && txn.valid_stack_play_permission(entry)?
                            } else {
                                d.can_cast_from_graveyard() || transformed_back
                            }
                        }
                    }
                    Zone::Exile | Zone::Library { .. } => txn.valid_stack_play_permission(entry)?,
                    Zone::Battlefield | Zone::Stack => false,
                }
        };
        if !consistent || !casting::allows_cast_origin(d, entry.cast_from) {
            return Err("snapshot spell casting origin invariant".into());
        }
    }
    // CR 608.2g: only a resolving instruction casts without paying the
    // mana cost, and only it names cards in a hand.
    if (entry.play_permission.is_some()
        && !(entry.kind.is_spell()
            && !txn.is_spell_copy(entry)
            && (resolution_cast
                || matches!(
                    entry.cast_from,
                    Zone::Exile | Zone::Graveyard { .. } | Zone::Library { .. }
                ))))
        || (!entry.play_cost.is_printed() && !resolution_cast)
    {
        return Err("unexpected casting permission".into());
    }
    // CR 614.1a, 702.127a: a resolution rider cannot weaken a
    // replacement that already applies to every stack departure.
    let departure_consistent = match entry.departure {
        StackDeparture::ExileInsteadOfGraveyard => {
            entry.kind.is_spell()
                && resolution_cast
                && txn.printed_departure(entry) == StackDeparture::Unchanged
        }
        printed => printed == txn.printed_departure(entry),
    };
    if !departure_consistent {
        return Err("snapshot stack departure invariant".into());
    }
    txn.validate_modes(entry)?;
    txn.validate_cost_lock(entry)?;
    txn.validate_damage_bindings(entry)?;
    txn.validate_target_triggers(entry)?;
    txn.validate_alternative_condition(entry)?;
    txn.validate_additional_cost_entry(entry)?;

    // CR 107.3a, 602.2b: a spell or activated ability announces its X.
    let x_spell = match entry.kind {
        StackKind::Spell => txn.stack_definition(entry)?.cost_announces_x(),
        StackKind::Activated { .. } => txn.entry_activated(entry)?.announces_x(),
        _ => false,
    };
    let announcing_x =
        matches!(&txn.state.rules.frame, Frame::AnnounceX { cast } if cast.stack_id == entry.id);
    // CR 601.2b: modes and optional additional costs are announced before
    // X, so X stays unbound through those stages.
    let before_x = announcing_x
        || matches!(&txn.state.rules.frame,
                Frame::ChooseModes { cast } | Frame::AdditionalCosts { cast } if cast.stack_id == entry.id);
    let x_bound = x_spell && !before_x;
    // A game can end (CR 104.2a) while a spell is still being announced;
    // its unpaid entry then keeps whatever it had announced.
    let unfinished = entry.paid.is_none()
        && matches!(
            txn.state.rules.frame,
            Frame::Fault { .. } | Frame::Finished { .. }
        );
    if entry.x.as_ref().is_some_and(|q| q.is_negative())
        || (entry.x.is_some() != x_bound && !(unfinished && x_spell))
        || (announcing_x && !x_spell)
        || entry.death_controller.is_some_and(|p| p.0 >= 4)
        || entry.death_controller.is_some()
            != matches!(&entry.kind,StackKind::Triggered {ability: ability @ EffectiveTriggerAbility::Intrinsic { .. },..} if triggers::binds_death_controller(&*txn.effective_trigger(entry.source_key, *ability)?))
    {
        return Err("snapshot X/death LKI binding invariant".into());
    }
    // Counter removal is announced after the hybrid symbols too.
    let before_counters = before_x
        || matches!(&txn.state.rules.frame, Frame::HybridCost { cast } if cast.stack_id == entry.id);
    validate_counter_removal_binding(txn, entry, before_counters, unfinished)?;
    let program = txn.program_for(entry)?;
    let stack_domain = program
        .targets
        .iter()
        .any(|target| target.route() == Some(TargetRoute::Stack));
    let mixed = program
        .targets
        .first()
        .is_some_and(|target| target.domain == TargetDomain::StackOrBattlefield);
    if mixed
        && (!entry.player_targets.is_empty()
            || !entry.entity_targets.is_empty()
            || entry.targets.len() + entry.stack_targets.len() > 1
            || entry.paid.is_some() && entry.targets.len() + entry.stack_targets.len() != 1)
    {
        return Err("snapshot mixed target binding invariant".into());
    }
    if !entry.stack_targets.is_empty() {
        if !(stack_domain || mixed)
            || !entry.targets.is_empty()
            || !entry.player_targets.is_empty()
            || entry.stack_targets.len() > program.targets.len()
            || entry.announced_stack_targets.len() != 4
            || entry
                .announced_stack_targets
                .iter()
                .any(|entries| entries.len() != entry.stack_targets.len())
            || !retargeted && entry.stack_targets.iter().any(|target| *target >= entry.id)
        {
            return Err("snapshot stack target binding invariant".into());
        }
    } else if !entry.announced_stack_targets.is_empty() {
        return Err("snapshot stack target announcement invariant".into());
    }
    if mixed {
        // A departed or moved target may be stale at restore. Compare both
        // kinds of live binding with the same viewer handles as announcement.
        if let [target] = entry.stack_targets.as_slice()
            && let Some(selected) = txn.state.rules.stack.iter().find(|row| row.id == *target)
            && (!selected.kind.is_spell()
                || (0..4).any(|viewer| {
                    txn.stack_handle_id(PlayerId(viewer), *target).ok()
                        != entry.announced_stack_targets[viewer as usize].first()
                }))
        {
            return Err("snapshot mixed spell target handle invariant".into());
        }
        if let [target] = entry.targets.as_slice()
            && let Ok(selected) = txn.current(*target)
            && (selected.zone != Zone::Battlefield
                || (0..4).any(|viewer| {
                    txn.object_handle_id(PlayerId(viewer), *target)
                        .ok()
                        .is_some_and(|handle| {
                            entry
                                .announced_targets
                                .get(viewer as usize)
                                .and_then(|targets| targets.first())
                                != Some(handle)
                        })
                }))
        {
            return Err("snapshot mixed permanent target handle invariant".into());
        }
    }
    if stack_domain && (!entry.targets.is_empty() || !entry.player_targets.is_empty()) {
        return Err("snapshot wrong target binding domain".into());
    }
    Ok(())
}
fn spell_cannot_be_countered(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    if !entry.kind.is_spell() {
        return Ok(false);
    }
    // CR 611.2f: a "next spell" rule spent by this spell.
    Ok(entry.mana_uncounterable
        || txn.state.rules.effects.iter().any(|e| {
            matches!(&e.kind, ResolvedEffectKind::SpellRule { gives, spent_by, .. }
                if *spent_by == Some(entry.id)
                    && matches!(gives, SpellGift::CantBeCountered))
        })
        || txn.has_uncounterable_static(entry.source_id()?, entry.controller)?)
}

/// CR 107.4e-f: one allowed alternative per printed symbol, in order.
pub(crate) fn validate_hybrid_choice(
    symbols: &[ColorHybridSymbol],
    colors: &[HybridPayment],
) -> Result<(), String> {
    if symbols.is_empty()
        || symbols.len() != colors.len()
        || !symbols
            .iter()
            .zip(colors)
            .all(|(s, c)| s.colors.contains(c))
    {
        return Err("hybrid announcement requires one allowed color per printed symbol".into());
    }
    Ok(())
}
