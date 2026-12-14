use super::*;
use mtg_contracts::kir::PlayerAction;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn apply_move(
        &mut self,
        object: ObjectId,
        destination: Zone,
        arg2: (Option<(PlayerId, CardFace)>, bool),
        movement: MoveContext<'_>,
        modifiers: battlefield_entry::EntryModifiers,
    ) -> Result<Option<MoveOutcome>, String> {
        apply_move(self, object, destination, arg2, movement, modifiers)
    }

    #[inline]
    pub(super) fn destruction_is_prevented(
        &self,
        object: ObjectId,
        before: Option<&PreEventFacts>,
    ) -> Result<bool, String> {
        destruction_is_prevented(self, object, before)
    }

    #[inline]
    pub(crate) fn apply_occurrence(
        &mut self,
        proposed: &ProposedEvent,
    ) -> Result<EventFacts, String> {
        apply_occurrence(self, proposed)
    }

    // CR 611.3b, 613.1f, 702.12b, 704.3: simultaneous destruction
    // consumes the common prior layer-6 view. Ordered leaves capture fresh facts.
    // No new snapshot state: this authority is already in occurrence evidence.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(crate) fn apply_occurrence_with_prior(
        &mut self,
        proposed: &ProposedEvent,
        before: Option<&PreEventFacts>,
    ) -> Result<EventFacts, String> {
        apply_occurrence_with_prior(self, proposed, before)
    }

    /// CR 400.7, 701.23e: one occurrence, with each physical departure from a
    /// publicly known hand accounted once, around any nested leaves (a
    /// discard is a move).
    #[inline]
    pub(super) fn apply_prepared_occurrence(
        &mut self,
        proposed: &ProposedEvent,
        before: Option<&PreEventFacts>,
        authority: BatchAuthority<'_>,
    ) -> Result<EventFacts, String> {
        apply_prepared_occurrence(self, proposed, before, authority)
    }

    #[inline]
    pub(super) fn apply_occurrence_with_entry_state(
        &mut self,
        proposed: &ProposedEvent,
        before: Option<&PreEventFacts>,
        authority: BatchAuthority<'_>,
        movement: MoveContext<'_>,
    ) -> Result<EventFacts, String> {
        apply_occurrence_with_entry_state(self, proposed, before, authority, movement)
    }

    #[inline]
    pub(super) fn apply_occurrence_leaf(
        &mut self,
        proposed: &ProposedEvent,
        before: Option<&PreEventFacts>,
        authority: BatchAuthority<'_>,
        movement: MoveContext<'_>,
    ) -> Result<EventFacts, String> {
        apply_occurrence_leaf(self, proposed, before, authority, movement)
    }
}

