use super::*;

impl RulesTxn {
    /// `validate_characteristic_identity` for captured facts, whose transform
    /// count names the face they were captured with (CR 712.15).
    /// CR 122.1, 608.2h: retained counters feed last-known reads, so they
    /// hold only admitted kinds, exactly as a permanent's own counters do.
    #[inline]
    pub(crate) fn validate_fact_counters(fact: &ObjectBefore) -> Result<(), String> {
        validate_fact_counters(fact)
    }

    #[inline]
    pub(crate) fn validate_fact_identity(&self, fact: &ObjectBefore) -> Result<(), String> {
        validate_fact_identity(self, fact)
    }

    // Copiable identity is immutable within each incarnation except for the
    // face a transforming permanent has up, which `transforms` records.
    // Independent replay proves the continuous changes present at the
    // capture boundary.
    #[inline]
    pub(crate) fn validate_characteristic_identity(
        &self,
        view: CopiableView<'_>,
        zone: Zone,
        c: &Characteristics,
    ) -> Result<(), String> {
        validate_characteristic_identity(self, view, zone, c)
    }

    // CR 104.3a/800.4a, 510.2, 608.2h: from attachments-v1 an Aura owned by
    // another player can leave with its conceding owner while prepared damage
    // awaits a choice. The frozen characteristics and keywords stay
    // authoritative; departure-invariant facts must still match.
    #[inline]
    pub(in crate::engine) fn frozen_damage_source_matches(
        &self,
        frozen: &ObjectBefore,
        current: ObjectBefore,
    ) -> bool {
        frozen_damage_source_matches(self, frozen, current)
    }

    #[inline]
    pub(super) fn validate_source_appearance(
        &self,
        damage: &PreparedDamage,
        fact: &ObjectBefore,
    ) -> Result<(), String> {
        validate_source_appearance(self, damage, fact)
    }

    #[inline]
    pub(in crate::engine) fn prepared_damage_source_matches(
        &self,
        damage: &PreparedDamage,
        current: ObjectBefore,
    ) -> bool {
        prepared_damage_source_matches(self, damage, current)
    }

    #[inline]
    pub(crate) fn validate_damage_group(&self, tx: &DamageGroup) -> Result<(), String> {
        validate_damage_group(self, tx)
    }
}

fn validate_fact_counters(fact: &ObjectBefore) -> Result<(), String> {
    if !tokens::counter_kinds_valid(&fact.counters) {
        return Err("captured counter kind admission".into());
    }
    if fact.plus_one_counters.is_negative()
        || fact.loyalty_counters.is_negative()
        || !tokens::counter_stacks_valid(&fact.counters)
    {
        return Err("captured counter facts".into());
    }
    Ok(())
}

fn validate_fact_identity(txn: &RulesTxn, fact: &ObjectBefore) -> Result<(), String> {
    history_query::validate_receipt(
        txn,
        fact.object,
        fact.zone,
        fact.completion_costs.as_deref(),
    )?;
    let seats = txn.state.rules.players.len();
    if let Some(destination) = fact.attacked
        && (fact.zone != Zone::Battlefield
            || !fact.characteristics.has_type(CardKind::Creature)
            || match destination {
                DamageRecipient::Player { player } => !txn.seating().has(player),
                DamageRecipient::Permanent { object } => {
                    !txn.state.rules.cards.contains_key(&object.card)
                }
            })
    {
        return Err("invalid captured attack destination".into());
    }
    let valid = |marks: &Marks| {
        (fact.zone == Zone::Battlefield || marks.is_empty())
            && marks.valid(false, |p| usize::from(p.0) < seats)
    };
    let bearer = |mark: &Mark| mark.name == MarkName::RingBearer;
    if !valid(&fact.marks)
        || !valid(&fact.effective_marks)
        || !(fact.marks.iter()).all(|mark| {
            fact.effective_marks.contains(mark) || bearer(mark) && fact.phased_out.is_some()
        })
        || !(fact.effective_marks.iter()).all(|mark| fact.marks.contains(mark) || mark.by.is_some())
    {
        return Err("captured marks".into());
    }
    RulesTxn::validate_fact_counters(fact)?;
    txn.validate_characteristic_identity(fact.view(), fact.zone, &fact.characteristics)
}

