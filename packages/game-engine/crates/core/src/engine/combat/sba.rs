//! State-based action sweeps, stabilization waves, creature/player loss checks, and game end.

use std::collections::BTreeSet;

use mtg_contracts::kir::PlayerAction;
use mtg_contracts::{CardFace, CardKind, KeywordAbility, Quantity};

use crate::engine::{
    BatchCause, BatchCompletion, CardId, Characteristics, Event, Frame, Object, ObjectId, PlayerId,
    PlayerLossReason, ProposedEvent, RulesTxn, Zone,
};

use super::CreatureLossReason;

impl RulesTxn {
    #[inline]
    pub(super) fn stabilization_wave(
        &mut self,
        resume: Frame,
        cleanup: bool,
        changed: bool,
    ) -> Result<(), String> {
        stabilization_wave(self, resume, cleanup, changed)
    }

    #[inline]
    pub(crate) fn stabilization_wave_with_legends(
        &mut self,
        resume: Frame,
        cleanup: bool,
        changed: bool,
        kept: Option<Vec<ObjectId>>,
    ) -> Result<(), String> {
        stabilization_wave_with_legends(self, resume, cleanup, changed, kept)
    }

    #[inline]
    pub(in crate::engine) fn creature_sba_reason(
        &self,
        object: ObjectId,
    ) -> Result<Option<CreatureLossReason>, String> {
        creature_sba_reason(self, object)
    }

    #[inline]
    fn creature_sba_reason_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Option<CreatureLossReason>, String> {
        creature_sba_reason_with_sources(self, object, sources)
    }

    /// CR 702.12b, 704.5g-h: whether damage would destroy this creature if it
    /// were not indestructible.
    pub(in crate::engine) fn outlives_damage(&self, object: ObjectId) -> bool {
        matches!(creature_sba(self, object, None), Ok(Some((_, true))))
    }

    #[inline]
    pub(in crate::engine) fn consume_checked_deathtouch(
        &mut self,
        checked: &[ObjectId],
    ) -> Result<(), String> {
        consume_checked_deathtouch(self, checked)
    }

    #[inline]
    pub(in crate::engine) fn finish_if_ended(&mut self) -> Result<bool, String> {
        finish_if_ended(self)
    }

    #[inline]
    pub(in crate::engine) fn finish_game(&mut self, winner: PlayerId) -> Result<(), String> {
        finish_game(self, winner)
    }
}

