//! Continuous-effect lifecycle, creation, and cleanup events.
use std::collections::BTreeSet;

use mtg_contracts::kir::{Fixed, Lasting, Lasts, ReplacedEvent, Until, Verb};

use crate::engine::effects::{
    Binder, EffectId, ResolvedEffect, ResolvedEffectKind, characteristics, instruction_until,
};
use crate::engine::kir::{Task, exchanged, exchanged_control};
use crate::engine::{
    BodyCause, CopiedValues, CopyEnd, EventFacts, Frame, ObjectId, ProposedEvent, Quantity,
    Resolving, RuleFault, RulesTables, RulesTxn, StackKind, Zone, kernel, marks, replacement,
};
use mtg_contracts::marks::MarkEnd;

impl RulesTxn {
    /// CR 500.5a, 511.2, 725.2d: as the combat phase ends, every effect
    /// "until end of combat" ends. The ended effects, in creation order.
    #[inline]
    pub(in crate::engine) fn expire_end_of_combat(&mut self) -> Vec<EffectId> {
        expire_end_of_combat(self)
    }

    /// CR 611.2b: end each started "as long as" effect whose bound is false
    /// and start each pending one whose bound holds. Every bound is read from
    /// the same state, after an event batch and outside layer application,
    /// before any effect is removed or started, so one ending cannot reorder
    /// another. An ended effect is removed and never starts again. Whether
    /// anything ended or started.
    #[inline]
    pub(in crate::engine) fn end_durations(&mut self) -> Result<bool, String> {
        end_durations(self)
    }

    #[inline]
    pub(in crate::engine) fn reserve_effect_slot(&mut self) -> Result<(), String> {
        reserve_effect_slot(self)
    }

    #[inline]
    pub(in crate::engine) fn apply_effect_event(
        &mut self,
        event: &ProposedEvent,
        common: Option<&Self>,
    ) -> Result<EventFacts, String> {
        apply_effect_event(self, event, common, None)
    }
}

fn expire_end_of_combat(txn: &mut RulesTxn) -> Vec<EffectId> {
    let ended = txn
        .state
        .rules
        .effects
        .iter()
        .filter(|e| e.duration.until == Until::EndOfCombat)
        .map(|e| e.id)
        .collect();
    txn.rules_mut()
        .effects
        .retain(|e| e.duration.until != Until::EndOfCombat);
    txn.end_waiting_rows(|lasts| *lasts.until == Until::EndOfCombat);
    ended
}

fn end_durations(txn: &mut RulesTxn) -> Result<bool, String> {
    let holds = |effect: &ResolvedEffect| -> Result<Option<bool>, String> {
        let Until::AsLongAs { cond } = &effect.duration.until else {
            return Ok(None);
        };
        txn.evaluate_condition(&Binder::lasting(effect), cond)
            .map(Some)
    };
    let mut ended = BTreeSet::new();
    for effect in txn.state.rules.effects.iter() {
        if !effect.over() && holds(effect)? == Some(false) {
            ended.insert(effect.id);
        }
    }
    let mut started = BTreeSet::new();
    for effect in &txn.state.rules.pending_effects {
        if holds(effect)? == Some(true) {
            started.insert(effect.id);
        }
    }
    if ended.is_empty() && started.is_empty() {
        return Ok(false);
    }
    let rules = txn.rules_mut();
    end_effects(rules, |effect| ended.contains(&effect.id));
    start_pending(rules, |effect| started.contains(&effect.id));
    Ok(true)
}

/// Ends the effects `ends` names in the middle of a turn.
pub(in crate::engine) fn end_effects(
    rules: &mut RulesTables,
    ends: impl Fn(&ResolvedEffect) -> bool,
) {
    rules.effects.retain_mut(|effect| {
        let ended = ends(effect);
        match &mut effect.kind {
            ResolvedEffectKind::Permit { over, .. } => {
                *over |= ended;
                true
            }
            _ => !ended,
        }
    });
}

/// Start the waiting effects `starts` names. Effects stay in creation order
/// (CR 613.7).
pub(in crate::engine) fn start_pending(
    rules: &mut RulesTables,
    starts: impl Fn(&ResolvedEffect) -> bool,
) {
    let (starting, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut rules.pending_effects)
        .into_iter()
        .partition(starts);
    rules.pending_effects = waiting;
    for effect in starting {
        let at = rules.effects.partition_point(|e| e.id < effect.id);
        rules.effects.insert(at, effect);
    }
}

