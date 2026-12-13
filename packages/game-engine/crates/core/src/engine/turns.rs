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
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(crate) fn has_land_play_allowance(&self, player: PlayerId) -> Result<bool, String> {
        has_land_play_allowance(self, player)
    }

    // CR 305.1-3: playing a land is a special action during the active
    // player's main phase with priority and an empty stack. CR 716.3d: an
    // exiled Adventure's controller may play its land card from exile.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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

    /// CR 305.2a-b, 305.3, 608.2g: an instruction's land play, made while
    /// it resolves in `frame`. Only the active player's unused land plays
    /// and the face's being a land limit it; not the main phase, priority,
    /// the stack or ownership.
    #[inline]
    pub(in crate::engine) fn resolution_land_face(
        &self,
        player: PlayerId,
        (object, face): (ObjectId, CardFace),
        frame: &Frame,
    ) -> Result<bool, String> {
        resolution_land_face(self, player, (object, face), frame)
    }

    /// The land-play timing of a land entering in `frame` (CR 305.3).
    #[inline]
    pub(super) fn land_play_timing(&self, player: PlayerId, frame: &Frame) -> bool {
        land_play_timing(self, player, frame)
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
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(crate) fn transition_turn_step(&mut self) -> Result<(), String> {
        transition_turn_step(self)
    }

    #[inline]
    pub(super) fn add_phases(
        &mut self,
        during: Option<mtg_contracts::kir::AddedPhase>,
        phases: &[mtg_contracts::kir::AddedPhase],
    ) {
        add_phases(self, during, phases)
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
        remaining: DrawProgress,
    ) -> Result<(), String> {
        turn_draw_step(self, player, remaining)
    }

    #[inline]
    pub(crate) fn enter_turn_step(&mut self) -> Result<(), String> {
        enter_turn_step(self)
    }
}