fn stabilization_wave(
    txn: &mut RulesTxn,
    resume: Frame,
    cleanup: bool,
    changed: bool,
) -> Result<(), String> {
    txn.stabilization_wave_with_legends(resume, cleanup, changed, None)
}
/// What one check of the state-based actions finds (CR 704.3). Finding
/// changes nothing; [`stabilization_wave_with_legends`] settles it.
pub(in crate::engine) struct StateBasedFindings {
    /// CR 704.5j: each group its controller keeps one of.
    pub(in crate::engine) legends: Vec<Vec<ObjectId>>,
    /// Every other action, in settlement order, player losses last.
    pub(in crate::engine) occurrences: Vec<ProposedEvent>,
    /// The deathtouch marks this check consumes.
    pub(super) checked_deathtouch: Vec<ObjectId>,
    /// CR 704.5b: players who can't lose, whose failed draw this check spends.
    spent_draws: Vec<PlayerId>,
}
/// CR 704.3: everything a check finds now, no legend being chosen yet.
pub(in crate::engine) fn find_state_based_actions(
    txn: &RulesTxn,
) -> Result<StateBasedFindings, String> {
    let battlefield = present_battlefield(txn);
    let legends = txn.legend_groups_on(&battlefield)?;
    state_based_sweep(txn, battlefield, legends, None)
}
pub(super) fn present_battlefield(txn: &RulesTxn) -> Vec<&Object> {
    let bf_cards = txn.state.rules.battlefield_cards();
    let mut battlefield: Vec<&Object> = Vec::with_capacity(bf_cards.len());
    for card in bf_cards {
        if let Some(o) = txn.state.rules.objects.get(card)
            && o.present_on_battlefield()
        {
            battlefield.push(o);
        }
    }
    battlefield
}
fn stabilization_wave_with_legends(
    txn: &mut RulesTxn,
    resume: Frame,
    cleanup: bool,
    changed: bool,
    kept: Option<Vec<ObjectId>>,
) -> Result<(), String> {
    let battlefield = present_battlefield(txn);
    let groups = txn.legend_groups_on(&battlefield)?;
    if kept.is_none() && !groups.is_empty() {
        let parent = txn.save_frame(resume);
        txn.rules_mut_preserving_layers().frame = Frame::LegendRule {
            resume: txn.save_frame(Frame::Stabilize {
                resume: parent,
                cleanup,
                changed,
            }),
            groups,
            kept: vec![],
        };
        return Ok(());
    }
    let StateBasedFindings {
        occurrences,
        checked_deathtouch,
        spent_draws,
        ..
    } = state_based_sweep(txn, battlefield, groups, kept.as_deref())?;
    for p in spent_draws {
        txn.rules_mut().players[p.0 as usize].failed_draw = false;
    }
    if occurrences.is_empty() {
        txn.consume_checked_deathtouch(&checked_deathtouch)?;
        if !txn.state.rules.commander_returns.is_empty() {
            let parent = txn.save_frame(resume.clone());
            if txn.offer_commander_sba(Frame::Stabilize {
                resume: parent,
                cleanup,
                changed,
            })? {
                return Ok(());
            }
        }
        // CR 603.8: with the state-based actions settled, the game checks its
        // state triggers before any trigger is put on the stack.
        txn.collect_state_triggers()?;
        // CR 725.1c, 725.1f: while an effect ends the turn, triggers wait for
        // the cleanup step and nobody gets priority.
        let ending = txn.state.rules.turn.ending;
        let resume = match resume {
            Frame::Priority if ending => Frame::Transition,
            resume => resume,
        };
        if !ending
            && !txn.state.rules.pending_triggers.is_empty()
            && txn.begin_trigger_placement(resume.clone(), cleanup, changed)?
        {
            return Ok(());
        }
        debug_assert!(
            txn.state
                .rules
                .objects
                .values()
                .all(|o| o.zone != Zone::Battlefield || !o.deathtouch_damage)
        );
        if cleanup && changed {
            let rules = txn.rules_mut_preserving_layers();
            rules.cleanup_repeat = true;
            rules.frame = Frame::Priority;
        } else {
            txn.rules_mut_preserving_layers().frame = resume;
        }
        if cleanup && changed && matches!(txn.state.rules.frame, Frame::Priority) {
            txn.rules_mut_preserving_layers().priority = txn
                .state
                .rules
                .active
                .or_else(|| txn.next_live(txn.state.rules.turn_owner))
                .ok_or("no stabilization priority")?;
        }
        if matches!(txn.state.rules.frame, Frame::Priority)
            && txn.state.rules.pending.is_none()
            && txn.state.rules.pending_concessions.is_empty()
            && txn.all_live_passed()
        {
            txn.begin_resolution()?;
        }
        return Ok(());
    }
    // CR 704.3/704.5: capture the whole wave before removal or winner tests.
    // All constituent changes commit in this single atomic rules unit.
    let parent = txn.save_frame(resume);
    let resume = txn.save_frame(Frame::Stabilize {
        resume: parent,
        cleanup,
        changed: true,
    });
    txn.settle_event_batch(
        BatchCause::StateBased,
        occurrences,
        BatchCompletion::StateBased {
            resume,
            checked: checked_deathtouch,
            kept: kept.unwrap_or_default(),
        },
    )
}
struct BattlefieldSweep<'a> {
    checked_deathtouch: Vec<ObjectId>,
    occurrences: Vec<ProposedEvent>,
    attachment_candidates: Vec<(&'a Object, std::borrow::Cow<'a, Characteristics>)>,
    annihilation_candidates: Vec<&'a Object>,
}
fn sweep_battlefield_objects<'a>(
    txn: &'a RulesTxn,
    battlefield: Vec<&'a Object>,
    sources: &[CardId],
    pt_layer_idle: bool,
) -> Result<BattlefieldSweep<'a>, String> {
    let type_layer_empty = txn.global_types()?.is_empty();
    let no_copies = txn.state.rules.copy_effects().is_empty();
    let min_token_id = txn.state.rules.min_token_id();
    let mut checked_deathtouch = Vec::new();
    let mut occurrences = Vec::new();
    let mut planeswalker_moves = Vec::new();
    let mut attachment_candidates = Vec::new();
    let mut annihilation_candidates = Vec::new();
    for o in battlefield {
        if o.deathtouch_damage {
            checked_deathtouch.push(o.id);
        }
        if o.plus_one_counters > Quantity::zero() && !o.counters.is_empty() {
            annihilation_candidates.push(o);
        }
        let fast_def = if type_layer_empty
            && no_copies
            && o.face_down.is_none()
            && o.copy.is_none()
            && o.id.card.0 < min_token_id
            && o.id.face == CardFace::Front
            && o.transforms == 0
        {
            txn.card_definition(o.id.card)
                .ok()
                .filter(|def| def.room.is_none())
        } else {
            None
        };
        let current = match fast_def {
            Some(def) => std::borrow::Cow::Borrowed(&def.characteristics),
            None => txn.structural_characteristics(o.id)?,
        };
        let is_enchantment = current.has_type(CardKind::Enchantment);
        let is_creature = current.has_type(CardKind::Creature);
        let is_artifact = current.has_type(CardKind::Artifact);
        // CR 704.5i: zero loyalty is a graveyard move, independent of
        // destruction, and the one way this permanent leaves in the wave.
        if o.loyalty_counters == Quantity::zero() && current.has_type(CardKind::Planeswalker) {
            planeswalker_moves.push(ProposedEvent::Move {
                object: o.id,
                destination: Zone::Graveyard {
                    owner: txn
                        .card_owner(o.id.card)
                        .ok_or("missing planeswalker owner")?,
                },
            });
        } else if current.is_saga()
            && let Some(sacrifice) = txn.saga_sacrifice(o, Some(sources))?
        {
            occurrences.push(sacrifice);
        } else if is_creature {
            let healthy_fast = pt_layer_idle
                && o.marked_damage == Quantity::zero()
                && !o.deathtouch_damage
                && o.plus_one_counters == Quantity::zero()
                && o.counters.is_empty()
                && current
                    .toughness
                    .as_ref()
                    .is_some_and(|t| *t > Quantity::zero())
                && fast_def
                    .ok_or(())
                    .or_else(|_| txn.copiable_definition(o.id).map_err(|_| ()))
                    .is_ok_and(|def| {
                        !def.static_abilities.iter().any(|a| {
                            matches!(
                                a.effect,
                                mtg_contracts::kir::StaticEffect::DefinePowerToughness { .. }
                            )
                        })
                    });
            if !healthy_fast
                && let Some(reason) = txn.creature_sba_reason_with_sources(o.id, Some(sources))?
            {
                occurrences.push(ProposedEvent::StateBasedGraveyard {
                    object: o.id,
                    reason,
                });
            }
        }
        if o.attached_to.is_some() || is_enchantment || is_artifact {
            attachment_candidates.push((o, current));
        }
    }
    occurrences.extend(planeswalker_moves);
    Ok(BattlefieldSweep {
        checked_deathtouch,
        occurrences,
        attachment_candidates,
        annihilation_candidates,
    })
}
/// The one state-based sweep. `kept` names the legend each group keeps;
/// without it the groups are only reported.
fn state_based_sweep(
    txn: &RulesTxn,
    battlefield: Vec<&Object>,
    legends: Vec<Vec<ObjectId>>,
    kept: Option<&[ObjectId]>,
) -> Result<StateBasedFindings, String> {
    // Freeze the CR 702.2b/704.5h observation window before deciding SBAs.
    // CR 704.3 repeats checks, not old damage. Marks remain until CR 514.2.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    // Nothing changes during this sweep: collect battlefield permanents and
    // index static sources once.
    let sources = txn.static_source_index();
    let summary = txn.static_summary();
    let pt_layer_idle = !summary.unresolved
        && !summary.layer_pt_set
        && !summary.layer_pt_mod
        && txn.state.rules.effects.is_empty();
    let BattlefieldSweep {
        checked_deathtouch,
        mut occurrences,
        attachment_candidates,
        annihilation_candidates,
    } = sweep_battlefield_objects(txn, battlefield, sources, pt_layer_idle)?;
    // CR 704.5j: put the unchosen legends into their owners' graveyards.
    // This is neither destruction nor sacrifice (CR 701.8/701.21).
    for group in legends.iter().filter(|_| kept.is_some()) {
        let keep = kept
            .and_then(|kept| kept.iter().find(|id| group.contains(id)))
            .ok_or("missing legend keep choice")?;
        for object in group.iter().filter(|id| *id != keep) {
            occurrences.push(ProposedEvent::Move {
                object: *object,
                destination: Zone::Graveyard {
                    owner: txn.card_owner(object.card).ok_or("missing legend owner")?,
                },
            });
        }
    }
    for (o, current) in &attachment_candidates {
        txn.attachment_sba_for(o, current, &mut occurrences)?;
    }
    crate::engine::attachments::older_roles(txn, &attachment_candidates, &mut occurrences)?;
    occurrences.extend(
        annihilation_candidates
            .into_iter()
            .filter_map(RulesTxn::annihilation),
    );
    // CR 704.3: one event per permanent and check; the repeated check finds
    // what still applies. Leaving comes first, so it wins.
    let mut settled = BTreeSet::new();
    occurrences.retain(|event| match event {
        ProposedEvent::StateBasedGraveyard { object, .. }
        | ProposedEvent::Move { object, .. }
        | ProposedEvent::Sacrifice { object, .. }
        | ProposedEvent::Attach { object, .. }
        | ProposedEvent::RemoveCounters { object, .. } => settled.insert(*object),
        _ => true,
    });
    // CR 111.7/704.5d-e: the previous movement already collected dies
    // triggers using lookback. Ceasing is its own next SBA wave.
    if !txn.state.rules.tokens.is_empty() {
        occurrences.extend(
            txn.state
                .rules
                .tokens
                .keys()
                .filter_map(|card| txn.state.rules.objects.get(card))
                .filter_map(|o| txn.cessation(o)),
        );
    }
    occurrences.extend(crate::engine::marks::starting_engines(txn)?);
    occurrences.extend(crate::engine::dungeons::finished(txn));
    let may_restrict_loss =
        summary.unresolved || summary.player_restrictions || !txn.state.rules.effects.is_empty();
    let mut spent_draws = vec![];
    for p in txn.live_players() {
        // CR 104.3, 101.2: a player who can't lose the game doesn't, by
        // any state-based action. Life, poison and commander damage persist
        // (CR 104.3b, c, j), so that player loses at the first check after
        // the rule stops applying.
        if may_restrict_loss && txn.player_restricted(p, PlayerAction::LoseGame)? {
            // CR 704.5b: an empty-library draw counts only until the next
            // check, so this check consumes it.
            if txn.state.rules.players[p.0 as usize].failed_draw {
                spent_draws.push(p);
            }
            continue;
        }
        if let Some(reason) = loss_reason(txn, p) {
            occurrences.push(ProposedEvent::Lose { player: p, reason });
        }
    }
    Ok(StateBasedFindings {
        legends,
        occurrences,
        checked_deathtouch,
        spent_draws,
    })
}
/// CR 704.5a-c, 903.10a: why `player` loses unless a rule says it can't.
pub(super) fn loss_reason(txn: &RulesTxn, player: PlayerId) -> Option<PlayerLossReason> {
    let x = &txn.state.rules.players[player.0 as usize];
    let poison = x.counter_count(mtg_contracts::kir::PlayerCounterKind::Poison);
    if !x.life.is_positive() {
        Some(PlayerLossReason::Life)
    } else if poison >= Quantity::from(10) {
        Some(PlayerLossReason::Poison)
    } else if x.failed_draw {
        Some(PlayerLossReason::FailedDraw)
    } else {
        let lethal = (txn.state.rules.commanders).has_lethal_commander_damage(player);
        lethal.then_some(PlayerLossReason::CommanderDamage)
    }
}
fn creature_sba_reason(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Option<CreatureLossReason>, String> {
    txn.creature_sba_reason_with_sources(object, None)
}
fn creature_sba_reason_with_sources(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Option<CreatureLossReason>, String> {
    // CR 702.12b/704.5g-h: ignore destructive SBAs entirely.
    let found = creature_sba(txn, object, sources)?;
    Ok(found.and_then(|(reason, indestructible)| (!indestructible).then_some(reason)))
}
/// Why the state-based actions would remove a creature, and whether it is
/// indestructible and stays.
fn creature_sba(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Option<(CreatureLossReason, bool)>, String> {
    // One derivation decides "battlefield creature" and supplies toughness.
    let Ok(o) = txn.current(object) else {
        return Ok(None);
    };
    if !o.present_on_battlefield() {
        return Ok(None);
    }
    // CR 704.5f-h: the toughness, damage and deathtouch SBAs apply only to creatures.
    if !txn
        .structural_characteristics(object)?
        .has_type(CardKind::Creature)
    {
        return Ok(None);
    }
    let characteristics = txn.characteristics_with_sources(object, sources)?;
    let toughness = characteristics.toughness.ok_or("missing toughness")?;
    if toughness <= Quantity::zero() {
        return Ok(Some((CreatureLossReason::ZeroToughness, false)));
    }
    let reason = if o.marked_damage >= toughness {
        CreatureLossReason::LethalDamage
    } else if o.deathtouch_damage {
        CreatureLossReason::Deathtouch
    } else {
        return Ok(None);
    };
    let keywords = txn.current_keywords_with_sources(object, sources)?;
    Ok(Some((
        reason,
        keywords.contains(&KeywordAbility::Indestructible),
    )))
}
fn consume_checked_deathtouch(txn: &mut RulesTxn, checked: &[ObjectId]) -> Result<(), String> {
    let objects = checked
        .iter()
        .copied()
        .filter(|id| {
            txn.current(*id)
                .is_ok_and(|o| o.present_on_battlefield() && o.deathtouch_damage)
        })
        .collect::<Vec<_>>();
    if !objects.is_empty() {
        txn.commit(
            ProposedEvent::ClearDamage {
                objects,
                marked: false,
            },
            BatchCause::DeathtouchCheck,
        )?;
    }
    Ok(())
}
fn finish_if_ended(txn: &mut RulesTxn) -> Result<bool, String> {
    let mut live = txn.live_players();
    // CR 104.3a: a player who conceded has lost, though their departure waits.
    let conceding = &txn.state.rules.pending_concessions;
    if !conceding.is_empty() && live.len() <= conceding.len() + 1 {
        let lost = |&player: &PlayerId| (player, PlayerLossReason::Conceded);
        let losses: Vec<_> = conceding.iter().map(lost).collect();
        txn.apply_simultaneous_losses(&losses, None)?;
        live = txn.live_players();
    }
    if live.len() <= 1 {
        txn.undo_declaration_taps()?;
    }
    match live.as_slice() {
        [] => {
            txn.rules_mut().pending = None;
            txn.rules_mut().pending_concessions.clear();
            txn.rules_mut().frame = Frame::Draw;
            txn.record_event(Event::GameDrawn)?;
            Ok(true)
        }
        [winner] => {
            finish_game(txn, *winner)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}
/// CR 104.1, 104.2: the game ends at once with `winner` as its winner.
fn finish_game(txn: &mut RulesTxn, winner: PlayerId) -> Result<(), String> {
    txn.rules_mut().pending = None;
    txn.rules_mut().pending_concessions.clear();
    txn.rules_mut().frame = Frame::Finished { winner };
    txn.rules_mut().priority = winner;
    txn.record_event(Event::GameWon { winner })
}
