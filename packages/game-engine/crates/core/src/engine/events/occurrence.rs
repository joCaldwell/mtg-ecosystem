use super::*;
use mtg_contracts::kir::Deed;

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
        ProposedEvent::Mark { holder, mark, by } => marks::apply(_txn, *holder, *mark, *by)?,
        ProposedEvent::Unmark { holder, mark, .. } => marks::lose(_txn, *holder, mark)?,
        ProposedEvent::MarkExiled {
            object,
            designation,
            ..
        } => marks::apply_exiled(_txn, *object, *designation)?,
        ProposedEvent::CompleteAction { completion }
            if matches!(**completion, CompletedAction::Paid { .. }) =>
        {
            _txn.apply_paid_action(completion, authority)?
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
                    if *action == mtg_contracts::kir::EventAct::Tempts {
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
        ProposedEvent::Venture {
            player,
            destination,
        } => {
            crate::engine::dungeons::enter(_txn, *player, *destination)?;
            EventFacts {
                player: Some(*player),
                keyword_action: Some(mtg_contracts::kir::EventAct::Ventures),
                ..Default::default()
            }
        }
        ProposedEvent::CompleteDungeon { player, dungeon } => {
            crate::engine::dungeons::complete(_txn, *player, *dungeon)?;
            EventFacts {
                player: Some(*player),
                keyword_action: Some(mtg_contracts::kir::EventAct::CompletesDungeon),
                ..Default::default()
            }
        }
        ProposedEvent::PlayerActed { player, action } => {
            if !_txn.is_live(*player) || !action.stands_alone() {
                return Err("invalid player action".into());
            }
            EventFacts {
                player: Some(*player),
                keyword_action: Some(*action),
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
            order,
        } => _txn.apply_library_placement(*owner, cards, *end, *order)?,
        ProposedEvent::PartitionLibraryTop {
            player,
            looked,
            top,
            selected,
            destination,
        } => {
            _txn.apply_library_partition(*player, looked, top, selected, *destination, movement)?
        }
        ProposedEvent::ShuffleLibrary { player, except } => {
            _txn.apply_library_shuffle(*player, except)?
        }
        ProposedEvent::RevealFromHand {
            player,
            objects,
            source,
        } => _txn.apply_hand_reveal(*player, objects, *source)?,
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
                        && !prior.protected_from_object(*t, *object)?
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
            let reconfigures = target.is_some() && attachments::reconfigures(prior, *object)?;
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
                // CR 702.103f.
                o.bestowed &= target.is_some();
                // CR 702.151b.
                o.reconfigured = target.is_some() && reconfigures;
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
                BatchAuthority::BoundPayment(_) => _txn.can_pay_counters(*player, *counter, amount),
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
            if !counters.values().all(Quantity::is_positive) {
                return Err("invalid player counter placement".into());
            }
            for (kind, amount) in counters {
                let counter = CounterAmount {
                    counter: kind.counter(),
                    amount: amount.clone(),
                };
                let application = entry_state.unwrap_or(_txn).counter_placement_application(
                    TargetEntity::Player { player: *player },
                    &counter,
                    true,
                    movement.placer,
                    None,
                );
                let application = _txn.defer_replacement(application)?;
                _txn.settle_player_counter_placement(application)?;
            }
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
            _txn.place_counters(*object, counters, effect, movement.placer, entry_state)?;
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
                        movement.placer,
                        entry_state,
                    )?;
                }
                CounterCost::Remove { counters } => {
                    let row = _txn.rules_mut().objects.get_mut(&object.card);
                    let row = row.ok_or("missing source")?;
                    for counter in counters {
                        row.pay_counters(&counter.counter, &counter.amount)?;
                    }
                }
                CounterCost::Loyalty { change } => {
                    _txn.pay_loyalty_counters(*object, change, movement.placer)?;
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
            counters,
            attached,
        } => _txn.apply_token_creation(
            *controller,
            *source,
            *count,
            spec,
            (*tapped, *attacking, counters, *attached),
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
            } else {
                let application = (entry_state.unwrap_or(_txn)).replace_life_loss(*player, amount);
                let application = _txn.defer_replacement(application)?;
                _txn.apply_life_loss(application)?
            };
            EventFacts {
                life: Some(change),
                ..Default::default()
            }
        }
        ProposedEvent::CounterStackObject { target, to, .. } => {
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
            let (movement, library) = if spell {
                let source = entry.source_id()?;
                let to = to
                    .as_ref()
                    .unwrap_or(&mtg_contracts::kir::Destination::OwnerGraveyard);
                let EventFacts {
                    movement: Some(movement),
                    library,
                    ..
                } = _txn.apply_occurrence_leaf(
                    &_txn.moving_event(source, to)?,
                    before,
                    authority,
                    movement,
                )?
                else {
                    return Err("missing countered spell movement".into());
                };
                (Some(movement), library)
            } else {
                (None, None)
            };
            // CR 608.2m: if the counter names the resolving spell,
            // its instruction still owns the detached invocation.
            _txn.unstack(index)?;
            EventFacts {
                movement,
                library,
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
        } => {
            if !_txn.is_live(*player) || cost.generic.is_negative() {
                return Err("invalid payment cost or player".into());
            }
            mtg_view::validate_selected_mana_cost(cost, spending.funds())?;
            let left = (_txn.state.rules.players[player.0 as usize].mana)
                .without(spending)
                .ok_or("selected mana exceeds available pool")?;
            _txn.rules_mut().players[player.0 as usize].mana = left;
            EventFacts {
                player: Some(*player),
                mana: Some(ManaChange {
                    cost: Some(cost.clone()),
                    spending: spending.clone(),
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
                        holder: TargetEntity::Object { object: *object },
                        controller: Some(*player),
                        placer: Some(*player),
                        counter: &mtg_contracts::kir::CounterKind::PlusOnePlusOne,
                        shown: Some(*object),
                        damage_source: None,
                        seen: None,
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
            // CR 614.1a: a replacement (an installed exile) can divert the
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
                || _txn.player_restricted(*player, Deed::LoseGame)?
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
                    // CR 104.3a: a concession departs at once, with no loss event.
                    PlayerLossReason::Conceded => true,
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
            // CR 121.3, 614.17c: a draw that can't happen isn't replaced.
            if _txn.draws_left(*player)? == Some(Quantity::zero()) {
                return Ok(EventFacts::default());
            }
            let card = _txn.top_library_card(*player);
            let settled = replacement::replace_draw(_txn, *player, inherited);
            let settled = _txn.defer_replacement(settled)?;
            if !settled.application.applied.is_empty() {
                _txn.record_quantity(settled.application);
                replacement::body::queue(_txn, settled.body)?;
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
        ProposedEvent::RemoveFromCombat { objects } => {
            for object in objects {
                if !combat::in_combat(_txn, *object) {
                    return Err("invalid removal from combat".into());
                }
                _txn.remove_from_combat(*object);
            }
            EventFacts {
                objects: objects.clone(),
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
        ProposedEvent::ClearMana { player, all } => {
            if !_txn.is_live(*player) {
                return Err("invalid mana clearing player".into());
            }
            let emptying::Emptied { lost, became } = emptying::empty(_txn, *player, *all)?;
            last_known::forget_unnamed(_txn.rules_mut());
            EventFacts {
                player: Some(*player),
                mana: Some(ManaChange {
                    lost,
                    became,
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
        ProposedEvent::SetDayNight { to } => {
            _txn.rules_mut().day_night = Some(*to);
            EventFacts::default()
        }
        ProposedEvent::TurnTransition { advance } => turns::transition::apply(_txn, advance)?,
        ProposedEvent::Mutate {
            object,
            spell,
            over,
        } => merge::apply(_txn, *object, *spell, *over, movement)?,
        ProposedEvent::ChangeFace { object, change, .. } => {
            change_face(_txn, *object, *change, movement)?
        }
        // CR 702.26b: every selected member is a present permanent; the
        // instruction dropped any that were not.
        ProposedEvent::PhaseOut { objects } => _txn.apply_phase_out(objects)?,
        ProposedEvent::RevealChoice { object, link } => {
            _txn.reveal_choice(*object, *link)?;
            EventFacts::default()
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
            units,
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
            if units.is_empty() || !_txn.is_live(*player) {
                return Err("empty mana production or departed recipient".into());
            }
            if !mana_units::valid(units) {
                return Err("invalid mana production".into());
            }
            let pool = &_txn.state.rules.players[player.0 as usize].mana;
            let requested = pool.len()
                + (units.iter())
                    .filter(|unit| pool.amount(&unit.kind).is_zero())
                    .count();
            if requested > mana_units::MAX_MANA_KINDS {
                return Err(_txn.capacity_error(RuleFault::ManaKindCapacityExceeded {
                    capacity: mana_units::MAX_MANA_KINDS,
                    requested,
                }));
            }
            (_txn.rules_mut().players[player.0 as usize].mana).add_all(units);
            EventFacts {
                player: Some(*player),
                mana: Some(ManaChange {
                    production: Some(ManaProductionFacts {
                        source: *source,
                        units: units.clone(),
                        activation: activation.clone(),
                        producer: None,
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
            let (intended, mut entry) =
                entry_gift::entry_terms(_txn, authority, *object, *destination)?;
            let changed = entry_override(authority.entry_overrides(), *object).changed;
            let attacking = entry.attacking;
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
                if (state.structural_characteristics(*object)?).has_subtype("Equipment") {
                    // CR 301.5e: it enters all the same.
                    if !state.equipment_may_enter(*object, target)? {
                        entry.attached_to = None;
                    }
                } else if !state.aura_may_enter(*object, target, you)? {
                    // CR 303.4g: what was given up for another entrant can
                    // take the chosen host, or its legality, with it.
                    if state.zone(*object) == Some(Zone::Stack) {
                        return Err("invalid attached Aura entry".into());
                    }
                    return Ok(EventFacts::default());
                }
            }
            let attached_to = entry.attached_to;
            let movement = _txn.apply_move(
                *object,
                *destination,
                (intended, face_down),
                movement,
                entry,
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
            if movement.destination == Zone::Battlefield
                && attached_to.is_some()
                && entered_attached != attached_to
            {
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
            let defender = match (attacking, movement.destination) {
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
            let effect = (changed && movement.destination == Zone::Battlefield)
                .then(|| effects::entry_effect(_txn, movement.successor))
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

/// CR 701.27a, 708.2a, 708.8, 712.15: the same permanent changes face. CR
/// 613.7f-g,m: each way refreshes its keyword timestamp.
fn change_face(
    txn: &mut RulesTxn,
    object: ObjectId,
    change: FaceChange,
    movement: MoveContext<'_>,
) -> Result<EventFacts, String> {
    let prior = txn.current(object)?;
    if !prior.present_on_battlefield() {
        return Err("face change requires a present permanent".into());
    }
    let controller = prior.controller;
    let mut turns = prior.transforms;
    let mut counters = vec![];
    match change {
        FaceChange::OtherPrintedFace => {
            turns = faces::turned(txn, prior)?.ok_or("invalid other printed face")?;
        }
        FaceChange::TurnUp => {
            // CR 702.37e, 701.40b: a special action has its own permission.
            let paid = match movement.face_up {
                Some(FaceUpRoute::ManaCost) => {
                    let front = &txn.physical_definition(object.card)?.characteristics;
                    (prior.face_down).is_some_and(|origin| origin.mana_turn_up(front))
                }
                _ => true,
            };
            if !paid || !object.face.is_front() || !face_down::turns_up(txn, prior)? {
                return Err("invalid turn face up event".into());
            }
            counters = turn_up_counters(txn, object, movement)?;
        }
        FaceChange::TurnDown { origin } => {
            if !face_down::turns_down(txn, prior)? || origin.definition(txn).is_err() {
                return Err("invalid turn face down event".into());
            }
        }
    }
    let rank = txn.apnap_rank(controller);
    let timestamp = txn.allocate_timestamp(movement.prior)?;
    match change {
        FaceChange::OtherPrintedFace => {}
        FaceChange::TurnUp => face_down::show_front(txn, object)?,
        FaceChange::TurnDown { origin } => face_down::hide_front(txn, object, origin)?,
    }
    let permanent =
        (txn.rules_mut().objects.get_mut(&object.card)).ok_or("missing face-change object")?;
    permanent.transforms = turns;
    permanent.keyword_timestamp = Some(timestamp);
    permanent.keyword_rank = rank;
    if !counters.is_empty() {
        let placements = (counters.into_iter())
            .map(|application| counter_placement::SettledCounterPlacement {
                placer: movement.placer,
                application,
            })
            .collect();
        txn.settle_counter_placement(object, placements, movement.prior)?;
    }
    // CR 506.4: a permanent that stops being a creature leaves combat.
    if !txn.is_battlefield_creature(object)? {
        combat::remove_creature_from_combat(txn, object);
    }
    Ok(EventFacts {
        object: Some(object),
        ..Default::default()
    })
}

/// CR 614.1e, 614.16, 702.37b, 708.11: the counters put on `object` as it
/// turns face up, one placement of each kind. The prospective face says what
/// they are and whether it is a creature.
fn turn_up_counters(
    txn: &mut RulesTxn,
    object: ObjectId,
    movement: MoveContext<'_>,
) -> Result<Vec<replacement::QuantityApplication>, String> {
    use mtg_contracts::kir::CounterKind;
    let face_up = face_down::as_face_up(txn, object)?;
    let holder = face_up.current(object)?;
    let controller = holder.controller;
    let definition = face_up.copiable_definition(object)?;
    let mut counters = BTreeMap::<CounterKind, Quantity>::new();
    // CR 702.37b: only a paid megamorph cost puts its counter.
    if movement.face_up == Some(FaceUpRoute::Morph) {
        let ability = (definition.face_down.as_ref()).ok_or("turning up a card without morph")?;
        if ability.kind == FaceDownKind::Megamorph {
            counters.insert(CounterKind::PlusOnePlusOne, Quantity::from(1));
        }
    }
    if !face_up.printed_abilities_lost(object)? {
        for ability in &definition.static_abilities {
            if let StaticEffect::TurnsUpWithCounters { kind, amount } = &ability.effect {
                let count =
                    Binder::holding(holder, effects::ReadAt::Now).amount(&face_up, amount)?;
                counters.entry(kind.clone()).or_default().add(&count);
            }
        }
    }
    counters.retain(|_, count| *count > Quantity::zero());
    (counters.iter())
        .map(|(counter, count)| {
            let application = txn.replace_quantity(
                replacement::QuantityMember::Counters {
                    holder: TargetEntity::Object { object },
                    controller: Some(controller),
                    placer: movement.placer,
                    counter,
                    shown: Some(object),
                    damage_source: None,
                    seen: Some(&face_up),
                },
                count,
                true,
            );
            txn.defer_replacement(application)
        })
        .collect()
}
