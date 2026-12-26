//! Combat damage preparation and damage prevention/replacement choices.
//!
//! - `events`: continuous-effect lifecycle, creation, and cleanup events.
//! - `settle`: damage settlement, life loss/gain results, and damage-driven counter placements.
use super::*;
use mtg_contracts::kir::{CounterKind, PreventionAmount};

mod events;
mod settle;

pub(super) use events::install_entry_effect;
pub(in crate::engine) use events::{end_effects, start_pending};

impl RulesTxn {
    // CR 608.2b / 611.2c: creation rechecks current control; the captured
    // effect subsequently follows only the exact incarnation, never control.
    #[inline]
    pub(in crate::engine) fn validate_combat_player_members<'a>(
        members: impl Iterator<Item = (ObjectId, &'a DamageRecipient)>,
    ) -> Result<(), String> {
        validate_combat_player_members(members)
    }

    #[inline]
    pub(crate) fn prepare_combat_damage(
        &mut self,
        damage: Vec<DamageOccurrence>,
    ) -> Result<(), String> {
        prepare_combat_damage(self, damage)
    }

    #[inline]
    pub(in crate::engine) fn recipient_chooser(
        &self,
        recipient: &DamageRecipient,
    ) -> Result<Option<PlayerId>, String> {
        recipient_chooser(self, recipient)
    }

    /// CR 608.2h/609.7c/702.2e/702.15b-c: damage-time properties use the
    /// exact source's current public-zone appearance or its LKI when it has
    /// left or phased out (702.26b). Assignment facts preserve quantities and legality.
    #[inline]
    pub(in crate::engine) fn damage_source_appearance(
        &self,
        damage: &PreparedDamage,
    ) -> Result<ObjectBefore, String> {
        damage_source_appearance(self, damage)
    }

    // CR 702.16e,g and 616.1: separate printed qualities have separate
    // candidate identities even when a multicolored source matches both.
    #[inline]
    pub(super) fn intrinsic_protection_keys(
        &self,
        recipient: &DamageRecipient,
    ) -> Result<Vec<EffectKey>, String> {
        intrinsic_protection_keys(self, recipient)
    }

    #[inline]
    pub(in crate::engine) fn damage_application(
        &self,
        tx: &DamageGroup,
        pair: &DamageEffectCandidate,
    ) -> Result<Option<DamageApplication>, String> {
        damage_application(self, tx, pair)
    }

    #[inline]
    pub(in crate::engine) fn damage_offer(
        &self,
        tx: &DamageGroup,
    ) -> Result<Option<(PlayerId, TargetEntity, Vec<DamageEffectCandidate>)>, String> {
        damage_offer(self, tx)
    }

    /// One effect, or only protections, apply without a choice, except that
    /// a CR 615.7 shield offered for several simultaneous events lets the
    /// recipient choose which damage it prevents.
    #[inline]
    pub(in crate::engine) fn automatic_damage_pair(
        &self,
        tx: &DamageGroup,
        pairs: &[DamageEffectCandidate],
    ) -> bool {
        automatic_damage_pair(self, tx, pairs)
    }
}

fn validate_combat_player_members<'a>(
    members: impl Iterator<Item = (ObjectId, &'a DamageRecipient)>,
) -> Result<(), String> {
    let mut pairs = BTreeSet::new();
    for (source, recipient) in members {
        if let DamageRecipient::Player { player } = recipient
            && !pairs.insert((source, *player))
        {
            return Err("duplicate combat source/player occurrence".into());
        }
    }
    Ok(())
}

