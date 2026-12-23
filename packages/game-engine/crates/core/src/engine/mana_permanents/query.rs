use super::*;

impl RulesTxn {
    /// CR 113.10a, 613.1f: the mana abilities battlefield statics grant
    /// `object` now that no later removal took, with each grant, in
    /// timestamp order.
    #[inline]
    pub(crate) fn granted_mana_abilities(
        &self,
        object: ObjectId,
    ) -> Result<Vec<(ability_layers::GrantKey, &ManaAbility)>, String> {
        granted_mana_abilities(self, object)
    }

    #[inline]
    pub(in crate::engine) fn granted_mana_with_sources<'a>(
        &'a self,
        object: ObjectId,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<(ability_layers::GrantKey, &'a ManaAbility)>, String> {
        granted_mana_with_sources(self, object, sources)
    }

    /// The printed mana abilities that still function (CR 113.10, 305.7).
    #[inline]
    pub(in crate::engine) fn printed_mana_abilities(
        &self,
        object: ObjectId,
    ) -> Result<&[ManaAbility], String> {
        printed_mana_abilities(self, object)
    }

    /// The object's current mana abilities: printed, then granted.
    #[inline]
    pub(crate) fn current_mana_abilities(
        &self,
        object: ObjectId,
    ) -> Result<Vec<(ManaSlot, ManaAbility)>, String> {
        current_mana_abilities(self, object)
    }

    #[inline]
    pub(in crate::engine) fn mana_ability_at(
        &self,
        source: ObjectId,
        slot: ManaSlot,
    ) -> Result<ManaAbility, String> {
        mana_ability_at(self, source, slot)
    }

    #[inline]
    pub(super) fn bind_mana_production(
        &self,
        source: ObjectId,
        ability: ManaAbility,
    ) -> Result<ManaAbility, String> {
        bind_mana_production(self, source, ability)
    }

    /// The activation is still the source's current ability at its slot;
    /// admitted grants cannot change while their activation is open.
    #[inline]
    pub(super) fn activation_matches(&self, a: &ManaActivation) -> Result<bool, String> {
        activation_matches(self, a)
    }

    /// The use row the next activation of `source`'s printed ability at
    /// `slot` writes (CR 602.5b).
    #[inline]
    pub(in crate::engine) fn next_mana_use(
        &self,
        source: ObjectId,
        slot: ManaSlot,
    ) -> Result<ManaAbilityUse, String> {
        next_mana_use(self, source, slot)
    }

    /// Whether the source's first printed mana ability has no use left this
    /// turn.
    #[inline]
    pub(crate) fn mana_ability_used(&self, source: ObjectId) -> bool {
        mana_ability_used(self, source)
    }

    /// CR 602.5b: how often the ability can still be activated this turn;
    /// `None` when it has no limit.
    pub(in crate::engine) fn mana_uses_left(
        &self,
        source: ObjectId,
        slot: ManaSlot,
        ability: &ManaAbility,
    ) -> Option<u32> {
        let times = ability.each_turn_limit()?;
        Some((self.mana_uses(source, slot)).map_or(0, |used| times.saturating_sub(used)))
    }

    #[inline]
    pub(super) fn mana_uses(&self, source: ObjectId, slot: ManaSlot) -> Option<u32> {
        mana_uses(self, source, slot)
    }

    #[inline]
    pub(super) fn mana_receipt_tap_matches(
        &self,
        ability: &ManaAbility,
        receipt: &ManaActivationReceipt,
    ) -> bool {
        mana_receipt_tap_matches(self, ability, receipt)
    }

    /// CR 605.3a: the receipt's own ability paid with a written tap of the
    /// source itself, not merely some ability on the source.
    #[inline]
    pub(super) fn mana_receipt_can_pay_with_written_tap(
        &self,
        receipt: &ManaActivationReceipt,
    ) -> bool {
        mana_receipt_can_pay_with_written_tap(self, receipt)
    }

    /// Snapshot validation of a permanent mana receipt's condition evidence
    /// against the printed ability it names.
    #[inline]
    pub(in crate::engine) fn validate_mana_condition_receipt(
        &self,
        player: PlayerId,
        source: ObjectId,
        receipt: &ManaActivationReceipt,
    ) -> Result<(), String> {
        validate_mana_condition_receipt(self, player, source, receipt)
    }

    /// Every permanent receipt's condition evidence in one held list: a
    /// spell's mana window, a resolution payment or a nested mana ability.
    #[inline]
    pub(in crate::engine) fn validate_mana_receipt_conditions(
        &self,
        receipts: &[ManaActivationReceipt],
    ) -> Result<(), String> {
        validate_mana_receipt_conditions(self, receipts)
    }

    #[inline]
    pub(in crate::engine) fn validate_mana_uses(&self) -> Result<(), String> {
        validate_mana_uses(self)
    }

    #[inline]
    pub(in crate::engine) fn is_permanent_mana(&self, object: ObjectId) -> Result<bool, String> {
        is_permanent_mana(self, object)
    }

