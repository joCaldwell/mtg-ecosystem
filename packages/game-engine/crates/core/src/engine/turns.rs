use super::*;

impl RulesTxn {
    #[inline]
    pub fn turn(&self) -> &TurnState {
        turn(self)
    }

    #[inline]
    pub(crate) fn main_phase_action(&self, player: PlayerId) -> bool {
        main_phase_action(self, player)
    }

    #[inline]
    fn main_phase_action_in_frame(&self, player: PlayerId, frame: &Frame) -> bool {
        main_phase_action_in_frame(self, player, frame)
    }

    // CR 305.2: compare the total allowance with lands already played. The
    // controller and turn were frozen when each continuous effect resolved.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    #[inline]
    pub(crate) fn has_land_play_allowance(&self, player: PlayerId) -> Result<bool, String> {
        has_land_play_allowance(self, player)
    }

    // CR 305.1-3: playing a land is a special action during the active
    // player's main phase with priority and an empty stack. CR 715.3d: an
    // exiled Adventure's controller may play its land card from exile.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    #[inline]
    pub(crate) fn validate_land_face(
        &self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
    ) -> Result<(), String> {
        validate_land_face(self, player, card, face)
    }

    #[inline]
    pub(super) fn validate_land_play_in_frame(
        &self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
        frame: &Frame,
    ) -> Result<(), String> {
        validate_land_play_in_frame(self, player, card, face, frame)
    }

    #[inline]
    pub(super) fn playable_land_face(
        &self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
    ) -> Result<bool, String> {
        playable_land_face(self, player, card, face)
    }

    #[inline]
    pub(super) fn play_land(
        &mut self,
        player: PlayerId,
        decision_id: u64,
        card: CardId,
        face: CardFace,
    ) -> Result<(), String> {
        play_land(self, player, decision_id, card, face)
    }

    // CR 500.5, 106.4: pools empty at each step/phase ending. CR 500-514:
    // transition and entry work are separate serializable, budgeted frames.
    // A departed active player's turn continues (800.4j), without its personal
    // turn actions, until cleanup advances to the next living seat.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    #[inline]
    pub(crate) fn transition_turn_step(&mut self) -> Result<(), String> {
        transition_turn_step(self)
    }

    #[inline]
    pub(crate) fn next_turn_state(&self) -> Result<(TurnState, PlayerId), String> {
        next_turn_state(self)
    }

    #[inline]
    fn cleanup_discard_count(&self, player: PlayerId) -> Result<usize, String> {
        cleanup_discard_count(self, player)
    }

    #[inline]
    pub(super) fn turn_draw_step(
        &mut self,
        player: PlayerId,
        remaining: Quantity,
    ) -> Result<(), String> {
        turn_draw_step(self, player, remaining)
    }

    #[inline]
    pub(super) fn finish_turn_draw_attempt(
        &mut self,
        player: PlayerId,
        remaining: Quantity,
        to_command: bool,
    ) -> Result<(), String> {
        finish_turn_draw_attempt(self, player, remaining, to_command)
    }

    #[inline]
    pub(crate) fn enter_turn_step(&mut self) -> Result<(), String> {
        enter_turn_step(self)
    }
}