/// CR 500.8: the phases come directly after the current phase, before any
/// added to it earlier. With `during`, only in a phase of that kind.
fn add_phases(
    txn: &mut RulesTxn,
    during: Option<mtg_contracts::kir::AddedPhase>,
    phases: &[mtg_contracts::kir::AddedPhase],
) {
    use mtg_contracts::kir::AddedPhase;
    let phase = |added: AddedPhase| match added {
        // CR 505.1a: an added main phase is a postcombat main phase.
        AddedPhase::Main => Phase::PostcombatMain,
        AddedPhase::Combat => Phase::Combat,
    };
    let current = txn.state.rules.turn.step.phase();
    let in_kind = during.is_none_or(|kind| match kind {
        AddedPhase::Main => matches!(current, Phase::PrecombatMain | Phase::PostcombatMain),
        AddedPhase::Combat => current == Phase::Combat,
    });
    if in_kind {
        let to_come = &mut txn.rules_mut().turn.schedule.to_come;
        to_come.splice(0..0, phases.iter().copied().map(phase));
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
fn land_play_timing(txn: &RulesTxn, player: PlayerId, frame: &Frame) -> bool {
    txn.main_phase_action_in_frame(player, frame)
        || (txn.is_live(player)
            && txn.state.rules.active == Some(player)
            && matches!(frame, Frame::Kernel { task } if task.play_chooser() == Some(player)))
}
fn resolution_land_face(
    txn: &RulesTxn,
    player: PlayerId,
    (object, face): (ObjectId, CardFace),
    frame: &Frame,
) -> Result<bool, String> {
    let Ok(current) = txn.current(object) else {
        return Ok(false);
    };
    let root = txn.card_definition(object.card)?;
    let Some(definition) = root.face(face) else {
        return Ok(false);
    };
    // CR 406.3b, 712.8b: a face-down card only by a player who may look
    // at it; a modal double-faced card's back face, not a transformed one.
    Ok(txn.land_play_timing(player, frame)
        && current.face_down.is_none()
        && current
            .exiled_face_down
            .is_none_or(|face_down| face_down.may_look(player))
        && (face.is_front() || root.layout == FaceLayout::ModalDoubleFaced)
        && definition.characteristics.kind == CardKind::Land
        && definition.capabilities.contains(&Capability::LandPlayV1)
        && txn.has_land_play_allowance(player)?)
}
fn validate_land_play_in_frame(
    txn: &RulesTxn,
    player: PlayerId,
    card: CardId,
    face: CardFace,
    frame: &Frame,
) -> Result<(), String> {
    if matches!(frame, Frame::Kernel { .. }) {
        let object = txn.object_id(card).ok_or("missing land source")?;
        if !txn.resolution_land_face(player, (object, face), frame)? {
            return Err("invalid resolution land play".into());
        }
        return Ok(());
    }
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
    let definition = txn
        .card_definition(card)?
        .face(face)
        .ok_or("card has no selected face")?;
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
    let rules = &txn.state.rules;
    let current = rules.turn.step;
    let mut next = rules.turn.clone();
    // CR 508.8: no declared attacker and no creature put onto the
    // battlefield attacking skips blockers and damage.
    next.step = if current == TurnStep::DeclareAttackers
        && !rules.combat_declared
        && !rules.combat_entrants
    {
        TurnStep::EndCombat
    } else if current == TurnStep::DeclareBlockers && !txn.first_strikers()?.is_empty() {
        TurnStep::FirstStrikeDamage
    } else if current == TurnStep::Cleanup && rules.cleanup_repeat {
        TurnStep::Cleanup
    } else if current.next_step().phase() == current.phase() {
        current.next_step()
    } else {
        // CR 500.8: an added phase follows the phase it was added after,
        // most recent first. The turn then resumes after its last printed
        // phase, which only a printed phase's end moves.
        let schedule = &mut next.schedule;
        let added = !schedule.to_come.is_empty();
        let phase = if added {
            schedule.to_come.remove(0)
        } else {
            schedule
                .begun
                .iter()
                .rev()
                .find(|entry| !entry.added)
                .ok_or("turn without a printed phase")?
                .phase
                .printed_successor()
        };
        schedule.begun.push(TurnPhase { phase, added });
        phase.first_step()
    };
    let mut owner = rules.turn_owner;
    if next.step == TurnStep::Untap {
        let number = next
            .number
            .checked_add(1)
            .ok_or("turn number resource limit")?;
        next = TurnState::new(number, TurnStep::Untap);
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
fn turn_draw_step(
    txn: &mut RulesTxn,
    player: PlayerId,
    mut remaining: DrawProgress,
) -> Result<(), String> {
    // CR 504.1: the draw ends once its count is drawn, including after
    // a reveal offer (CR 702.94a) suspended its last draw.
    if !txn.is_live(player) || remaining.originals == Quantity::zero() {
        return txn.grant_turn_priority();
    }
    let actual = remaining.attempt(txn, player, BatchCause::DrawStep { player })?;
    if remaining.children.is_empty() {
        remaining.originals.subtract(&Quantity::from(1));
    }
    let resume = Frame::TurnDraw { player, remaining };
    match txn.offer_reveal_as_drawn(&actual, resume)? {
        Some(Frame::TurnDraw { remaining, .. }) if remaining.originals == Quantity::zero() => {
            txn.grant_turn_priority()
        }
        Some(frame) => {
            txn.rules_mut().frame = frame;
            Ok(())
        }
        None => Ok(()),
    }
}
fn enter_turn_step(txn: &mut RulesTxn) -> Result<(), String> {
    if !txn.state.rules.stack.is_empty() || txn.state.rules.pending.is_some() {
        return Err("unsupported turn entry boundary".into());
    }
    match txn.state.rules.turn.step {
        TurnStep::Untap => {
            return txn.begin_untap_step();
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
            txn.rules_mut().combat_entrants = false;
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

    #[test]
    fn land_and_absent_active_transition_capture_consumed_turn_facts() {
        let raw = include_str!("../../../../tests/fixtures/expected-ir.json");
        let mut g = Game::new(
            Prepared::admit(
                Catalog::read(raw).unwrap(),
                ScenarioConfig::turns_permanents(),
            )
            .unwrap(),
        );
        let landed = g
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
        let f = g
            .trace
            .records
            .iter()
            .find_map(|r| match &r.record {
                EvidenceRecord::Batch { batch } => batch.before.turn.as_ref(),
                _ => None,
            })
            .unwrap();
        assert!(
            f.turn.step == TurnStep::PostcombatMain
                && f.turn.lands_played == 0
                && f.priority == Some(PlayerId(0))
                && f.stack_empty
        );
        assert_eq!(f.live_turn_order, [0, 1, 2, 3].map(PlayerId));
        g.concede(PlayerId(0)).unwrap();
        let _ = g.advance(Budget::new(1));
        g.state.rules.turn.step = TurnStep::Cleanup;
        g.state.rules.turn.schedule = PhaseSchedule::printed_through(TurnStep::Cleanup);
        g.state.rules.frame = Frame::Transition;
        let (next, owner) = g.next_turn_state().unwrap();
        let b = g
            .commit_batch(
                BatchCause::TurnProgression,
                EventGroup::Occurrence {
                    proposed: ProposedEvent::TurnTransition { next, owner },
                },
            )
            .unwrap();
        let tf = b.occurrences[0].before.turn.as_ref().unwrap();
        assert!(
            tf.active.is_none()
                && tf.priority.is_none()
                && tf.owner == PlayerId(0)
                && tf.live_turn_order == [1, 2, 3].map(PlayerId)
        );
        assert!(g.state.rules.active == Some(PlayerId(1)) && g.state.rules.turn.lands_played == 0);
    }
}