    /// CR 614.15, 605.3b: read the current state after paying costs. CR 106.7
    /// also uses this selection when asking what a land could produce now.
    #[inline]
    pub(in crate::engine) fn active_mana_production<'a>(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        production: &'a ManaProduction,
    ) -> Result<std::borrow::Cow<'a, ManaProduction>, String> {
        active_mana_production(self, player, source, production)
    }

    #[inline]
    pub fn mana_colors(
        &self,
        player: PlayerId,
        production: &ManaProduction,
        source: Option<ObjectId>,
    ) -> Result<Vec<Color>, String> {
        mana_colors(self, player, production, source)
    }

    /// CR 106.7: the types of mana the lands `controller` names, relative
    /// to `player`, could produce: every type an ability of theirs would
    /// produce if it resolved now, ignoring costs.
    #[inline]
    pub(super) fn lands_could_produce(
        &self,
        player: PlayerId,
        controller: ManaLandController,
        colors_only: bool,
    ) -> Result<BTreeSet<Color>, String> {
        lands_could_produce(self, player, controller, colors_only)
    }

    /// Whether a land controlled by `land_controller` is one of the lands
    /// `controller` names relative to `player` (CR 109.5, 102.3).
    #[inline]
    pub(super) fn names_land(
        &self,
        player: PlayerId,
        controller: ManaLandController,
        land_controller: PlayerId,
    ) -> bool {
        names_land(self, player, controller, land_controller)
    }

    /// CR 106.7: the types each battlefield land could produce, keyed by
    /// (land, controller). Abilities with a defined production seed the
    /// table; a "could produce" ability then adds the types of the lands it
    /// names, relative to its own land's controller, until nothing changes.
    /// This least fixed point is independent of object order, and a cycle
    /// of "could produce" lands adds no type that none of them defines.
    #[inline]
    pub(super) fn could_produce_table(
        &self,
    ) -> Result<BTreeMap<(ObjectId, PlayerId), BTreeSet<Color>>, String> {
        could_produce_table(self)
    }

    #[inline]
    pub(crate) fn mana_continuation_charge(&self) -> Result<usize, String> {
        mana_continuation_charge(self)
    }

    #[inline]
    pub(super) fn activation_settlement_frame<'a>(
        &'a self,
        frame: &'a Frame,
    ) -> Result<&'a Frame, String> {
        activation_settlement_frame(self, frame)
    }

    #[inline]
    pub(in crate::engine) fn underlying_mana_frame<'a>(
        &'a self,
        frame: &'a Frame,
    ) -> Result<&'a Frame, String> {
        underlying_mana_frame(self, frame)
    }

    #[inline]
    pub(in crate::engine) fn reserved_mana_source(&self, source: ObjectId) -> Result<bool, String> {
        reserved_mana_source(self, source)
    }

    #[inline]
    pub(crate) fn validate_permanent_mana_activation(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<(), String> {
        validate_permanent_mana_activation(self, player, source)
    }

    /// The single mana ability of a source that offers no selection.
    #[inline]
    pub(super) fn only_mana_slot(&self, source: ObjectId) -> Result<ManaSlot, String> {
        only_mana_slot(self, source)
    }

    /// CR 605.3a: the player chooses which mana ability of the source to
    /// activate when it has an intrinsic one (CR 305.6) or several printed
    /// or granted ones (CR 113.10a).
    #[inline]
    pub(in crate::engine) fn mana_ability_selection(
        &self,
        source: ObjectId,
    ) -> Result<bool, String> {
        mana_ability_selection(self, source)
    }
}