fn prepare_combat_damage(txn: &mut RulesTxn, damage: Vec<DamageOccurrence>) -> Result<(), String> {
    // Keep the existing typed capacity fault ahead of semantic validation,
    // including oversized vectors that also contain duplicate player edges.
    if damage.len() > txn.damage_limit() {
        return Err(txn.capacity_error(RuleFault::DamageCapacityExceeded {
            capacity: txn.damage_limit(),
            requested: damage.len(),
        }));
    }
    // CR 510.1b-c/510.2/603.2c: one player edge per source incarnation
    // in this combat damage step. Arbitrary vector splitting must not mint
    // extra occurrences. First/double strike use separate transactions.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    RulesTxn::validate_combat_player_members(damage.iter().map(|d| (d.source, &d.recipient)))?;
    let sources = damage.iter().map(|d| d.source).collect::<BTreeSet<_>>();
    let mut toughness_sources = BTreeSet::new();
    for source in sources {
        if txn.assigns_with_toughness(source)? {
            toughness_sources.insert(source);
        }
    }
    let entries = damage
        .into_iter()
        .enumerate()
        .map(|(i, d)| {
            Ok(PreparedDamage {
                source_appearance: None,
                source_handles: txn.capture_trigger_source_handles(d.source)?,
                id: DamageId(i as u32),
                source: txn.object_before(d.source)?,
                controller: d.controller,
                original_recipient: d.recipient,
                recipient: d.recipient,
                original_amount: d.amount.clone(),
                amount: d.amount,
                applied: vec![],
                unpreventable: false,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    txn.clear_damage_choices();
    txn.propose_damage(
        DamageKind::Combat,
        entries,
        BatchCause::Combat,
        BatchCompletion::Combat { toughness_sources },
    )
}

fn recipient_chooser(
    txn: &RulesTxn,
    recipient: &DamageRecipient,
) -> Result<Option<PlayerId>, String> {
    Ok(match recipient {
        DamageRecipient::Player { player } => txn.is_live(*player).then_some(*player),
        DamageRecipient::Permanent { object } => txn
            .is_permanent_damage_recipient(*object)?
            .then(|| txn.current(*object).ok().map(|o| o.controller))
            .flatten(),
    })
}

fn damage_source_appearance(
    txn: &RulesTxn,
    damage: &PreparedDamage,
) -> Result<ObjectBefore, String> {
    let appearance = if let Ok(current) = txn.current_source_facts(damage.source.object)
        && current.zone == damage.source.zone
    {
        current
    } else {
        damage
            .source_appearance
            .as_deref()
            .unwrap_or(&damage.source)
            .clone()
    };
    if !txn.seating().has(appearance.controller) {
        return Err("invalid damage-time source controller".into());
    }
    Ok(appearance)
}

fn intrinsic_protection_keys(
    txn: &RulesTxn,
    recipient: &DamageRecipient,
) -> Result<Vec<EffectKey>, String> {
    let DamageRecipient::Permanent { object } = *recipient else {
        return Ok(vec![]);
    };
    if !txn
        .current(object)
        .is_ok_and(|o| o.present_on_battlefield())
    {
        return Ok(vec![]);
    }
    let held = attachments::current_abilities::<KeywordAbility>(txn, object, None)?;
    let mut keys: Vec<_> = held
        .keywords
        .into_iter()
        .filter_map(KeywordAbility::fixed_protection_color)
        .map(|color| EffectKey::IntrinsicProtectionFromColor {
            source: object,
            color,
        })
        .collect();
    keys.extend((0..).zip(&held.qualities).map(|(quality, _)| {
        EffectKey::IntrinsicProtectionFromQuality {
            source: object,
            quality,
        }
    }));
    let from = |player| EffectKey::IntrinsicProtectionFromPlayer {
        source: object,
        player,
    };
    keys.extend(held.players.into_iter().map(from));
    if txn.has_keyword(object, KeywordAbility::ProtectionFromEverything)? {
        keys.push(EffectKey::IntrinsicProtectionFromEverything { source: object });
    }
    if txn.current(object)?.counter_count(&CounterKind::Shield) > Quantity::zero() {
        keys.push(EffectKey::ShieldCounter { object });
    }
    Ok(keys)
}

/// What `pair`'s effect makes of its hit; None when it doesn't apply. A
/// matching effect this engine cannot carry out is an error, never skipped.
pub(super) fn protects_hit(
    txn: &RulesTxn,
    d: &PreparedDamage,
    key: EffectKey,
) -> Result<bool, String> {
    let DamageRecipient::Player { player } = d.recipient else {
        return Ok(false);
    };
    let source = txn.damage_source_appearance(d)?;
    txn.player_protected_from(
        player,
        &source.characteristics,
        source.controller,
        Some(key),
    )
}

fn damage_application(
    txn: &RulesTxn,
    tx: &DamageGroup,
    pair: &DamageEffectCandidate,
) -> Result<Option<DamageApplication>, String> {
    let d = tx
        .entries
        .iter()
        .find(|d| d.id == pair.damage)
        .ok_or("unknown original damage occurrence")?;
    let Some(ref joined) = tx.combined(d, Some(pair.effect)) else {
        return Ok(None);
    };
    let d = joined.as_ref();
    if txn.recipient_chooser(&d.recipient)?.is_none() {
        return Ok(None);
    }
    let mut qualification = None;
    let mut relative = None;
    let mut limit = None;
    let mut recipient_after = None;
    let (after, prevented) = match &pair.effect {
        EffectKey::Delayed { .. } | EffectKey::Emblem { .. } => {
            return Err("non-damage effect in choice".into());
        }
        EffectKey::IntrinsicProtectionFromEverything { source } => {
            if d.recipient != (DamageRecipient::Permanent { object: *source })
                || !txn
                    .current(*source)
                    .is_ok_and(|o| o.present_on_battlefield())
                || !txn.has_keyword(*source, KeywordAbility::ProtectionFromEverything)?
            {
                return Ok(None);
            }
            // CR 615, 702.16e: the protector as it prevented the damage is
            // kept, so a later read never asks the recipient as it is now.
            qualification = Some(Box::new(DamageReplacementQualification {
                quality: None,
                effect_source: txn.object_before(*source)?,
                damage_source: txn.damage_source_appearance(d)?,
                given: None,
            }));
            (Quantity::zero(), d.amount.clone())
        }
        EffectKey::IntrinsicProtectionFromQuality { source, quality } => {
            if d.recipient != (DamageRecipient::Permanent { object: *source })
                || !txn
                    .current(*source)
                    .is_ok_and(|o| o.present_on_battlefield())
            {
                return Ok(None);
            }
            let damage_source = txn.damage_source_appearance(d)?;
            let Some(quality) =
                attachments::current_abilities::<KeywordAbility>(txn, *source, None)?
                    .qualities
                    .into_iter()
                    .nth(*quality as usize)
                    .filter(|q| {
                        q.matches_characteristics(&damage_source.characteristics) == Some(true)
                    })
            else {
                return Ok(None);
            };
            qualification = Some(Box::new(DamageReplacementQualification {
                quality: Some(quality),
                effect_source: txn.object_before(*source)?,
                damage_source,
                given: None,
            }));
            (Quantity::zero(), d.amount.clone())
        }
        // CR 702.16e, 702.16k: a source the player controls, or owns while
        // nobody controls it.
        EffectKey::IntrinsicProtectionFromPlayer { source, player } => {
            let damage_source = txn.damage_source_appearance(d)?;
            if d.recipient != (DamageRecipient::Permanent { object: *source })
                || damage_source.controller != *player
                || !(txn.current(*source)).is_ok_and(|o| o.present_on_battlefield())
                || !attachments::current_abilities::<KeywordAbility>(txn, *source, None)?
                    .players
                    .contains(player)
            {
                return Ok(None);
            }
            qualification = Some(Box::new(DamageReplacementQualification {
                quality: None,
                effect_source: txn.object_before(*source)?,
                damage_source,
                given: None,
            }));
            (Quantity::zero(), d.amount.clone())
        }
        EffectKey::IntrinsicProtectionFromColor { source, color } => {
            if d.recipient != (DamageRecipient::Permanent { object: *source })
                || !txn
                    .current(*source)
                    .is_ok_and(|o| o.present_on_battlefield())
                || !txn
                    .effective_protection_colors(*source)?
                    .any(|printed| printed == *color)
            {
                return Ok(None);
            }
            let damage_source = txn.damage_source_appearance(d)?;
            if !damage_source.characteristics.colors.contains(color) {
                return Ok(None);
            }
            qualification = Some(Box::new(DamageReplacementQualification {
                quality: None,
                effect_source: txn.object_before(*source)?,
                damage_source,
                given: None,
            }));
            (Quantity::zero(), d.amount.clone())
        }
        EffectKey::Resolved { id } => {
            let effect = txn
                .state
                .rules
                .effects
                .iter()
                .find(|e| e.id == *id)
                .ok_or("missing resolved effect")?;
            match &effect.kind {
                ResolvedEffectKind::Replacement { .. } => {
                    let Some(read) = txn.installed_damage_application(tx, d, effect)? else {
                        return Ok(None);
                    };
                    recipient_after = read.recipient;
                    relative = read.relative;
                    (read.after, read.prevented)
                }

                ResolvedEffectKind::Rule { .. } if protects_hit(txn, d, pair.effect)? => {
                    (Quantity::zero(), d.amount.clone())
                }
                _ => return Ok(None),
            }
        }
        EffectKey::ShieldCounter { object } => {
            if d.recipient != (DamageRecipient::Permanent { object: *object })
                || !txn
                    .current(*object)
                    .is_ok_and(|o| o.present_on_battlefield())
                || txn.current(*object)?.counter_count(&CounterKind::Shield) <= Quantity::zero()
            {
                return Ok(None);
            }
            qualification = Some(Box::new(DamageReplacementQualification {
                quality: None,
                effect_source: txn.object_before(*object)?,
                damage_source: txn.damage_source_appearance(d)?,
                given: None,
            }));
            // CR 615.12: unpreventable damage still applies the effect,
            // which prevents nothing but still removes its counter.
            if txn.damage_unpreventable(tx.kind, d)? {
                (d.amount.clone(), Quantity::zero())
            } else {
                (Quantity::zero(), d.amount.clone())
            }
        }
        EffectKey::StaticAbility { ability } => {
            let source = (ability.source.object()).ok_or("an emblem replaces no damage")?;
            qualification = Some(Box::new(DamageReplacementQualification {
                quality: None,
                effect_source: txn.object_before(source)?,
                damage_source: txn.damage_source_appearance(d)?,
                given: match ability.at {
                    StaticAt::Given { .. } => Some(txn.static_origin(*ability)?),
                    _ => None,
                },
            }));
            if matches!(d.recipient, DamageRecipient::Player { .. })
                && txn.static_summary().player_keywords
                && protects_hit(txn, d, pair.effect)?
            {
                (Quantity::zero(), d.amount.clone())
            } else {
                let Some(read) = txn.static_damage_application(tx.kind, d, *ability)? else {
                    return Ok(None);
                };
                recipient_after = read.recipient;
                relative = read.relative;
                limit = read.limit;
                (read.after, read.prevented)
            }
        }
    };
    // CR 615.12: no prevention effect, protection included, prevents
    // damage that can't be prevented; replacements still apply.
    if prevented > Quantity::zero() && txn.damage_unpreventable(tx.kind, d)? {
        return Ok(None);
    }
    Ok(Some(DamageApplication {
        qualification,
        relative,
        limit,
        damage: d.id,
        recipient: d.recipient,
        effect: pair.effect,
        before: d.amount.clone(),
        after,
        prevented,
        recipient_after,
    }))
}

fn damage_offer(
    txn: &RulesTxn,
    tx: &DamageGroup,
) -> Result<Option<(PlayerId, TargetEntity, Vec<DamageEffectCandidate>)>, String> {
    // CR 615.7, 616.1: a simultaneous redirect can add another
    // source to the same controller's shield. Resolve that recipient's
    // competing choices before spending a shield at its destination.
    let mut recipients: Vec<_> = vec![];
    for d in &tx.entries {
        if let Some(p) = txn.recipient_chooser(&d.recipient)? {
            recipients.push((p, d.recipient));
        }
    }
    recipients.sort_by_key(|(p, r)| {
        (
            txn.apnap_rank(*p),
            match r {
                DamageRecipient::Player { player } => (0, u32::from(player.0), 0),
                DamageRecipient::Permanent { object } => (1, object.card.0, object.incarnation),
            },
        )
    });
    recipients.dedup();
    let mut keys = txn.live_effect_keys();
    keys.extend(txn.static_damage_keys()?);
    let mut pending = None;
    for (player, recipient) in recipients {
        if pending.as_ref().is_some_and(|(who, _, _)| *who != player) {
            break;
        }
        let mut redirects = false;
        let intrinsic = txn.intrinsic_protection_keys(&recipient)?;
        let mut pairs = vec![];
        for d in tx.entries.iter().filter(|d| d.recipient == recipient) {
            for effect in keys.iter().chain(&intrinsic) {
                let pair = DamageEffectCandidate {
                    effect: *effect,
                    damage: d.id,
                };
                if let Some(application) = txn.damage_application(tx, &pair)? {
                    redirects |= application.recipient_after.is_some();
                    pairs.push(pair);
                }
            }
        }
        if !pairs.is_empty() {
            let mut pairs = contested(txn, tx, pairs)?;
            // One choice stands for every hit such an effect changes.
            let mut offered = BTreeSet::new();
            let mut whole = vec![];
            for pair in pairs {
                if !whole_event(txn, &pair.effect)? || offered.insert(pair.effect) {
                    whole.push(pair);
                }
            }
            pairs = whole;
            let offer = (player, recipient.entity(), pairs);
            if redirects {
                return Ok(Some(offer));
            }
            pending.get_or_insert(offer);
        }
    }
    Ok(pending)
}

impl DamageGroup {
    // CR 614.5, 614.9, 615.10: a redirect can join pieces that have
    // already used different effects. Each effect sees the sum of only
    // the pieces it has yet to change. Deal their final sum as one hit.
    pub(in crate::engine) fn combined<'a>(
        &'a self,
        hit: &'a PreparedDamage,
        effect: Option<EffectKey>,
    ) -> Option<std::borrow::Cow<'a, PreparedDamage>> {
        if !hit.amount.is_positive() || effect.is_some_and(|key| hit.applied.contains(&key)) {
            return None;
        }
        let mut joined = std::borrow::Cow::Borrowed(hit);
        if self
            .applications
            .iter()
            .any(|a| a.recipient_after.is_some())
        {
            let belongs = hit.same_event(effect);
            for part in self.entries.iter().filter(|part| belongs(part)) {
                if part.id.0 < hit.id.0 {
                    return None;
                }
                if part.id != hit.id {
                    let event = joined.to_mut();
                    event.amount.add(&part.amount);
                    if effect.is_none() {
                        event.original_amount.add(&part.original_amount);
                        for key in &part.applied {
                            if !event.applied.contains(key) {
                                event.applied.push(*key);
                            }
                        }
                    }
                }
            }
        }
        Some(joined)
    }

    pub(in crate::engine) fn apply_hit(
        &mut self,
        txn: &RulesTxn,
        application: DamageApplication,
    ) -> Result<(), String> {
        let change = live_replacement(txn, &application.effect)?.map(|rule| &rule.change);
        self.apply_recorded_hit(application, change)
    }

    pub(super) fn apply_recorded_hit(
        &mut self,
        application: DamageApplication,
        change: Option<&EventChange>,
    ) -> Result<(), String> {
        let index = application.damage.0 as usize;
        let hit = self.entries.get(index).ok_or("missing damage occurrence")?;
        let combined = self
            .combined(hit, Some(application.effect))
            .ok_or("repeated/out-of-order damage effect")?;
        if combined.amount != application.before || hit.recipient != application.recipient {
            return Err("invalid damage application prefix".into());
        }
        let update = |part: &mut PreparedDamage| {
            part.applied.push(application.effect);
            if let Some(to) = application.recipient_after {
                part.recipient = to;
            }
        };
        if matches!(combined, std::borrow::Cow::Borrowed(_)) {
            let hit = &mut self.entries[index];
            update(hit);
            hit.amount = application.after.clone();
        } else {
            // CR 614.5, 615.10, 616.1: each share keeps its own history.
            // Transform running totals, so every share scales and rounding
            // or a fixed adjustment is charged only once across the event.
            let belongs = hit.same_event(Some(application.effect));
            let mut before = Quantity::zero();
            let mut after = Quantity::zero();
            for part in self.entries[index..].iter_mut().filter(|p| belongs(p)) {
                update(part);
                before.add(&part.amount);
                let next = application.changed_prefix(change, &before)?;
                part.amount = next.clone();
                part.amount.subtract(&after);
                after = next;
            }
            if after != application.after {
                return Err("inconsistent joined damage".into());
            }
        }
        self.applications.push(application);
        Ok(())
    }
}

impl DamageApplication {
    fn changed_prefix(
        &self,
        change: Option<&EventChange>,
        before: &Quantity,
    ) -> Result<Quantity, String> {
        match change {
            // A fixed result changes the joined amount once. Apply its
            // difference in assignment order, as for a limited shield.
            Some(EventChange::Amount {
                change: mtg_contracts::QuantityModification::Set { .. },
            })
            | Some(EventChange::Redirect { .. })
            | None => {
                let mut result = before.clone();
                result.add(&self.after);
                result.subtract(&self.before);
                Ok(result.max(Quantity::zero()))
            }
            Some(change) => Ok(damage_rules::changed_amounts(
                change,
                before,
                Some(self.prevented.clone()),
                self.limit.as_ref(),
            )?
            .map_or_else(|| before.clone(), |(after, _)| after)),
        }
    }
}

impl PreparedDamage {
    fn same_event(&self, effect: Option<EffectKey>) -> impl Fn(&Self) -> bool + use<> {
        let source = self.source.object;
        let recipient = self.recipient;
        let unpreventable = self.unpreventable;
        move |part| {
            part.source.object == source
                && part.recipient == recipient
                && part.unpreventable == unpreventable
                && part.amount.is_positive()
                && effect.is_none_or(|key| !part.applied.contains(&key))
        }
    }
}

/// CR 616.1: the pairs among `pairs` that leave their player a choice. An
/// effect that alone applies to a hit, and that no other hit can use up,
/// changes that hit whatever is chosen for the rest, so it waits until
/// nothing else is left and then applies unasked.
fn contested(
    txn: &RulesTxn,
    tx: &DamageGroup,
    mut pairs: Vec<DamageEffectCandidate>,
) -> Result<Vec<DamageEffectCandidate>, String> {
    if pairs.iter().all(|pair| pair.effect == pairs[0].effect) {
        return Ok(pairs);
    }
    let mut open = vec![];
    for pair in &pairs {
        // A different first eligible piece can still compete for the
        // same source's damage to this recipient.
        let hit = &tx.entries[pair.damage.0 as usize];
        let alone = !pairs.iter().any(|p| {
            p.effect != pair.effect && hit.same_event(None)(&tx.entries[p.damage.0 as usize])
        });
        // A redirected hit asks its new recipient (CR 616.1f).
        let settles = alone
            && !used_up(txn, &pair.effect)
            && txn
                .damage_application(tx, pair)?
                .is_some_and(|application| application.recipient_after.is_none());
        if !settles {
            open.push(pair.clone());
        }
    }
    if open.is_empty() {
        pairs.truncate(1);
        return Ok(pairs);
    }
    Ok(open)
}

/// CR 616.1, 700.1: the hits `pair`'s effect changes once chosen: all the
/// recipient would be dealt at once that it applies to, or the one it is
/// offered for when it reads or is used up by single hits.
pub(in crate::engine) fn chosen_hits(
    txn: &RulesTxn,
    tx: &DamageGroup,
    pair: &DamageEffectCandidate,
) -> Result<Vec<DamageApplication>, String> {
    let recipient = (tx.entries.iter())
        .find(|d| d.id == pair.damage)
        .ok_or("missing damage occurrence")?
        .recipient;
    let whole = whole_event(txn, &pair.effect)?;
    let mut hits = vec![];
    for d in &tx.entries {
        if d.id != pair.damage && !(whole && d.recipient == recipient) {
            continue;
        }
        let hit = DamageEffectCandidate {
            effect: pair.effect,
            damage: d.id,
        };
        hits.extend(txn.damage_application(tx, &hit)?);
    }
    Ok(hits)
}

fn live_replacement<'a>(
    txn: &'a RulesTxn,
    effect: &EffectKey,
) -> Result<Option<&'a mtg_contracts::kir::Replacement>, String> {
    Ok(match effect {
        EffectKey::StaticAbility { ability } => {
            txn.live_damage_rule(*ability)?.map(|(_, rule)| rule)
        }
        EffectKey::Resolved { id } => (txn.state.rules.effects.iter())
            .find(|e| e.id == *id)
            .and_then(|e| match &e.kind {
                ResolvedEffectKind::Replacement { replacement, .. } => Some(&**replacement),
                _ => None,
            }),
        _ => None,
    })
}

