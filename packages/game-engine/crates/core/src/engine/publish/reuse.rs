//! The reuse path of publication: the record of what the last publication
//! read, the test that the current rules still project the same rows, and
//! the refresh of the fields a view shows that may still differ.
use crate::engine::*;

/// What the last publication read: the rules it projected and each viewer's
/// knowledge as that publication left it. A derived accelerator, never state.
/// It shares the state's tables, so a later write to any of them allocates a
/// copy and this record keeps exactly what was published.
pub struct Published {
    pub(super) rules: RulesState,
    pub(super) cache: visibility::ProjectionCache,
    knowledge: ViewerSlots,
}
#[cfg(debug_assertions)]
impl Published {
    pub(super) fn last_view_for(
        &self,
        viewer: usize,
    ) -> Option<&stored_history::StoredPermittedView> {
        self.knowledge
            .get(viewer)
            .and_then(|k| k.last_view.as_ref())
    }
}

impl Frame {
    /// True when this frame, with every frame it resumes, shows no view
    /// anything: no reveal, look, offer, choice list or resolving invocation.
    /// Two such frames differ, for a view, only in whether priority is held.
    /// Every variant is named: a new frame must be classified here.
    fn shows_nothing<'a>(&'a self, mut frames: &'a [Frame]) -> bool {
        let mut frame = self;
        loop {
            match frame {
                Frame::Priority
                | Frame::Transition
                | Frame::EnterStep
                | Frame::CleanupClear
                | Frame::Damage
                | Frame::Draw
                | Frame::TurnDraw { .. }
                | Frame::Attackers
                | Frame::Blockers { remaining: _ } => return true,
                Frame::Stabilize {
                    resume,
                    cleanup: _,
                    changed: _,
                } => {
                    let Some(parent) = frames.get(resume.0) else {
                        return false;
                    };
                    frame = parent;
                    frames = &frames[..resume.0];
                }
                Frame::BattlefieldEntry { entry: _ }
                | Frame::LinkedReturn { group: _ }
                | Frame::ReplacementOrder { order: _ }
                | Frame::Kernel { task: _ }
                | Frame::SettleBatch { .. }
                | Frame::ManaSourceChoice {
                    player: _,
                    source: _,
                    scope: _,
                    resume: _,
                }
                | Frame::LegendRule {
                    resume: _,
                    groups: _,
                    kept: _,
                }
                | Frame::RevealAsDrawn {
                    player: _,
                    object: _,
                    batch: _,
                    ability: _,
                    resume: _,
                }
                | Frame::UntapStep { choice: _ }
                | Frame::ChooseModes { cast: _ }
                | Frame::AdditionalCosts { cast: _ }
                | Frame::AnnounceX { cast: _ }
                | Frame::AnnounceCounterRemoval { cast: _ }
                | Frame::HybridCost { cast: _ }
                | Frame::SacrificeCost { cast: _ }
                | Frame::ChosenObjectCost {
                    cast: _,
                    counter_source: _,
                }
                | Frame::ResolutionPayment {
                    frame: _,
                    payment: _,
                }
                | Frame::SpecialAction { payment: _ }
                | Frame::DeclarationPayment { payment: _ }
                | Frame::ManaAbility { activation: _ }
                | Frame::ManaTrigger { mana: _ }
                | Frame::Setup
                | Frame::CounterPlacement { transaction: _ }
                | Frame::TriggerOrder { placement: _ }
                | Frame::TriggerTargets {
                    placement: _,
                    stack_id: _,
                }
                | Frame::TriggerDivide {
                    placement: _,
                    stack_id: _,
                }
                | Frame::EntityTargets { cast: _ }
                | Frame::Divide { cast: _ }
                | Frame::StackTargets { cast: _ }
                | Frame::PlayerTargets { cast: _ }
                | Frame::SpendMana { cast: _ }
                | Frame::ResolutionChoice {
                    frame: _,
                    choice: _,
                }
                | Frame::CommanderReturn {
                    object: _,
                    destination: _,
                    continuation: _,
                }
                | Frame::DamageChoice { source: _ }
                | Frame::Discard {
                    player: _,
                    count: _,
                }
                | Frame::Targets { cast: _ }
                | Frame::Mana { cast: _ }
                | Frame::Payment { .. }
                | Frame::Resolve { frame: _ }
                | Frame::Fault { reason: _ }
                | Frame::Finished { winner: _ } => return false,
            }
        }
    }
}