fn granted_mana_abilities(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Vec<(ability_layers::GrantKey, &ManaAbility)>, String> {
    txn.granted_mana_with_sources(object, None)
}

fn granted_mana_with_sources<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<(ability_layers::GrantKey, &'a ManaAbility)>, String> {
    Ok(txn
        .granted_abilities(object, sources)?
        .into_iter()
        .filter_map(|(grant, ability)| match ability {
            ability_layers::GrantedRef::Mana(ability) => Some((grant, ability)),
            _ => None,
        })
        .collect())
}

fn printed_mana_abilities(txn: &RulesTxn, object: ObjectId) -> Result<&[ManaAbility], String> {
    let definition = txn.copiable_definition(object)?;
    if definition.mana_abilities.is_empty() || txn.printed_abilities_lost(object)? {
        Ok(&[])
    } else {
        Ok(&definition.mana_abilities)
    }
}

fn current_mana_abilities(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Vec<(ManaSlot, ManaAbility)>, String> {
    let mut out = vec![];
    for (index, a) in txn.printed_mana_abilities(object)?.iter().enumerate() {
        let index = u32::try_from(index).map_err(|_| "mana ability index overflow")?;
        out.push((
            ManaSlot::Printed(index),
            txn.bind_mana_production(object, a.clone())?,
        ));
    }
    for (grant, a) in txn.granted_mana_abilities(object)? {
        out.push((ManaSlot::Granted(grant), a.clone()));
    }
    Ok(out)
}

fn mana_ability_at(
    txn: &RulesTxn,
    source: ObjectId,
    slot: ManaSlot,
) -> Result<ManaAbility, String> {
    let ability = match slot {
        ManaSlot::Printed(index) => txn
            .printed_mana_abilities(source)?
            .get(index as usize)
            .cloned(),
        ManaSlot::Granted(grant) => txn
            .granted_mana_abilities(source)?
            .into_iter()
            .find(|(key, _)| *key == grant)
            .map(|(_, a)| a.clone()),
    }
    .ok_or("missing mana ability")?;
    txn.bind_mana_production(source, ability)
}

fn bind_mana_production(
    txn: &RulesTxn,
    source: ObjectId,
    mut ability: ManaAbility,
) -> Result<ManaAbility, String> {
    if ability.production.reads_source_chosen() {
        let chosen = txn
            .current(source)?
            .entry_selection
            .as_ref()
            .and_then(EntrySelection::color);
        ability.production = ability.production.bind_color(chosen);
    }
    Ok(ability)
}

fn activation_matches(txn: &RulesTxn, a: &ManaActivation) -> Result<bool, String> {
    // CR 113.7a, 608.2h: once paid, the activation's ability exists apart
    // from its source. A printed ability whose source left to pay the cost
    // (a chosen sacrifice, or its own) is read from the facts its receipt
    // kept as it was activated. A granted ability whose recipient or
    // grantor has since left keeps the ability it was activated as.
    let paid = a
        .paid
        .as_ref()
        .filter(|paid| paid.source.object == a.source && paid.ability == a.slot.identity());
    let ability = match (a.slot(), paid) {
        (ManaSlot::Granted(grant), Some(_))
            if txn.current(a.source).is_err()
                || grant.grantor().is_some_and(|g| txn.current(*g).is_err()) =>
        {
            Some(a.ability.clone())
        }
        // Its steps can change the source, which no longer matters to it.
        (ManaSlot::Printed(_), Some(paid))
            if paid.chosen_sacrifice.is_some()
                || a.stage == ManaStage::Steps
                || txn.current(a.source).is_err() =>
        {
            let chosen = (paid.source.entry_selection.as_ref()).and_then(EntrySelection::color);
            (txn.mana_receipt_printed_ability(paid)).map(|ability| ManaAbility {
                production: ability.production.bind_color(chosen),
                ..ability
            })
        }
        _ => txn.mana_ability_at(a.source, a.slot()).ok(),
    };
    Ok(ability.as_ref() == Some(&a.ability))
}

/// CR 113.7a: the face the ability at `slot` of the source `last` describes
/// is printed on, and its index there.
pub(super) fn mana_origin(
    txn: &RulesTxn,
    last: &ObjectBefore,
    slot: ManaSlot,
) -> Result<(copiable_identity::ValuesKey, u32), String> {
    let index = slot.printed().ok_or("a quoted mana ability has no steps")?;
    match slot.borrowed_from() {
        Some(card) => Ok((copiable_identity::ValuesKey::of_card(card), index)),
        None => txn
            .copiable_values(last.view())?
            .origin(copiable_identity::AbilityList::Mana, index),
    }
}

/// CR 602.5b, 607.2a: a borrowed ability is keyed by the card it is printed
/// on, as a copy-gained one is (CR 707.9a), and a merged permanent's by the
/// component that prints it (CR 702.140e). The first of the turn's rows.
fn first_mana_use(
    txn: &RulesTxn,
    source: ObjectId,
    slot: ManaSlot,
) -> Result<ManaAbilityUse, String> {
    let index = slot
        .printed()
        .ok_or("no use row for a quoted mana ability")?;
    let (key, index) = match slot.borrowed_from() {
        Some(card) => (copiable_identity::ValuesKey::of_card(card), index),
        None => txn
            .copiable_values(copiable_identity::CopiableView::Live(source))?
            .origin(copiable_identity::AbilityList::Mana, index)?,
    };
    Ok(ManaAbilityUse {
        source,
        key,
        kind: ManaAbilityKind::Mana,
        index,
        turn: txn.state.rules.turn.number,
        nth: 0,
    })
}

/// This turn's rows of the same ability as `first`, in order.
fn use_rows(txn: &RulesTxn, first: ManaAbilityUse) -> impl Iterator<Item = &ManaAbilityUse> {
    let last = ManaAbilityUse {
        nth: u32::MAX,
        ..first
    };
    txn.state.rules.mana_ability_uses.range(first..=last)
}

/// A reversed use leaves its number free, which the next one takes.
fn next_mana_use(
    txn: &RulesTxn,
    source: ObjectId,
    slot: ManaSlot,
) -> Result<ManaAbilityUse, String> {
    let first = first_mana_use(txn, source, slot)?;
    let taken = (use_rows(txn, first).zip(0..)).take_while(|(row, nth)| row.nth == *nth);
    let nth = u32::try_from(taken.count()).map_err(|_| "mana ability use count")?;
    Ok(ManaAbilityUse { nth, ..first })
}

/// CR 602.5b: how often `source`'s ability at `slot` was activated this
/// turn; none for a quoted one, which no limit counts.
fn mana_uses(txn: &RulesTxn, source: ObjectId, slot: ManaSlot) -> Option<u32> {
    let first = first_mana_use(txn, source, slot).ok()?;
    u32::try_from(use_rows(txn, first).count()).ok()
}

fn mana_ability_used(txn: &RulesTxn, source: ObjectId) -> bool {
    let first = ManaSlot::Printed(0);
    let limit = txn.mana_ability_at(source, first).ok();
    (limit.and_then(|ability| ability.each_turn_limit()))
        .is_some_and(|times| (txn.mana_uses(source, first)).is_some_and(|used| used >= times))
}

fn mana_receipt_tap_matches(
    txn: &RulesTxn,
    ability: &ManaAbility,
    receipt: &ManaActivationReceipt,
) -> bool {
    let chosen = recorded_choice(ability).filter(|cost| cost.action == ChosenCostAction::Tap);
    let Some(cost) = chosen else {
        return receipt.written_taps.is_empty();
    };
    u32::try_from(receipt.written_taps.len()).ok() == cost.fixed_count()
        && receipt.written_taps.iter().all(|tap| {
            let before = if tap.object == receipt.source.object {
                if ability.taps_source() || cost.another || tap.before.is_some() {
                    return false;
                }
                &receipt.source
            } else {
                let Some(before) = tap.before.as_deref() else {
                    return false;
                };
                before
            };
            let facts = super::triggers::Frozen {
                names: None,
                facts: before,
                token: txn.is_token_card(before.components()),
                commander: None,
                live: true,
            };
            crate::query::is_controlled_permanent(&facts, receipt.player)
                && crate::query::matches_battlefield_pred(&facts, receipt.player, &cost.filter)
                    .is_yes()
        })
}

fn validate_written_taps(txn: &RulesTxn, receipt: &ManaActivationReceipt) -> Result<(), String> {
    let Some(first) = receipt.written_taps.first() else {
        return Ok(());
    };
    let [term, 0] = first.event.occurrence.path.as_slice() else {
        return Err("invalid written mana tap position".into());
    };
    let batch = first.event.occurrence.batch;
    // The mana that was paid with them comes first.
    let mana = usize::from(!receipt.spent.is_empty());
    let (one, other) = (mana as u32, mana as u32 + 1);
    let expected_term = if let Some(own) = &receipt.own_tap {
        if own.member != 0 || own.occurrence.batch != batch {
            return Err("invalid own tap beside written mana tap".into());
        }
        match own.occurrence.path.as_slice() {
            [at] if *at == one => other,
            [at] if *at == other => one,
            _ => return Err("invalid own tap beside written mana tap".into()),
        }
    } else {
        one
    };
    if *term != expected_term
        || receipt.cost_events.len()
            != mana + receipt.written_taps.len() + usize::from(receipt.own_tap.is_some())
        || !receipt
            .written_taps
            .windows(2)
            .all(|taps| taps[0].object.card < taps[1].object.card)
    {
        return Err("invalid written mana tap group".into());
    }
    for (index, tap) in receipt.written_taps.iter().enumerate() {
        if tap.event.member != 0
            || tap.event.occurrence.batch != batch
            || tap.event.occurrence.path
                != [
                    *term,
                    u32::try_from(index).map_err(|_| "written mana tap count")?,
                ]
            || !receipt.cost_events.contains(&tap.event)
        {
            return Err("invalid written mana tap event".into());
        }
        let before = match &tap.before {
            None if tap.object == receipt.source.object => &receipt.source,
            Some(before) if tap.object != receipt.source.object => before,
            _ => return Err("invalid written mana tap evidence".into()),
        };
        validate_mana_member(txn, tap.object, before)?;
        if before.tapped || before.controller != receipt.player {
            return Err("invalid written mana tap facts".into());
        }
    }
    Ok(())
}

fn mana_receipt_can_pay_with_written_tap(txn: &RulesTxn, receipt: &ManaActivationReceipt) -> bool {
    txn.mana_receipt_printed_ability(receipt)
        .is_some_and(|ability| {
            !ability.taps_source() && txn.mana_receipt_tap_matches(&ability, receipt)
        })
}

/// The frozen battlefield facts that both selected-member costs restore.
pub(super) fn validate_mana_member(
    txn: &RulesTxn,
    object: ObjectId,
    row: &ObjectBefore,
) -> Result<(), String> {
    if row.object != object
        || row.zone != Zone::Battlefield
        || row.phased_out.is_some()
        || row.exiled_face_down.is_some()
        || row.exile_permission.is_some()
        || row
            .loyalty_used_turn
            .is_some_and(|turn| turn == 0 || turn > txn.state.rules.turn.number)
        || row.attached_to.is_some() != row.attachment_timestamp.is_some()
        || row
            .attachment_timestamp
            .is_some_and(|timestamp| !txn.state.rules.timestamps.contains(timestamp))
        || txn
            .state
            .rules
            .objects
            .get(&object.card)
            .is_some_and(|live| live.id.incarnation < row.object.incarnation)
        || txn
            .state
            .rules
            .cards
            .get(&object.card)
            .is_some_and(|card| card.owner != row.owner)
    {
        return Err("invalid mana receipt permanent facts".into());
    }
    // CR 122.1, 734.1: all captured counters must be valid, even after a
    // token ceases and no longer has a definition to authenticate.
    if txn.physical_definition(object.card).is_ok() {
        txn.validate_fact_identity(row)?;
    } else {
        RulesTxn::validate_fact_counters(row)?;
        if txn.current(object).is_ok() {
            return Err("unknown mana receipt permanent".into());
        }
    }
    if row
        .counters
        .iter()
        .any(|stack| !txn.state.rules.timestamps.contains(stack.timestamp))
    {
        return Err("invalid mana receipt counters".into());
    }
    Ok(())
}

fn validate_mana_condition_receipt(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    receipt: &ManaActivationReceipt,
) -> Result<(), String> {
    if !mana_units::valid(&receipt.spent) {
        return Err("invalid restricted mana receipt".into());
    }
    validate_mana_member(txn, source, &receipt.source)?;
    if let Some(paid) = &receipt.chosen_sacrifice {
        paid.check(txn, receipt)?;
    }
    validate_written_taps(txn, receipt)?;
    if receipt.written_taps.iter().any(|tap| tap.object == source)
        && !txn.mana_receipt_can_pay_with_written_tap(receipt)
    {
        return Err("mana receipt source cannot be its written tap subject".into());
    }
    txn.validate_mana_receipt_ability(receipt)?;
    receipt.sacrifice_destination()?;
    if let Some(handles) = &receipt.sacrifice_handles {
        let object = receipt
            .sacrificed_object()
            .ok_or("aliases without a mana sacrifice")?;
        if handles.iter().all(Option::is_none) {
            return Err("empty retired mana sacrifice aliases".into());
        }
        txn.check_issued_object_handles(object, handles)?;
    }
    // Source costs can record a departure or death.
    // The facts still hold and the cost events name published batches.
    if receipt.ledger.records.iter().any(|record| {
        let history_query::HistoryId::Actual(id) = &record.id else {
            return true;
        };
        // Nothing reads a kept receipt's record to put it back.
        if receipt.kept {
            return !receipt.cost_events.contains(id);
        }
        record.player != receipt.player
            || !receipt.cost_events.contains(id)
            || !match &record.fact {
                // CR 701.21a: a sacrifice row shares its departure's actual.
                history_query::HistoryFact::Moved {
                    from: Some(Zone::Battlefield),
                    appearance,
                    ..
                }
                | history_query::HistoryFact::Sacrificed { appearance } => {
                    (receipt.sacrificed && appearance.object == Some(receipt.source.object))
                        || receipt
                            .chosen_sacrifice
                            .as_ref()
                            .is_some_and(|paid| paid.owns_departure(id))
                }
                history_query::HistoryFact::Life { gain: false, .. } => true,
                _ => false,
            }
    }) || receipt
        .ledger
        .check_holds(&txn.state.rules.history)
        .is_err()
        || !receipt.cost_events.windows(2).all(|w| w[0] < w[1])
        || receipt
            .cost_events
            .iter()
            .any(|e| e.occurrence.batch >= txn.state.rules.next_batch_id)
    {
        return Err("invalid mana receipt turn history".into());
    }
    if let Some(facts) = &receipt.own_tap_facts {
        if txn.physical_definition(source.card).is_ok() {
            txn.validate_fact_identity(facts)?;
        } else {
            RulesTxn::validate_fact_counters(facts)?;
        }
        if facts.object != source || !facts.tapped || facts.zone != Zone::Battlefield {
            return Err("invalid mana tap facts".into());
        }
    }
    if receipt.player != player
        || receipt.credits.is_empty() && !receipt.child_uses.is_empty()
        || !receipt.child_uses.is_subset(&txn.state.rules.trigger_uses)
        || receipt.own_tap.is_some() != receipt.own_tap_facts.is_some()
        || receipt
            .own_tap
            .as_ref()
            .is_some_and(|tap| !receipt.cost_events.contains(tap))
        || !receipt
            .credits
            .windows(2)
            .all(|pair| pair[0].occurrence < pair[1].occurrence)
        || receipt.credits.first().is_some_and(|credit| {
            credit.child.is_some()
                || credit.player != player
                || receipt
                    .cost_events
                    .iter()
                    .any(|event| event.occurrence >= credit.occurrence)
        })
        || receipt.credits.iter().skip(1).any(|credit| {
            credit
                .child
                .is_none_or(|child| child.0 >= txn.state.rules.next_trigger_id)
        })
        || receipt
            .credits
            .iter()
            .filter_map(|credit| credit.child)
            .collect::<BTreeSet<_>>()
            .len()
            != receipt.credits.len().saturating_sub(1)
        || receipt.credits.iter().any(|credit| {
            credit.player.0 as usize >= txn.state.rules.players.len()
                || credit.occurrence.batch >= txn.state.rules.next_batch_id
                || credit.units.is_empty()
                || !mana_units::valid(&credit.units)
        })
        || !receipt
            .pending_triggers
            .windows(2)
            .all(|pair| pair[0] < pair[1])
        || receipt
            .pending_triggers
            .iter()
            .any(|id| id.0 >= txn.state.rules.next_trigger_id)
    {
        return Err("invalid mana activation settlement receipt".into());
    }
    let Some(evidence) = &receipt.condition else {
        return Ok(());
    };
    // The condition is the ability's as it was activated: the face its
    // receipt kept (CR 113.7a). A token that ceased to exist after its
    // activation keeps no definition to compare with; any other source does.
    let definition = match mana_receipt_face(txn, receipt) {
        Ok(definition) => definition,
        Err(_) if txn.current(source).is_err() => return Ok(()),
        Err(e) => return Err(e),
    };
    let condition = definition
        .mana_abilities
        .get(evidence.index as usize)
        .and_then(|a| a.condition.as_ref())
        .ok_or("snapshot activation condition evidence invariant")?;
    txn.validate_activation_condition_check(player, source, Some(condition), Some(&evidence.check))
}

fn validate_mana_receipt_conditions(
    txn: &RulesTxn,
    receipts: &[ManaActivationReceipt],
) -> Result<(), String> {
    // CR 605.3a: one source can activate again in the same payment.
    // Each receipt proves its own source and ability, and each committed
    // cost occurrence belongs to exactly one receipt in the list.
    let mut paid_occurrences = BTreeMap::new();
    let mut ability_uses = BTreeSet::new();
    for (index, receipt) in receipts.iter().enumerate() {
        txn.validate_mana_condition_receipt(receipt.player, receipt.source.object, receipt)?;
        if receipt
            .ability_use
            .is_some_and(|key| !ability_uses.insert(key))
        {
            return Err("duplicate mana receipt ability use".into());
        }
        // CR 118.5: {0} is paid without an event.
        if receipt.cost_events.is_empty()
            && !txn
                .mana_receipt_printed_ability(receipt)
                .is_some_and(|ability| ability.costs.mana_only().is_some())
        {
            return Err("mana receipt without a paid cost event".into());
        }
        for event in &receipt.cost_events {
            if paid_occurrences
                .insert(&event.occurrence, index)
                .is_some_and(|previous| previous != index)
            {
                return Err("duplicate mana receipt cost event".into());
            }
        }
    }
    Ok(())
}

fn validate_mana_uses(txn: &RulesTxn) -> Result<(), String> {
    for k in &txn.state.rules.mana_ability_uses {
        if k.turn != txn.state.rules.turn.number
            || txn.current(k.source)?.zone != Zone::Battlefield
            || txn
                .face_definition(k.key)?
                .mana_abilities
                .get(k.index as usize)
                .and_then(ManaAbility::each_turn_limit)
                .is_none_or(|times| k.nth >= times)
        {
            return Err("mana ability use invariant".into());
        }
    }
    Ok(())
}

fn is_permanent_mana(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    Ok(!txn.printed_mana_abilities(object)?.is_empty()
        || !txn.granted_mana_abilities(object)?.is_empty())
}

fn active_mana_production<'a>(
    txn: &RulesTxn,
    player: PlayerId,
    source: Option<ObjectId>,
    production: &'a ManaProduction,
) -> Result<std::borrow::Cow<'a, ManaProduction>, String> {
    use mtg_contracts::{
        ManaReplacementCondition as Test,
        kir::{CondSite, check_cond},
    };
    use std::borrow::Cow;
    if let ManaProduction::EachColorAmong { set } = production {
        return crate::query::mana_among(
            txn.state
                .rules
                .objects
                .values()
                .map(|o| txn.object_facts(o)),
            player,
            set,
        )
        .map(Cow::Owned)
        .ok_or_else(|| "unreadable mana colors".into());
    }
    let ManaProduction::Instead {
        condition,
        original,
        replacement,
    } = production
    else {
        return Ok(Cow::Borrowed(production));
    };
    let replace = match condition {
        // An activation condition read with the producing permanent as its
        // source (CR 605.3a, 614.15).
        Test::Controlled { condition } => {
            check_cond(
                CondSite::Activation {
                    source: source.is_some(),
                },
                condition,
            )
            .map_err(|e| e.to_string())?;
            let ctx = CondCtx::Activation {
                player,
                source,
                spell: None,
            };
            txn.evaluate_condition(&ctx, condition)?
        }
        Test::LandPlayedThisTurn => {
            // CR 305.3: only the active player can play a land.
            let turn = &txn.state.rules.turn;
            txn.state.rules.active == Some(player) && turn.lands_played > 0
        }
    };
    Ok(Cow::Borrowed(if replace { replacement } else { original }))
}