fn apply_move(
    txn: &mut RulesTxn,
    object: ObjectId,
    destination: Zone,
    intent: (Option<(PlayerId, CardFace)>, bool),
    movement: MoveContext<'_>,
    modifiers: battlefield_entry::EntryModifiers,
) -> Result<Option<MoveOutcome>, String> {
    let object = &object;
    let o = txn.current(*object)?.clone();
    let owner = txn
        .state
        .rules
        .cards
        .get(&object.card)
        .ok_or("missing movement card")?
        .owner;
    let prior = movement.prior.unwrap_or(txn);
    let intended_exile = destination == Zone::Exile;
    let draft = (destination == Zone::Battlefield)
        .then(|| move_draft(prior, &o, owner, destination, intent, &modifiers))
        .transpose()?;
    let settlement =
        super::replacement::settle_move(prior, *object, destination, movement, draft.as_ref());
    let mut redirect = txn.defer_replacement(settlement)?;
    let mut destination = redirect
        .as_ref()
        .map_or(destination, |redirect| redirect.destination);
    let mut entering = if destination == Zone::Battlefield {
        draft.ok_or("battlefield entry has no move proposal")?
    } else {
        move_draft(
            movement.prior.unwrap_or(txn),
            &o,
            owner,
            destination,
            intent,
            &modifiers,
        )?
    };
    let mut copied = None;
    let mut attacking = None;
    if destination == Zone::Battlefield {
        let entered = movement
            .prior
            .unwrap_or(txn)
            .enter_as_copy(*object, &mut entering, None);
        match txn.defer_replacement(entered)? {
            battlefield_entry::EntryCopy::Entered(additions) => copied = additions,
            // CR 303.4g: from the stack it goes to its owner's graveyard;
            // from any other zone it stays where it is.
            battlefield_entry::EntryCopy::Hostless if o.zone == Zone::Stack => {
                let graveyard = Zone::Graveyard { owner };
                let prior = movement.prior.unwrap_or(txn);
                let settlement =
                    super::replacement::settle_move(prior, *object, graveyard, movement, None);
                redirect = txn.defer_replacement(settlement)?;
                destination = redirect.as_ref().map_or(graveyard, |r| r.destination);
                if destination == Zone::Battlefield {
                    return Err("hostless Aura redirected to the battlefield".into());
                }
                let prior = movement.prior.unwrap_or(txn);
                entering = move_draft(prior, &o, owner, destination, intent, &modifiers)?;
            }
            battlefield_entry::EntryCopy::Hostless => return Ok(None),
        }
    }
    let destination = &destination;
    let successor = entering.id;
    let face_down_entry = entering.face_down.is_some();
    if intent.1 && (*destination != Zone::Stack || successor.face != CardFace::Front) {
        return Err("face-down cast outside the stack".into());
    }
    // CR 304.4, 307.4, 712.11b: an instant or sorcery cannot enter, unless
    // face down as a creature (CR 701.40a).
    if *destination == Zone::Battlefield
        && !face_down_entry
        && matches!(
            txn.card_definition(object.card)?
                .face(successor.face)
                .ok_or("card has no selected face")?
                .characteristics
                .kind,
            CardKind::Instant | CardKind::Sorcery
        )
    {
        return Err("an instant or sorcery cannot enter the battlefield".into());
    }
    // CR 111.8: once a token has left the battlefield it cannot move again.
    if txn
        .state
        .rules
        .tokens
        .get(&object.card)
        .is_some_and(|t| t.is_token(&o))
        && o.zone != Zone::Battlefield
    {
        return Err("token cannot move again after leaving battlefield".into());
    }
    txn.retain_source_lki(*object)?;
    if o.zone == Zone::Battlefield && o.phased_out.is_some() {
        txn.strand_indirect_members(*object);
    }
    if let Zone::Hand { owner: p }
    | Zone::Graveyard { owner: p }
    | Zone::Library { owner: p }
    | Zone::Command { owner: p } = destination
        && *p != owner
    {
        return Err("zone owner invariant".into());
    }
    if txn
        .state
        .rules
        .match_state
        .as_ref()
        .is_some_and(|m| m.setup.is_none())
        && o.zone == (Zone::Library { owner })
        && *destination == (Zone::Hand { owner })
    {
        let oracle_id = txn.state.rules.cards[&object.card].oracle_id.clone();
        txn.remember_draw(owner, oracle_id);
    }
    txn.rules_mut()
        .mana_ability_uses
        .retain(|k| k.source != *object);
    txn.rules_mut()
        .activation_uses
        .retain(|k| k.source != *object);
    txn.rules_mut()
        .commander_returns
        .retain(|id| id.card != object.card);
    if txn.state.rules.commanders.history(object.card).is_some()
        && matches!(destination, Zone::Graveyard { .. } | Zone::Exile)
    {
        txn.rules_mut().commander_returns.insert(successor);
    }
    // CR 716.3d: the permission belongs to the applied Adventure rule
    // and to this actual exile incarnation.
    if *destination == Zone::Exile
        && redirect.as_ref().is_some_and(|change| {
            change
                .applied
                .iter()
                .any(|key| matches!(key, MoveReplacementKey::Adventure { .. }))
        })
    {
        entering.exile_permission = Some(ExilePermission {
            player: o.controller,
            designation: ExileDesignation::Adventure,
            action: mtg_contracts::kir::PlayAction::Play,
            after_turn: None,
        });
    }
    let mut exile_counters = BTreeMap::<mtg_contracts::kir::CounterKind, Quantity>::new();
    if intended_exile && *destination == Zone::Exile {
        for (kind, count) in modifiers.counters {
            exile_counters.entry(kind.clone()).or_default().add(count);
        }
    }
    // CR 406.3: the one entry of a card exiled face down; only the players
    // its instruction allows may look at it (CR 702.75a's inspector).
    // CR 702.143a: a foretold card is face down; its owner may look at it
    // and cast it on a later turn by its designation. CR 702.62a: a
    // suspended card is exiled face up with its counters.
    let mut face_down = modifiers.exiled_face_down;
    if let Some(player) = movement.hand_exile
        && *destination == Zone::Exile
        && o.zone == (Zone::Hand { owner: player })
        && let Some(action) = txn.physical_definition(object.card)?.hand_exile.clone()
    {
        match action.exiled {
            HandExiled::Foretold { .. } => {
                face_down = Some(FaceDownExile::seen_by(player));
                entering.exile_permission = Some(ExilePermission {
                    player,
                    designation: ExileDesignation::Foretold,
                    action: mtg_contracts::kir::PlayAction::Cast,
                    after_turn: Some(txn.state.rules.turn.number),
                });
            }
            HandExiled::WithCounters { counter, amount } => {
                exile_counters
                    .entry(counter)
                    .or_default()
                    .add(&Quantity::from(i64::from(amount)));
            }
        }
    }
    if *destination == Zone::Exile {
        entering.exiled_face_down = face_down;
    }
    // CR 400.7, 613.7d/m: only the final destination earns a time.
    // The new nonbattlefield object already has its owner's APNAP rank.
    if matches!(destination, Zone::Graveyard { .. })
        && ability_layers::graveyard_grantor(txn.physical_definition(object.card)?)
    {
        let boundary = movement.member_time.or_else(|| {
            movement
                .prior
                .map(|prior| prior.state.rules.timestamps.next())
        });
        entering.keyword_timestamp = Some(timestamps::allocate_shared(txn, boundary)?);
    }
    if *destination == Zone::Exile && !exile_counters.is_empty() {
        let timestamp = txn.allocate_timestamp(movement.prior)?;
        let placements = battlefield_entry::place_entry_counters(
            movement.prior.unwrap_or(txn),
            *object,
            &mut entering,
            None,
            exile_counters,
            &BTreeMap::new(),
            timestamp,
        );
        for placed in txn.defer_replacement(placements)? {
            txn.record_quantity(placed);
        }
    }
    if *destination == Zone::Battlefield {
        let timestamp = txn.allocate_timestamp(movement.prior)?;
        if entering.battlefield_entry_timestamp != Some(timestamp) {
            return Err("move proposal timestamp differs from settlement".into());
        }
        let prior = movement.prior.unwrap_or(txn);
        let replacements =
            prior.apply_entry_replacements(*object, &mut entering, &modifiers, None, copied);
        for placed in txn.defer_replacement(replacements)? {
            txn.record_quantity(placed);
        }
        // CR 508.4: what it attacks is chosen as it enters, from the settled
        // entrant.
        if let Some(attack) = modifiers.attacking {
            let prior = movement.prior.unwrap_or(txn);
            let settled = prior.settle_entry_attack(&entering, None, attack);
            attacking = txn.defer_replacement(settled)?;
        }
    }
    txn.remove_from_combat(*object);
    txn.remove_object_bound_effects(*object);
    txn.remove_graveyard_member(*object, o.zone)?;
    for library in txn.rules_mut().libraries.values_mut() {
        library.retain(|c| *c != object.card);
    }
    if let Zone::Library { owner } = destination {
        txn.rules_mut()
            .libraries
            .entry(*owner)
            .or_default()
            .push(object.card);
    }
    txn.rules_mut().objects.insert(object.card, entering);
    if let Some(defender) = attacking {
        txn.enter_attacking(successor, defender);
    }
    if o.zone == Zone::Stack && *destination == Zone::Battlefield {
        txn.carry_spell_changes(*object, successor)?;
    }
    // CR 708.9: a face-down permanent or spell leaving for any zone other
    // than the battlefield is revealed to all players as it moves. Public
    // zones show it; a hand or library keeps that public knowledge.
    if o.face_down.is_some() && !face_down_entry {
        if *destination != Zone::Battlefield {
            publish::table_events::push_reveal(
                txn,
                kir::Shown::All,
                owner,
                o.zone,
                &[*object],
                None,
            )?;
        }
        match *destination {
            Zone::Hand { owner } => txn.remember_revealed_hand(owner, &[successor])?,
            Zone::Library { .. } => txn.remember_revealed_library_top(successor),
            _ => {}
        }
    } else if matches!(destination, Zone::Library { .. })
        && !matches!(o.zone, Zone::Hand { .. } | Zone::Library { .. })
        && o.exiled_face_down.is_none()
        && !txn.state.rules.tokens.contains_key(&object.card)
    {
        // CR 400.2: a card seen in a public zone stays known where it lands;
        // a token or copy ceases there (CR 704.5d-e) and is never remembered.
        txn.remember_revealed_library_top(successor);
    }
    Ok(Some(MoveOutcome {
        previous: *object,
        successor,
        from: o.zone,
        destination: *destination,
        redirect,
    }))
}

fn move_draft(
    prior: &RulesTxn,
    previous: &Object,
    owner: PlayerId,
    destination: Zone,
    (intended, face_down_cast): (Option<(PlayerId, CardFace)>, bool),
    modifiers: &battlefield_entry::EntryModifiers,
) -> Result<Object, String> {
    // CR 712.6a,e, 712.8–11: use the chosen face on cast or land play,
    // retain it on spell resolution, and otherwise use the front.
    let face = match destination {
        Zone::Battlefield if previous.zone == Zone::Stack => previous.id.face,
        Zone::Battlefield | Zone::Stack => intended.map_or(CardFace::Front, |(_, face)| face),
        _ => CardFace::Front,
    };
    // CR 702.37c, 708.3–4, 708.9: only a face-down cast, a face-down
    // permanent spell resolving or a manifest (CR 701.40a) enters face down.
    let face_down = match destination {
        Zone::Stack => face_down_cast.then_some(FaceDown::Cast),
        Zone::Battlefield if previous.zone == Zone::Stack => previous.face_down,
        Zone::Battlefield => modifiers.manifested.then_some(FaceDown::Manifested),
        _ => None,
    };
    // CR 400.7: both preview and commit use the same successor incarnation.
    let successor = ObjectId {
        face,
        incarnation: previous
            .id
            .incarnation
            .checked_add(1)
            .ok_or("incarnation resource limit")?,
        ..previous.id
    };
    let controller = match destination {
        Zone::Battlefield => intended.map_or(previous.controller, |(player, _)| player),
        Zone::Stack => intended.map_or(owner, |(player, _)| player),
        _ => owner,
    };
    let mut draft = prior.new_zone_object(
        successor,
        controller,
        destination,
        face_down,
        (destination == Zone::Battlefield).then(|| prior.state.rules.timestamps.next()),
        modifiers,
    );
    // CR 702.109a: an alternative cost can grant haste before entry
    // characteristics are read.
    if destination == Zone::Battlefield
        && let Some(spell) = modifiers.resolving_spell
    {
        draft.entry_haste = prior
            .paid_permanent_completion(prior.entry(spell)?)?
            .is_some_and(|completion| completion.grant_haste);
    }
    Ok(draft)
}