impl Published {
    pub(super) fn of(state: &State, cache: visibility::ProjectionCache) -> Self {
        Self {
            rules: state.rules.clone(),
            cache,
            knowledge: state.knowledge.visibility.clone(),
        }
    }

    /// True when `rules` projects the same rows, handles and public tables as
    /// the published rules: every field is equal except those no projection
    /// reads, and the priority, turn step and view-neutral frame that the
    /// reuse path refreshes itself. Both states are destructured in full, so
    /// a new rules field must be classified here before this compiles.
    fn projects_same_rows(&self, rules: &RulesTables) -> bool {
        let RulesTables {
            retained_auxiliary_charge: _,
            // Decision identity and execution counters: token keys read the
            // revision, no projection does.
            revision: _,
            rule_steps: _,
            room: _,
            players,
            objects,
            active,
            turn_owner,
            turn,
            history,
            timestamps,
            // Refreshed by the reuse path together with the frame.
            priority: _,
            passes: _,
            next_stack_id,
            stack,
            frames,
            frame,
            pending: _,
            next_batch_id: _,
            next_event_sequence: _,
            cold,
        } = rules;
        let was = &self.rules;
        // Cheapest and most often different first. The large tables compare
        // by shared allocation before they compare by value.
        let hot_same = (frames == &was.frames && *frame == was.frame
            || (frame.shows_nothing(frames) && was.frame.shows_nothing(&was.frames)))
            && objects.shares_rows(&was.objects)
            && Shared::same(stack, &was.stack)
            // Rows show whether an object entered this turn; the step and the
            // land count are refreshed by the reuse path, except that kept mana
            // empties at Cleanup (CR 514.2) and changes `VisiblePlayer::emptying_mana`.
            && turn.number == was.turn.number
            && ((turn.step == TurnStep::Cleanup) == (was.turn.step == TurnStep::Cleanup)
                || players.iter().all(|p| p.kept_mana.is_empty()))
            && *active == was.active
            && *turn_owner == was.turn_owner
            && *players == was.players
            && *history == was.history
            && *timestamps == was.timestamps
            && *next_stack_id == was.next_stack_id;
        if !hot_same {
            return false;
        }
        if Shared::same(cold, &was.cold) {
            return true;
        }
        let ColdRules {
            // Shown only in the turn, which the reuse path refreshes.
            turn_order: _,
            mana_ability_uses,
            activation_uses: _,
            trigger_uses: _,
            action_uses: _,
            tokens,
            emblems,
            typed_fault: _,
            match_state,
            effects,
            pending_effects,
            next_effect_id,
            next_damage_transaction_id,
            random_outcomes,
            // Read only when an outcome is recorded, which changes the list.
            next_random_outcome: _,
            votes,
            // Read only when a vote begins, which changes the list.
            next_vote: _,
            pending_triggers,
            departed_facts,
            // Delayed-trigger rows (controller, event, capture) are fixed at
            // registration; a row appears or retires with a stack or turn
            // change, and its targets' zones are read from `objects`.
            resolution_triggers: _,
            next_trigger_id,
            libraries,
            graveyards,
            combat,
            combat_declared,
            combat_entrants,
            combat_defenders,
            assign_as_unblocked,
            damage_choices,
            defender_damage_choices,
            first_strike_participants,
            blocking_creatures,
            cleanup_repeat,
            simultaneous_losses,
            losing_players,
            cards,
            monarch,
            day_night,
            // Read by the untap step only.
            previous_turn_owner: _,
            citys_blessing,
            original_seating,
            play_permission_uses,
            commanders,
            commander_returns,
            linked_exile,
            linked_returns: _,
            // A queued concession and an accepted input suppress the decision
            // token only; the departure itself changes players and objects.
            pending_concessions: _,
            detached,
            // Empty between rule steps.
            replacement_bodies: _,
            interrupted,
        } = &**cold;
        Shared::same(effects, &was.effects)
            && *pending_effects == was.pending_effects
            && Shared::same(libraries, &was.libraries)
            && Shared::same(graveyards, &was.graveyards)
            && Arc::ptr_eq(cards, &was.cards)
            && Arc::ptr_eq(tokens, &was.tokens)
            && *emblems == was.emblems
            && *monarch == was.monarch
            && *day_night == was.day_night
            && *citys_blessing == was.citys_blessing
            && *pending_triggers == was.pending_triggers
            && *departed_facts == was.departed_facts
            && *random_outcomes == was.random_outcomes
            && *votes == was.votes
            && *combat == was.combat
            && *combat_declared == was.combat_declared
            && *combat_entrants == was.combat_entrants
            && *combat_defenders == was.combat_defenders
            && *commanders == was.commanders
            && *commander_returns == was.commander_returns
            && *linked_exile == was.linked_exile
            && *match_state == was.match_state
            && *mana_ability_uses == was.mana_ability_uses
            && *assign_as_unblocked == was.assign_as_unblocked
            && *damage_choices == was.damage_choices
            && *defender_damage_choices == was.defender_damage_choices
            && *first_strike_participants == was.first_strike_participants
            && *blocking_creatures == was.blocking_creatures
            && *cleanup_repeat == was.cleanup_repeat
            && *simultaneous_losses == was.simultaneous_losses
            && *losing_players == was.losing_players
            && *original_seating == was.original_seating
            && *play_permission_uses == was.play_permission_uses
            && *detached == was.detached
            && *interrupted == was.interrupted
            && *next_effect_id == was.next_effect_id
            && *next_damage_transaction_id == was.next_damage_transaction_id
            && *next_trigger_id == was.next_trigger_id
    }