fn mana_colors(
    txn: &RulesTxn,
    player: PlayerId,
    production: &ManaProduction,
    source: Option<ObjectId>,
) -> Result<Vec<Color>, String> {
    Ok(
        match txn
            .active_mana_production(player, source, production)?
            .as_ref()
        {
            ManaProduction::Fixed { symbols } => symbols.clone(),
            ManaProduction::SourceChosenColor
            | ManaProduction::Choose {
                source_chosen: true,
                ..
            } => {
                return Err("unbound mana production".into());
            }
            ManaProduction::Instead { .. } => return Err("nested mana replacement".into()),
            ManaProduction::EventProducedType {} => {
                return Err("unbound event mana production".into());
            }
            production @ (ManaProduction::Repeated { symbols, count }
            | ManaProduction::Combination {
                colors: symbols,
                count,
            }) => {
                // CR 106.7: a chosen cost does not limit the hypothetical type.
                if production.counter_removal_colors().is_some()
                    || count.as_fixed().is_some()
                    || txn.immediate_mana_count(player, source, count)? > Quantity::zero()
                {
                    symbols.clone()
                } else {
                    vec![]
                }
            }
            ManaProduction::Bundles { options } => options.iter().flatten().copied().collect(),
            ManaProduction::AnyColor | ManaProduction::ChooseDevotion {} => {
                vec![Color::W, Color::U, Color::B, Color::R, Color::G]
            }
            ManaProduction::Choose { colors, .. } => colors.clone(),
            ManaProduction::LandsCouldProduce {
                controller,
                colors_only,
            } => txn
                .lands_could_produce(player, *controller, *colors_only)?
                .into_iter()
                .collect(),
            // CR 702.124c, 903.4: both designations contribute their
            // original color identities, independently of zone or control.
            ManaProduction::EachColorAmong { .. } => return Err("unresolved mana colors".into()),
            ManaProduction::CommanderColor => {
                crate::query::commander_colors(txn.state.rules.commanders.records.values(), player)
                    .unwrap_or_default()
                    .into_iter()
                    .collect()
            }
        },
    )
}