/// Whether the effect takes all the damage dealt at once to a recipient as
/// one event and changes all of it alike.
fn whole_event(txn: &RulesTxn, effect: &EffectKey) -> Result<bool, String> {
    let Some(replacement) = live_replacement(txn, effect)? else {
        return whole_protection(txn, effect);
    };
    let one = matches!(&replacement.event, ReplacedEvent::Damage(event) if !event.each_source);
    let all = matches!(
        replacement.change,
        EventChange::Nothing
            | EventChange::Redirect { .. }
            | EventChange::Prevent {
                amount: PreventionAmount::All
            }
    );
    Ok(one && all && !used_up(txn, effect))
}

/// CR 122.1c, 702.16e: a shield counter or one protection prevents it all.
/// A player's protection from several qualities or players is several
/// effects under one key (CR 702.16g-i), so it applies hit by hit.
fn whole_protection(txn: &RulesTxn, effect: &EffectKey) -> Result<bool, String> {
    use mtg_contracts::kir::ProtectionFrom;
    if !matches!(
        effect,
        EffectKey::StaticAbility { .. } | EffectKey::Resolved { .. }
    ) {
        return Ok(true);
    }
    let wanted = |rule: &Rule| matches!(rule, Rule::PlayerKeywords { .. });
    let rules = txn.rules_now(None, |s| s.player_keywords, wanted)?;
    let Some(now) = rules.iter().find(|now| now.effect() == *effect) else {
        return Ok(false);
    };
    Ok(match now.rule {
        Rule::PlayerKeywords {
            protection: Some(from),
            ..
        } => match from {
            ProtectionFrom::Everything => true,
            ProtectionFrom::Qualities(qualities) => qualities.len() == 1,
            ProtectionFrom::Player(who) => {
                let named = (txn.seating().all()).filter(|player| now.names(txn, who, *player));
                named.count() == 1
            }
            _ => false,
        },
        _ => false,
    })
}

