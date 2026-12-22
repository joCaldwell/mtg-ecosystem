//! One destruction, proposed and settled (CR 701.8, 701.19, 702.12b, 702.89a,
//! 704.5g-h, 122.1c): what replaces it, and what that effect does instead.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use batch_settlement::{RegenerationPermission, SettlementAuthority};
use events::{BatchAuthority, MoveContext};
use mtg_contracts::kir::{
    CounterKind, EventObjectRole, EventPlayerRole, ReplacedEvent, ReplacedKind, ReplacementUses,
};
use replacement::{OrderRequest, ReplacementAnswer, ReplacementChoice, body};

pub(super) fn creates_shield(event: &ProposedEvent) -> bool {
    matches!(event, ProposedEvent::CreateEffect { effect } if effect.kind.shields().is_some())
}

pub(super) fn destruction_object(e: &ProposedEvent) -> Option<ObjectId> {
    match e {
        ProposedEvent::DestroyPermanent { object }
        | ProposedEvent::StateBasedGraveyard {
            object,
            reason: CreatureLossReason::LethalDamage | CreatureLossReason::Deathtouch,
        } => Some(*object),
        _ => None,
    }
}

/// The permission a destruction wave's settlement carries.
fn permission(authority: BatchAuthority<'_>) -> Option<RegenerationPermission> {
    match authority {
        BatchAuthority::Settlement(SettlementAuthority::Regeneration(permission)) => {
            Some(permission)
        }
        _ => None,
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn remove_object_bound_effects(&mut self, object: ObjectId) {
        remove_object_bound_effects(self, object)
    }

    /// Whether anything could replace a member's destruction, so the wave
    /// settles across its own rule boundary. No per-member choice needs
    /// storing: each is selected from the wave's common prior.
    #[inline]
    pub(super) fn destruction_wave_is_replaceable(
        &self,
        leaves: &[ProposedEvent],
    ) -> Result<bool, String> {
        destruction_wave_is_replaceable(self, leaves)
    }

    /// CR 701.8a: an effect destroys `object`.
    #[inline]
    pub(super) fn destroy_permanent(
        &mut self,
        object: ObjectId,
        before: Option<&PreEventFacts>,
        authority: BatchAuthority<'_>,
        movement: MoveContext<'_>,
    ) -> Result<EventFacts, String> {
        destroy_permanent(self, object, before, authority, movement)
    }

    /// CR 704.5f-h: state-based actions put a creature into its owner's
    /// graveyard or destroy it.
    #[inline]
    pub(super) fn state_based_graveyard(
        &mut self,
        object: ObjectId,
        reason: CreatureLossReason,
        before: Option<&PreEventFacts>,
        authority: BatchAuthority<'_>,
        movement: MoveContext<'_>,
    ) -> Result<EventFacts, String> {
        state_based_graveyard(self, object, reason, before, authority, movement)
    }
}

/// CR 400.7, 611.2c: a regeneration shield, an untap skip or a copy effect
/// acts only on the incarnation it bound, so it ends as that incarnation
/// moves, one still waiting for its "as long as" bound included.
fn remove_object_bound_effects(txn: &mut RulesTxn, object: ObjectId) {
    let bound = |effect: &ResolvedEffect| effect.kind.ends_with_incarnation() == Some(object);
    let rules = txn.rules_mut();
    rules.effects.retain(|effect| !bound(effect));
    rules.pending_effects.retain(|effect| !bound(effect));
}

/// An effect that could replace a destruction. CR 122.1c: a shield counter
/// is one of its own.
#[derive(Clone, Copy, Debug)]
pub(super) struct Applicable {
    key: EffectKey,
    /// CR 701.19c: read by that rule and by the told outcome alone.
    regeneration: bool,
}

impl Applicable {
    fn is_counter(self) -> bool {
        matches!(self.key, EffectKey::ShieldCounter { .. })
    }
}

/// What becomes of one proposed destruction.
pub(super) enum Fate {
    Proceeds,
    /// CR 702.12b: an indestructible permanent can't be destroyed.
    Prevented,
    Replaced(Applicable),
}

/// CR 616.1, 701.19, 702.89a: everything that could replace `object`'s
/// destruction, in the order it is offered: the installed effects by age,
/// its shield counters, then the static rules in battlefield order. Equal
/// installed effects are one choice: the oldest is used first.
fn live_destruction_replacements(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Vec<Applicable>, String> {
    let spent = body::lineage(txn);
    // CR 101.2, 701.19c.
    let banned = regeneration_banned(txn, object)?;
    let mut live = vec![];
    let mut add = |key, regeneration| {
        // CR 614.5: no effect replaces what it did itself.
        if !spent.contains(&ReplacementKey::Effect { effect: key }) && !(regeneration && banned) {
            live.push(Applicable { key, regeneration });
        }
    };
    let mut offered: Vec<&mtg_contracts::kir::Replacement> = vec![];
    for (effect, replacement, bound) in replacement::installed_replacements(txn) {
        let ReplacedEvent::Destroy {
            object: affects,
            regeneration,
        } = &replacement.event
        else {
            continue;
        };
        if replacement::binds_permanent(txn, affects, effect, bound, object)?
            && !offered.contains(&replacement)
        {
            offered.push(replacement);
            add(EffectKey::Resolved { id: effect.id }, *regeneration);
        }
    }
    if txn.current(object)?.counter_count(&CounterKind::Shield) > Quantity::zero() {
        add(EffectKey::ShieldCounter { object }, false);
    }
    for rule in replacement::live_replacements(txn, &[ReplacedKind::Destroy])? {
        let ReplacedEvent::Destroy {
            object: affects,
            regeneration,
        } = &rule.replacement.event
        else {
            continue;
        };
        if replacement::watches_permanent(txn, affects, rule.holder, object)? {
            let key = EffectKey::StaticAbility {
                source: rule.source,
                ability: rule.ability,
            };
            add(key, *regeneration);
        }
    }
    Ok(live)
}

/// CR 701.19c: whether an effect says `object` can't be regenerated.
fn regeneration_banned(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    for effect in txn.state.rules.effects.iter() {
        let ResolvedEffectKind::CantBeReplaced {
            event:
                ReplacedEvent::Destroy {
                    object: affects,
                    regeneration: true,
                },
            bound,
        } = &effect.kind
        else {
            continue;
        };
        if replacement::binds_permanent(txn, affects, effect, bound, object)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The keys a destruction choice about `object` may offer. Whether the
/// destroying effect forbids regeneration is the replayed step's question.
pub(super) fn live_keys(txn: &RulesTxn, object: ObjectId) -> Result<Vec<EffectKey>, String> {
    if !txn
        .current(object)
        .is_ok_and(|o| o.present_on_battlefield())
    {
        return Ok(vec![]);
    }
    let live = live_destruction_replacements(txn, object)?;
    Ok(live.into_iter().map(|by| by.key).collect())
}

/// Whether a saved destruction choice is one `txn` could still ask.
pub(super) fn offer_is_live(
    txn: &RulesTxn,
    object: ObjectId,
    offered: &[EffectKey],
) -> Result<bool, String> {
    let live = live_keys(txn, object)?;
    Ok(offered.len() > 1
        && offered
            .iter()
            .enumerate()
            .all(|(i, key)| live.contains(key) && !offered[..i].contains(key)))
}

/// CR 616.1, 616.1g: settle one destruction before any replacement of the
/// move it contains. `prior` is the group's common prior state, or the state
/// before a lone event, so validating a leaf and applying it select the same
/// replacement, whatever other members have changed. Two or more applicable
/// effects ask the permanent's controller.
fn fate(
    prior: &RulesTxn,
    event: &ProposedEvent,
    permission: Option<RegenerationPermission>,
    before: Option<&PreEventFacts>,
) -> Result<Fate, RuleError> {
    let Some(object) = destruction_object(event) else {
        return Ok(Fate::Proceeds);
    };
    // CR 702.12b, 701.8b, 614.17c: a forbidden destruction never reaches
    // Move or its death-to-exile replacement. State-based actions propose
    // none (CR 704.5g-h).
    let by_effect = matches!(event, ProposedEvent::DestroyPermanent { .. });
    if by_effect && destruction_is_prevented(prior, object, before)? {
        return Ok(Fate::Prevented);
    }
    let mut live = live_destruction_replacements(prior, object)?;
    // CR 122.1c: only an effect's destruction meets a shield counter;
    // state-based destruction (CR 704.5g, 704.5h) is no effect.
    if !by_effect {
        live.retain(|by| !by.is_counter());
    }
    if live.iter().any(|by| by.regeneration) {
        // CR 701.19c: "can't be regenerated" withholds only regeneration.
        if !permission
            .ok_or("regeneration requires its prepared destruction wave")?
            .allows()
        {
            live.retain(|by| !by.regeneration);
        }
    }
    // The recorded prior facts carry the shield an event consumes.
    for by in &live {
        if let EffectKey::Resolved { id } = by.key
            && !before.is_some_and(|prior| prior.effects.iter().any(|e| e.id == id))
        {
            return Err("missing common-prior destruction shield".into());
        }
    }
    match live.as_slice() {
        [] => return Ok(Fate::Proceeds),
        [by] => return Ok(Fate::Replaced(*by)),
        _ => {}
    }
    let chooser = prior.current(object)?.controller;
    let request = OrderRequest {
        chooser,
        holder: TargetEntity::Object { object },
        shown: prior.handle_for(chooser, object).is_ok().then_some(object),
        choice: ReplacementChoice::Destroy {
            offered: live.iter().map(|by| by.key).collect(),
        },
    };
    let ReplacementAnswer::Destroy { effect } = prior.replacement_answer(request)? else {
        return Err("expected a destruction replacement answer".into());
    };
    let by = live
        .into_iter()
        .find(|by| by.key == effect)
        .ok_or("destruction replaced by a foreign effect")?;
    Ok(Fate::Replaced(by))
}

/// CR 614.6, 701.8a, 122.1c: `object` isn't destroyed. What `by` does
/// instead, read in `prior`, runs right after this event.
fn apply_chosen_replacement(
    txn: &mut RulesTxn,
    prior: Option<&RulesTxn>,
    object: ObjectId,
    by: Applicable,
) -> Result<EventFacts, String> {
    let mut facts = EventFacts {
        object: Some(object),
        prevented: true,
        ..Default::default()
    };
    if by.is_counter() {
        let live = txn.rules_mut().objects.get_mut(&object.card);
        live.filter(|live| live.id == object)
            .ok_or("missing object of a replaced destruction")?
            .remove_counters(&CounterKind::Shield, &Quantity::from(1));
        facts.undestroyed = Some(Undestroyed::ShieldCounter);
        return Ok(facts);
    }
    let read = prior.unwrap_or(txn);
    let key = ReplacementKey::Effect { effect: by.key };
    let effect =
        replacement::applied_replacement(read, &key)?.ok_or("destruction replaced by no effect")?;
    facts.undestroyed = Some(if by.regeneration {
        Undestroyed::Regenerated
    } else {
        Undestroyed::Effect {
            source: effect.source,
        }
    });
    let next = effect.replacement.uses == ReplacementUses::Next;
    let before = read.object_before(object)?;
    let controller = before.controller;
    let mut body = body::of_effect(read, &key, body::descent(read, &[]), |_| {
        Ok(triggers::EventBinding::replaced(
            Some((EventPlayerRole::ControllerOfEventObject, controller)),
            [(EventObjectRole::Spared, before)],
            None,
        ))
    })?;
    // CR 701.19a, 800.4a: a shield outlasts the player who made it, and the
    // permanent's controller does what it says.
    if let Some(body) = &mut body
        && !txn.is_live(body.controller)
    {
        body.controller = controller;
    }
    if let EffectKey::Resolved { id } = by.key {
        facts.replacement = Some(id);
        if next {
            txn.rules_mut().effects.retain(|effect| effect.id != id);
        }
    }
    body::queue(txn, body)?;
    Ok(facts)
}

fn destruction_wave_is_replaceable(
    txn: &RulesTxn,
    leaves: &[ProposedEvent],
) -> Result<bool, String> {
    for event in leaves {
        let Some(object) = destruction_object(event) else {
            continue;
        };
        if !txn
            .current(object)
            .is_ok_and(|o| o.present_on_battlefield())
        {
            continue;
        }
        let by_effect = matches!(event, ProposedEvent::DestroyPermanent { .. });
        let replaceable = live_destruction_replacements(txn, object)?
            .iter()
            .any(|by| by_effect || !by.is_counter());
        if replaceable && !txn.has_keyword(object, KeywordAbility::Indestructible)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn destruction_is_prevented(
    txn: &RulesTxn,
    object: ObjectId,
    before: Option<&PreEventFacts>,
) -> Result<bool, String> {
    let Some(before) = before else {
        return txn.has_keyword(object, KeywordAbility::Indestructible);
    };
    // The leaf's facts are produced against its pre-event fork, not supplied
    // by a caller. Captured characteristics may include layer-4 effects.
    // Missing facts never mean an unprotected target. Restore verifies the
    // complete prior payload (including keywords) through boundary replay.
    let [fact] = before.objects.as_slice() else {
        return Err("missing or ambiguous destruction prior object".into());
    };
    let current = txn.current(object)?;
    txn.validate_fact_identity(fact)?;
    if fact.object != object
        || fact.zone != Zone::Battlefield
        || current.zone != fact.zone
        || fact.owner != txn.state.rules.cards[&object.card].owner
        || fact.controller != current.controller
    {
        return Err("mismatched destruction prior object".into());
    }
    Ok(fact.keywords.contains(&KeywordAbility::Indestructible))
}

fn destroy_permanent(
    txn: &mut RulesTxn,
    object: ObjectId,
    before: Option<&PreEventFacts>,
    authority: BatchAuthority<'_>,
    movement: MoveContext<'_>,
) -> Result<EventFacts, String> {
    if !txn
        .current(object)
        .is_ok_and(|o| o.present_on_battlefield())
    {
        return Err("invalid destroy permanent event".into());
    }
    let event = ProposedEvent::DestroyPermanent { object };
    let prior = movement.prior.unwrap_or(txn);
    let fate = fate(prior, &event, permission(authority), before);
    match txn.defer_replacement(fate)? {
        Fate::Prevented => {
            return Ok(EventFacts {
                object: Some(object),
                prevented: true,
                undestroyed: Some(Undestroyed::Indestructible),
                ..Default::default()
            });
        }
        Fate::Replaced(by) => {
            return apply_chosen_replacement(txn, movement.prior, object, by);
        }
        Fate::Proceeds => {}
    }
    txn.apply_occurrence_leaf(
        &ProposedEvent::Move {
            object,
            destination: Zone::Graveyard {
                owner: txn.state.rules.cards[&object.card].owner,
            },
        },
        before,
        authority,
        movement,
    )
}
fn state_based_graveyard(
    txn: &mut RulesTxn,
    object: ObjectId,
    reason: CreatureLossReason,
    before: Option<&PreEventFacts>,
    authority: BatchAuthority<'_>,
    movement: MoveContext<'_>,
) -> Result<EventFacts, String> {
    let o = txn.current(object)?;
    let facts = match before {
        Some(prior) => prior
            .objects
            .iter()
            .find(|f| f.object == object)
            .ok_or("missing common-prior SBA object")?
            .clone(),
        None => txn.object_before(object)?,
    };
    let toughness = facts
        .characteristics
        .toughness
        .as_ref()
        .ok_or("missing SBA toughness")?;
    // CR 704.5f-h: these state-based actions apply only to creatures.
    if !o.present_on_battlefield()
        || facts.zone != Zone::Battlefield
        || !facts.characteristics.has_type(CardKind::Creature)
        || match reason {
            CreatureLossReason::ZeroToughness => toughness > &Quantity::zero(),
            CreatureLossReason::Deathtouch => {
                toughness <= &Quantity::zero() || !facts.deathtouch_damage
            }
            CreatureLossReason::LethalDamage => {
                toughness <= &Quantity::zero() || &facts.marked_damage < toughness
            }
        }
    {
        return Err("invalid creature SBA".into());
    }
    if reason != CreatureLossReason::ZeroToughness
        && facts.keywords.contains(&KeywordAbility::Indestructible)
    {
        return Err("indestructible creature ignores destruction SBA".into());
    }
    // CR 704.5f: zero toughness is no destruction, so `fate` lets it proceed.
    let event = ProposedEvent::StateBasedGraveyard { object, reason };
    let prior = movement.prior.unwrap_or(txn);
    let fate = fate(prior, &event, permission(authority), before);
    if let Fate::Replaced(by) = txn.defer_replacement(fate)? {
        return apply_chosen_replacement(txn, movement.prior, object, by);
    }
    let destination = Zone::Graveyard {
        owner: txn.state.rules.cards[&object.card].owner,
    };
    let EventFacts {
        movement: Some(movement),
        ..
    } = txn.apply_occurrence_leaf(
        &ProposedEvent::Move {
            object,
            destination,
        },
        before,
        authority,
        movement,
    )?
    else {
        return Err("SBA movement".into());
    };
    Ok(EventFacts {
        movement: Some(movement),
        creature_loss: Some(reason),
        ..Default::default()
    })
}