fn reserve_effect_slot(txn: &mut RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let requested = rules.effects.len() + rules.pending_effects.len() + 1;
    let capacity = txn.effect_limit();
    if requested > capacity {
        return Err(txn.capacity_error(RuleFault::EffectCapacityExceeded {
            capacity,
            requested,
        }));
    }
    Ok(())
}

pub(in crate::engine::effects) fn install_entry_effect(
    txn: &mut RulesTxn,
    effect: ResolvedEffect,
    successor: ObjectId,
) -> Result<Box<ResolvedEffect>, String> {
    let event = ProposedEvent::CreateEffect {
        effect: Box::new(effect),
    };
    apply_effect_event(txn, &event, None, Some(successor))?
        .effect
        .ok_or_else(|| "missing entrant effect".into())
}

fn apply_effect_event(
    txn: &mut RulesTxn,
    event: &ProposedEvent,
    common: Option<&RulesTxn>,
    entrant: Option<ObjectId>,
) -> Result<EventFacts, String> {
    match event {
        ProposedEvent::CreateEffect { effect } => create_effect_event(txn, effect, common, entrant),
        ProposedEvent::CleanupEffects => cleanup_effects_event(txn),
        _ => Err("not an effects event".into()),
    }
}

fn create_effect_event(
    txn: &mut RulesTxn,
    effect: &ResolvedEffect,
    common: Option<&RulesTxn>,
    entrant: Option<ObjectId>,
) -> Result<EventFacts, String> {
    txn.reserve_effect_slot()?;
    let timestamp = common.unwrap_or(txn).state.rules.timestamps.next();
    if effect.id != EffectId(txn.state.rules.next_effect_id)
        || effect.timestamp != timestamp
        || effect.duration.turn != txn.state.rules.turn.number
        || !txn.seating().has(effect.origin.controller)
        || !txn.handles_fit(
            &effect.origin.source_handles,
            usize::from(effect.origin.source.is_some()),
        )
    {
        return Err("invalid effect creation identity".into());
    }
    // CR 611.2: an effect a kernel task performs is created from
    // the node at the task's address, which its origin records;
    // a top-level instruction's effect has the empty address.
    let (frame, nested, member) = match &txn.state.rules.frame {
        Frame::Resolve { frame } => (frame, None, None),
        Frame::Kernel { task } => (
            txn.kernel_root()?,
            Some(txn.node_at(task)?),
            Some(task.as_ref()),
        ),
        _ => return Err("effect outside resolving instruction".into()),
    };
    if effect.origin.path != member.map_or(&[][..], |task| task.path()) {
        return Err("unbound continuous effect".into());
    }
    let entry = txn.entry(frame.stack_id)?;
    if entry.kind.activated() != effect.origin.activated_ability
        || entry.source != effect.origin.source
        || crate::engine::emblems::ProgramKey::of(txn, entry)? != effect.origin.source_key
        || frame.stack_id != effect.origin.stack_id
        || entry.controller != effect.origin.controller
        || frame.cursor != effect.origin.cursor
    {
        return Err("unbound continuous effect".into());
    }
    let instruction = txn
        .program_for(entry)?
        .instructions
        .get(frame.cursor as usize)
        .ok_or("effect instruction absent")?;
    let (verb, source_block) = nested.map_or_else(
        || (instruction.verb(), instruction.source_block()),
        |(node, source_block)| (node.verb(), source_block),
    );
    if effect.duration.until != instruction_until(verb) {
        return Err("invalid continuous effect facts".into());
    }
    if source_block != effect.origin.source_block {
        return Err("unbound continuous effect".into());
    }
    let produced = verb.is_some_and(|verb| effect.kind.produced_by(verb));
    let valid = valid_effect_creation(txn, frame, member, entrant, verb, effect)?;
    let valid_handles = match &txn.entry(frame.stack_id)?.kind {
        StackKind::Activated { source_handles, .. }
        | StackKind::Triggered { source_handles, .. }
        | StackKind::Body {
            by:
                BodyCause::ManaAbility { source_handles, .. }
                | BodyCause::ManaTrigger { source_handles },
            ..
        } => *source_handles == effect.origin.source_handles,
        StackKind::Spell => {
            txn.entry(frame.stack_id)?.effect_source_handles == effect.origin.source_handles
        }
        StackKind::Body { .. } => false,
    };
    let targets = effect.kind.bound_objects();
    let valid_target_handles = targets.len() <= txn.event_group_limit()
        && txn.handles_fit(&effect.target_handles, targets.len())
        && targets.iter().enumerate().all(|(i, o)| {
            txn.seating().all().all(|viewer| {
                let handle = txn.object_handle_id(viewer, *o).ok();
                handle.is_some() && handle == effect.member_handle(txn.seating(), i, viewer)
            })
        });
    if !produced || !valid || !valid_handles || !valid_target_handles {
        return Err("invalid continuous effect facts".into());
    }
    txn.rules_mut().next_effect_id = txn
        .state
        .rules
        .next_effect_id
        .checked_add(1)
        .ok_or("effect identity limit")?;
    txn.allocate_timestamp(common)?;
    if let ResolvedEffectKind::Copy { targets, .. } = &effect.kind {
        for target in targets {
            txn.forget_copied_choices(target.card);
        }
    }
    // CR 611.2b: an "as long as" effect waits until the end of
    // this batch reads its bound (`end_durations`). One "during a
    // player's next turn" waits for that turn to begin.
    if let Until::AsLongAs { .. } | Until::DuringNextTurn = effect.duration.until {
        txn.rules_mut().pending_effects.push(effect.clone());
    } else {
        txn.rules_mut().effects.push(effect.clone());
    }
    Ok(EventFacts {
        effect: Some(Box::new(effect.clone())),
        ..Default::default()
    })
}