fn destruction_is_prevented(
    txn: &RulesTxn,
    object: ObjectId,
    before: Option<&PreEventFacts>,
) -> Result<bool, String> {
    let Some(before) = before else {
        return txn.has_keyword(object, KeywordAbility::Indestructible);
    };
    // The leaf's facts are produced against its pre-event fork, not supplied
    // by a caller. Captured characteristics may include layer-4 effects.
    // Missing facts never mean an unprotected target. Restore verifies the
    // complete prior payload (including keywords) through boundary replay.
    let [fact] = before.objects.as_slice() else {
        return Err("missing or ambiguous destruction prior object".into());
    };
    let current = txn.current(object)?;
    txn.validate_fact_identity(fact)?;
    if fact.object != object
        || fact.zone != Zone::Battlefield
        || current.zone != fact.zone
        || fact.owner != txn.state.rules.cards[&object.card].owner
        || fact.controller != current.controller
    {
        return Err("mismatched destruction prior object".into());
    }
    Ok(fact.keywords.contains(&KeywordAbility::Indestructible))
}

fn apply_occurrence(txn: &mut RulesTxn, proposed: &ProposedEvent) -> Result<EventFacts, String> {
    txn.apply_occurrence_with_prior(proposed, None)
}

fn apply_occurrence_with_prior(
    txn: &mut RulesTxn,
    proposed: &ProposedEvent,
    before: Option<&PreEventFacts>,
) -> Result<EventFacts, String> {
    txn.apply_prepared_occurrence(proposed, before, BatchAuthority::Ordinary)
}

fn apply_prepared_occurrence(
    txn: &mut RulesTxn,
    proposed: &ProposedEvent,
    before: Option<&PreEventFacts>,
    authority: BatchAuthority<'_>,
) -> Result<EventFacts, String> {
    txn.apply_occurrence_with_entry_state(proposed, before, authority, MoveContext::default())
}

fn apply_occurrence_with_entry_state(
    txn: &mut RulesTxn,
    proposed: &ProposedEvent,
    before: Option<&PreEventFacts>,
    authority: BatchAuthority<'_>,
    movement: MoveContext<'_>,
) -> Result<EventFacts, String> {
    let known_hand = txn.known_hand_cards();
    let actual = txn.apply_occurrence_leaf(proposed, before, authority, movement)?;
    txn.forget_departed_hand_cards(known_hand)?;
    Ok(actual)
}