fn validate_characteristic_identity(
    txn: &RulesTxn,
    view: CopiableView<'_>,
    zone: Zone,
    c: &Characteristics,
) -> Result<(), String> {
    let CopiableView::Fact {
        source,
        transforms,
        face_down,
        copy,
        lock,
    } = view
    else {
        return Err("characteristic identity reads captured facts".into());
    };
    // CR 709.5: facts that kept no lock state match any state a
    // battlefield Room can have.
    if lock.is_none()
        && zone == Zone::Battlefield
        && txn.copiable_values(view)?.doors(txn)?.is_some()
    {
        let mut result = Err("captured Room facts match no lock state".to_owned());
        for lock in crate::engine::rooms::LockState::ALL {
            let view = CopiableView::Fact {
                source,
                transforms,
                face_down,
                copy,
                lock: Some(lock),
            };
            result = validate_characteristic_identity(txn, view, zone, c);
            if result.is_ok() {
                break;
            }
        }
        return result;
    }
    // CR 707.5: an entry copy exists only on the battlefield.
    if copy.is_some() && zone != Zone::Battlefield {
        return Err("captured copy facts off the battlefield".into());
    }
    // CR 707.9a: captured copied values name real faces and gained abilities.
    if copy.is_some_and(|copy| !copy.valid(txn)) {
        return Err("captured copy facts name unknown values".into());
    }
    let definition = txn.physical_definition(source.card)?;
    if transforms > 0 && !definition.transforms() {
        return Err("captured facts transformed a card that does not transform".into());
    }
    // CR 708.2: face-down facts have the face-down copiable values. Any
    // card can be manifested face down (CR 701.40a), never transformed.
    if face_down.is_some() && transforms > 0
        || matches!(face_down, Some(FaceDown::Turned | FaceDown::Listed(_)))
            && zone != Zone::Battlefield
    {
        return Err("captured face-down facts for a card that cannot be face down".into());
    }
    let values = txn.copiable_values(view)?;
    let mut base = if face_down.is_none()
        && copy.is_none()
        && definition.layout == FaceLayout::Split
        && zone != Zone::Stack
        && values.lock().is_none()
    {
        if source.face != CardFace::Front {
            return Err("captured split half outside the stack".into());
        }
        definition.card_characteristics().into_owned()
    } else {
        // CR 707.9b: the copy exceptions are copiable values.
        values.characteristics()?.into_owned()
    };
    if values.definition.bestows()
        && !c.has_type(CardKind::Creature)
        && c.subtypes.iter().any(|subtype| subtype == "Aura")
    {
        crate::engine::layers::types::become_aura(&mut base);
    }
    // CR 208.3: on the battlefield only a creature has power and toughness;
    // elsewhere an object has its printed values.
    let has_stats =
        c.has_type(CardKind::Creature) || (zone != Zone::Battlefield && base.power.is_some());
    if has_stats != c.power.is_some() || c.power.is_some() != c.toughness.is_some() {
        return Err("modified source has invalid stat shape".into());
    }
    // Replay authenticates which provider existed at the original capture.
    base.power = c.power.clone();
    base.toughness = c.toughness.clone();
    // CR 613.1: layers 4 and 5 can change types, subtypes and colors. The
    // engine derives the result, and restore replays it. No effect changes
    // basic or removes legendary.
    if zone == Zone::Battlefield {
        base.legendary |= c.legendary;
        base.snow = c.snow;
    }
    base.kind = c.kind;
    base.additional_types.clone_from(&c.additional_types);
    base.subtypes.clone_from(&c.subtypes);
    base.all_creature_types = c.all_creature_types;
    base.colors.clone_from(&c.colors);
    if base != *c {
        return Err("modified source changed printed identity".into());
    }
    Ok(())
}

/// CR 506.4, 800.4a: whether `now` can be what is left of the part `before`
/// had in combat after a player left: the creatures it opposed and what it
/// attacked may be gone, or it was itself removed. Nothing else changes a
/// part while damage waits.
fn combat_remains(txn: &RulesTxn, before: &ObjectBefore, now: &ObjectBefore) -> bool {
    use crate::query::Attacked;
    let (was, is) = (&before.combat, &now.combat);
    if (was, before.attacked) == (is, now.attacked) {
        return true;
    }
    if !txn.someone_left() {
        return false;
    }
    if *is == CombatBefore::default() {
        return now.attacked.is_none();
    }
    let mut opposed = was.opposed.iter();
    let attacks = (is.attacked, now.attacked) == (was.attacked, before.attacked)
        || was.attacked.is_some() && (is.attacked, now.attacked) == (Some(Attacked::Nothing), None);
    attacks
        && (is.unblocked, is.blocked, is.blocking) == (was.unblocked, was.blocked, was.blocking)
        && is
            .opposed
            .iter()
            .all(|kept| opposed.any(|object| object == kept))
}