fn valid_effect_creation(
    txn: &RulesTxn,
    frame: &Resolving,
    member: Option<&Task>,
    entrant: Option<ObjectId>,
    verb: Option<&Verb>,
    effect: &ResolvedEffect,
) -> Result<bool, String> {
    Ok(match (verb, &effect.kind) {
        (Some(verb @ Verb::Move { .. }), kind) => {
            if let (Some(id), Some(changes)) = (entrant, verb.entry_changes()) {
                txn.current(id)?.zone == Zone::Battlefield
                    && characteristics::entry_kind(changes, id)? == *kind
            } else {
                false
            }
        }
        (kernel!(ExchangeControl { what }), kind) => {
            let task = member.ok_or("exchange outside its task")?;
            exchanged_control(txn, task, what)?.as_ref() == Some(kind)
        }
        (
            kernel!(ExchangeLife {
                player,
                object,
                stat
            }),
            kind,
        ) => exchanged(txn, frame, player, object, *stat)?
            .is_some_and(|(exchange, _)| exchange == *kind),
        (
            Some(
                verb @ Verb::Continuous(Lasting {
                    hold: Fixed { what, until },
                    changes,
                }),
            ),
            kind @ (ResolvedEffectKind::Continuous { .. } | ResolvedEffectKind::Copy { .. }),
        ) if let Some(task) = member => {
            until.admits(&Lasts::Changes { what, changes })
                && txn.nested_continuous_kind(task, verb)?.as_ref() == Some(kind)
        }
        (
            kernel!(InstallReplacement {
                replacement: rule,
                ..
            }),
            kind @ ResolvedEffectKind::Replacement { .. },
        ) => replacement::installed(txn, frame, member, rule)?.contains(kind),
        (
            Some(
                verb @ Verb::Continuous(Lasting {
                    hold: Fixed { what, until },
                    changes,
                }),
            ),
            kind @ (ResolvedEffectKind::Continuous { .. } | ResolvedEffectKind::Copy { .. }),
        ) => {
            until.admits(&Lasts::Changes { what, changes })
                && txn.continuous_kind(frame, verb)?.as_ref() == Some(kind)
        }
        (
            kernel!(Permit {
                permit: printed,
                until
            }),
            ResolvedEffectKind::Permit {
                permit,
                players,
                objects,
                of,
                used,
                over: false,
            },
        ) => {
            txn.is_live(effect.origin.controller)
                && *until == effect.duration.until
                && of.is_some() == permit.names_zone_owner().is_some()
                && used.is_empty()
                && txn.valid_lasting_permit(
                    printed,
                    effect.origin.controller,
                    (permit, players, objects),
                    true,
                )
        }
        (
            kernel!(AdditionalLandPlays { amount, .. }),
            ResolvedEffectKind::AdditionalLandPlays { count },
        ) => {
            txn.is_live(effect.origin.controller)
                && amount.as_fixed() == Some(count)
                && *count > Quantity::zero()
        }
        (
            kernel!(SetCombatRules { affects, rules, .. }),
            kind @ ResolvedEffectKind::Combat { .. },
        ) => txn
            .combat_rule_kinds(frame, member, affects, rules)?
            .contains(kind),
        (
            kernel!(InstallRule { rule, until }),
            kind @ (ResolvedEffectKind::PlayerRestriction { .. }
            | ResolvedEffectKind::PlayerKeywords { .. }
            | ResolvedEffectKind::MaximumHandSize { .. }
            | ResolvedEffectKind::DamageCantBePrevented { .. }
            | ResolvedEffectKind::ActivationProhibition { .. }
            | ResolvedEffectKind::UntapSkip { .. }
            | ResolvedEffectKind::CantBeReplaced { .. }
            | ResolvedEffectKind::SpellRule { .. }),
        ) => {
            until.admits(&Lasts::Rule(rule))
                && txn
                    .installed_rule_kinds(frame, member, rule, until)?
                    .contains(kind)
        }
        _ => false,
    })
}

