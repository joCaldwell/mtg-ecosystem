use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "entity", rename_all = "snake_case", deny_unknown_fields)]
pub enum TargetEntity {
    Player { player: PlayerId },
    Object { object: ObjectId },
}
fn update_entry(entry: &mut StackInstance, fact: &ObjectBefore) {
    for target in &mut entry.target_triggers {
        target.refresh_source(fact);
    }
    if let StackKind::Triggered {
        witness, binding, ..
    } = &mut entry.kind
    {
        binding.refresh(witness, fact);
    }
    if entry.source == Some(fact.object) && entry.source_facts.is_some() {
        entry.source_facts = Some(fact.clone());
    }
    // CR 608.2h: a granted ability's grantor is read as last known.
    match &mut entry.kind {
        StackKind::Activated {
            grantor: Some(record),
            ..
        } => {
            if let Some(facts) = record.grantor.facts_mut()
                && facts.object == fact.object
            {
                *facts = fact.clone();
            }
        }
        StackKind::Triggered {
            grantor: Some(record),
            ..
        } => {
            if let Some(facts) = record.facts_mut()
                && facts.object == fact.object
            {
                *facts = fact.clone();
            }
        }
        _ => {}
    }
}
/// Whether `update_entry` would write `entry` for this departure.
fn reads_last_known(entry: &StackInstance, fact: &ObjectBefore) -> bool {
    entry
        .target_triggers
        .iter()
        .any(|target| target.reads(fact.object))
        || (entry.source == Some(fact.object) && entry.source_facts.is_some())
        || entry
            .kind
            .grantor()
            .is_some_and(|record| record.facts.object == fact.object)
        || matches!(&entry.kind, StackKind::Triggered { witness, binding, .. }
            if binding.reads_departure(witness, fact))
}
fn update_source_appearances(entries: &mut [effects::PreparedDamage], fact: &ObjectBefore) {
    for entry in entries {
        if entry.source.object == fact.object {
            entry.source_appearance = Some(Box::new(fact.clone()));
        }
    }
}
impl RulesTxn {
    /// The typed control transition owns this refresh. A changed controller
    /// cannot be excused merely by recomputing or discarding assignment facts.
    #[inline]
    pub(super) fn retain_damage_control_facts(&mut self, fact: &ObjectBefore) {
        retain_damage_control_facts(self, fact)
    }

    #[inline]
    pub(crate) fn object_before(&self, object: ObjectId) -> Result<ObjectBefore, String> {
        object_before(self, object)
    }

    // CR 608.2h/113.7a: retain the exact last-known incarnation before it
    // leaves, including paid tap state; a successor cannot become this source.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(crate) fn retain_source_lki(&mut self, object: ObjectId) -> Result<(), String> {
        retain_source_lki(self, object)
    }

    // CR 608.2h/113.7a: every pending trigger and every invocation's single
    // owner (its stack entry, or the detached entry a frame still resolves)
    // receives a departure's last-known facts. A frame holds no invocation.
    #[inline]
    pub(crate) fn retain_source_facts(&mut self, fact: &ObjectBefore) {
        retain_source_facts(self, fact)
    }

    /// CR 608.2h/702.26b: a phased-out source is unavailable even though
    /// its incarnation still has a battlefield row. Read LKI at the caller.
    #[inline]
    pub(super) fn current_source_facts(&self, source: ObjectId) -> Result<ObjectBefore, String> {
        current_source_facts(self, source)
    }

    #[inline]
    pub(crate) fn source_facts(&self, entry: &StackInstance) -> Result<ObjectBefore, String> {
        source_facts(self, entry)
    }

    /// CR 301.5f, 303.4m, 608.2h, 113.7a: the object the source is attached
    /// to, as last known once the source has left. A host that has itself
    /// left is that incarnation, which no longer exists (CR 400.7).
    #[inline]
    pub(crate) fn source_host(&self, entry: &StackInstance) -> Result<Option<ObjectId>, String> {
        source_host(self, entry)
    }

    #[inline]
    pub(crate) fn eligible_players(
        &self,
        domain: &TargetDomain,
        controller: PlayerId,
    ) -> Result<Vec<PlayerId>, String> {
        eligible_players(self, domain, controller)
    }

    #[inline]
    pub(super) fn player_target_legal(
        &self,
        entry: &StackInstance,
        slot: usize,
        player: PlayerId,
    ) -> bool {
        player_target_legal(self, entry, slot, player)
    }

    // CR 120.3c,e: planeswalkers lose loyalty through the counter facet;
    // marked damage keeps its damage receipt.
    #[inline]
    pub(super) fn apply_permanent_damage(
        &mut self,
        object: ObjectId,
        loyalty_damage: Option<&Quantity>,
        marked_damage: Option<&Quantity>,
    ) -> Result<Option<DamageResult>, String> {
        apply_permanent_damage(self, object, loyalty_damage, marked_damage)
    }

    #[inline]
    pub(crate) fn entity_legal(&self, target: TargetEntity) -> Result<bool, String> {
        entity_legal(self, target)
    }

    /// The players and objects legal for one damage-target `slot`.
    #[inline]
    pub(super) fn eligible_entities(&self, slot: usize) -> Result<Vec<TargetEntity>, String> {
        eligible_entities(self, slot)
    }

    #[inline]
    pub(super) fn validate_entity_targets(
        &self,
        player: PlayerId,
        entities: &[TargetEntity],
    ) -> Result<(), String> {
        validate_entity_targets(self, player, entities)
    }

    #[inline]
    pub(super) fn bind_entity_targets(&mut self, cast: Casting) -> Result<(), String> {
        bind_entity_targets(self, cast)
    }

    #[inline]
    pub(super) fn continue_activation_after_targets(
        &mut self,
        cast: Casting,
    ) -> Result<(), String> {
        continue_activation_after_targets(self, cast)
    }

    #[inline]
    pub(super) fn validate_damage_bindings(&self, entry: &StackInstance) -> Result<(), String> {
        validate_damage_bindings(self, entry)
    }

    #[inline]
    pub(super) fn directed_damage_target(
        &self,
        spell: &StackInstance,
        slot: u32,
    ) -> Result<TargetEntity, String> {
        directed_damage_target(self, spell, slot)
    }
}