fn frozen_damage_source_matches(
    txn: &RulesTxn,
    frozen: &ObjectBefore,
    current: ObjectBefore,
) -> bool {
    if !combat_remains(txn, frozen, &current) {
        return false;
    }
    ObjectBefore {
        combat: frozen.combat.clone(),
        attacked: frozen.attacked,
        marks: frozen.marks.clone(),
        effective_marks: frozen.effective_marks.clone(),
        transforms: frozen.transforms,
        face_down: frozen.face_down,
        characteristics: frozen.characteristics.clone(),
        base: frozen.base.clone(),
        bearing: frozen.bearing.clone(),
        keywords: frozen.keywords.clone(),
        plus_one_counters: frozen.plus_one_counters.clone(),
        counters: frozen.counters.clone(),
        // Reversible-row facts outside the damage source's consumed identity.
        loyalty_counters: frozen.loyalty_counters.clone(),
        loyalty_used_turn: frozen.loyalty_used_turn,
        attached_to: frozen.attached_to,
        bestowed: frozen.bestowed,
        reconfigured: frozen.reconfigured,
        attachment_timestamp: frozen.attachment_timestamp,
        phased_out: frozen.phased_out,
        exiled_face_down: frozen.exiled_face_down,
        exile_permission: frozen.exile_permission,
        ..current
    } == *frozen
}

fn validate_source_appearance(
    txn: &RulesTxn,
    damage: &PreparedDamage,
    fact: &ObjectBefore,
) -> Result<(), String> {
    txn.validate_fact_identity(fact)?;
    if !txn.seating().has(fact.controller)
        || !txn.seating().has(fact.default_controller)
        || fact.marked_damage.is_negative()
        || txn
            .state
            .rules
            .cards
            .get(&fact.object.card)
            .is_none_or(|c| c.owner != fact.owner)
        || (fact.attack_ready && !damage.source.attack_ready)
        || (fact.controller != damage.source.controller && fact.zone != Zone::Battlefield)
        || !combat_remains(txn, &damage.source, fact)
        || (ObjectBefore {
            combat: fact.combat.clone(),
            attacked: fact.attacked,
            transforms: fact.transforms,
            face_down: fact.face_down,
            controller: fact.controller,
            // CR 702.30a: a control change restarts control history.
            control_upkeeps: fact.control_upkeeps,
            attack_ready: fact.attack_ready,
            characteristics: fact.characteristics.clone(),
            base: fact.base.clone(),
            bearing: fact.bearing.clone(),
            keywords: fact.keywords.clone(),
            plus_one_counters: fact.plus_one_counters.clone(),
            counters: fact.counters.clone(),
            loyalty_counters: fact.loyalty_counters.clone(),
            loyalty_used_turn: fact.loyalty_used_turn,
            attached_to: fact.attached_to,
            bestowed: fact.bestowed,
            reconfigured: fact.reconfigured,
            attachment_timestamp: fact.attachment_timestamp,
            phased_out: fact.phased_out,
            exiled_face_down: fact.exiled_face_down,
            exile_permission: fact.exile_permission,
            ..damage.source.clone()
        }) != *fact
    {
        return Err("invalid replacement source identity/consumed facts".into());
    }
    Ok(())
}

fn prepared_damage_source_matches(
    txn: &RulesTxn,
    damage: &PreparedDamage,
    current: ObjectBefore,
) -> bool {
    if txn.frozen_damage_source_matches(&damage.source, current.clone()) {
        return true;
    }
    // Only the bounded fact refreshed by a typed ControlChanged can
    // justify changed control/readiness. Every other consumed fact remains
    // bound, and coherent historical lies still require input replay.
    damage.source_appearance.as_deref().is_some_and(|latest| {
        txn.validate_source_appearance(damage, latest).is_ok()
            && txn.frozen_damage_source_matches(latest, current)
    })
}

