//! Publishing layer-2 control: ending control grants and "as long as"
//! durations, caching the derived controllers (`layers::control`) and
//! exiling what a departed player would control. Pinned CR 109.5, 110.2,
//! 302.6, 506.4, 611.2b, 611.3 and 800.4a-c.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl RulesTxn {
    /// CR 611.2b, 702.26d, 800.4a: whether an "as long as" duration sees
    /// `object` on the battlefield. A phased-out permanent is treated as
    /// though it doesn't exist even though phasing preserves the
    /// incarnation (CR 702.26f), and a departed owner's objects are gone
    /// even mid-removal.
    #[inline]
    pub(super) fn duration_battlefield(&self, object: ObjectId) -> bool {
        duration_battlefield(self, object)
    }

    /// Only layer-2 consequences: no stabilization, trigger placement, priority
    /// change or continuation replacement. The caller owns the atomic boundary.
    #[inline]
    pub(crate) fn reconcile_controllers(&mut self) -> Result<(), String> {
        reconcile_controllers(self)
    }

    #[inline]
    fn reconcile_control_wave(&mut self) -> Result<bool, String> {
        reconcile_control_wave(self)
    }

    #[inline]
    pub(crate) fn validate_control_state(&self) -> Result<(), String> {
        validate_control_state(self)
    }
}