/// CR 615.7-8: whether applying the effect to one hit can leave less of it
/// for another.
fn used_up(txn: &RulesTxn, effect: &EffectKey) -> bool {
    let EffectKey::Resolved { id } = effect else {
        return false;
    };
    txn.state.rules.effects.iter().any(|e| {
        e.id == *id
            && matches!(&e.kind, ResolvedEffectKind::Replacement { replacement, .. }
                if replacement.uses != mtg_contracts::kir::ReplacementUses::Each)
    })
}

fn automatic_damage_pair(
    txn: &RulesTxn,
    tx: &DamageGroup,
    pairs: &[DamageEffectCandidate],
) -> bool {
    let Some(first) = pairs.first() else {
        return false;
    };
    // CR 616.1, 702.16e: when every offered effect is a protection, each
    // prevents the same whole hit, so the order changes nothing; the first
    // in offer order applies. An offered pair already matches its hit.
    let protection = |pair: &DamageEffectCandidate| match pair.effect {
        EffectKey::IntrinsicProtectionFromColor { .. }
        | EffectKey::IntrinsicProtectionFromQuality { .. }
        | EffectKey::IntrinsicProtectionFromPlayer { .. }
        | EffectKey::IntrinsicProtectionFromEverything { .. } => true,
        EffectKey::Resolved { id } => txn
            .state
            .rules
            .effects
            .iter()
            .any(|e| e.id == id && matches!(e.rule(), Some((Rule::PlayerKeywords { .. }, _)))),
        _ => false,
    };
    if pairs.iter().all(protection) {
        return true;
    }
    let shield = match first.effect {
        EffectKey::Resolved { id } => txn.state.rules.effects.iter().any(|e| {
            e.id == id
                && matches!(
                    e.kind,
                    ResolvedEffectKind::Replacement {
                        remaining: Some(_),
                        ..
                    }
                )
        }),
        _ => false,
    };
    // CR 615.8: so does "the next time" of one of several sources.
    let source = |pair: &DamageEffectCandidate| {
        (tx.entries.iter().find(|d| d.id == pair.damage)).map(|d| d.source.object)
    };
    let next = match first.effect {
        EffectKey::Resolved { id } => txn.state.rules.effects.iter().any(|e| {
            e.id == id
                && matches!(&e.kind, ResolvedEffectKind::Replacement { replacement, .. }
                    if replacement.uses == mtg_contracts::kir::ReplacementUses::Next)
        }),
        _ => false,
    };
    let which = next && pairs.iter().any(|pair| source(pair) != source(first));
    pairs.iter().all(|pair| pair.effect == first.effect) && (pairs.len() == 1 || !(shield || which))
}
