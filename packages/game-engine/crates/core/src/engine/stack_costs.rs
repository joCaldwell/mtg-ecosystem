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
/// a transformed permanent's other face has its own abilities (CR 712.18).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivationUse {
    pub source: ObjectId,
    #[serde(default, skip_serializing_if = "CardFace::is_front")]
    pub face: CardFace,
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
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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

    /// The condition of printed stack ability `ability` of `source`'s
    /// `face` (CR 113.7a: the face it was activated from).
    #[inline]
    pub(super) fn activated_condition(
        &self,
        source: ObjectId,
        face: CardFace,
        ability: ability_layers::ActivatedKey,
    ) -> Result<Option<KirCond>, String> {
        activated_condition(self, source, face, ability)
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
    /// incarnation's face.
    #[inline]
    fn activation_use_count(&self, source: ObjectId, face: CardFace, ability: u32) -> u32 {
        activation_use_count(self, source, face, ability)
    }

    #[inline]
    pub(super) fn validate_activation_uses(&self) -> Result<(), String> {
        validate_activation_uses(self)
    }

    #[inline]
    pub(super) fn activation_limit(
        &self,
        source: ObjectId,
        face: CardFace,
        ability: u32,
    ) -> Result<Option<u32>, String> {
        activation_limit(self, source, face, ability)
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

    /// CR 602.2b, 601.2c: the announcement stage for an activation's first
    /// target domain.
    #[inline]
    pub(super) fn activation_target_frame(
        domain: &TargetDomain,
        cast: Casting,
    ) -> Result<Frame, String> {
        activation_target_frame(domain, cast)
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
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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
    source: ObjectId,
    face: CardFace,
    ability: ability_layers::ActivatedKey,
) -> Result<Option<KirCond>, String> {
    // `face` is the face defining the ability: the source's for a printed
    // ability, the grantor's for a granted one (CR 113.7a).
    let defined = match ability {
        ActivatedAbilityIdentity::Printed { index } => txn
            .face_definition(source.card, face)?
            .activated
            .get(index as usize)
            .ok_or("missing activated ability")?,
        ActivatedAbilityIdentity::Granted { grant } => ability_layers::granted_activated(
            txn.face_definition(grant.grantor.card, face)?,
            grant,
        )?,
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
        Some(ActivationWindow::YourTurnBeforeAttackers) => {
            own_turn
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
            // Use rows are keyed by printed index (CR 602.5b).
            let face = txn.current(source).map_or(source.face, Object::face);
            ability
                .printed_index()
                .is_some_and(|index| txn.activation_use_count(source, face, index) < limit)
        })
}
fn activation_use_count(txn: &RulesTxn, source: ObjectId, face: CardFace, ability: u32) -> u32 {
    let uses = txn
        .state
        .rules
        .activation_uses
        .iter()
        .filter(|k| k.source == source && k.face == face && k.ability == ability)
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
                .activation_limit(key.source, key.face, key.ability)?
                .is_none_or(|limit| key.nth >= limit)
        {
            return Err("snapshot activation use invariant".into());
        }
    }
    Ok(())
}
pub(super) fn activation_limit(
    txn: &RulesTxn,
    source: ObjectId,
    face: CardFace,
    ability: u32,
) -> Result<Option<u32>, String> {
    Ok(txn
        .face_definition(source.card, face)?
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
    // The activated face, fixed as the ability was put on the stack.
    let entry = txn.entry(stack_id)?;
    let face = entry.source_face;
    let from = entry.cast_from;
    if let Some(index) = ability.printed_index()
        && let Some(limit) = txn.activation_limit(source, face, index)?
        && txn.current(source).is_ok()
    {
        let nth = txn.activation_use_count(source, face, index);
        if nth >= limit
            || !txn.rules_mut().activation_uses.insert(ActivationUse {
                source,
                face,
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
        HistoryFact::Activated { from },
    );
    txn.rules_mut().history.push(record);
    txn.record_event(Event::AbilityActivated {
        stack_id,
        source,
        player,
        ability,
    })?;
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
        FunctioningZone::Battlefield | FunctioningZone::Stack | FunctioningZone::Any => false,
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
fn activation_target_frame(domain: &TargetDomain, cast: Casting) -> Result<Frame, String> {
    Ok(match domain {
        TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer => Frame::PlayerTargets { cast },
        TargetDomain::Stack { .. } => Frame::StackTargets { cast },
        TargetDomain::ControlledBattlefieldPermanent
        | TargetDomain::BattlefieldPermanent
        | TargetDomain::GraveyardCard { .. }
        | TargetDomain::OwnGraveyardCard
        | TargetDomain::OwnGraveyardCreatureCard => Frame::Targets { cast },
        TargetDomain::AnyDamageTarget
        | TargetDomain::PlayerOrPlaneswalker
        | TargetDomain::PlayerGraveyardCards { .. } => Frame::EntityTargets { cast },
        TargetDomain::StackOrBattlefield => {
            return Err("mixed target outside spell or trigger".into());
        }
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
    let controller = txn.current(object)?.controller;
    let kind = mtg_contracts::kir::CounterKind::Loyalty;
    // CR 118.11, 614.16: a cost's placement is not produced by an
    // effect; only any-origin quantity replacements see it.
    let placed = if *change > zero {
        // `creature` answers the printed recipient noun (replacement::applies).
        let creature = txn.is_battlefield_creature(object)?;
        let application = txn.replace_quantity(
            replacement::QuantityMember::Counters {
                holder: object,
                controller,
                creature,
                counter: &kind,
                shown: Some(object),
            },
            change,
            false,
        );
        Some(txn.defer_replacement(application)?)
    } else {
        None
    };
    // Loyalty is a balance with no stack timestamp.
    let source = txn
        .rules_mut()
        .objects
        .get_mut(&object.card)
        .ok_or("missing loyalty source")?;
    if let Some(placed) = placed {
        source.loyalty_counters.add(&placed.amount);
        txn.record_quantity(placed);
    } else {
        let mut removed = zero;
        removed.subtract(change);
        source.pay_counters(&kind, &removed)?;
    }
    Ok(())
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
    // CR 602.5: the condition is read once, as the activation begins.
    let defining = match ability.granted() {
        Some(grant) => txn.current(grant.grantor)?.face(),
        None => txn.current(object)?.face(),
    };
    let condition = txn
        .activated_condition(object, defining, ability)?
        .map(|c| txn.activation_condition_check(player, object, &c))
        .transpose()?;
    let cost = txn.object_activated(object, ability)?.cost.clone();
    let cast_from = txn.current(object)?.zone;
    let source_handles = txn.capture_trigger_source_handles(object)?;
    // CR 113.7a: a granted ability keeps its grantor's face and facts.
    let grantor = match ability.granted() {
        Some(grant) => Some(Box::new(actions::GrantorRecord {
            face: defining,
            facts: txn.object_before(grant.grantor)?,
            handles: txn.capture_trigger_source_handles(grant.grantor)?,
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
    let cost_lock =
        txn.activation_cost_lock(object, &txn.object_activated(object, ability)?.cost_changes)?;
    let total_cost = costs::locked_activation_total(cost.fixed_mana(), cost_lock.as_ref())?;
    let activated = txn.object_activated(object, ability)?;
    // CR 107.3a, 107.4e-f, 602.2b: hybrid symbols, then X, are announced
    // before targets and the mana window.
    let announces = activated.x_mana_cost
        || !activated.hybrid_mana.is_empty()
        || activated.cost.chosen_counter_removal().is_some();
    // CR 602.2b, 700.2a: modes are chosen first, then their targets.
    let targeted = !activated.program.targets.is_empty() || activated.modal.is_some();
    let entry = StackInstance {
        target_update: None,
        target_triggers: vec![],
        mode_mask: None,
        mode_condition: None,
        hybrid_colors: vec![],
        cost_lock,
        selected_additional_costs: None,

        x: None,
        counter_removal: None,
        death_controller: None,
        sacrificed: None,
        sacrificed_set: vec![],
        chosen_payment: vec![],
        effect_source_handles: vec![],
        source_facts: { Some(txn.object_before(object)?) },
        entity_targets: vec![],
        announced_entity_targets: vec![],
        kind: StackKind::Activated {
            ability,
            grantor,
            source_handles,
            condition,
        },
        // CR 602.2a, 113.7a: the activated face, fixed as it is put on
        // the stack (CR 701.27f).
        source_face: txn.current(object)?.face(),
        source_transforms: txn.current(object)?.transforms,
        stack_targets: vec![],
        announced_stack_targets: vec![],
        player_targets: vec![],
        id,
        source: Some(object),
        controller: player,
        targets: vec![],
        announced_targets: vec![vec![]; 4],
        paid: None,
        mana_uncounterable: false,
        without_mana_cost: false,
        cast_children: vec![],
        departure: StackDeparture::Unchanged,
        total_cost,
        play_permission: None,
        cast_from,
    };
    txn.rules_mut().stack.push(entry);
    let cast = Casting {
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
    } else if !activated.hybrid_mana.is_empty() && entry.hybrid_colors.is_empty() {
        Frame::HybridCost { cast }
    } else if activated.x_mana_cost && entry.x.is_none() {
        Frame::AnnounceX { cast }
    } else if activated.cost.chosen_counter_removal().is_some() && entry.counter_removal.is_none() {
        Frame::AnnounceCounterRemoval { cast }
    } else if let Some(target) = txn.program_for(entry)?.targets.first() {
        RulesTxn::activation_target_frame(&target.domain, cast)?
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
    let source = entry.source_id()?;
    let min = cost.amount.minimum().clone();
    let max = txn.counter_removal_balance(entry.controller, source, cost)?;
    if max < min {
        return Err("counter removal has no payable count".into());
    }
    Ok(txn.decision(
        entry.controller,
        Reason::CounterRemovalCost {
            source,
            counter: cost.kind.clone(),
        },
        vec![],
        Shape::Number {
            min,
            max: Some(max),
        },
    ))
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
    if ability.granted().map(|grant| grant.grantor)
        != entry.kind.grantor().map(|record| record.facts.object)
        || entry
            .kind
            .grantor()
            .is_some_and(|record| record.handles.len() != 4)
    {
        return Err("snapshot granted activation grantor invariant".into());
    }
    let activated = txn.entry_activated(entry)?;
    // CR 606.3: payment consumes the turn's activation for this incarnation.
    if entry.paid.is_some()
        && activated.cost.loyalty().is_some()
        && txn.current(entry.source_id()?).is_ok_and(|source| {
            source.zone == Zone::Battlefield
                && source.loyalty_used_turn != Some(txn.state.rules.turn.number)
        })
    {
        return Err("snapshot paid loyalty activation lacks its turn marker".into());
    }
    let expected = costs::locked_activation_total(
        activated.announced_cost(&entry.hybrid_colors, entry.x.as_ref()),
        entry.cost_lock.as_ref(),
    )?;
    let program = txn.program_for(entry)?;
    // CR 602.5b: a paid activation recorded its use; an unpaid one may
    // still begin, and a once-each-turn ability has no other use.
    if let Some(limit) = activated
        .restriction
        .as_ref()
        .and_then(ActivationRestriction::each_turn_limit)
        && txn.current(entry.source_id()?).is_ok()
    {
        let source = entry.source_id()?;
        let uses = ability.printed_index().map_or(0, |index| {
            txn.activation_use_count(source, entry.source_face, index)
        });
        // Every paid activation of this ability still on the stack
        // recorded one use; resolved ones may account for the rest.
        let paid_waiting = txn
            .state
            .rules
            .stack
            .iter()
            .filter(|e| {
                e.paid.is_some()
                    && e.source == entry.source
                    && e.source_face == entry.source_face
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
                && !activated.x_mana_cost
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
    let player_target_domain = program.targets.first().is_some_and(|t| {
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
                )
            }))
        || (!entry.player_targets.is_empty()
            && (!player_target_domain
                || !matches!(entry.player_targets.as_slice(), [p] if p.0 < 4)))
        || (entry.paid.is_some() && player_target_domain && entry.player_targets.len() != 1)
        || (!entry.stack_targets.is_empty()
            && program
                .targets
                .first()
                .is_none_or(|t| !matches!(t.domain, TargetDomain::Stack { .. })))
        || entry.total_cost != expected
        || entry.cast_from
            != match activated.functioning_zone {
                FunctioningZone::Hand => Zone::Hand {
                    owner: entry.controller,
                },
                FunctioningZone::Graveyard => Zone::Graveyard {
                    owner: entry.controller,
                },
                FunctioningZone::Battlefield => Zone::Battlefield,
                FunctioningZone::Stack | FunctioningZone::Any => {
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
    if matches!(
        activated.functioning_zone,
        FunctioningZone::Hand | FunctioningZone::Graveyard
    ) {
        let fact = entry
            .source_facts
            .as_ref()
            .ok_or("missing hand activation source facts")?;
        // CR 602.2b, 601.2h: the source card is the cost, so an unpaid
        // entry keeps it in place and a paid entry has moved it away.
        let shape = if activated
            .cost
            .has_source_object_cost(ChosenCostAction::ExileFromGraveyard)
        {
            activated.functioning_zone == FunctioningZone::Graveyard
        } else if activated
            .cost
            .has_source_object_cost(ChosenCostAction::Discard)
        {
            hand_discard_activation(activated)
        } else {
            // CR 702.84a: unearth pays mana; its card stays until resolution.
            activated.is_unearth()
        };
        if !shape
            || fact.object != entry.source_id()?
            || fact.owner != entry.controller
            || fact.zone != entry.cast_from
            || (entry.paid.is_none()
                && !txn.zone_source_payable(
                    activated.functioning_zone,
                    entry.controller,
                    entry.source_id()?,
                ))
            || (entry.paid.is_some()
                && !activated.is_unearth()
                && txn.current(entry.source_id()?).is_ok())
        {
            return Err("snapshot hand activation cost/source invariant".into());
        }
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
                        && fact.controller == entry.controller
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

fn validate_stack_bindings(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let retargeted = spell_copy::validate_live_target_update(txn, entry)?;
    if entry.mana_uncounterable && (!entry.kind.is_spell() || entry.paid.is_none()) {
        return Err("spending rider requires a paid spell".into());
    }
    txn.validate_paid_chosen_cost(entry)?;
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
                .definition(entry.source_id()?.card)?
                .transformed_cast_cost()
                .is_some();
        // CR 608.2g: an effect cast it while resolving, under that
        // effect's permission, from the zone the effect named.
        let consistent = if resolution_cast {
            !transformed_back && txn.valid_stack_play_permission(entry)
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
                            let d = txn.stack_definition(entry)?;
                            if entry.play_permission.is_some() {
                                !transformed_back && txn.valid_stack_play_permission(entry)
                            } else {
                                d.can_cast_from_graveyard() || transformed_back
                            }
                        }
                    }
                    Zone::Exile => txn.valid_stack_play_permission(entry),
                    Zone::Battlefield | Zone::Library { .. } | Zone::Stack => false,
                }
        };
        if !consistent {
            return Err("snapshot spell casting origin invariant".into());
        }
    }
    // CR 608.2g: only a resolving instruction casts without paying the
    // mana cost, and only it names cards in a hand or library.
    if (entry.play_permission.is_some()
        && !(entry.kind.is_spell()
            && !txn.is_spell_copy(entry)
            && (resolution_cast
                || matches!(entry.cast_from, Zone::Exile | Zone::Graveyard { .. }))))
        || (entry.without_mana_cost && !resolution_cast)
    {
        return Err("unexpected casting permission".into());
    }
    // CR 614.1a: a departure stamp is exactly what its cast fixed: the
    // printed graveyard route, or an effect that cast it while resolving.
    let departure_consistent = match entry.departure {
        StackDeparture::ExileInsteadOfGraveyard => entry.kind.is_spell() && resolution_cast,
        printed => printed == txn.printed_departure(entry),
    };
    if !departure_consistent {
        return Err("snapshot stack departure invariant".into());
    }
    txn.validate_modes(entry)?;
    txn.validate_cost_lock(entry)?;
    txn.validate_damage_bindings(entry)?;
    txn.validate_target_triggers(entry)?;
    txn.validate_additional_cost_entry(entry)?;

    // CR 107.3a, 602.2b: a spell or activated ability announces its X.
    let x_spell = match entry.kind {
        StackKind::Spell => txn.stack_definition(entry)?.x_mana_cost,
        StackKind::Activated { .. } => txn.entry_activated(entry)?.x_mana_cost,
        _ => false,
    };
    let announcing_x =
        matches!(&txn.state.rules.frame, Frame::AnnounceX { cast } if cast.stack_id == entry.id);
    // CR 601.2b: optional additional costs and hybrid symbols are
    // announced before X, so X stays unbound through those stages.
    let before_x = announcing_x
        || matches!(&txn.state.rules.frame,
                Frame::ChooseModes { cast } | Frame::AdditionalCosts { cast } | Frame::HybridCost { cast } if cast.stack_id == entry.id);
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
            != matches!(&entry.kind,StackKind::Triggered {ability: ability @ EffectiveTriggerAbility::Intrinsic { .. },..} if triggers::binds_death_controller(&*txn.effective_trigger(entry.source_id()?, entry.source_face, *ability)?))
    {
        return Err("snapshot X/death LKI binding invariant".into());
    }
    validate_counter_removal_binding(txn, entry, before_x, unfinished)?;
    let program = txn.program_for(entry)?;
    let stack_domain = program
        .targets
        .first()
        .is_some_and(|target| matches!(target.domain, TargetDomain::Stack { .. }));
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
    Ok(entry.mana_uncounterable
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A land-return scenario whose battlefield land is given three loyalty
    /// counters; loyalty payment reads only the row, not the card type.
    fn loyal_source() -> (RulesTxn, ObjectId) {
        let prepared = Prepared::admit(
            Catalog::read(include_str!("../../../../tests/fixtures/expected-ir.json")).unwrap(),
            ScenarioConfig::land_return(),
        )
        .unwrap();
        let mut txn = RulesTxn::new(prepared);
        let object = txn.state.rules.objects[&CardId(0)].id;
        let row = txn.rules_mut().objects.get_mut(&object.card).unwrap();
        assert!(row.present_on_battlefield() && row.controller == PlayerId(0));
        row.loyalty_counters = 3.into();
        (txn, object)
    }

    /// CR 606.4: a counter-only change never stamps the separate use.
    #[test]
    fn loyalty_counter_payment_is_exact() {
        for (change, current) in [(0, 3), (2, 5), (-3, 0)] {
            let (mut txn, object) = loyal_source();
            txn.pay_loyalty_counters(object, &change.into()).unwrap();
            let row = txn.current(object).unwrap();
            assert_eq!(row.loyalty_counters, current.into(), "{change}");
            assert_eq!(row.loyalty_used_turn, None, "{change}");
        }
        let (mut txn, object) = loyal_source();
        let before = txn.state.rules.objects[&object.card].clone();
        assert!(txn.pay_loyalty_counters(object, &(-4).into()).is_err());
        assert_eq!(txn.state.rules.objects[&object.card], before);
    }
}