    pub(super) fn same_viewer(&self, viewer: usize, state: &State) -> bool {
        self.knowledge
            .get(viewer)
            .zip(state.knowledge.visibility.get(viewer))
            .is_some_and(|(old, current)| Shared::same(old, current))
    }

    /// True when no viewer's knowledge was written since this publication.
    fn knowledge_untouched(&self, knowledge: &KnowledgeState) -> bool {
        self.knowledge.len() == knowledge.visibility.len()
            && self
                .knowledge
                .iter()
                .zip(&knowledge.visibility)
                .all(|(was, now)| Shared::same(was, now))
    }
}

impl RulesTxn {
    /// The reuse path. Returns false, having changed nothing, unless every
    /// viewer's last view still shows the rows of the current rules.
    #[inline]
    pub(super) fn republish_rows(&mut self, decider: Option<&Decider>) -> Result<bool, String> {
        republish_rows(self, decider)
    }
}

fn republish_rows(txn: &mut RulesTxn, decider: Option<&Decider>) -> Result<bool, String> {
    let Some(published) = &txn.published else {
        return Ok(false);
    };
    let state = &txn.state;
    if !published.knowledge_untouched(&state.knowledge)
        || !published.projects_same_rows(&state.rules)
        || state
            .knowledge
            .visibility
            .iter()
            .any(|knowledge| knowledge.last_view.is_none())
    {
        return Ok(false);
    }
    let revision = state.rules.revision;
    let priority = matches!(state.rules.frame, Frame::Priority).then_some(state.rules.priority);
    let turn = Shared::new(turns::order::visible_turn(txn)?);
    for v in 0..state.knowledge.visibility.len() {
        let knowledge = &txn.state.knowledge.visibility[v];
        let key = decider
            .filter(|decider| decider.player.0 as usize == v)
            .map(|decider| (revision, decider.reason.code()));
        let last = knowledge
            .last_view
            .as_ref()
            .ok_or("missing published view")?;
        let choosing = txn.view_choosing(PlayerId(v as u8), decider);
        let view = (last.priority != priority
            || last.passed != txn.state.rules.passes
            || last.turn != turn
            || last.choosing != choosing)
            .then(|| {
                last.with_header(
                    priority,
                    txn.state.rules.passes.clone(),
                    turn.clone(),
                    choosing,
                )
            });
        if view.is_none() && knowledge.decision_key() == key {
            // Nothing to write: this viewer's knowledge stays shared.
            continue;
        }
        let knowledge = &mut *txn.state.knowledge.visibility[v];
        knowledge.set_decision_key(v, key)?;
        if let Some(view) = view {
            knowledge.record_view(view)?;
        }
    }
    Ok(true)
}