fn apply_occurrence_leaf(
    _txn: &mut RulesTxn,
    proposed: &ProposedEvent,
    before: Option<&PreEventFacts>,
    authority: BatchAuthority<'_>,
    movement: MoveContext<'_>,
) -> Result<EventFacts, String> {
    let entry_state = movement.prior;
    let regeneration = match authority {
        BatchAuthority::Settlement(batch_settlement::SettlementAuthority::Regeneration(
            permission,
        )) => Some(permission),
        _ => None,
    };
    if regeneration::creates_shield(proposed)
        && !matches!(authority, BatchAuthority::CreateRegenerationShield)
    {
        return Err("regeneration shield requires authenticated creation".into());
    }

    if matches!(authority, BatchAuthority::TransferCounters) {
        let Frame::CounterPlacement { transaction } = &_txn.state.rules.frame else {
            return Err("transfer outside placement".into());
        };
        let transfer = transaction.transfer.as_ref().ok_or("missing transfer")?;
        let Some((_, [index])) = movement.occurrence else {
            return Err("invalid transfer leaf".into());
        };
        if transfer.leaves().get(*index as usize) != Some(proposed) {
            return Err("unbound transfer leaf".into());
        }
    }
    let actual = match proposed {
        ProposedEvent::DesignateObject {
            object,
            designation,
            controller,
        } => {
            use mtg_contracts::kir::ObjectDesignation;
            if !matches!(authority, BatchAuthority::DesignateObjects)
                || !_txn.current(*object)?.present_on_battlefield()
            {
                return Err("designation without a bound permanent".into());
            }
            if *designation == ObjectDesignation::RingBearer {
                if _txn.current(*object)?.controller != *controller {
                    return Err("selection no longer controlled".into());
                }
                // CR 701.54a: even a phased-out former bearer is superseded.
                for permanent in _txn.rules_mut().objects.values_mut() {
                    if permanent.controller == *controller {
                        permanent.designations.ring_bearer = false;
                    }
                }
            }
            let marks = &mut _txn
                .rules_mut()
                .objects
                .get_mut(&object.card)
                .ok_or("missing designation object")?
                .designations;
            match designation {
                ObjectDesignation::RingBearer => marks.ring_bearer = true,
                ObjectDesignation::Monstrous if !marks.monstrous => marks.monstrous = true,
                ObjectDesignation::Goaded
                    if let Err(i) = marks.goaders.binary_search(controller) =>
                {
                    marks.goaders.insert(i, *controller)
                }
                _ => return Err("repeated designation transition".into()),
            }
            EventFacts {
                object: Some(*object),
                ..Default::default()
            }
        }
        ProposedEvent::CompleteAction { completion } => {
            let Frame::Kernel { task } = &_txn.state.rules.frame else {
                return Err("keyword action outside kernel".into());
            };
            if task.completion(_txn)? != **completion {
                return Err("unbound keyword action completion".into());
            }
            let action = match completion.as_ref() {
                CompletedAction::Object { binding, .. } => binding.action,
                CompletedAction::Player { player, action, .. } => {
                    // CR 701.54d: count the instruction, even without a creature.
                    if *action == mtg_contracts::kir::KeywordAction::Tempt {
                        _txn.rules_mut().players[usize::from(player.0)]
                            .temptations
                            .add(&Quantity::from(1));
                    }
                    *action
                }
            };
            EventFacts {
                player: Some(completion.player()),
                keyword_action: Some(action),
                completion: Some(completion.clone()),
                ..Default::default()
            }
        }
        ProposedEvent::Mill {
            player,
            count,
            cards,
        } => _txn.apply_mill(*player, count, cards, movement)?,

        ProposedEvent::PlaceInLibrary {
            owner,
            cards,
            end,
            random,
        } => _txn.apply_library_placement(*owner, cards, *end, *random)?,
        ProposedEvent::PartitionLibraryTop {
            player,
            looked,
            top,
            selected,
            destination,
        } => {
            _txn.apply_library_partition(*player, looked, top, selected, *destination, movement)?
        }
        ProposedEvent::ShuffleLibrary { player } => _txn.apply_library_shuffle(*player, None)?,
        ProposedEvent::ShuffleLibraryToTop { player, found } => {
            _txn.apply_library_shuffle(*player, *found)?
        }
        ProposedEvent::RevealFound {
            player,
            objects,
            source,
        } => _txn.apply_found_reveal(*player, objects, *source)?,
        ProposedEvent::Attach { object, target } => {
            let prior = entry_state.unwrap_or(_txn);
            let current = prior.current(*object)?;
            let target_valid = match target {
                Some(t) => {
                    *t != *object
                        && prior.current(*t).is_ok_and(|o| {
                            o.present_on_battlefield() && prior.is_live(o.controller)
                        })
                        && prior.attachment_legal(*object, *t)?
                        && !prior.protected_from(*t, prior.color_layer(*object)?.as_ref())?
                }
                None => true,
            };
            // CR 704.5p: anything attached may become unattached; only an
            // Aura or Equipment attaches.
            if !current.present_on_battlefield()
                || !prior.is_live(current.controller)
                || (target.is_some()
                    && !prior
                        .structural_characteristics(*object)?
                        .subtypes
                        .iter()
                        .any(|s| s == "Equipment" || s == "Aura"))
                || !target_valid
            {
                return Err("invalid attachment event".into());
            }
            let previous = current.attached_to;
            let target = target.map(AttachmentHost::Object);
            let rank = prior.apnap_rank(current.controller);
            let allocation = if previous != target && target.is_some() {
                Some(_txn.allocate_timestamp(movement.prior)?)
            } else {
                None
            };
            let o = _txn
                .rules_mut()
                .objects
                .get_mut(&object.card)
                .ok_or("missing attachment")?;
            if previous != target {
                o.attached_to = target;
                o.attachment_timestamp = allocation;
                if let Some(timestamp) = allocation {
                    o.keyword_timestamp = Some(timestamp);
                    o.keyword_rank = rank;
                }
            }
            EventFacts {
                object: Some(*object),
                attachment: Some(AttachmentChange {
                    previous,
                    target,
                    timestamp: None,
                }),
                ..Default::default()
            }
        }
        ProposedEvent::DestroyPermanent { object } => {
            if !_txn
                .current(*object)
                .is_ok_and(|o| o.present_on_battlefield())
            {
                return Err("invalid destroy permanent event".into());
            }
            // CR 702.12b, 701.8b, 614.17c: a forbidden destruction
            // never reaches Move or its death-to-exile replacement.
            if _txn.destruction_is_prevented(*object, before)? {
                return Ok(EventFacts {
                    object: Some(*object),
                    replacement: None,
                    prevented: true,
                    ..Default::default()
                });
            }
            let replacement = _txn.destroy_replacement(*object, regeneration, before);
            match _txn.defer_replacement(replacement)? {
                Some(EffectKey::Resolved { id }) => return _txn.apply_regeneration(*object, id),
                // CR 122.1c: remove a shield counter instead.
                Some(EffectKey::ShieldCounter { .. }) => {
                    _txn.rules_mut()
                        .objects
                        .get_mut(&object.card)
                        .ok_or("missing shielded object")?
                        .remove_counters(
                            &mtg_contracts::kir::CounterKind::Shield,
                            &Quantity::from(1),
                        );
                    return Ok(EventFacts {
                        object: Some(*object),
                        prevented: true,
                        ..Default::default()
                    });
                }
                Some(_) => return Err("destruction replaced by a foreign effect".into()),
                None => {}
            }
            _txn.apply_occurrence_leaf(
                &ProposedEvent::Move {
                    object: *object,
                    destination: Zone::Graveyard {
                        owner: _txn.state.rules.cards[&object.card].owner,
                    },
                },
                before,
                authority,
                movement,
            )?
        }
        ProposedEvent::RemovePlayerCounters {
            player,
            counter,
            amount,
        } => {
            if !matches!(
                authority,
                BatchAuthority::BoundPayment(_) | BatchAuthority::ScalarPayment
            ) || !_txn.can_pay_counters(*player, *counter, amount)
            {
                return Err("unpayable player counter cost".into());
            }
            _txn.rules_mut().players[player.0 as usize]
                .energy_counters
                .subtract(amount);
            EventFacts::default()
        }
        ProposedEvent::GivePlayerCounters {
            player,
            poison,
            energy,
        } => {
            if !matches!(authority, BatchAuthority::PlaceCounters) {
                return Err("counter placement requires complete batch authority".into());
            }
            _txn.settle_player_counter_placement(*player, poison, energy)?;
            EventFacts::default()
        }
        ProposedEvent::PutCounters { object, counters } => {
            if !matches!(
                authority,
                BatchAuthority::TransferCounters
                    | BatchAuthority::PlaceCounters
                    | BatchAuthority::PlaceMainPhaseLore
            ) {
                return Err("counter placement requires complete batch authority".into());
            }
            let effect = matches!(
                authority,
                BatchAuthority::PlaceCounters | BatchAuthority::TransferCounters
            );
            _txn.place_counters(*object, counters, effect, entry_state)?;
            let placement_action = match &_txn.state.rules.frame {
                Frame::CounterPlacement { transaction } => transaction.action.clone(),
                _ => None,
            };
            EventFacts {
                placement_action,
                ..Default::default()
            }
        }
        ProposedEvent::PayCounterCost { object, cost } => {
            if !matches!(authority, BatchAuthority::BoundPayment(_)) {
                return Err("counter cost requires payment authority".into());
            }
            _txn.current(*object)?;
            match cost {
                CounterCost::Place { counters } => {
                    _txn.place_counters(
                        *object,
                        std::slice::from_ref(counters),
                        false,
                        entry_state,
                    )?;
                }
                CounterCost::Remove { counters } => {
                    _txn.rules_mut()
                        .objects
                        .get_mut(&object.card)
                        .ok_or("missing source")?
                        .pay_counters(&counters.counter, &counters.amount)?;
                }
                CounterCost::Loyalty { change } => {
                    _txn.pay_loyalty_counters(*object, change)?;
                    _txn.stamp_loyalty_use(*object)?;
                }
            }
            EventFacts::default()
        }
        ProposedEvent::RemoveCounters { object, counters } => {
            // CR 122.3, 704.5q: the SBA can remove only the matching
            // positive and negative P/T counters, in one occurrence.
            if !matches!(
                authority,
                BatchAuthority::RemoveCounters | BatchAuthority::TransferCounters
            ) && RulesTxn::annihilation(_txn.current(*object)?).as_ref() != Some(proposed)
            {
                return Err("invalid counter removal".into());
            }
            let row = _txn
                .rules_mut()
                .objects
                .get_mut(&object.card)
                .ok_or("missing counter removal recipient")?;
            for counter in counters {
                row.remove_counters(&counter.counter, &counter.amount);
            }
            EventFacts::default()
        }
        ProposedEvent::CreateTokens {
            controller,
            source,
            count,
            spec,
            tapped,
            attacking,
        } => _txn.apply_token_creation(
            *controller,
            *source,
            *count,
            spec,
            (*tapped, *attacking),
            entry_state,
        )?,
        event @ (ProposedEvent::CeaseToken { object } | ProposedEvent::CeaseCopy { object }) => {
            _txn.apply_token_cessation(*object, event)?
        }
        ProposedEvent::Setup { action } => {
            let setup = _txn.apply_setup_action(action)?;
            // CR 103.6a, 603.6a: a card begun on the battlefield enters it,
            // so its move is published like any other entry and abilities
            // trigger on it; they wait for the first priority (CR 603.3b).
            let movement = match (action, &setup) {
                (
                    SetupAction::OpeningAction {
                        object: Some(_), ..
                    },
                    SetupOutcome::Moved { moves, .. },
                ) => moves.first().cloned(),
                _ => None,
            };
            EventFacts {
                setup: Some(setup),
                movement,
                ..Default::default()
            }
        }
        ProposedEvent::Damage { group } => {
            if !matches!(
                authority,
                BatchAuthority::Settlement(batch_settlement::SettlementAuthority::Damage(_))
            ) {
                return Err("damage requires checked settlement authority".into());
            }
            _txn.write_damage(group, before.ok_or("missing damage before-state")?)?
        }
        event @ (ProposedEvent::CreateEffect { .. } | ProposedEvent::CleanupEffects) => {
            _txn.apply_effect_event(event, entry_state)?
        }
        ProposedEvent::GainLife { player, amount } | ProposedEvent::LoseLife { player, amount } => {
            if !_txn.is_live(*player) || *amount <= Quantity::zero() {
                return Err("invalid life change".into());
            }
            let change = if matches!(proposed, ProposedEvent::GainLife { .. }) {
                let application = entry_state
                    .unwrap_or(_txn)
                    .replace_life_gain(*player, None, amount);
                let application = _txn.defer_replacement(application)?;
                _txn.apply_life_gain(application)?
            } else if entry_state
                .unwrap_or(_txn)
                .player_restricted(*player, PlayerAction::LoseLife)?
            {
                // CR 119.8: a player who can't lose life keeps their total.
                let life = _txn.state.rules.players[player.0 as usize].life.clone();
                LifeChange {
                    player: *player,
                    previous: life.clone(),
                    current: life,
                    source: None,
                }
            } else {
                let (previous, current) =
                    _txn.rules_mut().players[player.0 as usize].lose_life(amount);
                LifeChange {
                    player: *player,
                    previous,
                    current,
                    source: None,
                }
            };
            EventFacts {
                life: Some(change),
                ..Default::default()
            }
        }
        ProposedEvent::CounterStackObject { target, .. } => {
            if !matches!(authority, BatchAuthority::CounterStackObject) {
                return Err("counter requires authenticated resolution".into());
            }
            let index = _txn
                .state
                .rules
                .stack
                .iter()
                .position(|entry| entry.id == *target)
                .ok_or("missing counter target")?;
            let entry = &_txn.state.rules.stack[index];
            if !_txn.stack_entry_complete(entry) {
                return Err("counter target is incomplete".into());
            }
            if _txn.spell_cannot_be_countered(entry)? {
                return Ok(EventFacts {
                    stack: Some(StackChange {
                        target: *target,
                        spell: false,
                        source: None,
                    }),
                    prevented: true,
                    ..Default::default()
                });
            }
            let spell = entry.kind.is_spell();
            let source = entry.source;
            let movement = if spell {
                let source = entry.source_id()?;
                let owner = _txn
                    .state
                    .rules
                    .cards
                    .get(&source.card)
                    .ok_or("missing countered spell physical card")?
                    .owner;
                let destination = Zone::Graveyard { owner };
                let EventFacts {
                    movement: Some(movement),
                    ..
                } = _txn.apply_occurrence_leaf(
                    &ProposedEvent::Move {
                        object: source,
                        destination,
                    },
                    before,
                    authority,
                    movement,
                )?
                else {
                    return Err("missing countered spell movement".into());
                };
                Some(movement)
            } else {
                None
            };
            // CR 608.2m: if the counter names the resolving spell,
            // its instruction still owns the detached invocation.
            _txn.unstack(index)?;
            EventFacts {
                movement,
                stack: Some(StackChange {
                    target: *target,
                    source,
                    spell,
                }),
                ..Default::default()
            }
        }
        ProposedEvent::PayManaSelected {
            player,
            cost,
            spending,
            restricted,
        } => {
            if !_txn.is_live(*player) || cost.generic.is_negative() {
                return Err("invalid payment cost or player".into());
            }
            let payer = &_txn.state.rules.players[player.0 as usize];
            let mut total = spending.clone();
            for unit in restricted {
                total.entry(unit.color).or_default().add(&unit.amount);
            }
            mtg_view::validate_selected_mana_cost(cost, &total)?;
            let remaining = mtg_view::subtract_selected_mana(payer.mana.clone(), spending)?;
            let buckets =
                mtg_view::subtract_restricted_mana(payer.restricted_mana.clone(), restricted)?;
            let payer = &mut _txn.rules_mut().players[player.0 as usize];
            payer.mana = remaining;
            payer.restricted_mana = buckets;
            // CR 106.4: unmarked units are spent first; the kept units this
            // spent are the mark's drop, which a mana reversal restores.
            payer.clamp_kept_mana();
            EventFacts {
                player: Some(*player),
                mana: Some(ManaChange {
                    cost: Some(cost.clone()),
                    spending: spending.clone(),
                    restricted: restricted.clone(),
                    ..Default::default()
                }),
                ..Default::default()
            }
        }
        ProposedEvent::Sacrifice { object, player } => {
            if !entry_state.unwrap_or(_txn).is_live(*player)
                || !_txn.current(*object)?.present_on_battlefield()
                || _txn.current(*object)?.controller != *player
            {
                return Err("invalid sacrifice event".into());
            }
            #[cfg(feature = "testkit")]
            if matches!(authority, BatchAuthority::BoundPayment(_))
                && crate::testkit::sacrifice_replacement_subject(*object)
            {
                let result = _txn.replace_quantity(
                    replacement::QuantityMember::Counters {
                        holder: *object,
                        controller: Some(*player),
                        creature: true,
                        counter: &mtg_contracts::kir::CounterKind::PlusOnePlusOne,
                        shown: Some(*object),
                        damage_source: None,
                    },
                    &1.into(),
                    true,
                );
                _txn.defer_replacement(result)?;
            }
            let owner = _txn
                .state
                .rules
                .cards
                .get(&object.card)
                .ok_or("missing sacrificed card")?
                .owner;
            let EventFacts {
                movement: Some(movement),
                ..
            } = _txn.apply_occurrence_leaf(
                &ProposedEvent::Move {
                    object: *object,
                    destination: Zone::Graveyard { owner },
                },
                before,
                authority,
                movement,
            )?
            else {
                return Err("missing sacrifice movement".into());
            };
            EventFacts {
                movements: vec![movement],
                action: Some(ZoneAction::Sacrifice { player: *player }),
                ..Default::default()
            }
        }
        ProposedEvent::DiscardCard { object, player } => {
            if !_txn.is_live(*player)
                || _txn.current(*object)?.zone != (Zone::Hand { owner: *player })
            {
                return Err("invalid discard event".into());
            }
            let EventFacts {
                movement: Some(movement),
                ..
            } = _txn.apply_occurrence_leaf(
                &ProposedEvent::Move {
                    object: *object,
                    destination: Zone::Graveyard { owner: *player },
                },
                before,
                authority,
                MoveContext {
                    discard: true,
                    ..movement
                },
            )?
            else {
                return Err("missing discard movement".into());
            };
            EventFacts {
                movements: vec![movement],
                action: Some(ZoneAction::Discard {
                    player: *player,
                    cycled: false,
                }),
                ..Default::default()
            }
        }

        ProposedEvent::PutOnTopOwnerLibrary { object } => {
            let owner = _txn
                .state
                .rules
                .cards
                .get(&object.card)
                .ok_or("missing top-library card")?
                .owner;
            let previous_top = _txn
                .state
                .rules
                .libraries
                .get(&owner)
                .and_then(|cards| cards.first())
                .copied();
            let EventFacts {
                movement: Some(movement),
                ..
            } = _txn.apply_occurrence_leaf(
                &ProposedEvent::Move {
                    object: *object,
                    destination: Zone::Library { owner },
                },
                before,
                authority,
                movement,
            )?
            else {
                return Err("top-library movement invariant".into());
            };
            // CR 614.1a: a replacement (unearth's exile) can divert the
            // move; only a card that reached the library goes on top.
            if movement.destination == (Zone::Library { owner }) {
                let cards = _txn
                    .rules_mut()
                    .libraries
                    .get_mut(&owner)
                    .ok_or("missing owner library")?;
                cards.retain(|card| *card != object.card);
                cards.insert(0, object.card);
            }
            EventFacts {
                movement: Some(movement),
                library: Some(LibraryChange {
                    previous_top,
                    ..Default::default()
                }),
                ..Default::default()
            }
        }
        ProposedEvent::Lose { player, reason } => {
            // CR 104.3: the wave left out every player who can't lose.
            if !_txn.is_live(*player)
                || _txn.player_restricted(*player, PlayerAction::LoseGame)?
                || match reason {
                    // The singleton instruction and target were checked at the
                    // batch boundary before any occurrence could change state.
                    PlayerLossReason::Life => {
                        _txn.state.rules.players[player.0 as usize].life > Quantity::zero()
                    }
                    PlayerLossReason::CommanderDamage => !_txn
                        .state
                        .rules
                        .commanders
                        .combat_loss_candidates()
                        .contains(player),
                    PlayerLossReason::Poison => {
                        _txn.state.rules.players[player.0 as usize].poison_counters
                            < Quantity::from(10)
                    }
                    PlayerLossReason::FailedDraw => {
                        !_txn.state.rules.players[player.0 as usize].failed_draw
                    }
                    // The batch boundary admits it only from an instruction.
                    PlayerLossReason::Effect => false,
                }
            {
                return Err("invalid state-based player loss".into());
            }
            _txn.rules_mut().losing_players.push(*player);
            EventFacts {
                player: Some(*player),
                loss: Some(*reason),
                ..Default::default()
            }
        }
        ProposedEvent::DeclareAttackers { attacks } => {
            _txn.confirm_attack_declaration(attacks)?;
            _txn.rules_mut().combat_declared = !attacks.is_empty();
            let mut defenders: Vec<_> = attacks
                .iter()
                .filter_map(|(_, defender, planeswalker)| {
                    planeswalker.is_none().then_some(*defender)
                })
                .collect();
            defenders.sort();
            defenders.dedup();
            _txn.rules_mut().combat_defenders = defenders;
            // CR 508.4: creatures put onto the battlefield attacking
            // earlier this combat stay attacking beside the declared ones.
            let declared: Vec<_> = attacks
                .iter()
                .map(|(attacker, defender, planeswalker)| Attacker {
                    planeswalker: *planeswalker,
                    defender_removed: planeswalker.is_some_and(|target| {
                        !_txn.is_battlefield_planeswalker(target)
                            || _txn
                                .current(target)
                                .is_ok_and(|o| o.controller != *defender)
                    }),
                    attacker: *attacker,
                    defender: *defender,
                    blocked: false,
                    blockers: vec![],
                })
                .collect();
            _txn.rules_mut().combat.extend(declared);
            EventFacts {
                attacks: attacks.clone(),
                ..Default::default()
            }
        }
        ProposedEvent::DeclareBlockers { player, blocks } => {
            _txn.confirm_block_declaration(*player, blocks)?;
            for (b, a) in blocks {
                let attacker = _txn
                    .rules_mut()
                    .combat
                    .iter_mut()
                    .find(|x| x.attacker == *a)
                    .ok_or("missing blocker attacker")?;
                attacker.blocked = true;
                attacker.blockers.push(*b);
                _txn.rules_mut().blocking_creatures.insert(*b);
            }
            EventFacts {
                blocks: blocks.clone(),
                player: Some(*player),
                ..Default::default()
            }
        }
        ProposedEvent::DrawInstruction { player, amount } => {
            if !_txn.is_live(*player) || *amount <= Quantity::zero() {
                return Err("invalid draw instruction".into());
            }
            let hand_size = _txn
                .state
                .rules
                .objects
                .values()
                .filter(|o| o.zone == (Zone::Hand { owner: *player }))
                .count();
            let application = _txn.replace_quantity(
                replacement::QuantityMember::DrawCards {
                    player: *player,
                    hand_size,
                },
                amount,
                false,
            );
            let application = _txn.defer_replacement(application)?;
            _txn.record_quantity(application);
            EventFacts::default()
        }
        ProposedEvent::DrawAttempt { player, inherited } => {
            if !_txn.is_live(*player) {
                return Err("invalid draw player".into());
            }
            // CR 121.6a-b, 614.11: replace each attempt, even with an
            // empty library. The caller drains child draws before siblings.
            let card = _txn.top_library_card(*player);
            let rules = &_txn.state.rules;
            let application = _txn.replace_quantity(
                replacement::QuantityMember::DrawCard {
                    player: *player,
                    first_in_draw_step: rules.turn.step == TurnStep::Draw
                        && rules.active == Some(*player)
                        && !rules.history.drew_in_step(*player),
                    empty: card.is_none(),
                    inherited,
                },
                &Quantity::from(1),
                false,
            );
            let application = _txn.defer_replacement(application)?;
            if !application.applied.is_empty() {
                _txn.record_quantity(application);
                EventFacts::default()
            } else if let Some(card) = card {
                let object = _txn.object_id(card).ok_or("missing library object")?;
                EventFacts::moved(
                    _txn.apply_move(
                        object,
                        Zone::Hand { owner: *player },
                        (None, false),
                        movement,
                        Default::default(),
                    )?
                    .ok_or("a draw always moves")?,
                )
            } else {
                _txn.rules_mut().players[player.0 as usize].failed_draw = true;
                EventFacts::default()
            }
        }
        ProposedEvent::ClearDamage { objects, marked } => {
            if objects.is_empty() || objects.windows(2).any(|pair| pair[0] >= pair[1]) {
                return Err("empty or noncanonical damage clearing set".into());
            }
            for object in objects {
                let o = _txn.current(*object)?;
                if o.zone != Zone::Battlefield || (!marked && !o.deathtouch_damage) {
                    return Err("invalid damage clearing recipient".into());
                }
            }
            let mut cleared_damage = Vec::new();
            for object in objects {
                let row = _txn
                    .rules_mut()
                    .objects
                    .get_mut(&object.card)
                    .ok_or("missing damage clearing object")?;
                if let Some(amount) = row.clear_damage(*marked) {
                    cleared_damage.push((*object, amount));
                }
            }
            EventFacts {
                objects: objects.clone(),
                cleared_damage,
                ..Default::default()
            }
        }
        ProposedEvent::StateBasedGraveyard { object, reason } => {
            let o = _txn.current(*object)?;
            let facts = match before {
                Some(prior) => prior
                    .objects
                    .iter()
                    .find(|f| f.object == *object)
                    .ok_or("missing common-prior SBA object")?
                    .clone(),
                None => _txn.object_before(*object)?,
            };
            let toughness = facts
                .characteristics
                .toughness
                .as_ref()
                .ok_or("missing SBA toughness")?;
            // CR 704.5f-h: these state-based actions apply only to creatures.
            if !o.present_on_battlefield()
                || facts.zone != Zone::Battlefield
                || !facts.characteristics.has_type(CardKind::Creature)
                || match reason {
                    CreatureLossReason::ZeroToughness => toughness > &Quantity::zero(),
                    CreatureLossReason::Deathtouch => {
                        toughness <= &Quantity::zero() || !facts.deathtouch_damage
                    }
                    CreatureLossReason::LethalDamage => {
                        toughness <= &Quantity::zero() || &facts.marked_damage < toughness
                    }
                }
            {
                return Err("invalid creature SBA".into());
            }
            if *reason != CreatureLossReason::ZeroToughness
                && facts.keywords.contains(&KeywordAbility::Indestructible)
            {
                return Err("indestructible creature ignores destruction SBA".into());
            }
            if *reason != CreatureLossReason::ZeroToughness
                && let Some(shield) = _txn.settle_destruction(*object, regeneration, before)?
            {
                return _txn.apply_regeneration(*object, shield);
            }
            let destination = Zone::Graveyard {
                owner: _txn.state.rules.cards[&object.card].owner,
            };
            let EventFacts {
                movement: Some(movement),
                ..
            } = _txn.apply_occurrence_leaf(
                &ProposedEvent::Move {
                    object: *object,
                    destination,
                },
                before,
                authority,
                movement,
            )?
            else {
                return Err("SBA movement".into());
            };
            EventFacts {
                movement: Some(movement),
                creature_loss: Some(*reason),
                ..Default::default()
            }
        }
        ProposedEvent::Untap { object } => {
            let o = _txn.current(*object)?;
            if !o.present_on_battlefield() || !o.tapped {
                return Err("invalid untap event".into());
            }
            // CR 122.1d, 614.1a: a stun counter is removed instead, on
            // every untap path (untap step, effects and costs).
            let stun = mtg_contracts::kir::CounterKind::Stun;
            if o.counter_count(&stun) > Quantity::zero() {
                _txn.rules_mut()
                    .objects
                    .get_mut(&object.card)
                    .ok_or("missing untap object")?
                    .remove_counters(&stun, &Quantity::from(1));
                return Ok(EventFacts::default());
            }
            _txn.rules_mut()
                .objects
                .get_mut(&object.card)
                .ok_or("missing untap object")?
                .tapped = false;
            _txn.mark_chosen_cost_untapped(*object);
            EventFacts {
                object: Some(*object),
                tapped: Some(false),
                ..Default::default()
            }
        }
        ProposedEvent::ClearMana { player } => {
            if !_txn.is_live(*player) {
                return Err("invalid mana clearing player".into());
            }
            let ending = _txn.state.rules.turn.step;
            let p = &mut _txn.rules_mut().players[player.0 as usize];
            // CR 106.4, 500.5, 514.2: kept units stay, and are then the
            // whole pool, until a cleanup step ends.
            let previous = p.emptying_mana(ending);
            let mut kept = std::mem::take(&mut p.kept_mana);
            if ending == TurnStep::Cleanup {
                kept.clear();
            }
            p.kept_mana = kept;
            p.clamp_kept_mana();
            p.mana = p.kept_mana.clone();
            let previous_restricted = std::mem::take(&mut p.restricted_mana);
            triggers::forget_spent_origins(_txn.rules_mut());
            EventFacts {
                player: Some(*player),
                mana: Some(ManaChange {
                    previous,
                    restricted: previous_restricted,
                    ..Default::default()
                }),
                ..Default::default()
            }
        }
        ProposedEvent::LandPlayed { player } => {
            if !_txn.land_play_timing(*player, &_txn.state.rules.frame)
                || !_txn.has_land_play_allowance(*player)?
            {
                return Err("invalid land-play counting event".into());
            }
            let previous = _txn.state.rules.turn.lands_played;
            let current = previous.checked_add(1).ok_or("land play resource limit")?;
            _txn.rules_mut().turn.lands_played = current;
            EventFacts {
                player: Some(*player),
                land_plays: Some(LandPlayChange { previous, current }),
                ..Default::default()
            }
        }
        ProposedEvent::TurnTransition { next, owner } => {
            if !matches!(_txn.state.rules.frame, Frame::Transition)
                || _txn.next_turn_state()? != (next.clone(), *owner)
            {
                return Err("invalid turn-transition event".into());
            }
            // CR510.4/702.7b: capture eligibility atomically as the first
            // damage step begins, before any later departure boundary.
            if next.step == TurnStep::FirstStrikeDamage {
                _txn.rules_mut().first_strike_participants = _txn.first_strikers()?;
            }
            // CR511.3: remove every combatant as the end of combat step
            // ends, before the separately budgeted postcombat entry unit.
            // CR 500.5a, 511.2: the combat phase ends with it, and so does
            // every effect "until end of combat".
            let mut expired_effects = if _txn.state.rules.turn.step == TurnStep::EndCombat {
                _txn.clear_combat();
                _txn.rules_mut().history.combat = None;
                _txn.expire_end_of_combat()
            } else {
                vec![]
            };
            // CR 503.1a, 702.30a: count each player's upkeeps as they begin.
            if next.step == TurnStep::Upkeep && next.step != _txn.state.rules.turn.step {
                _txn.rules_mut().players[owner.0 as usize].upkeeps += 1;
            }
            let previous = std::mem::replace(&mut _txn.rules_mut().turn, next.clone());
            let previous_owner = std::mem::replace(&mut _txn.rules_mut().turn_owner, *owner);
            _txn.rules_mut().active = _txn.is_live(*owner).then_some(*owner);
            if next.step != previous.step || next.number != previous.number {
                expired_effects.extend(_txn.expire_at_step_start(&previous, previous_owner));
            }
            if next.number != previous.number {
                _txn.rules_mut().mana_ability_uses.clear();
                _txn.rules_mut().activation_uses.clear();
                _txn.rules_mut().trigger_uses.clear();
                _txn.rules_mut().action_uses.clear();
                _txn.rules_mut().history.rotate(next.number);
                _txn.retire_random_outcomes(next.number);
                _txn.retire_votes(next.number);
                _txn.rules_mut().play_permission_uses = std::array::from_fn(|_| vec![]);
                let active = _txn.state.rules.active;
                for o in _txn.rules_mut().objects.values_mut() {
                    if o.zone == Zone::Battlefield && Some(o.controller) == active {
                        o.attack_ready = true;
                    }
                }
            }
            let phased_in = if next.step == TurnStep::Untap {
                _txn.phase_in_for_next_untap(previous_owner)?
            } else {
                vec![]
            };
            EventFacts {
                turn: Some(TurnChange {
                    phased_in,
                    previous,
                    current: next.clone(),
                    previous_owner,
                    owner: *owner,
                }),
                expired_effects,
                ..Default::default()
            }
        }
        // CR 701.27a, 708.8, 712.15: the same permanent changes face.
        // CR 613.7f-g,m: both operations refresh its keyword timestamp.
        ProposedEvent::ChangeFace { object, change } => {
            use mtg_contracts::kir::FaceChange;
            let prior = _txn.current(*object)?;
            if !prior.present_on_battlefield() {
                return Err("face change requires a present permanent".into());
            }
            let definition = _txn.physical_definition(object.card)?;
            let (turns, megamorph) = match change {
                FaceChange::OtherPrintedFace => {
                    let turns = prior
                        .transforms
                        .checked_add(1)
                        .ok_or("face change count limit")?;
                    if prior.face_down.is_some()
                        || !definition.supports_permanent_face_change()
                        || definition
                            .face(state::face_after(object.face, turns))
                            .is_none_or(|face| {
                                matches!(
                                    face.characteristics.kind,
                                    CardKind::Instant | CardKind::Sorcery
                                )
                            })
                    {
                        return Err("invalid other printed face".into());
                    }
                    (turns, false)
                }
                // CR 702.37b, 701.40b: only a paid megamorph cost puts its
                // counter; a manifested creature card can turn up for its
                // mana cost.
                FaceChange::RevealFront => {
                    if prior.face_down.is_none() || !object.face.is_front() {
                        return Err("invalid turn face up event".into());
                    }
                    let megamorph = match movement.face_up {
                        Some(mtg_view::FaceUpRoute::Morph) => {
                            definition
                                .face_down
                                .as_ref()
                                .ok_or("revealing a card without morph")?
                                .kind
                                == FaceDownKind::Megamorph
                        }
                        Some(mtg_view::FaceUpRoute::ManaCost)
                            if prior.face_down == Some(FaceDown::Manifested)
                                && definition.characteristics.has_type(CardKind::Creature) =>
                        {
                            false
                        }
                        _ => return Err("turning face up without its permission".into()),
                    };
                    (prior.transforms, megamorph)
                }
            };
            // CR 614.1e, 614.16, 702.37b: the megamorph counter is put
            // as the permanent turns face up. The prospective face
            // determines whether it is a creature.
            let controller = prior.controller;
            let application = if megamorph {
                let mut face_up = _txn.fork();
                face_up
                    .rules_mut()
                    .objects
                    .get_mut(&object.card)
                    .ok_or("missing face-down object")?
                    .face_down = None;
                let application = _txn.replace_quantity(
                    replacement::QuantityMember::Counters {
                        holder: *object,
                        controller: Some(controller),
                        // `creature` answers the printed recipient noun (replacement::applies).
                        creature: face_up.is_battlefield_creature(*object)?,
                        counter: &mtg_contracts::kir::CounterKind::PlusOnePlusOne,
                        shown: Some(*object),
                        damage_source: None,
                    },
                    &Quantity::from(1),
                    true,
                );
                Some(_txn.defer_replacement(application)?)
            } else {
                None
            };
            let rank = _txn.apnap_rank(controller);
            let timestamp = _txn.allocate_timestamp(movement.prior)?;
            let permanent = _txn
                .rules_mut()
                .objects
                .get_mut(&object.card)
                .ok_or("missing face-change object")?;
            permanent.transforms = turns;
            permanent.face_down = None;
            permanent.keyword_timestamp = Some(timestamp);
            permanent.keyword_rank = rank;
            if let Some(application) = application {
                permanent.plus_one_counters.add(&application.amount);
                _txn.record_quantity(application);
            }
            // CR 506.4: a permanent that stops being a creature leaves combat.
            if !_txn.is_battlefield_creature(*object)? {
                _txn.remove_from_combat(*object);
            }
            EventFacts {
                object: Some(*object),
                ..Default::default()
            }
        }
        // CR 702.26b: every selected member is a present permanent; the
        // instruction dropped any that were not.
        ProposedEvent::PhaseOut { objects } => _txn.apply_phase_out(objects)?,
        ProposedEvent::Tap { object } => {
            let o = _txn.current(*object)?;
            if !o.present_on_battlefield() || o.tapped {
                return Err("invalid tap event".into());
            }
            _txn.rules_mut()
                .objects
                .get_mut(&object.card)
                .ok_or("missing tap object")?
                .tapped = true;
            EventFacts {
                object: Some(*object),
                tapped: Some(true),
                ..Default::default()
            }
        }
        ProposedEvent::AddMana {
            player,
            source,
            buckets,
            activation,
        } => {
            if _txn.current(*source).is_err()
                && !matches!(
                    authority,
                    BatchAuthority::ResolveManaProduction | BatchAuthority::ActivateMana(_)
                )
                && !_txn
                    .state
                    .rules
                    .cards
                    .get(&source.card)
                    .is_some_and(|card| !_txn.is_live(card.owner))
            {
                return Err("missing mana source".into());
            }
            if buckets.is_empty() || !_txn.is_live(*player) {
                return Err("empty mana production or departed recipient".into());
            }
            let mut keys = BTreeSet::new();
            for bucket in buckets {
                if bucket.amount <= Quantity::zero()
                    || !keys.insert((bucket.color, &bucket.restriction, bucket.kept))
                    || (bucket.kept && bucket.restriction.is_some())
                    || bucket
                        .restriction
                        .as_ref()
                        .is_some_and(|rule| !rule.valid_bucket())
                {
                    return Err("invalid mana production bucket".into());
                }
            }
            let pool = &_txn.state.rules.players[player.0 as usize].restricted_mana;
            let requested = pool.len()
                + buckets
                    .iter()
                    .filter(|bucket| {
                        bucket.restriction.as_ref().is_some_and(|rule| {
                            pool.binary_search_by(|unit| unit.key().cmp(&(rule, bucket.color)))
                                .is_err()
                        })
                    })
                    .count();
            if requested > restricted_mana::MAX_RESTRICTED_BUCKETS {
                return Err(
                    _txn.capacity_error(RuleFault::RestrictedManaBucketCapacityExceeded {
                        capacity: restricted_mana::MAX_RESTRICTED_BUCKETS,
                        requested,
                    }),
                );
            }
            let p = &mut _txn.rules_mut().players[player.0 as usize];
            for bucket in buckets {
                if let Some(restriction) = &bucket.restriction {
                    restricted_mana::credit(
                        &mut p.restricted_mana,
                        &RestrictedMana {
                            restriction: restriction.clone(),
                            color: bucket.color,
                            amount: bucket.amount.clone(),
                        },
                    );
                } else {
                    p.mana.entry(bucket.color).or_default().add(&bucket.amount);
                    // CR 106.4, 500.5: the mark rises over the kept units.
                    if bucket.kept {
                        p.kept_mana
                            .entry(bucket.color)
                            .or_default()
                            .add(&bucket.amount);
                    }
                }
            }
            EventFacts {
                player: Some(*player),
                mana: Some(ManaChange {
                    production: Some(ManaProductionFacts {
                        source: *source,
                        buckets: buckets.clone(),
                        activation: activation.clone(),
                        producer_at_tap: None,
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }
        }
        ProposedEvent::ReverseManaActivation { receipt } => {
            _txn.reverse_mana_activation(receipt)?
        }
        ProposedEvent::LeaveGame {
            object,
            departing_owner,
        } => {
            let leaving = _txn.current(*object)?;
            let (from, phased) = (leaving.zone, leaving.phased_out.is_some());
            _txn.retain_source_lki(*object)?;
            if _txn.state.rules.cards[&object.card].owner != *departing_owner
                || _txn.is_live(*departing_owner)
            {
                return Err("invalid leave-game ownership/status".into());
            }
            // CR 702.26k.
            if from == Zone::Battlefield && phased {
                _txn.strand_indirect_members(*object);
            }
            _txn.rules_mut()
                .commander_returns
                .retain(|id| id.card != object.card);
            _txn.remove_from_combat(*object);
            _txn.remove_object_bound_effects(*object);
            _txn.remove_graveyard_member(*object, from)?;
            for library in _txn.rules_mut().libraries.values_mut() {
                library.retain(|c| *c != object.card);
            }
            _txn.rules_mut()
                .mana_ability_uses
                .retain(|k| k.source != *object);
            _txn.rules_mut()
                .activation_uses
                .retain(|k| k.source != *object);
            _txn.rules_mut().objects.remove(&object.card);
            EventFacts {
                object: Some(*object),
                player: Some(*departing_owner),
                ..Default::default()
            }
        }
        ProposedEvent::Move {
            object,
            destination,
        } => {
            let intended = match authority {
                BatchAuthority::SpellToStack { player, face, .. } => Some((player, face)),
                BatchAuthority::BattlefieldEntry {
                    land: Some((source, player, face)),
                    ..
                } if source == *object && *destination == Zone::Battlefield => Some((player, face)),
                _ => None,
            };
            let entry = if matches!(destination, Zone::Battlefield | Zone::Exile) {
                entry_override(authority.entry_overrides(), *object)
            } else {
                EntryOverride::default()
            };
            let intended = entry
                .controller
                .map(|player| (player, object.face))
                .or(intended);
            let face_down = matches!(
                authority,
                BatchAuthority::SpellToStack {
                    face_down: true,
                    ..
                }
            );
            if let Some(target) = entry.attached_to {
                // CR 110.2a, 303.4e: "you" is the player it enters under.
                let state = entry_state.unwrap_or(_txn);
                let you = match intended {
                    Some((player, _)) => player,
                    None => state.current(*object)?.controller,
                };
                state.validate_aura_entry(*object, target, you)?;
            }
            let movement = _txn.apply_move(
                *object,
                *destination,
                (intended, face_down),
                movement,
                battlefield_entry::EntryModifiers {
                    tapped: entry.tapped,
                    counters: entry.counters,
                    accepted: entry.accepted,
                    attached_to: entry.attached_to,
                    resolving_spell: authority.resolving_spell(*object),
                    effects: authority.entry_effects(*object),
                    attacking: entry.attacking,
                    manifested: entry.manifested,
                    exiled_face_down: entry.exiled_face_down,
                },
            )?;
            // CR 303.4g: a copied Aura with nothing to enchant stays put.
            let Some(movement) = movement else {
                return Ok(EventFacts::default());
            };
            // CR 303.4f: the host is chosen by the effect, or as a copied
            // Aura enters.
            let entered_attached = match movement.destination {
                Zone::Battlefield => _txn.current(movement.successor)?.attached_to,
                _ => None,
            };
            if entry.attached_to.is_some() && entered_attached != entry.attached_to {
                return Err("unsupported replaced attached entry".into());
            }
            let attachment = if let Some(target) = entered_attached {
                // CR 603.6a, 613.7d–e: publish one entry already attached
                // at the entrant's timestamp, before observing its ETB.
                let timestamp = _txn
                    .current(movement.successor)?
                    .keyword_timestamp
                    .ok_or("missing attached entry timestamp")?;
                Some(AttachmentChange {
                    target: Some(target),
                    timestamp: Some(timestamp),
                    previous: None,
                })
            } else {
                None
            };
            // CR 508.4: the defender an entrant attacking attacks.
            let defender = match (entry.attacking, movement.destination) {
                (Some(_), Zone::Battlefield) => _txn
                    .state
                    .rules
                    .combat
                    .iter()
                    .find(|attack| attack.attacker == movement.successor)
                    .map(|attack| AttackDefender {
                        player: attack.defender,
                        planeswalker: attack.planeswalker,
                    }),
                _ => None,
            };
            // CR 611.2e: ETB observers see the effect and the successful
            // entry together. A redirect has no battlefield recipient.
            let effect = authority
                .entry_effects(*object)
                .characteristic_block
                .filter(|_| movement.destination == Zone::Battlefield)
                .map(|block| effects::entry_effect(_txn, movement.successor, block))
                .transpose()?;
            EventFacts {
                attachment,
                defender,
                effect,
                ..EventFacts::moved(movement)
            }
        }
    };
    _txn.update_library_position_memory(proposed, &actual);
    Ok(actual)
}