fn cleanup_effects_event(txn: &mut RulesTxn) -> Result<EventFacts, String> {
    let (owner, turn) = (txn.state.rules.turn_owner, txn.state.rules.turn.number);
    let expired: Vec<_> = txn
        .state
        .rules
        .effects
        .iter()
        .filter(|e| !e.lasts().survives_cleanup(owner, turn) || e.over() || spent(txn, e))
        .map(|e| e.id)
        .collect();
    if !expired.is_empty() {
        txn.rules_mut().effects.retain(|e| !expired.contains(&e.id));
    }
    txn.end_waiting_rows(|lasts| !lasts.survives_cleanup(owner, turn));
    marks::expire(txn, MarkEnd::EndOfTurn, &[]);
    // CR 514.2, 611.2a, 613.7: an entry copy made "until end of
    // turn" ends; the copy it covered is in effect again.
    if txn
        .state
        .rules
        .objects
        .values()
        .any(|o| o.copy_ends.is_some())
    {
        let objects = &txn.state.rules.objects;
        let ending = (objects.iter()).filter(|(_, o)| o.copy_ends.is_some());
        let ending: Vec<_> = ending.map(|(card, _)| card).collect();
        txn.rules_mut().objects.mutate_where(
            |o| o.copy_ends.is_some(),
            |object| {
                if let Some(CopyEnd { then }) = object.copy_ends.take() {
                    let merges = object.merged.len().saturating_sub(1);
                    object.copy = CopiedValues::rebased(object.copy.take(), merges, then);
                }
            },
        );
        for card in ending {
            txn.forget_copied_choices(card);
        }
    }
    let mut previous = Vec::new();
    if txn
        .state
        .rules
        .objects
        .values()
        .any(|o| o.marked_damage.is_positive() || o.deathtouch_damage)
    {
        txn.rules_mut().objects.mutate_where(
            |o| o.marked_damage.is_positive() || o.deathtouch_damage,
            |o| {
                if let Some(amount) = o.clear_damage(true) {
                    previous.push((o.id, amount));
                }
            },
        );
    }
    Ok(EventFacts {
        expired_effects: expired,
        cleared_damage: previous,
        ..Default::default()
    })
}

/// CR 400.7: whether the effect replaces only how named permanents leave the
/// battlefield, and each has left. CR 702.26d: phasing out isn't leaving.
fn spent(txn: &RulesTxn, effect: &ResolvedEffect) -> bool {
    let ResolvedEffectKind::Replacement {
        replacement, bound, ..
    } = &effect.kind
    else {
        return false;
    };
    let objects = bound.objects();
    matches!(replacement.event, ReplacedEvent::Move { .. })
        && !objects.is_empty()
        && !objects
            .iter()
            .any(|id| txn.zone(*id) == Some(Zone::Battlefield))
}