fn lands_could_produce(
    txn: &RulesTxn,
    player: PlayerId,
    controller: ManaLandController,
    colors_only: bool,
) -> Result<BTreeSet<Color>, String> {
    let table = txn.could_produce_table()?;
    let mut colors: BTreeSet<Color> = table
        .iter()
        .filter(|(land, _)| txn.names_land(player, controller, land.1))
        .flat_map(|(_, types)| types.iter().copied())
        .collect();
    if colors_only {
        colors.remove(&Color::C);
    }
    Ok(colors)
}

fn names_land(
    txn: &RulesTxn,
    player: PlayerId,
    controller: ManaLandController,
    land_controller: PlayerId,
) -> bool {
    match controller {
        ManaLandController::You => land_controller == player,
        ManaLandController::Opponents => land_controller != player && txn.is_live(land_controller),
    }
}

fn could_produce_table(
    txn: &RulesTxn,
) -> Result<BTreeMap<(ObjectId, PlayerId), BTreeSet<Color>>, String> {
    let mut table = BTreeMap::new();
    let mut reads = vec![];
    for o in txn.state.rules.objects.values() {
        if !o.present_on_battlefield() || !txn.characteristics(o.id)?.has_type(CardKind::Land) {
            continue;
        }
        let key = (o.id, o.controller);
        let mut types: BTreeSet<Color> = txn.intrinsic_mana_colors(o.id)?.into_iter().collect();
        // CR 106.7: granted abilities are abilities the land has.
        for (_, ability) in txn.current_mana_abilities(o.id)? {
            match &ability.production {
                ManaProduction::LandsCouldProduce {
                    controller,
                    colors_only,
                } => reads.push((key, *controller, *colors_only)),
                ManaProduction::ChooseDevotion {} => {
                    for color in txn.mana_colors(o.controller, &ability.production, Some(o.id))? {
                        if txn.devotion(o.controller, &[color])? > Quantity::zero() {
                            types.insert(color);
                        }
                    }
                }
                production => {
                    types.extend(txn.mana_colors(o.controller, production, Some(o.id))?)
                }
            }
        }
        table.insert(key, types);
    }
    loop {
        let mut changed = false;
        for &(key, controller, colors_only) in &reads {
            let mut found: BTreeSet<Color> = table
                .iter()
                .filter(|(land, _)| txn.names_land(key.1, controller, land.1))
                .flat_map(|(_, types)| types.iter().copied())
                .collect();
            if colors_only {
                found.remove(&Color::C);
            }
            let types = table.get_mut(&key).ok_or("missing could-produce land")?;
            let before = types.len();
            types.extend(found);
            changed |= types.len() != before;
        }
        if !changed {
            return Ok(table);
        }
    }
}

