use super::*;
use mtg_contracts::kir::PhaseKind;
use std::num::NonZeroU32;
pub mod order;
pub(in crate::engine) mod transition;
pub use order::{ExtraTurn, ExtraTurnId, NewSkip, SkippedPart, TurnAdvance, TurnOrder, TurnState};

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
    pub(super) fn main_phase_action_in_frame(&self, player: PlayerId, frame: &Frame) -> bool {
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
        land: (ObjectId, CardFace),
        frame: &Frame,
    ) -> Result<bool, String> {
        resolution_land_face(self, player, land, frame)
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
        under: Option<mtg_view::Under<ObjectId>>,
    ) -> Result<(), String> {
        play_land(self, player, decision_id, card, face, under)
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
    pub(super) fn add_phases(&mut self, phases: &[PhaseKind]) {
        add_phases(self, phases)
    }

    #[inline]
    pub(super) fn add_turns(&mut self, players: &[PlayerId], count: u32) -> Result<(), String> {
        add_turns(self, players, count)
    }

    #[inline]
    pub(super) fn add_skips(&mut self, players: &[PlayerId], skip: NewSkip) -> Result<(), String> {
        add_skips(self, players, skip)
    }

    #[inline]
    pub(super) fn end_turn(&mut self, frame: &Resolving, source_block: u32) -> Result<(), String> {
        end_turn(self, frame, source_block)
    }

    #[inline]
    pub(super) fn in_phase(&self, kind: PhaseKind, ordinal: Option<NonZeroU32>) -> bool {
        in_phase(self, kind, ordinal)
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

/// Tell every seat what a resolving effect gave `player`.
fn tell(txn: &mut RulesTxn, player: PlayerId, change: VisibleScheduleChange) {
    if let Some(events) = &mut txn.table_events {
        events.push(publish::table_events::Beat::Schedule(player, change));
    }
}

/// CR 500.8: the phases come directly after the current phase, before any
/// added to it earlier.
fn add_phases(txn: &mut RulesTxn, phases: &[PhaseKind]) {
    let added = phases.iter().map(|kind| TurnPhase {
        phase: match kind {
            // CR 505.1a: an added main phase is a postcombat main phase.
            PhaseKind::Main => Phase::PostcombatMain,
            PhaseKind::Combat => Phase::Combat,
            PhaseKind::Beginning => Phase::Beginning,
        },
        added: true,
    });
    let to_come = &mut txn.rules_mut().turn.schedule.to_come;
    to_come.splice(0..0, added);
    let phases = phases.to_vec();
    let owner = txn.state.rules.turn_owner;
    tell(txn, owner, VisibleScheduleChange::ExtraPhases { phases });
}

/// CR 500.7: each player in APNAP order gets the turns one at a time, and the
/// one created last is taken first.
fn add_turns(txn: &mut RulesTxn, players: &[PlayerId], count: u32) -> Result<(), String> {
    for player in txn.apnap_players() {
        if players.contains(&player) {
            for _ in 0..count {
                txn.rules_mut().turn_order.add(player)?;
            }
            tell(txn, player, VisibleScheduleChange::ExtraTurns { count });
        }
    }
    Ok(())
}

/// CR 614.10: each player skips this from now on.
fn add_skips(txn: &mut RulesTxn, players: &[PlayerId], skip: NewSkip) -> Result<(), String> {
    for player in players {
        txn.rules_mut().turn_order.skip(*player, skip)?;
        let (what, times, during) = skip;
        let change = VisibleScheduleChange::Skip {
            what,
            times,
            during,
        };
        tell(txn, *player, change);
    }
    Ok(())
}

/// CR 725.1a-b, 725.1d: what triggered before this is gone, everything on the
/// stack is exiled, the resolving object included, and of this turn only the
/// ending phase is left. The rest of the instructions still finish.
fn end_turn(txn: &mut RulesTxn, frame: &Resolving, source_block: u32) -> Result<(), String> {
    use publish::table_events::{Beat, Exit};
    let cause = txn.instruction_cause(frame, source_block)?;
    txn.drop_pending_triggers(|_| true);
    let mut spells = vec![];
    for entry in &txn.state.rules.stack {
        if entry.kind.is_spell() {
            spells.push(ProposedEvent::Move {
                object: entry.source_id()?,
                destination: Zone::Exile,
            });
        } else if let Some(events) = &mut txn.table_events {
            let exit = if entry.id == frame.stack_id {
                Exit::Resolved
            } else {
                Exit::Removed
            };
            events.push(Beat::Depart(entry.id, exit, None, None));
        }
    }
    if !spells.is_empty() {
        txn.commit_batch(
            cause,
            EventGroup::Simultaneous {
                occurrences: spells,
            },
        )?;
    }
    while !txn.state.rules.stack.is_empty() {
        txn.unstack(0)?;
    }
    let turn = &mut txn.rules_mut().turn;
    turn.ending = true;
    (turn.schedule.to_come).retain(|entry| entry.phase == Phase::Ending);
    Ok(())
}

/// Whether the current phase is of this kind, and the `ordinal`th such phase
/// that began this turn.
fn in_phase(txn: &RulesTxn, kind: PhaseKind, ordinal: Option<NonZeroU32>) -> bool {
    let of_kind = |phase: Phase| match kind {
        PhaseKind::Beginning => phase == Phase::Beginning,
        PhaseKind::Main => matches!(phase, Phase::PrecombatMain | Phase::PostcombatMain),
        PhaseKind::Combat => phase == Phase::Combat,
    };
    let turn = turn(txn);
    of_kind(turn.step.phase())
        && ordinal.is_none_or(|ordinal| {
            let begun = turn.schedule.begun.iter();
            begun.filter(|entry| of_kind(entry.phase)).count() == ordinal.get() as usize
        })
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
        && txn.has_land_play_allowance(player)?
        && !txn.land_play_prohibited(player, current.zone)?)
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
        && (object.zone == (Zone::Hand { owner: player })
            || txn.may_play_land_with_permission(player, object, face)?)
        && !txn.land_play_prohibited(player, object.zone)?)
}
fn play_land(
    txn: &mut RulesTxn,
    player: PlayerId,
    decision_id: u64,
    card: CardId,
    face: CardFace,
    under: Option<mtg_view::Under<ObjectId>>,
) -> Result<(), String> {
    txn.validate_land_face(player, card, face)?;
    let object = txn.object_id(card).ok_or("missing land source")?;
    let ways = casting::land_ways(txn, player, txn.current(object)?, face)?;
    let permission = match ways.into_iter().find(|way| way.under == under) {
        Some(way) => casting::recorded_land_permission(txn, way.id),
        None if under.is_none() && txn.current(object)?.zone == (Zone::Hand { owner: player }) => {
            None
        }
        None => return Err("missing or used play permission".into()),
    };
    let tapped =
        casting::enters_tapped(txn, permission.as_ref(), player, txn.current(object)?, face)?;
    txn.begin_battlefield_entry(
        object,
        BatchCause::LandPlay {
            player,
            decision_id,
            source: object,
            face,
            permission,
        },
        Frame::Priority,
        tapped,
    )
}
fn transition_turn_step(txn: &mut RulesTxn) -> Result<(), String> {
    if !txn.state.rules.stack.is_empty() || txn.state.rules.pending.is_some() {
        return Err("unsupported phase transition boundary".into());
    }
    let advance = Box::new(order::advance(txn)?);
    let mut children = txn
        .live_players()
        .into_iter()
        .map(|player| EventGroup::Occurrence {
            proposed: ProposedEvent::ClearMana { player, all: false },
        })
        .collect::<Vec<_>>();
    children.push(EventGroup::Occurrence {
        proposed: ProposedEvent::TurnTransition { advance },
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
            // CR 502.2-502.3, 702.145c: before anything untaps.
            day_night::check_previous_turn(txn)?;
            day_night::follow(txn)?;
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
            let remaining = (txn.seating().after(txn.state.rules.turn_owner))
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
