//! Trigger witness collection from committed event batches and stack announcements.
//!
//! Modules:
//! - `actions`: spell, ability, draw, keyword-action, tap, status, mana, counter, and flip witnesses.
//! - `combat`: attack declaration, unblocked attacker, and blocking witness collection.
//! - `damage_life`: damage dealt, prevention, permanent-damaged, and life-gain witnesses.
//! - `zones`: zone-change, entry, Room-unlock, sacrifice, discard, mill, and land-play witnesses.
use super::*;

mod actions;
mod combat;
mod damage_life;
mod zones;

use actions::{
    collect_activation_triggers, collect_cast_triggers, collect_copy_triggers,
    collect_flip_triggers, collect_mana_spent_triggers, present_targets, set_creature_types,
    status_witness, tap_witness,
};
pub use combat::BlockingChanges;
use zones::actual_witness;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn collect_flip_triggers(
        &mut self,
        outcome: u64,
        player: PlayerId,
        won: bool,
    ) -> Result<(), String> {
        collect_flip_triggers(self, outcome, player, won)
    }

    #[inline]
    pub(crate) fn stack_limit(&self) -> usize {
        stack_limit(self)
    }

    // CR 603.2c/603.10/701.26a-b: observe a committed tap or untap. Entry
    // tapped or untapped, an attempted tap of a tapped object, a stun
    // counter's replaced untap and mana reversal have no tap occurrence.
    // The player who caused the change is irrelevant.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn tap_witness(
        &self,
        object: ObjectId,
        untapped: bool,
    ) -> Result<Option<TriggerEventWitness>, String> {
        tap_witness(self, object, untapped)
    }

    // CR 701.37, 702.37e, 708.8: observe the permanent after its change,
    // with the abilities it now has. Entry abilities do not trigger.
    #[inline]
    pub(super) fn status_witness(
        &self,
        status: mtg_contracts::kir::ObjectStatus,
        object: ObjectId,
    ) -> Result<Option<TriggerEventWitness>, String> {
        status_witness(self, status, object)
    }

    /// The witness a creation, entry or movement member offers matching:
    /// a zone change, a token entering without a move, or a permanent
    /// leaving the game (CR 603.6a, 603.6c, 111.13).
    #[inline]
    pub(in crate::engine) fn actual_witness(actual: &Actual) -> Option<TriggerEventWitness> {
        actual_witness(actual)
    }

    // CR 603.2c/603.3a/603.10a: one match per actual occurrence, with
    // pre-event lookback for dies and post-event observers for enters. An
    // atomic simultaneous group shares one observer view, including sources
    // that die together. LeaveGame/exile/replaced command moves are not dies.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(crate) fn collect_triggers(
        &mut self,
        before: &RulesTxn,
        occurrences: &[OccurrenceResult],
        actuals: &[Vec<Actual>],
        public_order: &[ObjectId],
    ) -> Result<(), String> {
        collect_triggers(self, before, occurrences, actuals, public_order)
    }

    // CR 601.2i/603.2g/603.3: only the complete successful casting path calls
    // this, after every cost and the real SpellCast event, before priority/SBAs.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    /// CR 115.9b, 601.2c: the cast spell's announced targets that are
    /// permanents still on the battlefield, in announcement order.
    #[inline]
    pub(super) fn present_targets<'a>(
        &'a self,
        cast: &'a CastOccurrence,
    ) -> impl Iterator<Item = &'a Object> {
        present_targets(self, cast)
    }

    #[inline]
    pub(crate) fn collect_cast_triggers(&mut self, entry: &StackInstance) -> Result<(), String> {
        collect_cast_triggers(self, entry)
    }

    /// CR 603.2c, 707.10: one spell copy was put onto the stack.
    #[inline]
    pub(crate) fn collect_copy_triggers(&mut self, copy: StackId) -> Result<(), String> {
        collect_copy_triggers(self, copy)
    }

    /// CR 602.2, 603.2: one non-mana activation was put onto the stack.
    #[inline]
    pub(crate) fn collect_activation_triggers(
        &mut self,
        activation: StackId,
        player: PlayerId,
    ) -> Result<(), String> {
        collect_activation_triggers(self, activation, player)
    }

    /// CR 106.6, 603.7a, 603.7e: each spent unit whose mana ability created
    /// a delayed trigger triggers it when its spell matches, controlled by
    /// that ability's controller, the caster whose pool held the unit. Its
    /// source is the producer, read now or as it last existed (CR 608.2h).
    #[inline]
    pub(super) fn collect_mana_spent_triggers(
        &mut self,
        cast: CastOccurrence,
    ) -> Result<(), String> {
        collect_mana_spent_triggers(self, cast)
    }

    /// CR 205.3m, 608.2h: read types from the objects in an audited set.
    #[inline]
    pub(super) fn set_creature_types(
        &self,
        player: PlayerId,
        set: &kir::SetExpr,
    ) -> Result<CreatureTypeSet, String> {
        set_creature_types(self, player, set)
    }
}