fn mana_continuation_charge(txn: &RulesTxn) -> Result<usize, String> {
    let levels = txn.state.rules.levels();
    levels
        .map(|(frame, frames)| level_mana_charge(frames, frame))
        .try_fold(0usize, |sum, charge| Ok(sum.saturating_add(charge?)))
}

fn level_mana_charge(frames: &[Frame], installed: &Frame) -> Result<usize, String> {
    let mut frame = installed;
    let mut charge = 0usize;
    loop {
        let activation = match frame {
            Frame::ManaSourceChoice { resume, .. } => {
                charge = charge.saturating_add(stored_history::payload_charge(frame));
                frame = saved(frames, *resume)?;
                continue;
            }
            Frame::ManaTrigger { mana } => {
                charge = charge.saturating_add(stored_history::payload_charge(frame));
                frame = saved(frames, mana.resume)?;
                continue;
            }
            Frame::ManaAbility { activation } => {
                charge = charge.saturating_add(stored_history::payload_charge(frame));
                activation
            }
            // Payment owns the resolution and its nested mana receipts.
            // kernel_charge already accounts for every saved Kernel task.
            Frame::ResolutionPayment { .. } => {
                return Ok(frames
                    .iter()
                    .filter(|parent| {
                        !matches!(parent, Frame::Kernel { .. } | Frame::SettleBatch { .. })
                    })
                    .fold(
                        stored_history::payload_charge(installed),
                        |charge, parent| {
                            charge.saturating_add(stored_history::payload_charge(parent))
                        },
                    ));
            }
            Frame::Mana { .. } | Frame::DeclarationPayment { .. } | Frame::SpecialAction { .. } => {
                charge = charge.saturating_add(stored_history::payload_charge(frame));
                break;
            }
            _ => break,
        };
        frame = saved(frames, activation.resume)?;
    }
    Ok(charge)
}