/// CR 120.1, 615, 702.16e: an intrinsic protection row's protector, read
/// from the facts kept as the damage was prevented, never the live object
/// (it may have left): the recipient itself, on the battlefield then, and a
/// permanent that could be dealt damage, by the executor's own type test
/// (`damageable_permanent_type`). Marked damage is a mark, not a type
/// (CR 120.6), so it is only checked for sign.
fn kept_protector(
    txn: &RulesTxn,
    d: &PreparedDamage,
    source: ObjectId,
    protector: &ObjectBefore,
) -> bool {
    d.recipient == (DamageRecipient::Permanent { object: source })
        && protector.object == source
        && protector.zone == Zone::Battlefield
        && RulesTxn::damageable_permanent_type(&protector.characteristics)
        && txn.seating().has(protector.controller)
        && txn.seating().has(protector.default_controller)
        && !protector.marked_damage.is_negative()
        && txn
            .state
            .rules
            .cards
            .get(&source.card)
            .is_some_and(|card| card.owner == protector.owner)
}

fn validate_damage_group(txn: &RulesTxn, tx: &DamageGroup) -> Result<(), String> {
    let existing_limit = txn
        .damage_limit()
        .saturating_mul(txn.effect_limit().saturating_add(2));
    // Static damage abilities are bounded by the unique (event, ability)
    // prefix below; each needs a distinct live battlefield ability.
    let applications = tx
        .applications
        .iter()
        .filter(|a| !matches!(a.effect, EffectKey::StaticAbility { .. }))
        .count();
    if tx.entries.is_empty()
            || tx.entries.len() > txn.damage_limit()
            // At most one additional intrinsic source per original occurrence.
            || applications > existing_limit.saturating_add(tx.entries.len())
            || (applications > existing_limit && tx.applications.iter().filter(|a|
                !matches!(a.effect, EffectKey::IntrinsicProtectionFromEverything { .. }
                    | EffectKey::IntrinsicProtectionFromColor { .. }
                    | EffectKey::IntrinsicProtectionFromQuality { .. }
                    | EffectKey::IntrinsicProtectionFromPlayer { .. }
                    | EffectKey::ShieldCounter { .. }
                    | EffectKey::StaticAbility { .. })
            ).count() > existing_limit)

            || tx.id.0 >= txn.state.rules.next_damage_transaction_id
    {
        return Err("damage transaction resource/identity invariant".into());
    }
    if tx.kind == DamageKind::Combat {
        RulesTxn::validate_combat_player_members(
            tx.entries
                .iter()
                .map(|d| (d.source.object, &d.original_recipient)),
        )?;
    }
    for (i, d) in tx.entries.iter().enumerate() {
        let physical = txn
            .state
            .rules
            .cards
            .get(&d.source.object.card)
            .ok_or("missing damage physical source")?;
        if d.id != DamageId(i as u32)
            || d.source.owner != physical.owner
            || !txn.seating().has(d.controller)
            || !txn.seating().has(d.source.controller)
            || !txn.seating().has(d.source.default_controller)
            || !txn.handles_fit(&d.source_handles, 1)
            || d.original_amount <= Quantity::zero()
            || d.amount.is_negative()
        {
            return Err("damage source identity/quantity invariant".into());
        }
        txn.validate_fact_identity(&d.source)?;
        if let Some(fact) = &d.source_appearance {
            txn.validate_source_appearance(d, fact)?;
        }
        let battlefield_creature = d.source.zone == Zone::Battlefield
            && d.source.characteristics.has_type(CardKind::Creature);
        if let Ok(current) = txn.current_source_facts(d.source.object)
            && !txn.prepared_damage_source_matches(d, current)
        {
            return Err("prepared damage source changed consumed facts".into());
        }
        // CR 510.1a: combat damage is dealt only by attacking and blocking creatures.
        if tx.kind == DamageKind::Combat
            && (!battlefield_creature || d.source.controller != d.controller)
        {
            return Err("invalid assigned combat source".into());
        }
    }
    let mut prefix = tx.clone();
    prefix.applications.clear();
    for hit in &mut prefix.entries {
        hit.amount = hit.original_amount.clone();
        hit.recipient = hit.original_recipient;
        hit.applied.clear();
    }
    let everyone_live = !txn.someone_left();
    let mut shields: BTreeMap<EffectId, Quantity> = BTreeMap::new();
    for a in &tx.applications {
        let d = prefix
            .entries
            .get(a.damage.0 as usize)
            .ok_or("unknown application occurrence")?
            .clone();
        if !a.before.is_positive() {
            return Err("empty damage prefix".into());
        }
        // CR 616.1f: as long as the board is intact, re-read eligibility,
        // roles and limits from the authenticated prefix rather than the save.
        if everyone_live {
            let pair = DamageEffectCandidate {
                effect: a.effect,
                damage: a.damage,
            };
            if txn.damage_application(&prefix, &pair)?.as_ref() != Some(a) {
                return Err("invalid damage application".into());
            }
            prefix.apply_hit(txn, a.clone())?;
            continue;
        }
        if let Some(role) = a.relative.as_deref() {
            txn.validate_fact_identity(role)?;
            if role.object != d.source.object
                && d.recipient
                    != (DamageRecipient::Permanent {
                        object: role.object,
                    })
            {
                return Err("damage role differs from its hit".into());
            }
        }
        let mut redirected = None;
        let mut change = None;
        if a.qualification
            .as_ref()
            .is_some_and(|q| q.quality.is_some())
            != matches!(a.effect, EffectKey::IntrinsicProtectionFromQuality { .. })
        {
            return Err("inconsistent damage protection qualification".into());
        }
        let (after, prevented) = match &a.effect {
            EffectKey::Delayed { .. } | EffectKey::Emblem { .. } => {
                return Err("non-damage effect in choice".into());
            }
            EffectKey::IntrinsicProtectionFromEverything { source } => {
                // CR 615, 702.16e, 702.16j: the protector's facts kept as the
                // damage was prevented, never the recipient as it is now (it
                // may have left). Protection from everything has no
                // damage-source test, so only the source's identity is read.
                let qualification = a
                    .qualification
                    .as_deref()
                    .ok_or("missing consumed protection-from-everything facts")?;
                let protector = &qualification.effect_source;
                txn.validate_fact_identity(protector)?;
                txn.validate_source_appearance(&d, &qualification.damage_source)?;
                if !kept_protector(txn, &d, *source, protector)
                    || !protector
                        .keywords
                        .has(KeywordAbility::ProtectionFromEverything)
                {
                    return Err("invalid intrinsic prevention prefix".into());
                }
                (Quantity::zero(), a.before.clone())
            }
            EffectKey::IntrinsicProtectionFromQuality { source, .. } => {
                let qualification = a
                    .qualification
                    .as_deref()
                    .ok_or("missing protection facts")?;
                let quality = qualification
                    .quality
                    .as_ref()
                    .ok_or("missing protection quality")?;
                let protector = &qualification.effect_source;
                txn.validate_fact_identity(protector)?;
                txn.validate_source_appearance(&d, &qualification.damage_source)?;
                if !kept_protector(txn, &d, *source, protector)
                    || !Pred::valid_protection(std::slice::from_ref(quality))
                    || quality.matches_characteristics(&qualification.damage_source.characteristics)
                        != Some(true)
                {
                    return Err("invalid quality prevention prefix".into());
                }
                (Quantity::zero(), a.before.clone())
            }
            EffectKey::IntrinsicProtectionFromColor { source, color } => {
                let qualification = a
                    .qualification
                    .as_deref()
                    .ok_or("missing consumed fixed-color protection facts")?;
                let protector = &qualification.effect_source;
                txn.validate_fact_identity(protector)?;
                txn.validate_source_appearance(&d, &qualification.damage_source)?;
                // Replay proves the already-consumed recipient and damage-time
                // colors even when either object or its color provider left.
                if !kept_protector(txn, &d, *source, protector)
                    || !protector
                        .keywords
                        .iter()
                        .any(|k| k.name.fixed_protection_color() == Some(*color))
                    || !qualification
                        .damage_source
                        .characteristics
                        .colors
                        .contains(color)
                {
                    return Err("invalid fixed-color prevention prefix".into());
                }
                (Quantity::zero(), a.before.clone())
            }
            EffectKey::IntrinsicProtectionFromPlayer { source, player } => {
                let qualification = a
                    .qualification
                    .as_deref()
                    .ok_or("missing protection facts")?;
                let protector = &qualification.effect_source;
                txn.validate_fact_identity(protector)?;
                txn.validate_source_appearance(&d, &qualification.damage_source)?;
                if !kept_protector(txn, &d, *source, protector)
                    || qualification.damage_source.controller != *player
                {
                    return Err("invalid player protection prefix".into());
                }
                (Quantity::zero(), a.before.clone())
            }
            EffectKey::ShieldCounter { object } => {
                let qualification = a
                    .qualification
                    .as_deref()
                    .ok_or("missing consumed shield counter facts")?;
                let shielded = &qualification.effect_source;
                txn.validate_fact_identity(shielded)?;
                txn.validate_source_appearance(&d, &qualification.damage_source)?;
                if !kept_protector(txn, &d, *object, shielded)
                    || !shielded.counters.iter().any(|stack| {
                        stack.kind == mtg_contracts::kir::CounterKind::Shield
                            && stack.count > Quantity::zero()
                    })
                {
                    return Err("invalid shield counter prefix".into());
                }
                // CR 615.12: unpreventable damage passes through whole.
                if a.prevented == Quantity::zero() {
                    (a.before.clone(), Quantity::zero())
                } else {
                    (Quantity::zero(), a.before.clone())
                }
            }
            EffectKey::Resolved { id } => {
                if a.qualification.is_some() {
                    return Err(
                        "resolved damage effect cannot carry protection qualification".into(),
                    );
                }
                let applied = txn.state.rules.effects.iter().find(|e| e.id == *id);
                match applied.map(|e| &e.kind) {
                    // CR 611.2b, 800.4a: one that lasted for as long as
                    // something a player took along was there has ended. What
                    // it prevented stays prevented.
                    None => {
                        let mut whole = a.after.clone();
                        whole.add(&a.prevented);
                        if id.0 >= txn.state.rules.next_effect_id
                            || a.recipient_after.is_some()
                            || a.after.is_negative()
                            || !a.prevented.is_positive()
                            || whole != a.before
                        {
                            return Err("missing applied resolved effect".into());
                        }
                        (a.after.clone(), a.prevented.clone())
                    }
                    Some(ResolvedEffectKind::Replacement {
                        replacement,
                        bound,
                        remaining,
                        ..
                    }) => {
                        let mtg_contracts::kir::ReplacedEvent::Damage(event) = &replacement.event
                        else {
                            return Err("applied effect wrong domain".into());
                        };
                        if !damage_rules::may_watch(event, bound, &d.recipient) {
                            return Err("resolved damage effect names another recipient".into());
                        }
                        change = Some(&replacement.change);
                        if let EventChange::Redirect { to } = &replacement.change {
                            let to = damage_rules::project(to, a.relative.as_deref(), |name| {
                                damage_rules::captured_recipient(name, bound)
                            })
                            .filter(|to| *to != d.recipient)
                            .ok_or("redirect prefix has no destination")?;
                            redirected = Some(to);
                            (a.before.clone(), Quantity::zero())
                        } else if unprevented(replacement, a) {
                            (a.before.clone(), Quantity::zero())
                        } else {
                            // CR 615.7: the shield's value before this
                            // transaction less what earlier members used.
                            let left = remaining.as_ref().map(|remaining| {
                                let mut left = remaining.clone();
                                left.subtract(&shields.get(id).cloned().unwrap_or_default());
                                left
                            });
                            let (after, prevented) = damage_rules::changed_amounts(
                                &replacement.change,
                                &a.before,
                                left,
                                None,
                            )?
                            .ok_or("damage prefix applied a prevention of nothing")?;
                            shields.entry(*id).or_default().add(&prevented);
                            (after, prevented)
                        }
                    }

                    // CR 800.4a: a player who left is no longer protected.
                    Some(ResolvedEffectKind::Rule { .. })
                        if damage::protects_hit(txn, &d, a.effect)?
                            || (txn.recipient_chooser(&d.recipient)?.is_none()
                                && matches!(
                                    applied.and_then(|e| e.rule()),
                                    Some((
                                        Rule::PlayerKeywords {
                                            protection: Some(_),
                                            ..
                                        },
                                        _
                                    ))
                                )) =>
                    {
                        (Quantity::zero(), a.before.clone())
                    }
                    _ => return Err("applied effect wrong domain".into()),
                }
            }
            EffectKey::StaticAbility { ability } => {
                // The consumed static source may since have departed;
                // its consumed facts bind the applied ability.
                let qualification = a
                    .qualification
                    .as_deref()
                    .ok_or("missing consumed static damage facts")?;
                let holder = &qualification.effect_source;
                txn.validate_fact_identity(holder)?;
                txn.validate_source_appearance(&d, &qualification.damage_source)?;
                if ability.source.object() != Some(holder.object)
                    || holder.zone != Zone::Battlefield
                {
                    return Err("invalid static damage prefix".into());
                }
                // CR 712.15: the face the holder had up when its
                // ability applied, even after it departed (CR 800.4a).
                let given = qualification.given.as_ref();
                let text = ability_layers::used_static(txn, ability.at, holder, given)?
                    .map(|used| &used.ability.effect);
                if matches!(
                    text,
                    Some(StaticEffect::Rule {
                        rule: Rule::PlayerKeywords {
                            protection: Some(_),
                            ..
                        },
                        ..
                    })
                ) {
                    if !matches!(d.recipient, DamageRecipient::Player { .. }) {
                        return Err("invalid player protection prefix".into());
                    }
                    (Quantity::zero(), a.before.clone())
                } else {
                    let Some(StaticEffect::Rule {
                        rule: Rule::Replacement { replacement },
                        ..
                    }) = text
                    else {
                        return Err("static damage prefix names no rule".into());
                    };
                    change = Some(&replacement.change);
                    if !matches!(
                        replacement.event,
                        mtg_contracts::kir::ReplacedEvent::Damage(_)
                    ) {
                        return Err("static damage prefix names another event".into());
                    }
                    if let EventChange::Redirect { to } = &replacement.change {
                        let destination =
                            damage_rules::project(to, a.relative.as_deref(), |name| {
                                damage_rules::redirect_recipient(
                                    name,
                                    holder.object,
                                    holder.attached_to,
                                )
                            })
                            .ok_or("redirect prefix has no destination")?;
                        if destination == d.recipient {
                            return Err("redirect prefix leaves recipient unchanged".into());
                        }
                        // CR 800.4a can remove a participant or object
                        // mid-choice, or end what the rule reads, so that it
                        // no longer applies. One that still does must name the
                        // same destination.
                        let whose = a.relative.as_deref().unwrap_or(holder).controller;
                        let recipient = match d.recipient {
                            DamageRecipient::Permanent { .. } => Some(whose),
                            DamageRecipient::Player { player } => Some(player),
                        };
                        if txn.recipient_chooser(&d.recipient)? == recipient
                            && txn.recipient_chooser(&destination)?.is_some()
                            && txn.is_live(holder.controller)
                            && txn.current(holder.object).is_ok_and(|now| {
                                (now.controller, now.attached_to)
                                    == (holder.controller, holder.attached_to)
                            })
                        {
                            let applied = txn.static_damage_application(tx.kind, &d, *ability)?;
                            let now = applied.and_then(|read| read.recipient);
                            if now.is_some_and(|now| now != destination) {
                                return Err(
                                    "redirect prefix destination differs from static rule".into()
                                );
                            }
                        }
                        redirected = Some(destination);
                        (a.before.clone(), Quantity::zero())
                    } else if unprevented(replacement, a) {
                        (a.before.clone(), Quantity::zero())
                    } else {
                        damage_rules::changed_amounts(
                            &replacement.change,
                            &a.before,
                            None,
                            a.limit.as_ref(),
                        )?
                        .ok_or("damage prefix applied a prevention of nothing")?
                    }
                }
            }
        };
        if a.after != after || a.prevented != prevented || a.recipient_after != redirected {
            return Err("invalid transformed damage prefix".into());
        }
        prefix.apply_recorded_hit(a.clone(), change)?;
    }
    if prefix.entries != tx.entries {
        return Err("damage ledger/prefix mismatch".into());
    }
    Ok(())
}

/// CR 615.12: a prevention that applied only for what else it does.
fn unprevented(replacement: &mtg_contracts::kir::Replacement, a: &DamageApplication) -> bool {
    a.prevented == Quantity::zero()
        && replacement.then.is_some()
        && matches!(replacement.change, EventChange::Prevent { .. })
}