fn turn(txn: &RulesTxn) -> &TurnState {
    &txn.state.rules.turn
}
fn main_phase_action(txn: &RulesTxn, player: PlayerId) -> bool {
    txn.main_phase_action_in_frame(player, &txn.state.rules.frame)
}
fn main_phase_action_in_frame(txn: &RulesTxn, player: PlayerId, frame: &Frame) -> bool {
    txn.is_live(player)
        && txn.state.rules.active == Some(player)
        && txn.state.rules.priority == player
        && matches!(frame, Frame::Priority)
        && txn.state.rules.stack.is_empty()
        && matches!(
            txn.state.rules.turn.step,
            TurnStep::PrecombatMain | TurnStep::PostcombatMain
        )
}
fn has_land_play_allowance(txn: &RulesTxn, player: PlayerId) -> Result<bool, String> {
    let turn = &txn.state.rules.turn;
    let mut allowance = Quantity::from(1);
    if txn.static_land_allowance(player, &mut allowance)? {
        return Ok(true);
    }
    for effect in &txn.state.rules.effects {
        if let Some(count) = effect.additional_land_plays(player, turn.number) {
            allowance.add(count);
        }
    }
    Ok(allowance > Quantity::from(i64::from(turn.lands_played)))
}
fn validate_land_face(
    txn: &RulesTxn,
    player: PlayerId,
    card: CardId,
    face: CardFace,
) -> Result<(), String> {
    txn.validate_land_play_in_frame(player, card, face, &txn.state.rules.frame)
}
fn validate_land_play_in_frame(
    txn: &RulesTxn,
    player: PlayerId,
    card: CardId,
    face: CardFace,
    frame: &Frame,
) -> Result<(), String> {
    if !txn.main_phase_action_in_frame(player, frame) {
        return Err(
            "land play requires unused active-player main-phase land play and empty stack".into(),
        );
    }
    if !txn.playable_land_face(player, card, face)? || !txn.has_land_play_allowance(player)? {
        return Err("invalid or unsupported land play".into());
    }
    Ok(())
}
fn playable_land_face(
    txn: &RulesTxn,
    player: PlayerId,
    card: CardId,
    face: CardFace,
) -> Result<bool, String> {
    let object = txn
        .state
        .rules
        .objects
        .get(&card)
        .ok_or("invalid land source")?;
    let definition = txn.face_definition(card, face)?;
    Ok(definition.characteristics.kind == CardKind::Land
        && definition.capabilities.contains(&Capability::LandPlayV1)
        && txn.state.rules.cards[&card].owner == player
        && (object.zone == (Zone::Hand { owner: player })
            || txn.may_play_land_with_permission(player, object, face)?))
}
fn play_land(
    txn: &mut RulesTxn,
    player: PlayerId,
    decision_id: u64,
    card: CardId,
    face: CardFace,
) -> Result<(), String> {
    txn.validate_land_face(player, card, face)?;
    let object = txn.object_id(card).ok_or("missing land source")?;
    txn.begin_battlefield_entry(
        object,
        BatchCause::LandPlay {
            player,
            decision_id,
            source: object,
            face,
        },
        Frame::Priority,
        false,
    )
}
fn transition_turn_step(txn: &mut RulesTxn) -> Result<(), String> {
    if !txn.state.rules.stack.is_empty() || txn.state.rules.pending.is_some() {
        return Err("unsupported phase transition boundary".into());
    }
    let (next, owner) = txn.next_turn_state()?;
    let mut children = txn
        .live_players()
        .into_iter()
        .map(|player| EventGroup::Occurrence {
            proposed: ProposedEvent::ClearMana { player },
        })
        .collect::<Vec<_>>();
    children.push(EventGroup::Occurrence {
        proposed: ProposedEvent::TurnTransition { next, owner },
    });
    txn.commit_batch(
        BatchCause::TurnProgression,
        EventGroup::Ordered { children },
    )?;
    txn.rules_mut().passes.clear();
    txn.rules_mut().cleanup_repeat = false;
    txn.rules_mut().frame = Frame::EnterStep;
    Ok(())
}
fn next_turn_state(txn: &RulesTxn) -> Result<(TurnState, PlayerId), String> {
    let mut next = txn.state.rules.turn.clone();
    next.step = if txn.state.rules.turn.step == TurnStep::DeclareAttackers
        && (!txn.state.rules.combat_declared)
    {
        TurnStep::EndCombat
    } else if txn.state.rules.turn.step == TurnStep::DeclareBlockers
        && !txn.first_strikers()?.is_empty()
    {
        TurnStep::FirstStrikeDamage
    } else if txn.state.rules.turn.step == TurnStep::Cleanup && txn.state.rules.cleanup_repeat {
        TurnStep::Cleanup
    } else {
        next.step.next_step()
    };
    let mut owner = txn.state.rules.turn_owner;
    if txn.state.rules.turn.step == TurnStep::Cleanup && !txn.state.rules.cleanup_repeat {
        next.number = next
            .number
            .checked_add(1)
            .ok_or("turn number resource limit")?;
        next.lands_played = 0;
        owner = txn.next_live(owner).ok_or("no next turn owner")?;
    }
    Ok((next, owner))
}
fn cleanup_discard_count(txn: &RulesTxn, player: PlayerId) -> Result<usize, String> {
    let hand_size = txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == (Zone::Hand { owner: player }))
        .count();
    // CR 402.2/514.1: the maximum hand size is seven.
    let Some(maximum) = txn.static_hand_size(player)? else {
        return Ok(0);
    };
    Ok(maximum
        .to_u32()
        .map_or(0, |limit| hand_size.saturating_sub(limit as usize)))
}
fn turn_draw_step(txn: &mut RulesTxn, player: PlayerId, remaining: Quantity) -> Result<(), String> {
    if !txn.is_live(player) {
        return txn.grant_turn_priority();
    }
    if let Some(card) = txn.top_library_card(player)
        && txn.offer_commander_draw(player, card, &remaining)?
    {
        return Ok(());
    }
    txn.finish_turn_draw_attempt(player, remaining, false)
}
fn finish_turn_draw_attempt(
    txn: &mut RulesTxn,
    player: PlayerId,
    mut remaining: Quantity,
    to_command: bool,
) -> Result<(), String> {
    txn.commit(
        ProposedEvent::DrawAttempt { player, to_command },
        BatchCause::DrawStep { player },
    )?;
    remaining.subtract(&Quantity::from(1));
    if remaining == Quantity::zero() {
        return txn.grant_turn_priority();
    }
    txn.rules_mut().frame = Frame::TurnDraw { player, remaining };
    Ok(())
}
fn enter_turn_step(txn: &mut RulesTxn) -> Result<(), String> {
    if !txn.state.rules.stack.is_empty() || txn.state.rules.pending.is_some() {
        return Err("unsupported turn entry boundary".into());
    }
    match txn.state.rules.turn.step {
        TurnStep::Untap => {
            // CR 502.3-4: simultaneous untap, with no priority in this step.
            let occurrences = txn
                .state
                .rules
                .objects
                .values()
                .filter(|object| {
                    object.present_on_battlefield()
                        && object.tapped
                        && Some(object.controller) == txn.state.rules.active
                })
                .map(|object| ProposedEvent::Untap { object: object.id })
                .collect::<Vec<_>>();
            if !occurrences.is_empty() {
                txn.commit_batch(
                    BatchCause::UntapStep,
                    EventGroup::Simultaneous { occurrences },
                )?;
            }
            txn.rules_mut().frame = Frame::Transition;
            return Ok(());
        }
        TurnStep::Draw => {
            if let Some(player) = txn.state.rules.active {
                let remaining = txn.settle_draw_instruction(
                    BatchCause::DrawStep { player },
                    player,
                    Quantity::from(1),
                )?;
                txn.rules_mut().frame = Frame::TurnDraw { player, remaining };
                return Ok(());
            }
        }
        TurnStep::PrecombatMain => {
            if let Some(group) = txn.main_phase_lore_group()? {
                txn.commit_batch(BatchCause::PrecombatMainLore, group)?;
            }
        }
        TurnStep::BeginningCombat => {
            txn.clear_combat();
            txn.rules_mut().combat_declared = false;
        }
        TurnStep::DeclareAttackers => {
            if txn.state.rules.active.is_some() {
                txn.rules_mut().frame = Frame::Attackers;
                return Ok(());
            }
        }
        TurnStep::DeclareBlockers => {
            let remaining = (1..4)
                .map(|n| PlayerId((txn.state.rules.turn_owner.0 + n) % 4))
                .filter(|p| {
                    txn.is_live(*p) && txn.state.rules.combat.iter().any(|a| a.defender == *p)
                })
                .collect::<Vec<_>>();
            if !remaining.is_empty() {
                txn.rules_mut().frame = Frame::Blockers { remaining };
                return Ok(());
            }
        }
        TurnStep::FirstStrikeDamage => {
            txn.rules_mut().frame = Frame::Damage;
            return Ok(());
        }
        TurnStep::CombatDamage => {
            txn.rules_mut().frame = Frame::Damage;
            return Ok(());
        }
        TurnStep::EndCombat => {}
        TurnStep::PostcombatMain => {}
        TurnStep::Cleanup => {
            txn.rules_mut().frame = if let Some(player) = txn.state.rules.active {
                let count = txn.cleanup_discard_count(player)?;
                if count > 0 {
                    Frame::Discard { player, count }
                } else {
                    Frame::CleanupClear
                }
            } else {
                Frame::CleanupClear
            };
            return Ok(());
        }

        _ => {}
    }
    txn.grant_turn_priority()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Game {
        Game::new(
            Prepared::admit(
                Catalog::read(include_str!("../../../../tests/fixtures/expected-ir.json")).unwrap(),
                ScenarioConfig::turns_permanents(),
            )
            .unwrap(),
        )
    }

    #[test]
    fn land_and_absent_active_transition_capture_consumed_turn_facts() {
        let mut game = game();
        let landed = game
            .commit(
                ProposedEvent::LandPlayed {
                    player: PlayerId(0),
                },
                BatchCause::Fixture,
            )
            .unwrap();
        assert_eq!(
            landed,
            EventFacts {
                player: Some(PlayerId(0)),
                land_plays: Some(LandPlayChange {
                    previous: 0,
                    current: 1
                }),
                ..Default::default()
            }
        );
        let batch = game.trace.records.iter().find_map(|record| {
            if let EvidenceRecord::Batch { batch } = &record.record {
                Some(batch)
            } else {
                None
            }
        });
        let facts = batch.unwrap().before.turn.as_ref().unwrap();
        assert_eq!(facts.turn.step, TurnStep::PostcombatMain);
        assert_eq!(facts.turn.lands_played, 0);
        assert_eq!(facts.priority, Some(PlayerId(0)));
        assert_eq!(
            facts.live_turn_order,
            vec![PlayerId(0), PlayerId(1), PlayerId(2), PlayerId(3)]
        );
        assert!(facts.stack_empty);
        game.concede(PlayerId(0)).unwrap();
        let _ = game.advance(Budget::new(1));
        game.state.rules.turn.step = TurnStep::Cleanup;
        game.state.rules.frame = Frame::Transition;
        let (next, owner) = game.next_turn_state().unwrap();
        let batch = game
            .commit_batch(
                BatchCause::TurnProgression,
                EventGroup::Occurrence {
                    proposed: ProposedEvent::TurnTransition { next, owner },
                },
            )
            .unwrap();
        let facts = batch.occurrences[0].before.turn.as_ref().unwrap();
        assert_eq!(facts.active, None);
        assert_eq!(facts.priority, None);
        assert_eq!(facts.owner, PlayerId(0));
        assert_eq!(
            facts.live_turn_order,
            vec![PlayerId(1), PlayerId(2), PlayerId(3)]
        );
        assert_eq!(game.state.rules.active, Some(PlayerId(1)));
        assert_eq!(game.state.rules.turn.lands_played, 0);
    }

    #[test]
    fn failed_land_count_rolls_back_earlier_movement_and_evidence() {
        let mut game = game();
        game.state.rules.turn.lands_played = 1;
        let before = game.snapshot().unwrap();
        let object = game.object_id(CardId(1)).unwrap();
        assert!(
            game.commit_batch(
                BatchCause::Fixture,
                EventGroup::Ordered {
                    children: vec![
                        EventGroup::Occurrence {
                            proposed: ProposedEvent::Move {
                                object,
                                destination: Zone::Battlefield
                            }
                        },
                        EventGroup::Occurrence {
                            proposed: ProposedEvent::LandPlayed {
                                player: PlayerId(0)
                            }
                        },
                    ]
                },
            )
            .is_err()
        );
        assert_eq!(game.snapshot().unwrap(), before);
    }

    #[test]
    fn invalid_turn_transition_rolls_back_mana_and_turn_facts() {
        let mut game = game();
        game.state.rules.frame = Frame::Transition;
        game.state.rules.players[0]
            .mana
            .insert(Color::G, Quantity::from(2));
        let before = game.snapshot().unwrap();
        let mut next = game.state.rules.turn.clone();
        next.step = TurnStep::PrecombatMain;
        assert!(
            game.commit_batch(
                BatchCause::TurnProgression,
                EventGroup::Ordered {
                    children: vec![
                        EventGroup::Occurrence {
                            proposed: ProposedEvent::ClearMana {
                                player: PlayerId(0)
                            }
                        },
                        EventGroup::Occurrence {
                            proposed: ProposedEvent::TurnTransition {
                                next,
                                owner: PlayerId(0)
                            }
                        },
                    ]
                },
            )
            .is_err()
        );
        assert_eq!(game.snapshot().unwrap(), before);
        game.state.rules.turn.number = u64::MAX;
        game.state.rules.turn.step = TurnStep::Cleanup;
        let before = game.snapshot().unwrap();
        assert!(game.transition_turn_step().is_err());
        assert_eq!(game.snapshot().unwrap(), before);
    }

    #[test]
    fn untap_simultaneity_rejects_interacting_writes_and_keeps_pre_event_facts() {
        let mut game = game();
        let object = game.object_id(CardId(0)).unwrap();
        game.state.rules.objects.get_mut(&CardId(0)).unwrap().tapped = true;
        let before = game.snapshot().unwrap();
        assert!(
            game.commit_batch(
                BatchCause::UntapStep,
                EventGroup::Simultaneous {
                    occurrences: vec![
                        ProposedEvent::Untap { object },
                        ProposedEvent::Tap { object },
                    ]
                },
            )
            .is_err()
        );
        assert_eq!(game.snapshot().unwrap(), before);
        let batch = game
            .commit_batch(
                BatchCause::UntapStep,
                EventGroup::Simultaneous {
                    occurrences: vec![ProposedEvent::Untap { object }],
                },
            )
            .unwrap();
        assert!(batch.before.objects[0].tapped);
        assert_eq!(
            batch.result(&[0]),
            Some(&EventFacts {
                object: Some(object),
                tapped: Some(false),
                ..Default::default()
            })
        );
        assert!(!game.state.rules.objects[&CardId(0)].tapped);
    }
}