fn saved(frames: &[Frame], link: FrameLink) -> Result<&Frame, String> {
    (frames.get(link.0)).ok_or_else(|| "invalid saved frame link".into())
}

fn activation_settlement_frame<'a>(
    txn: &'a RulesTxn,
    frame: &'a Frame,
) -> Result<&'a Frame, String> {
    settling_frame(&txn.state.rules.frames, frame)
}

fn underlying_mana_frame<'a>(txn: &'a RulesTxn, frame: &'a Frame) -> Result<&'a Frame, String> {
    mana_root(&txn.state.rules.frames, frame)
}

fn settling_frame<'a>(frames: &'a [Frame], frame: &'a Frame) -> Result<&'a Frame, String> {
    let frame = if let Frame::LinkedReturn { group } = frame {
        // CR 610.3c: the return suspends payment but doesn't complete it.
        saved(frames, group.resume)?
    } else {
        frame
    };
    if let Frame::ReplacementOrder { order } = frame {
        let resume = saved(frames, order.resume)?;
        if matches!(resume, Frame::Payment { order: Some(_), .. })
            || matches!(resume, Frame::ManaAbility { activation } if activation.stage == ManaStage::Order)
        {
            return Ok(resume);
        }
    }
    Ok(frame)
}

/// The frame of `frames` that a mana ability's own frames, and the questions
/// its costs or the payment's own ask, resume.
pub(in crate::engine) fn mana_root<'a>(
    frames: &'a [Frame],
    frame: &'a Frame,
) -> Result<&'a Frame, String> {
    let mut f = frame;
    loop {
        f = match f {
            // CR 610.3c, 616.1: a return or a replacement to choose suspends
            // the payment beneath without completing it.
            Frame::LinkedReturn { group } => saved(frames, group.resume)?,
            Frame::ReplacementOrder { order } => saved(frames, order.resume)?,
            Frame::ManaAbility { activation } => saved(frames, activation.resume)?,
            Frame::ManaTrigger { mana } => saved(frames, mana.resume)?,
            Frame::ManaSourceChoice { resume, .. } => saved(frames, *resume)?,
            _ => break,
        };
    }
    Ok(f)
}

