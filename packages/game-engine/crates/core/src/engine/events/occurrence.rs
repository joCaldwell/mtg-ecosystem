use super::*;
use mtg_contracts::kir::PlayerAction;

impl RulesTxn {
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
    pub(in crate::engine) fn apply_occurrence_leaf(
        &mut self,
        proposed: &ProposedEvent,
        before: Option<&PreEventFacts>,
        authority: BatchAuthority<'_>,
        movement: MoveContext<'_>,
    ) -> Result<EventFacts, String> {
        apply_occurrence_leaf(self, proposed, before, authority, movement)
    }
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
    if destruction::creates_shield(proposed)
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
        ProposedEvent::SetClassLevel { .. } | ProposedEvent::DesignateObject { .. } => {
            designations::apply_designation(_txn, proposed, authority)?
        }
        ProposedEvent::CompleteAction { completion }
            if matches!(**completion, CompletedAction::Paid { .. }) =>
        {
            _txn.apply_paid_action(completion)?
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
                CompletedAction::Paid { action, .. } => *action,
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
            _txn.destroy_permanent(*object, before, authority, movement)?
        }
        ProposedEvent::RemovePlayerCounters {
            player,
            counter,
            amount,
        } => {
            let allowed = match authority {
                BatchAuthority::BoundPayment(_) | BatchAuthority::ScalarPayment => {
                    _txn.can_pay_counters(*player, *counter, amount)
                }
                BatchAuthority::RemovePlayerCounters => {
                    amount.is_positive()
                        && *amount <= _txn.player_counter_total(*player, Some(*counter))
                }
                _ => false,
            };
            if !allowed {
                return Err("invalid player counter removal".into());
            }
            _txn.rules_mut().players[player.0 as usize].remove_counters(*counter, amount);
            EventFacts::default()
        }
        ProposedEvent::GivePlayerCounters { player, counters } => {
            if !matches!(authority, BatchAuthority::PlaceCounters) {
                return Err("counter placement requires complete batch authority".into());
            }
            _txn.settle_player_counter_placement(*player, counters)?;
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

        ProposedEvent::PutInOwnerLibrary { object, depth } => {
            let owner = _txn
                .state
                .rules
                .cards
                .get(&object.card)
                .ok_or("missing library card")?
                .owner;
            let previous_top = _txn
                .state
                .rules
                .libraries
                .get(&owner)
                .and_then(|cards| cards.first())
                .copied();
            // CR 401.4, 401.7: the cards one event puts in a library share
            // the place counted before any of them is in it: its bottom
            // when it holds fewer cards.
            let above = usize::try_from(depth.saturating_sub(1)).map_err(|_| "library depth")?;
            let above = movement
                .prior
                .unwrap_or(_txn)
                .state
                .rules
                .libraries
                .get(&owner)
                .map_or(0, |cards| above.min(cards.len()));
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
                return Err("library movement invariant".into());
            };
            // CR 614.1a: a replacement (unearth's exile) can divert the
            // move. CR 731.3a, 903.9c: a merged permanent's cards that
            // reached the library go there together, in their owner's order.
            if movement.destination == (Zone::Library { owner }) {
                let cards = _txn
                    .rules_mut()
                    .libraries
                    .get_mut(&owner)
                    .ok_or("missing owner library")?;
                let landed: Vec<_> = movement.landed().map(|id| id.card).collect();
                cards.retain(|card| !landed.contains(card));
                let above = above.min(cards.len());
                cards.splice(above..above, landed);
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
                        _txn.state.rules.players[player.0 as usize]
                            .counter_count(mtg_contracts::kir::PlayerCounterKind::Poison)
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
            _txn.state_based_graveyard(*object, *reason, before, authority, movement)?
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
            last_known::forget_unnamed(_txn.rules_mut());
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
            let previous =
                (*std::mem::replace(&mut _txn.rules_mut().turn, Shared::new(next.clone()))).clone();
            let previous_owner = std::mem::replace(&mut _txn.rules_mut().turn_owner, *owner);
            _txn.rules_mut().active = _txn.is_live(*owner).then_some(*owner);
            if next.step != previous.step || next.number != previous.number {
                expired_effects.extend(_txn.expire_at_step_start(&previous, previous_owner));
            }
            if next.number != previous.number {
                if !_txn.state.rules.mana_ability_uses.is_empty() {
                    _txn.rules_mut().mana_ability_uses.clear();
                }
                if !_txn.state.rules.activation_uses.is_empty() {
                    _txn.rules_mut().activation_uses.clear();
                }
                if !_txn.state.rules.trigger_uses.is_empty() {
                    _txn.rules_mut().trigger_uses.clear();
                }
                if !_txn.state.rules.action_uses.is_empty() {
                    _txn.rules_mut().action_uses.clear();
                }
                _txn.rules_mut().history.rotate(next.number);
                _txn.retire_random_outcomes(next.number);
                _txn.retire_votes(next.number);
                if _txn
                    .state
                    .rules
                    .play_permission_uses
                    .iter()
                    .any(|uses| !uses.is_empty())
                {
                    _txn.rules_mut().play_permission_uses = std::array::from_fn(|_| vec![]);
                }
                let active = _txn.state.rules.active;
                if active.is_some() {
                    _txn.rules_mut().objects.mutate_where(
                        |o| {
                            o.zone == Zone::Battlefield
                                && Some(o.controller) == active
                                && !o.attack_ready
                        },
                        |o| o.attack_ready = true,
                    );
                }
            }
            let phased_in = if next.step == TurnStep::Untap {
                // CR 502.1: the turn begins before anything phases in.
                if next.number != previous.number
                    && let Some(events) = &mut _txn.table_events
                {
                    events.push(publish::table_events::Beat::TurnBegan(
                        *owner,
                        next.number,
                        next.round,
                    ));
                }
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
        ProposedEvent::Mutate {
            object,
            spell,
            over,
        } => merge::apply(_txn, *object, *spell, *over, movement)?,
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
                            if prior.face_down.is_some_and(|origin| {
                                origin.mana_turn_up(&definition.characteristics)
                            }) =>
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
                combat::remove_creature_from_combat(_txn, *object);
            }
            EventFacts {
                object: Some(*object),
                ..Default::default()
            }
        }
        // CR 702.26b: every selected member is a present permanent; the
        // instruction dropped any that were not.
        ProposedEvent::PhaseOut { objects } => _txn.apply_phase_out(objects)?,
        ProposedEvent::RemoveFromCombat { object } => {
            if !combat::in_combat(_txn, *object) {
                return Err("invalid removal from combat".into());
            }
            _txn.remove_from_combat(*object);
            EventFacts {
                object: Some(*object),
                ..Default::default()
            }
        }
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
            _txn.retain_source_lki(*object, from == Zone::Battlefield)?;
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
                    face_down: entry.face_down,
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