fn stack_limit(_txn: &RulesTxn) -> usize {
    #[cfg(feature = "testkit")]
    if let Some(limit) = _txn.prepared.stack_limit {
        return limit;
    }
    capacities::STACK_LIMIT
}

/// Whether a permanent, graveyard card, emblem or waiting ability has a
/// trigger, printed or granted, on an event `watches` accepts, so unobserved
/// events record no witness.
pub(super) fn observed(
    txn: &RulesTxn,
    watches: impl Fn(&EventPattern) -> bool,
) -> Result<bool, String> {
    if observed_off_objects(txn, &watches)? {
        return Ok(true);
    }
    for object in txn.state.rules.objects.values() {
        if (object.present_on_battlefield() || matches!(object.zone, Zone::Graveyard { .. }))
            && observes(txn, object.id, &watches)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether anything watches cards that are put into exile.
pub(super) fn watches_exile(txn: &RulesTxn) -> Result<bool, String> {
    fn to_exile(event: &EventPattern) -> bool {
        match event {
            EventPattern::Grouped { pattern, .. } => pattern.alternatives().any(to_exile),
            event => matches!(
                event,
                EventPattern::Moves {
                    to: Some(mtg_contracts::kir::HistoryZone::Exile),
                    ..
                }
            ),
        }
    }
    observed(txn, to_exile)
}

/// CR 603.7, 114.4: [`observed`] by an ability no object has.
fn observed_off_objects(
    txn: &RulesTxn,
    watches: impl Fn(&EventPattern) -> bool,
) -> Result<bool, String> {
    let watching =
        |ability: &TriggeredAbility| ability.condition.event_alternatives().any(&watches);
    if txn.waiting_abilities().any(watching) {
        return Ok(true);
    }
    for emblem in &txn.state.rules.emblems {
        if txn.emblem_abilities(emblem)?.0.iter().any(watching) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn observes(
    txn: &RulesTxn,
    object: ObjectId,
    watches: impl Fn(&EventPattern) -> bool,
) -> Result<bool, String> {
    Ok(txn
        .object_triggered_abilities(object)?
        .into_iter()
        .any(|held| held.definition.condition.event_alternatives().any(&watches)))
}

// Reorder only the slots occupied by members of this public wave. Actuals,
// member identities and unrelated occurrences keep their committed order.
fn order_wave_members<T>(rows: Vec<T>, rank: impl Fn(&T) -> Option<usize>) -> Vec<T> {
    let mut ranked = Vec::new();
    let slots = rows
        .into_iter()
        .map(|row| {
            if let Some(rank) = rank(&row) {
                ranked.push((rank, row));
                None
            } else {
                Some(row)
            }
        })
        .collect::<Vec<_>>();
    ranked.sort_by_key(|(rank, _)| *rank);
    let mut ranked = ranked.into_iter().map(|(_, row)| row);
    slots
        .into_iter()
        .map(|slot| {
            slot.unwrap_or_else(|| ranked.next().expect("ranked member for each empty slot"))
        })
        .collect()
}

fn collect_triggers(
    txn: &mut RulesTxn,
    before: &RulesTxn,
    occurrences: &[OccurrenceResult],
    actuals: &[Vec<Actual>],
    public_order: &[ObjectId],
) -> Result<(), String> {
    if occurrences.len() != actuals.len() {
        return Err("trigger collection actual invariant".into());
    }
    let rank = |object| public_order.iter().position(|&id| id == object);
    let wave = (!public_order.is_empty()).then(|| {
        order_wave_members((0..occurrences.len()).collect(), |&i| {
            occurrences[i]
                .actual
                .moves()
                .filter_map(|movement| rank(movement.successor))
                .min()
        })
    });
    let mut blocking = BlockingChanges::default();
    for i in (0..occurrences.len()).map(|i| wave.as_ref().map_or(i, |wave| wave[i])) {
        let (occurrence, members) = (&occurrences[i], &actuals[i]);
        let mut taps = members
            .iter()
            .filter_map(|member| match member.facet(FacetKind::TapStatus) {
                Some(Facet::TapStatus { object, tapped, .. }) => {
                    Some((*object, !*tapped, &member.id))
                }
                _ => None,
            })
            .peekable();
        let tap_observed = taps.peek().is_some()
            && observed(txn, |pattern| {
                matches!(
                    pattern,
                    EventPattern::BecomesTapped {
                        activator: None,
                        ..
                    }
                )
            })?;
        let mut witnesses = match &occurrence.proposed {
            ProposedEvent::DeclareAttackers { .. } => combat::collect_attack_declaration(
                txn,
                before,
                occurrence,
                &mut taps,
                tap_observed,
            )?,
            ProposedEvent::DeclareBlockers { player, .. } => {
                combat::collect_unblocked_attackers(txn, *player)?
            }
            // CR 732.1a: from neither, night didn't become day.
            ProposedEvent::SetDayNight { to } => (before.state.rules.day_night)
                .filter(|was| was != to)
                .map(|_| TriggerEventWitness::DayNightChanged { to: *to })
                .into_iter()
                .collect(),
            // No ability triggers on a permanent turning face down.
            ProposedEvent::ChangeFace {
                change: FaceChange::TurnDown { .. },
                ..
            } => vec![],
            ProposedEvent::ChangeFace {
                object,
                change,
                x: announced,
            } => txn
                .status_witness(
                    match change {
                        FaceChange::TurnUp => kir::ObjectStatus::FaceUp,
                        _ => kir::ObjectStatus::Transformed,
                    },
                    *object,
                )?
                .into_iter()
                .map(|mut witness| {
                    if let TriggerEventWitness::BecameStatus { x, .. } = &mut witness {
                        x.clone_from(announced);
                    }
                    witness
                })
                .collect(),
            // CR 702.140d: every component's ability triggers.
            ProposedEvent::Mutate { object, .. } => txn
                .status_witness(mtg_contracts::kir::ObjectStatus::Mutated, *object)?
                .into_iter()
                .collect(),
            // CR 603.10: read the grant after the new level takes effect.
            ProposedEvent::SetClassLevel { object, level } => txn
                .status_witness(
                    mtg_contracts::kir::ObjectStatus::ClassLevel(*level),
                    *object,
                )?
                .into_iter()
                .collect(),
            ProposedEvent::DesignateObject {
                object,
                designation,
                ..
            } => txn
                .status_witness(
                    mtg_contracts::kir::ObjectStatus::Designated(*designation),
                    *object,
                )?
                .into_iter()
                .collect(),
            // CR 603.2b/503.1a/504.1/117.5: collect at the actual
            // boundary; EnterStep still owns the normal draw/replacement.
            // Stabilization/APNAP placement follows those entry actions.
            ProposedEvent::TurnTransition { advance } => {
                vec![TriggerEventWitness::StepBegan {
                    turn: advance.next.clone(),
                    owner: advance.owner,
                    active: txn.state.rules.active,
                }]
            }
            _ => vec![],
        };
        if let (ProposedEvent::Damage { group }, Some(settled)) =
            (&occurrence.proposed, &occurrence.actual.damage)
        {
            witnesses.extend(damage_life::prevented_damage(group, settled));
        }
        damage_life::collect_damage_dealt(txn, members, &mut witnesses)?;
        actions::collect_draw_static_keyword(txn, occurrence, members, &mut witnesses)?;
        zones::collect_attachments(txn, before, occurrence, &mut witnesses)?;
        zones::collect_movements_and_unlocks(txn, members, &mut witnesses)?;
        actions::collect_taps(txn, occurrence, taps, tap_observed, &mut witnesses)?;
        damage_life::collect_life_changes(members, &mut witnesses);
        blocking.collect(txn, before, occurrence, &mut witnesses)?;
        damage_life::collect_permanent_damaged(before, members, &mut witnesses)?;
        zones::collect_zone_actions_and_land_plays(txn, before, members, &mut witnesses)?;
        actions::collect_mana_and_counters(txn, members, &mut witnesses)?;
        if !public_order.is_empty() {
            witnesses = order_wave_members(witnesses, |witness| match witness {
                TriggerEventWitness::ZoneChange { change, .. } => rank(change.successor),
                TriggerEventWitness::Discarded { movement, .. } => rank(movement.successor),
                _ => None,
            });
        }
        let mut seen = BTreeSet::new();
        let batch = TriggerOccurrenceId::Batch(occurrence.id.clone());
        for witness in witnesses {
            txn.collect_designation_trigger(&occurrence.id, &witness)?;
            if witness.enters()
                || matches!(
                    witness,
                    TriggerEventWitness::StepBegan { .. }
                        | TriggerEventWitness::DayNightChanged { .. }
                        | TriggerEventWitness::CreatureAttacked { .. }
                        | TriggerEventWitness::AttackDeclared { .. }
                        | TriggerEventWitness::CardDrawn { .. }
                        | TriggerEventWitness::StaticApplied { .. }
                        | TriggerEventWitness::AttackerUnblocked { .. }
                        | TriggerEventWitness::DamageDealt { .. }
                        | TriggerEventWitness::Tapped { .. }
                        | TriggerEventWitness::ManaProduced { .. }
                        | TriggerEventWitness::BecameStatus { .. }
                        | TriggerEventWitness::AttachmentChanged { .. }
                        | TriggerEventWitness::LifeChanged { .. }
                        | TriggerEventWitness::Discarded { .. }
                        | TriggerEventWitness::Milled { .. }
                        | TriggerEventWitness::KeywordAction { .. }
                        | TriggerEventWitness::LandPlayed { .. }
                        | TriggerEventWitness::Sacrificed { .. }
                        | TriggerEventWitness::Blocked { .. }
                        | TriggerEventWitness::BlockedCreature { .. }
                        | TriggerEventWitness::BlockedByCreature { .. }
                        | TriggerEventWitness::BecameBlocked { .. }
                        | TriggerEventWitness::PermanentDamaged { .. }
                        | TriggerEventWitness::DamagePrevented { .. }
                        | TriggerEventWitness::CounterChanged { .. }
                )
                || witness.leaves()
                || witness.involves_graveyard()
                || (witness.reaches_exile() && watches_exile(txn)?)
            {
                txn.collect_trigger_witness(
                    Some(ActualTriggerContext {
                        prior: before,
                        occurrence,
                        members,
                        all: actuals,
                        public_order,
                        member: witness.committed_member(|| witness.actual_member(members)),
                        seen: &mut seen,
                    }),
                    batch.clone(),
                    witness,
                )?;
            }
        }
    }
    Ok(())
}
