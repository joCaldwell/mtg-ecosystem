//! One destruction, proposed and settled (CR 701.8, 701.19, 702.12b, 704.5g-h,
//! 122.1c): what replaces it, the state change of each replacement, and the
//! instructions that create regeneration shields.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use batch_settlement::{RegenerationPermission, SettlementAuthority};
use events::{BatchAuthority, MoveContext};
use mtg_contracts::kir::{CounterKind, Ref, SetExpr};
use replacement::{OrderRequest, ReplacementAnswer, ReplacementChoice, next_replacement};

pub(super) fn creates_shield(event: &ProposedEvent) -> bool {
    matches!(event, ProposedEvent::CreateEffect { effect } if matches!(effect.kind, ResolvedEffectKind::RegenerationShield { .. }))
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

fn shield_target(effect: &ResolvedEffect) -> Option<ObjectId> {
    match effect.kind {
        ResolvedEffectKind::RegenerationShield { target } => Some(target),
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
    pub(super) fn regeneration_target(
        &self,
        frame: &Resolving,
        what: &SetExpr,
    ) -> Result<Option<ObjectId>, String> {
        regeneration_target(self, frame, what)
    }

    #[inline]
    pub(super) fn remove_object_bound_effects(&mut self, object: ObjectId) {
        remove_object_bound_effects(self, object)
    }

    #[inline]
    pub(super) fn apply_regeneration(
        &mut self,
        object: ObjectId,
        shield: EffectId,
    ) -> Result<EventFacts, String> {
        apply_regeneration(self, object, shield)
    }

    /// Preserve the separate rule boundary for a wave with a live shield. No
    /// per-member choice needs storing because all shields on one object are
    /// equivalent and the batch will select from its common prior.
    #[inline]
    pub(super) fn destruction_wave_has_shield(
        &self,
        leaves: &[ProposedEvent],
    ) -> Result<bool, String> {
        destruction_wave_has_shield(self, leaves)
    }

    /// CR 616.1g: settle destruction before considering any replacement of
    /// the contained move. All admitted shields on this incarnation have
    /// the same result and expiry, so use the oldest equivalent instance.
    #[inline]
    pub(super) fn settle_destruction(
        &self,
        object: ObjectId,
        permission: Option<RegenerationPermission>,
        before: Option<&PreEventFacts>,
    ) -> Result<Option<EffectId>, String> {
        settle_destruction(self, object, permission, before)
    }

    /// CR 122.1c, 616.1: the effect that replaces an effect's destruction
    /// of `object`, or a request for its controller to choose one.
    #[inline]
    pub(super) fn destroy_replacement(
        &self,
        object: ObjectId,
        permission: Option<RegenerationPermission>,
        before: Option<&PreEventFacts>,
    ) -> Result<Option<EffectKey>, RuleError> {
        destroy_replacement(self, object, permission, before)
    }

    #[inline]
    pub(super) fn destruction_is_prevented(
        &self,
        object: ObjectId,
        before: Option<&PreEventFacts>,
    ) -> Result<bool, String> {
        destruction_is_prevented(self, object, before)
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

fn regeneration_target(
    txn: &RulesTxn,
    frame: &Resolving,
    what: &SetExpr,
) -> Result<Option<ObjectId>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let target = match what {
        SetExpr::One {
            object: Ref::Source,
        } => entry.source_id()?,
        SetExpr::One {
            object: Ref::Target { slot },
        } => {
            if frame.legal_targets.get(*slot as usize) != Some(&true) {
                return Ok(None);
            }
            *txn.bound_object_target(entry, *slot as usize)
                .ok_or("missing regeneration target")?
        }
        SetExpr::One {
            object: Ref::AttachedTo,
        } => match txn.source_host(entry)? {
            Some(host) => host,
            None => return Ok(None),
        },
        _ => return Err("regeneration requires one permanent".into()),
    };
    Ok(txn
        .current(target)
        .is_ok_and(|o| o.present_on_battlefield())
        .then_some(target))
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
fn apply_regeneration(
    txn: &mut RulesTxn,
    object: ObjectId,
    shield: EffectId,
) -> Result<EventFacts, String> {
    let o = txn
        .rules_mut()
        .objects
        .get_mut(&object.card)
        .ok_or("missing regeneration object")?;
    o.tapped = true;
    o.marked_damage = Quantity::zero();
    // CR 704.5h checks damage since the preceding SBA observation.
    // The SBA wave separately consumes its checked deathtouch windows.
    txn.remove_from_combat(object);
    txn.rules_mut().effects.retain(|e| e.id != shield);
    Ok(EventFacts {
        object: Some(object),
        replacement: Some(shield),
        prevented: true,
        ..Default::default()
    })
}
fn destruction_wave_has_shield(txn: &RulesTxn, leaves: &[ProposedEvent]) -> Result<bool, String> {
    let targets: BTreeSet<_> = leaves.iter().filter_map(destruction_object).collect();
    for object in txn.state.rules.effects.iter().filter_map(shield_target) {
        if targets.contains(&object)
            && txn.current(object)?.present_on_battlefield()
            && !txn.has_keyword(object, KeywordAbility::Indestructible)?
        {
            return Ok(true);
        }
    }
    // CR 122.1c: only an effect's destruction meets a shield counter;
    // state-based destruction (CR 704.5g, 704.5h) is no effect.
    for event in leaves {
        if let ProposedEvent::DestroyPermanent { object } = event
            && txn.current(*object).is_ok_and(|o| {
                o.present_on_battlefield()
                    && o.counter_count(&CounterKind::Shield) > Quantity::zero()
            })
            && !txn.has_keyword(*object, KeywordAbility::Indestructible)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}
fn destroy_replacement(
    txn: &RulesTxn,
    object: ObjectId,
    permission: Option<RegenerationPermission>,
    before: Option<&PreEventFacts>,
) -> Result<Option<EffectKey>, RuleError> {
    let regeneration =
        settle_destruction(txn, object, permission, before)?.map(|id| EffectKey::Resolved { id });
    let subject = txn.current(object)?;
    // CR 701.19c: "can't be regenerated" withholds only the regeneration
    // shield; the shield counter's effect still applies.
    let counter = (subject.counter_count(&CounterKind::Shield) > Quantity::zero())
        .then_some(EffectKey::ShieldCounter { object });
    let (Some(regeneration), Some(counter)) = (regeneration, counter) else {
        return Ok(regeneration.or(counter));
    };
    let chooser = subject.controller;
    let request = OrderRequest {
        chooser,
        holder: TargetEntity::Object { object },
        shown: txn.handle_for(chooser, object).is_ok().then_some(object),
        choice: ReplacementChoice::Destroy {
            offered: vec![regeneration, counter],
        },
    };
    let ReplacementAnswer::Destroy { effect } = txn.replacement_answer(request)? else {
        return Err("expected a destruction replacement answer".into());
    };
    Ok(Some(effect))
}
fn settle_destruction(
    txn: &RulesTxn,
    object: ObjectId,
    permission: Option<RegenerationPermission>,
    before: Option<&PreEventFacts>,
) -> Result<Option<EffectId>, String> {
    let live = txn
        .state
        .rules
        .effects
        .iter()
        .find(|effect| shield_target(effect) == Some(object));
    let Some(live) = live else {
        return Ok(None);
    };
    if !permission
        .ok_or("regeneration requires its prepared destruction wave")?
        .allows()
    {
        return Ok(None);
    }
    let prior = before.ok_or("missing common-prior regeneration shield")?;
    let candidates = prior
        .effects
        .iter()
        .filter(|effect| shield_target(effect) == Some(object))
        .map(|effect| effect.id);
    let settled = next_replacement(candidates, &[], |id| *id, |_| Ok(0))?;
    if settled != Some(live.id) {
        return Err("missing common-prior regeneration shield".into());
    }
    Ok(settled)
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
    // CR 702.12b, 701.8b, 614.17c: a forbidden destruction
    // never reaches Move or its death-to-exile replacement.
    if txn.destruction_is_prevented(object, before)? {
        return Ok(EventFacts {
            object: Some(object),
            replacement: None,
            prevented: true,
            ..Default::default()
        });
    }
    let replacement = txn.destroy_replacement(object, permission(authority), before);
    match txn.defer_replacement(replacement)? {
        Some(EffectKey::Resolved { id }) => return txn.apply_regeneration(object, id),
        // CR 122.1c: remove a shield counter instead.
        Some(EffectKey::ShieldCounter { .. }) => {
            txn.rules_mut()
                .objects
                .get_mut(&object.card)
                .ok_or("missing shielded object")?
                .remove_counters(&CounterKind::Shield, &Quantity::from(1));
            return Ok(EventFacts {
                object: Some(object),
                prevented: true,
                ..Default::default()
            });
        }
        Some(_) => return Err("destruction replaced by a foreign effect".into()),
        None => {}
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
    if reason != CreatureLossReason::ZeroToughness
        && let Some(shield) = txn.settle_destruction(object, permission(authority), before)?
    {
        return txn.apply_regeneration(object, shield);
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