fn reserved_mana_source(txn: &RulesTxn, source: ObjectId) -> Result<bool, String> {
    for (frame, frames) in txn.state.rules.levels() {
        if reserves_mana_source(txn, frames, frame, source)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn reserves_mana_source(
    txn: &RulesTxn,
    frames: &[Frame],
    installed: &Frame,
    source: ObjectId,
) -> Result<bool, String> {
    let mut f = installed;
    if let Frame::ManaSourceChoice {
        source: selected,
        resume,
        ..
    } = f
    {
        if *selected == source {
            return Ok(true);
        }
        f = saved(frames, *resume)?;
    }
    // CR 605.3c: `validate_permanent_mana_costs` compares the abilities.
    while let Frame::ManaAbility { activation } = f {
        f = saved(frames, activation.resume)?;
    }
    // CR 601.2g–h, 602.2b: when the source must be exiled, the payment
    // budget checks each mana slot and chosen payer. A slot that sacrifices
    // another permanent can still leave the source untapped for {T}.
    if let Frame::Mana { cast } | Frame::SpendMana { cast } | Frame::Payment { cast, .. } = f
        && cast.origin == AnnouncementOrigin::Activated
        && let Ok(top) = txn.top()
        && top.source_id()? == source
        && txn.stack_cost_terms(top).is_some_and(|terms| {
            terms.has_source_object_cost(ChosenCostAction::Sacrifice)
                || (terms.taps_source()
                    && !terms.has_source_object_cost(ChosenCostAction::EXILE_FROM_BATTLEFIELD))
        })
    {
        return Ok(true);
    }
    Ok(false)
}

fn validate_permanent_mana_activation(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
) -> Result<(), String> {
    if txn.reserved_mana_source(source)? {
        return Err("reserved permanent mana source".into());
    }
    if txn.mana_ability_selection(source)? {
        return txn.mixed_mana_choices(player, source).map(|_| ());
    }
    txn.validate_permanent_mana_costs(player, source, txn.only_mana_slot(source)?)
}

fn only_mana_slot(txn: &RulesTxn, source: ObjectId) -> Result<ManaSlot, String> {
    Ok(txn
        .current_mana_abilities(source)?
        .first()
        .ok_or("unsupported permanent mana source")?
        .0)
}

fn mana_ability_selection(txn: &RulesTxn, source: ObjectId) -> Result<bool, String> {
    let current = txn.current_mana_abilities(source)?.len();
    if current == 0 {
        return Err("unsupported permanent mana source".into());
    }
    Ok(current > 1 || !txn.intrinsic_mana_colors(source)?.is_empty())
}