fn retain_damage_control_facts(txn: &mut RulesTxn, fact: &ObjectBefore) {
    let rules = txn.rules_mut();
    rules
        .frame
        .for_each_held_mut(&mut rules.frames, &mut |held| match held {
            frame::HeldMut::Damage(entries) => update_source_appearances(entries, fact),
            frame::HeldMut::Invocation(_) => {}
        });
}
fn object_before(txn: &RulesTxn, object: ObjectId) -> Result<ObjectBefore, String> {
    let o = txn.current(object)?;
    Ok(ObjectBefore {
        entry_selection: o.entry_selection,
        transforms: o.transforms,
        face_down: o.face_down,
        copy: txn.effective_copy(o).cloned(),
        copy_ends: o.copy_ends.clone(),
        battlefield_entry_turn: o.battlefield_entry_turn,
        battlefield_entry_timestamp: o.battlefield_entry_timestamp,
        control_upkeeps: o.control_upkeeps,
        exile_on_leave: o.exile_on_leave,
        entry_haste: o.entry_haste,
        keyword_timestamp: o.keyword_timestamp,
        keyword_rank: o.keyword_rank,
        keywords: txn.current_keywords(object)?,
        deathtouch_damage: o.deathtouch_damage,
        plus_one_counters: o.plus_one_counters.clone(),
        counters: o.counters.clone(),
        loyalty_counters: o.loyalty_counters.clone(),
        loyalty_used_turn: o.loyalty_used_turn,
        attached_to: o.attached_to,
        attachment_timestamp: o.attachment_timestamp,
        phased_out: o.phased_out,
        hideaway: o.hideaway.clone(),
        exiled_face_down: o.exiled_face_down,
        exile_permission: o.exile_permission,
        object,
        owner: txn
            .state
            .rules
            .cards
            .get(&object.card)
            .ok_or("missing source card")?
            .owner,
        controller: o.controller,
        default_controller: o.default_controller,
        zone: o.zone,
        tapped: o.tapped,
        marked_damage: o.marked_damage.clone(),
        attack_ready: o.attack_ready,
        characteristics: txn.characteristics(object)?,
    })
}
fn retain_source_lki(txn: &mut RulesTxn, object: ObjectId) -> Result<(), String> {
    // This exile incarnation has no printed or activated source characteristics.
    if txn.current(object)?.exiled_face_down.is_some() {
        return Ok(());
    }
    let fact = txn.object_before(object)?;
    txn.retain_source_facts(&fact);
    Ok(())
}
fn retain_source_facts(txn: &mut RulesTxn, fact: &ObjectBefore) {
    let object = fact.object;
    let rules = txn.rules_mut();
    // CR 603.7e: a departing producer's trigger mana still in a pool
    // keeps the facts its delayed trigger's source is read with.
    if triggers::pools_mana_from(rules, object) {
        let ledger = &mut rules.mana_origin_facts;
        match ledger.binary_search_by_key(&object, |kept| kept.object) {
            Ok(at) => ledger[at] = fact.clone(),
            Err(at) => ledger.insert(at, fact.clone()),
        }
    }
    if !rules.resolution_triggers.is_empty() {
        for row in rules.resolution_triggers.values_mut() {
            row.refresh_source(fact);
        }
    }
    for trigger in &mut rules.pending_triggers {
        trigger.binding.refresh(&trigger.witness, fact);
        if trigger.source == Some(object) {
            trigger.source_facts = Some(fact.clone());
        }
        // CR 608.2h: a granted trigger's grantor is read as last known.
        if let Some(facts) = trigger.grantor.as_deref_mut().and_then(|r| r.facts_mut())
            && facts.object == object
        {
            *facts = fact.clone();
        }
    }
    // The stack is shared with the staged copy's origin: write it only
    // when an entry holds facts of this object.
    if rules
        .stack
        .iter()
        .any(|entry| reads_last_known(entry, fact))
    {
        for entry in rules.stack.iter_mut() {
            update_entry(entry, fact);
        }
    }
    for entry in rules.detached.values_mut() {
        update_entry(entry, fact);
    }
    // CR 608.2h/702.2e/702.15c: every prepared damage source the frame
    // holds retains this departure's actual last appearance. The
    // simultaneous event path then replaces appearances with its common
    // prior view. Assigned damage keeps its frozen facts.
    rules
        .frame
        .for_each_held_mut(&mut rules.frames, &mut |held| match held {
            frame::HeldMut::Invocation(_) => {}
            frame::HeldMut::Damage(entries) => update_source_appearances(entries, fact),
        });
}
fn current_source_facts(txn: &RulesTxn, source: ObjectId) -> Result<ObjectBefore, String> {
    if txn.current(source)?.phased_out.is_some() {
        return Err("phased-out source has no current facts".into());
    }
    txn.object_before(source)
}
fn source_facts(txn: &RulesTxn, entry: &StackInstance) -> Result<ObjectBefore, String> {
    txn.current_source_facts(entry.source_id()?).or_else(|_| {
        entry
            .source_facts
            .clone()
            .ok_or("missing last-known damage source".into())
    })
}
fn source_host(txn: &RulesTxn, entry: &StackInstance) -> Result<Option<ObjectId>, String> {
    Ok(txn
        .source_facts(entry)?
        .attached_to
        .and_then(AttachmentHost::object))
}
fn eligible_players(
    txn: &RulesTxn,
    domain: &TargetDomain,
    controller: PlayerId,
) -> Result<Vec<PlayerId>, String> {
    let mut players = txn.targetable_players(controller)?;
    players.retain(|p| domain == &TargetDomain::AnyPlayer || *p != controller);
    Ok(players)
}
fn player_target_legal(
    txn: &RulesTxn,
    entry: &StackInstance,
    slot: usize,
    player: PlayerId,
) -> bool {
    txn.program_for(entry).is_ok_and(|p| {
        p.targets.get(slot).is_some_and(|spec| {
            matches!(
                spec.domain,
                TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer
            ) && txn
                .eligible_players(&spec.domain, entry.controller)
                .is_ok_and(|players| players.contains(&player))
        })
    })
}
fn apply_permanent_damage(
    txn: &mut RulesTxn,
    object: ObjectId,
    loyalty_damage: Option<&Quantity>,
    marked_damage: Option<&Quantity>,
) -> Result<Option<DamageResult>, String> {
    let permanent = txn
        .rules_mut()
        .objects
        .get_mut(&object.card)
        .ok_or("missing damage object")?;
    if let Some(loyalty_damage) = loyalty_damage {
        permanent.remove_counters(&mtg_contracts::kir::CounterKind::Loyalty, loyalty_damage);
    }
    let Some(marked_damage) = marked_damage else {
        return Ok(None);
    };
    let previous = permanent.marked_damage.clone();
    permanent.marked_damage.add(marked_damage);
    Ok(Some(DamageResult {
        recipient: DamageRecipient::Permanent { object },
        previous,
        current: permanent.marked_damage.clone(),
    }))
}
fn entity_legal(txn: &RulesTxn, target: TargetEntity) -> Result<bool, String> {
    match target {
        TargetEntity::Player { player } => Ok(txn.is_live(player)),
        TargetEntity::Object { object } => txn.is_permanent_damage_recipient(object),
    }
}
fn eligible_entities(txn: &RulesTxn, slot: usize) -> Result<Vec<TargetEntity>, String> {
    let players = match txn.top() {
        Ok(entry) => txn.targetable_players(entry.controller)?,
        Err(_) => txn.live_players(),
    };
    let mut out: Vec<TargetEntity> = players
        .into_iter()
        .map(|player| TargetEntity::Player { player })
        .collect();
    if let Ok(entry) = txn.top() {
        for o in txn.state.rules.objects.values() {
            let target = TargetEntity::Object { object: o.id };
            if txn.entity_target_legal(target, entry, slot)? {
                out.push(target);
            }
        }
    }
    Ok(out)
}
fn validate_entity_targets(
    txn: &RulesTxn,
    player: PlayerId,
    entities: &[TargetEntity],
) -> Result<(), String> {
    let top = txn.top()?;
    let program = txn.program()?;

    let mut legal = true;
    for (slot, target) in entities.iter().enumerate() {
        legal &= txn.entity_target_legal(*target, top, slot)?;
    }
    if player != top.controller
        || entities.len() != program.targets.len()
        || !legal
        || (!program.uses_mixed_entity_targets()
            && program.targets.iter().any(|spec| {
                !matches!(
                    spec.domain,
                    TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker
                )
            }))
    {
        return Err("invalid entity targets".into());
    }
    Ok(())
}
fn bind_entity_targets(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing entity targets")?;
    let entities = input.entities()?;
    txn.validate_entity_targets(input.player, &entities)?;
    let announced = (0..4)
        .map(|viewer| {
            entities
                .iter()
                .map(|target| match target {
                    TargetEntity::Player { .. } => Ok(None),
                    TargetEntity::Object { object } => txn
                        .object_handle_id(PlayerId(viewer), *object)
                        .cloned()
                        .map(Some),
                })
                .collect::<Result<Vec<_>, String>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let top = txn
        .rules_mut()
        .stack
        .last_mut()
        .ok_or("missing targeted invocation")?;
    top.entity_targets.extend(entities);
    if top.announced_entity_targets.is_empty() {
        top.announced_entity_targets = announced;
    } else {
        for (old, new) in top.announced_entity_targets.iter_mut().zip(announced) {
            old.extend(new);
        }
    }
    txn.stage_target_triggers()?;
    if cast.origin.is_spell() {
        txn.rules_mut().frame = txn.announcement_mana_frame(cast)?;
    } else {
        txn.continue_activation_after_targets(cast)?;
    }
    Ok(())
}
fn continue_activation_after_targets(txn: &mut RulesTxn, mut cast: Casting) -> Result<(), String> {
    let entry = txn.top()?;
    // CR 601.2f, 602.2b: the total cost locks after targets, so a reduction
    // for "abilities that target [this]" reads them. A copy pays nothing.
    if entry.copy_of.is_none() {
        let activated = txn.entry_activated(entry)?;
        let targets: Vec<ObjectId> = entry
            .targets
            .iter()
            .copied()
            .chain(
                entry
                    .entity_targets
                    .iter()
                    .filter_map(|target| match target {
                        TargetEntity::Object { object } => Some(*object),
                        TargetEntity::Player { .. } => None,
                    }),
            )
            .collect();
        let lock = txn
            .activation_cost_lock(
                entry.source_id()?,
                entry.controller,
                Some(activated),
                &targets,
            )?
            .0
            .unwrap_or_else(|| costs::CostLock::activation(vec![]));
        let total = costs::locked_activation_total(
            activated.announced_cost(&entry.hybrid_colors, entry.x.as_ref()),
            Some(&lock),
        )?;
        let top = txn
            .rules_mut()
            .stack
            .last_mut()
            .ok_or("missing activation")?;
        top.total_cost = total;
        top.cost_lock = Some(lock);
    }
    let entry = txn.top()?;
    let terms = txn
        .stack_cost_terms(entry)
        .ok_or("missing activation terms")?;
    // CR 601.2g: only a locked cost requiring mana opens a mana window.
    if entry.total_cost != zero_mana_cost() {
        txn.rules_mut().frame = txn.announcement_mana_frame(cast)?;
    } else {
        cast.spending = Some(BTreeMap::new());
        if let Some(chosen) = terms.chosen() {
            txn.rules_mut().frame = if chosen.action == ChosenCostAction::Sacrifice {
                Frame::SacrificeCost { cast }
            } else {
                RulesTxn::chosen_cost_frame(cast)
            };
        } else if terms
            .0
            .iter()
            .any(|term| term.chosen_counter_placement().is_some())
        {
            txn.rules_mut().frame = RulesTxn::chosen_cost_frame(cast);
        } else {
            txn.rules_mut().frame = Frame::Payment { cast, order: None };
        }
    }
    Ok(())
}
fn validate_damage_bindings(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    if let Some(fact) = &entry.source_facts {
        if fact.object != entry.source_id()? {
            return Err("stack source fact identity mismatch".into());
        }
        txn.validate_fact_identity(fact)?;
    }
    if entry.kind.is_spell() {
        if entry.effect_source_handles.len() != 4 {
            return Err("missing public spell source references".into());
        }
    } else if !entry.effect_source_handles.is_empty() {
        return Err("unexpected spell effect source references".into());
    }
    let program = txn.program_for(entry)?;
    let damage = program.targets.iter().any(|t| {
        matches!(
            t.domain,
            TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker
        )
    });
    if entry.source.is_some() {
        let fact = entry
            .source_facts
            .as_ref()
            .ok_or("snapshot missing source facts")?;
        let card = txn
            .state
            .rules
            .cards
            .get(&entry.source_id()?.card)
            .ok_or("snapshot unknown source")?;
        if fact.object != entry.source_id()?
            || fact.owner != card.owner
            || fact.controller.0 >= 4
            || fact.default_controller.0 >= 4
        {
            return Err("snapshot damage source facts invariant".into());
        }
    }
    let mixed = program.uses_mixed_entity_targets();
    if !entry.entity_targets.is_empty() {
        if !(damage || mixed)
            || !entry.targets.is_empty()
            || !entry.player_targets.is_empty()
            || !entry.stack_targets.is_empty()
            || entry.entity_targets.len() > program.targets.len()
            || entry.announced_entity_targets.len() != 4
            || entry.announced_entity_targets.iter().any(|row| {
                row.len() != entry.entity_targets.len()
                    || row
                        .iter()
                        .zip(&entry.entity_targets)
                        .any(|(h, t)| h.is_some() != matches!(t, TargetEntity::Object { .. }))
            })
            || entry.entity_targets.iter().any(|t| match t {
                TargetEntity::Player { player } => player.0 >= 4,
                TargetEntity::Object { object } => {
                    !txn.state.rules.cards.contains_key(&object.card)
                }
            })
        {
            return Err("snapshot entity binding invariant".into());
        }
    } else if !entry.announced_entity_targets.is_empty() {
        return Err("snapshot entity announcement invariant".into());
    }
    if mixed {
        if (txn.stack_entry_complete(entry) || !entry.entity_targets.is_empty())
            && entry.entity_targets.len() != program.targets.len()
        {
            return Err("snapshot mixed entity target count invariant".into());
        }
        for (slot, (target, spec)) in entry
            .entity_targets
            .iter()
            .zip(&program.targets)
            .enumerate()
        {
            match *target {
                TargetEntity::Player { .. } if spec.domain.is_player() => {}
                TargetEntity::Object { object } if spec.domain.is_battlefield_permanent() => {
                    // A moved permanent can be legitimately stale (CR 400.7, 608.2b).
                    if txn
                        .current(object)
                        .is_ok_and(|current| current.zone != Zone::Battlefield)
                        || (0..4).any(|viewer| {
                            txn.object_handle_id(PlayerId(viewer), object)
                                .ok()
                                .is_some_and(|h| {
                                    entry.announced_entity_targets[viewer as usize][slot].as_ref()
                                        != Some(h)
                                })
                        })
                    {
                        return Err("snapshot mixed entity target handle invariant".into());
                    }
                }
                _ => return Err("snapshot mixed entity target slot invariant".into()),
            }
        }
    }
    if (damage || mixed)
        && (!entry.targets.is_empty()
            || !entry.player_targets.is_empty()
            || !entry.stack_targets.is_empty())
    {
        return Err("snapshot wrong damage binding domain".into());
    }
    Ok(())
}
fn directed_damage_target(
    txn: &RulesTxn,
    spell: &StackInstance,
    slot: u32,
) -> Result<TargetEntity, String> {
    let index = slot as usize;
    let spec = txn.program_for(spell)?.targets.get(index);
    let target = match spec.map(|spec| &spec.domain) {
        Some(TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker) => *txn
            .bound_damage_target(spell, index)
            .ok_or("missing damage binding")?,
        Some(domain @ (TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer)) => {
            let player = *txn
                .bound_player_target(spell, index)
                .ok_or("missing opponent damage binding")?;
            if (domain == &TargetDomain::OpponentPlayer && player == spell.controller)
                || player.0 >= 4
            {
                return Err("invalid announced opponent damage binding".into());
            }
            TargetEntity::Player { player }
        }
        Some(TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent) => {
            TargetEntity::Object {
                object: *txn
                    .bound_object_target(spell, index)
                    .ok_or("missing creature damage binding")?,
            }
        }

        _ => return Err("unsupported directed damage target domain".into()),
    };
    Ok(target)
}
