//! One destruction, proposed and settled (CR 701.8, 701.19, 702.12b, 702.89a,
//! 704.5g-h, 122.1c): what replaces it, the state change of each replacement,
//! and the instructions that create regeneration shields.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use batch_settlement::{RegenerationPermission, SettlementAuthority};
use events::{BatchAuthority, MoveContext};
use mtg_contracts::kir::{CounterKind, EventChange, Ref, ReplacedEvent, Scope, StaticRule};
use replacement::{OrderRequest, ReplacementAnswer, ReplacementChoice};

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
    /// settles across its own rule boundary. An Aura appended to the wave
    /// (CR 702.89a) is destroyed only by a member's static rule, so such a
    /// wave always has that boundary too. No per-member choice needs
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

/// What an applicable effect does instead of a destruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Instead {
    /// CR 122.1c: remove a shield counter.
    ShieldCounter,
    /// CR 701.19a-b, 702.89a: remove all damage and do each listed part.
    Survive(Survival),
}

/// The parts of one `EventChange::Survive`, bound to this destruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Survival {
    tap: bool,
    leave_combat: bool,
    destroy: Option<ObjectId>,
    /// CR 701.19c: read by that rule and by the told outcome alone.
    regeneration: bool,
    /// The installed effect this uses up; none for a static ability.
    shield: Option<EffectId>,
}

impl Survival {
    fn of(
        change: &EventChange,
        source: Option<ObjectId>,
        shield: Option<EffectId>,
    ) -> Result<Self, String> {
        let EventChange::Survive {
            tap,
            leave_combat,
            destroy,
            regeneration,
        } = change
        else {
            return Err("unchecked destruction replacement".into());
        };
        let destroy = match destroy {
            None => None,
            Some(Ref::Source) => Some(source.ok_or("a destroyed source needs its static")?),
            Some(_) => return Err("unchecked destruction replacement".into()),
        };
        Ok(Self {
            tap: *tap,
            leave_combat: *leave_combat,
            destroy,
            regeneration: *regeneration,
            shield,
        })
    }
}

/// What becomes of one proposed destruction.
pub(super) enum Fate {
    Proceeds,
    /// CR 702.12b: an indestructible permanent can't be destroyed.
    Prevented,
    Replaced(Instead),
}

/// CR 616.1, 701.19, 702.89a: everything that could replace `object`'s
/// destruction, in the order it is offered: one installed shield (the checker
/// admits one change and expiry, so all on one incarnation are equal), its shield
/// counters, then the static rules in battlefield order.
fn live_replacements(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Vec<(EffectKey, Instead)>, String> {
    let mut live = vec![];
    let mut shields = txn.state.rules.effects.iter();
    if let Some(shield) = shields.find(|effect| effect.kind.shields() == Some(object))
        && let ResolvedEffectKind::Replacement { replacement, .. } = &shield.kind
    {
        live.push((
            EffectKey::Resolved { id: shield.id },
            Instead::Survive(Survival::of(&replacement.change, None, Some(shield.id))?),
        ));
    }
    if txn.current(object)?.counter_count(&CounterKind::Shield) > Quantity::zero() {
        live.push((EffectKey::ShieldCounter { object }, Instead::ShieldCounter));
    }
    let statics = replacement::live_replacements(txn, |event| {
        matches!(event, ReplacedEvent::Destroy { .. })
    })?;
    for rule in statics {
        let ReplacedEvent::Destroy { object: affects } = &rule.replacement.event else {
            continue;
        };
        let source = rule.source;
        let protects = match affects {
            Scope::Source => source == object,
            _ => affects.attachment().is_some() && txn.current(source)?.is_attached_to(object),
        };
        if protects {
            live.push((
                EffectKey::StaticAbility {
                    source,
                    ability: rule.ability,
                },
                Instead::Survive(Survival::of(&rule.replacement.change, Some(source), None)?),
            ));
        }
    }
    Ok(live)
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
    let live = live_replacements(txn, object)?;
    Ok(live.into_iter().map(|(key, _)| key).collect())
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

/// Whether the static destruction replacement `effect` names destroys its
/// source (CR 702.89a); otherwise it regenerates the permanent.
pub(super) fn destroys_source(txn: &RulesTxn, effect: &EffectKey) -> Option<bool> {
    let EffectKey::StaticAbility { source, ability } = effect else {
        return None;
    };
    let definition = txn.copiable_definition(source).ok()?;
    match &definition.static_abilities.get(*ability as usize)?.effect {
        StaticEffect::Rule {
            rule: StaticRule::Replacement { replacement },
            ..
        } if matches!(replacement.event, ReplacedEvent::Destroy { .. }) => Some(matches!(
            replacement.change,
            EventChange::Survive {
                destroy: Some(Ref::Source),
                ..
            }
        )),
        _ => None,
    }
}

/// CR 616.1, 616.1g: settle one destruction before any replacement of the
/// move it contains. `prior` is the group's common prior state, or the state
/// before a lone event, so validating a leaf, appending to its group and
/// applying it all select the same replacement, whatever other members have
/// changed. Two or more applicable effects ask the permanent's controller.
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
    let mut live = live_replacements(prior, object)?;
    // CR 122.1c: only an effect's destruction meets a shield counter;
    // state-based destruction (CR 704.5g, 704.5h) is no effect.
    if !by_effect {
        live.retain(|(_, by)| *by != Instead::ShieldCounter);
    }
    let regenerates = |by: &Instead| {
        matches!(
            by,
            Instead::Survive(Survival {
                regeneration: true,
                ..
            })
        )
    };
    if live.iter().any(|(_, by)| regenerates(by)) {
        // CR 701.19c: "can't be regenerated" withholds only regeneration.
        if !permission
            .ok_or("regeneration requires its prepared destruction wave")?
            .allows()
        {
            live.retain(|(_, by)| !regenerates(by));
        }
    }
    // The recorded prior facts carry the shield an event consumes.
    for (_, by) in &live {
        if let Instead::Survive(Survival {
            shield: Some(id), ..
        }) = by
            && !before.is_some_and(|prior| prior.effects.iter().any(|e| e.id == *id))
        {
            return Err("missing common-prior destruction shield".into());
        }
    }
    match live.as_slice() {
        [] => return Ok(Fate::Proceeds),
        [(_, by)] => return Ok(Fate::Replaced(*by)),
        _ => {}
    }
    let chooser = prior.current(object)?.controller;
    let request = OrderRequest {
        chooser,
        holder: TargetEntity::Object { object },
        shown: prior.handle_for(chooser, object).is_ok().then_some(object),
        choice: ReplacementChoice::Destroy {
            offered: live.iter().map(|(key, _)| *key).collect(),
        },
    };
    let ReplacementAnswer::Destroy { effect } = prior.replacement_answer(request)? else {
        return Err("expected a destruction replacement answer".into());
    };
    let (_, by) = live
        .into_iter()
        .find(|(key, _)| *key == effect)
        .ok_or("destruction replaced by a foreign effect")?;
    Ok(Fate::Replaced(by))
}

/// The permission of an Aura's destruction that its own static rule
/// proposes: nothing forbids that Aura's regeneration.
pub(super) fn appended_authority() -> BatchAuthority<'static> {
    BatchAuthority::Settlement(SettlementAuthority::Regeneration(
        RegenerationPermission::for_appended_destruction(),
    ))
}