fn duration_battlefield(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.current(object)
        .is_ok_and(|object| object.present_on_battlefield())
        && txn.is_live(txn.state.rules.cards[&object.card].owner)
}
fn reconcile_controllers(txn: &mut RulesTxn) -> Result<(), String> {
    // CR 611.2b, 800.4c: a wave follows any duration that ended or
    // started, and each further wave begins only after control changed
    // or a permanent was exiled, either of which can end an "as long
    // as" duration. Every "as long as" effect starts and ends at most
    // once and every permanent is exiled at most once; layer 2 is a
    // function of the rest of the state, so a wave that does neither
    // is followed by one that changes nothing. A pass past that bound
    // is an engine fault, never a rules outcome.
    let mut bound = None;
    let mut passes = 0;
    loop {
        passes += 1;
        if passes > 1 {
            let limit = *bound.get_or_insert_with(|| {
                let durations = txn
                    .state
                    .rules
                    .effects
                    .iter()
                    .chain(&txn.state.rules.pending_effects)
                    .filter(|e| {
                        matches!(e.duration.until, mtg_contracts::kir::Until::AsLongAs { .. })
                    })
                    .count();
                let permanents = txn.state.rules.battlefield_cards().len();
                2 * (durations + permanents) + 2
            });
            if passes > limit {
                return Err("control reconciliation bound (CR 800.4a)".into());
            }
        }
        let ended =
            if txn.state.rules.effects.is_empty() && txn.state.rules.pending_effects.is_empty() {
                false
            } else {
                txn.end_durations()?
            };
        let moved = txn.reconcile_control_wave()?;
        txn.settle_relations()?;
        if !moved && !ended {
            break;
        }
    }
    // CR 406.3: grant lasting access only after layer 2 has settled.
    txn.grant_linked_looks();
    if txn.state.rules.combat.is_empty() && txn.state.rules.blocking_creatures.is_empty() {
        return Ok(());
    }
    // CR 506.4: a permanent that stops being a creature, such as a God
    // whose devotion falls (CR 700.5), is removed from combat.
    let gone: Vec<ObjectId> = txn
        .state
        .rules
        .combat
        .iter()
        .flat_map(|a| std::iter::once(a.attacker).chain(a.blockers.iter().copied()))
        .chain(txn.state.rules.blocking_creatures.iter().copied())
        .map(|o| {
            Ok((
                o,
                txn.current(o)
                    .is_ok_and(|object| object.present_on_battlefield())
                    && !txn.is_battlefield_creature(o)?,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?
        .into_iter()
        .filter_map(|(o, gone)| gone.then_some(o))
        .collect();
    // CR 506.4c-d: losing the planeswalker type ends only the attack
    // destination, even if that permanent is also blocking. Regaining the
    // type later in combat does not restore the destination.
    let mut lost_destinations = Vec::new();
    for (index, attack) in txn.state.rules.combat.iter().enumerate() {
        if !attack.defender_removed
            && let Some(id) = attack.planeswalker
            && !txn
                .structural_characteristics(id)?
                .has_type(CardKind::Planeswalker)
        {
            lost_destinations.push(index);
        }
    }
    for index in lost_destinations {
        txn.rules_mut().combat[index].defender_removed = true;
    }
    for object in gone {
        combat::remove_creature_from_combat(txn, object);
    }
    Ok(())
}
fn reconcile_control_wave(txn: &mut RulesTxn) -> Result<bool, String> {
    let summary = txn.static_summary();
    if !summary.unresolved
        && !summary.layer_control
        && txn.state.rules.linked_exile.is_empty()
        && !txn
            .state
            .rules
            .effects
            .iter()
            .chain(&txn.state.rules.pending_effects)
            .any(|effect| effect.kind.control_change().is_some())
        && txn
            .state
            .rules
            .battlefield_cards()
            .iter()
            .filter_map(|card| txn.state.rules.objects.get(card))
            .all(|o| {
                if o.phased_out.is_some() {
                    txn.is_live(o.controller)
                        || !txn.is_live(txn.card_owner(o.id.card).unwrap_or(o.controller))
                } else {
                    o.controller == o.default_controller && txn.is_live(o.default_controller)
                }
            })
    {
        return Ok(false);
    }
    let ended = txn
        .state
        .rules
        .effects
        .iter()
        // CR 611.2b: one still waiting for its duration to start, too.
        .chain(&txn.state.rules.pending_effects)
        .filter_map(|effect| {
            let change = effect.kind.control_change()?;
            // A phase-out preserves its incarnation (CR 702.26d).
            let holds = change.grants(txn).any(|(id, _)| {
                txn.current(id)
                    .is_ok_and(|object| object.zone == Zone::Battlefield)
                    && txn.is_live(txn.state.rules.cards[&id.card].owner)
            });
            (!holds).then_some(effect.id)
        })
        .collect::<BTreeSet<_>>();
    if !ended.is_empty() {
        let rules = txn.rules_mut();
        (rules.effects).retain(|effect| !ended.contains(&effect.id));
        (rules.pending_effects).retain(|effect| !ended.contains(&effect.id));
    }
    let controllers = txn.derived_controllers()?;
    let mut changed = vec![];
    let mut exiled = vec![];
    let phased = phased_out_controllers(txn);
    for (object, controller) in controllers.into_iter().chain(phased) {
        let previous = txn.current(object)?.controller;
        if !txn.is_live(controller) {
            exiled.push(object);
        } else if previous != controller {
            changed.push((object, previous, controller));
        }
    }
    if changed.is_empty() && exiled.is_empty() {
        return Ok(false);
    }
    let authority = txn.control_before()?;
    // Publish the complete layer-2 view before deriving any layer-6 source
    // facts. Its meaning cannot depend on iteration order among objects.
    for (object, _, controller) in &changed {
        let upkeeps = txn.state.rules.players[controller.0 as usize]
            .steps
            .upkeeps();
        let cached = txn.rules_mut().objects.get_mut(&object.card).unwrap();
        // CR 701.54a: regaining control never restores the old selection.
        cached
            .marks
            .retain(|mark| mark.name.ends() != MarkEnd::ControlChange);
        cached.controller = *controller;
        cached.attack_ready = false;
        cached.control_upkeeps = Some(upkeeps);
        txn.remove_from_combat(*object);
    }
    for (object, previous, controller) in changed {
        let fact = txn.object_before(object)?;
        txn.retain_damage_control_facts(&fact);
        if let Some(events) = &mut txn.table_events {
            events.controls.push((object, previous, controller));
        }
        txn.record_event(Event::ControlChanged {
            object,
            previous,
            controller,
        })?;
    }
    let prior = exiled
        .iter()
        .map(|object| txn.object_before(*object))
        .collect::<Result<Vec<_>, _>>()?;
    for object in exiled {
        // A dedicated movement batch avoids commit -> apply_group ->
        // reconciliation recursion, while retaining consumed authority,
        // ordinary zone history, exact incarnation and bounded LKI.
        txn.exile_without_controller(object, authority.clone())?;
    }
    for fact in prior {
        txn.retain_source_facts(&fact, true);
    }
    Ok(true)
}
/// CR 702.26b, d, 800.4a, 800.4c: a phased-out permanent keeps its
/// controller while that player is in the game. When the controller has
/// left, layer 2 is derived for it alone: its default controller, then
/// each surviving resolved control change from a live player, in
/// timestamp order. Statics can't reach it (CR 702.26b). A result that is
/// not a live player is exiled with the departed controller's objects.
fn phased_out_controllers(txn: &RulesTxn) -> Vec<(ObjectId, PlayerId)> {
    let mut grants: Vec<_> = txn
        .state
        .rules
        .effects
        .iter()
        .filter_map(|effect| Some((effect.timestamp, effect.kind.control_change()?)))
        .collect();
    grants.sort_by_key(|(timestamp, _)| *timestamp);
    txn.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.phased_out.is_some()
                && !txn.is_live(o.controller)
                && txn.is_live(txn.state.rules.cards[&o.id.card].owner)
        })
        .map(|o| {
            let last = grants
                .iter()
                .flat_map(|(_, change)| change.grants(txn))
                .filter(|(object, _)| *object == o.id)
                .last();
            (
                o.id,
                last.map_or(o.default_controller, |(_, player)| player),
            )
        })
        .collect()
}
fn validate_control_state(txn: &RulesTxn) -> Result<(), String> {
    for (object, controller) in txn.derived_controllers()? {
        if !txn.is_live(controller) || txn.current(object)?.controller != controller {
            return Err("snapshot cached controller invariant".into());
        }
    }
    // CR 800.4a, 800.4c: no phased-out permanent stays under a departed
    // player's control.
    if txn.state.rules.objects.values().any(|o| {
        o.zone == Zone::Battlefield
            && o.phased_out.is_some()
            && txn.is_live(txn.state.rules.cards[&o.id.card].owner)
            && !txn.is_live(o.controller)
    }) {
        return Err("phased-out permanent under a departed controller".into());
    }
    Ok(())
}