/// CR 702.89a: the permanent destroyed instead of `event`'s, as a new leaf of
/// the same group. One that a member already destroys or moves off the
/// battlefield gets no second event, even if that member is itself replaced:
/// CR 704.7 has one replacement answer simultaneous actions with the same
/// result, and one event destroys a permanent once.
pub(super) fn appended_destruction<'e>(
    common: &RulesTxn,
    event: &ProposedEvent,
    mut members: impl Iterator<Item = &'e ProposedEvent>,
    before: &PreEventFacts,
    authority: BatchAuthority<'_>,
) -> Result<Option<ProposedEvent>, RuleError> {
    let Fate::Replaced(Instead::Survive(Survival {
        destroy: Some(object),
        ..
    })) = fate(common, event, permission(authority), Some(before))?
    else {
        return Ok(None);
    };
    Ok((!members.any(|member| departs(member, object)))
        .then_some(ProposedEvent::DestroyPermanent { object }))
}

/// Whether `event` destroys `permanent` or moves it off the battlefield.
fn departs(event: &ProposedEvent, permanent: ObjectId) -> bool {
    match event {
        ProposedEvent::DestroyPermanent { object }
        | ProposedEvent::StateBasedGraveyard { object, .. }
        | ProposedEvent::Sacrifice { object, .. }
        | ProposedEvent::PutInOwnerLibrary { object, .. }
        | ProposedEvent::CeaseToken { object } => *object == permanent,
        ProposedEvent::Move {
            object,
            destination,
        } => *object == permanent && *destination != Zone::Battlefield,
        _ => false,
    }
}

/// CR 701.19a-b, 122.1c, 702.89a: the state change a replacement makes to
/// the permanent itself.
fn apply_chosen_replacement(
    txn: &mut RulesTxn,
    object: ObjectId,
    by: Instead,
    grouped: bool,
) -> Result<EventFacts, String> {
    let live = txn
        .rules_mut()
        .objects
        .get_mut(&object.card)
        .filter(|live| live.id == object)
        .ok_or("missing object of a replaced destruction")?;
    let mut facts = EventFacts {
        object: Some(object),
        prevented: true,
        undestroyed: Some(match by {
            Instead::ShieldCounter => Undestroyed::ShieldCounter,
            Instead::Survive(Survival {
                regeneration: true, ..
            }) => Undestroyed::Regenerated,
            Instead::Survive(Survival {
                destroy: Some(aura),
                ..
            }) => Undestroyed::AuraDestroyed { aura },
            Instead::Survive(_) => return Err("untold destruction replacement".into()),
        }),
        ..Default::default()
    };
    match by {
        Instead::ShieldCounter => {
            live.remove_counters(&CounterKind::Shield, &Quantity::from(1));
        }
        Instead::Survive(Survival {
            tap,
            leave_combat,
            destroy,
            shield,
            ..
        }) => {
            // Only a simultaneous group appends the other destruction.
            if destroy.is_some() && !grouped {
                return Err("a destruction in its place needs a simultaneous group".into());
            }
            live.marked_damage = Quantity::zero();
            if tap {
                // A shield's receipt names the shield, and its tap is read
                // from the two states. A static ability has no resolved
                // effect to name, so its receipt records the tap itself.
                facts.tapped = (shield.is_none() && !live.tapped).then_some(true);
                live.tapped = true;
            }
            // CR 704.5h checks damage since the preceding SBA observation.
            // The SBA wave separately consumes its checked deathtouch windows.
            if leave_combat {
                txn.remove_from_combat(object);
            }
            if let Some(shield) = shield {
                facts.replacement = Some(shield);
                txn.rules_mut().effects.retain(|e| e.id != shield);
            }
        }
    }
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
        let replaceable = live_replacements(txn, object)?
            .iter()
            .any(|(_, by)| by_effect || *by != Instead::ShieldCounter);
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
            return apply_chosen_replacement(txn, object, by, movement.prior.is_some());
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
        return apply_chosen_replacement(txn, object, by, movement.prior.is_some());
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
