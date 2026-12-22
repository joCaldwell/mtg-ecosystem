//! CR 609.7a, 614.1a, 615 and 616.1: static damage rules and resolved
//! prevention effects as candidates of a prepared damage transaction.
//!
//! A static prevention or damage replacement is one candidate per live
//! static ability; a resolved prevention is one candidate per effect row.
//! Each applies at most once to each damage event, in the order the
//! affected recipient's chooser picks (CR 616.1e-f). Matching sources are
//! read from the source's damage-time facts (CR 609.7a); recipients from
//! the current battlefield. Damage that can't be prevented (CR 615.12)
//! offers no prevention candidate: shields are not reduced by such damage,
//! and an admitted follow-up reads only the amount prevented (CR 615.5).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{
    Cond, DamageEvent, DamageKindFilter, DamageRecipients, EventChange, PlayerExpr, Pred,
    PreventionAmount, Ref, ReplacedEvent, Replacement, Scope, StaticRule,
};
use replacement::{Bindings, Bound};

fn kind_matches(filter: DamageKindFilter, kind: DamageKind) -> bool {
    match filter {
        DamageKindFilter::All => true,
        DamageKindFilter::Combat => kind == DamageKind::Combat,
        DamageKindFilter::Noncombat => kind == DamageKind::Noncombat,
    }
}

fn same_incarnation(left: ObjectId, right: ObjectId) -> bool {
    left.card == right.card && left.incarnation == right.incarnation
}

/// CR 615.1, 615.10: the damage a static prevention prevents from one event.
pub(super) fn static_prevented(
    prevent: &PreventionAmount,
    before: &Quantity,
) -> Result<Quantity, String> {
    Ok(match prevent {
        PreventionAmount::All => before.clone(),
        PreventionAmount::UpTo { amount } => before.clone().min(amount.clone()),
        PreventionAmount::Half { round_up } => before.divided(2, *round_up),
    })
}

impl RulesTxn {
    #[inline]
    fn damage_rule(ability: &StaticAbility) -> Option<(&StaticRule, Option<&Cond>)> {
        damage_rule(ability)
    }

    /// The live static damage replacement at `index` of a battlefield
    /// permanent's static abilities, if its condition holds (CR 604.1,
    /// 611.3a).
    #[inline]
    pub(super) fn live_damage_rule(
        &self,
        source: ObjectId,
        index: u32,
    ) -> Result<Option<(&Object, &Replacement)>, String> {
        live_damage_rule(self, source, index)
    }

    #[inline]
    fn live_damage_rules(&self) -> Result<Vec<(ObjectId, u32, &Object, &StaticRule)>, String> {
        live_damage_rules(self)
    }

    /// The candidate keys of live static preventions and damage
    /// replacements (CR 616.1).
    #[inline]
    pub(super) fn static_damage_keys(&self) -> Result<Vec<EffectKey>, String> {
        static_damage_keys(self)
    }

    /// CR 609.7a: a damage source's damage-time facts against a filter
    /// whose "you" is `you`.
    #[inline]
    pub(super) fn damage_fact_matches(
        &self,
        filter: &Pred,
        you: PlayerId,
        holder: Option<ObjectId>,
        fact: &ObjectBefore,
    ) -> bool {
        damage_fact_matches(self, filter, you, holder, fact)
    }

    #[inline]
    fn damage_source_in(
        &self,
        scope: &Scope,
        holder: &Object,
        d: &PreparedDamage,
    ) -> Result<bool, String> {
        damage_source_in(self, scope, holder, d)
    }

    #[inline]
    fn recipient_in(
        &self,
        recipients: &DamageRecipients,
        holder: &Object,
        recipient: &DamageRecipient,
    ) -> Result<bool, String> {
        recipient_in(self, recipients, holder, recipient)
    }

    /// CR 609.7a, 120.1: whether a static damage rule's event matches one
    /// prepared damage event now.
    #[inline]
    fn damage_event_matches(
        &self,
        event: &DamageEvent,
        holder: &Object,
        kind: DamageKind,
        d: &PreparedDamage,
    ) -> Result<bool, String> {
        damage_event_matches(self, event, holder, kind, d)
    }

    /// CR 615.12: a live static says this damage can't be prevented.
    #[inline]
    pub(super) fn damage_unpreventable(
        &self,
        kind: DamageKind,
        d: &PreparedDamage,
    ) -> Result<bool, String> {
        damage_unpreventable(self, kind, d)
    }

    /// CR 614.1a, 614.9, 615.1: the new amount, prevented amount, and any
    /// recipient change from a live static damage rule.
    #[inline]
    pub(super) fn static_damage_application(
        &self,
        kind: DamageKind,
        d: &PreparedDamage,
        source: ObjectId,
        ability: u32,
    ) -> Result<(Quantity, Quantity, Option<DamageRecipient>), String> {
        static_damage_application(self, kind, d, source, ability)
    }

    /// The `(after, prevented)` pair a matching static damage rule yields.
    #[inline]
    pub(super) fn static_rule_amounts(
        change: &EventChange,
        before: &Quantity,
    ) -> Result<(Quantity, Quantity), String> {
        static_rule_amounts(change, before)
    }

    /// CR 615.7: the shield's damage this transaction has already used.
    #[inline]
    pub(super) fn shield_used(tx: &DamageGroup, key: &EffectKey) -> Quantity {
        shield_used(tx, key)
    }

    /// CR 615.1, 615.7: the `(after, prevented)` pair of a resolved
    /// prevention effect for `d`.
    #[inline]
    pub(super) fn resolved_prevention_application(
        &self,
        tx: &DamageGroup,
        d: &PreparedDamage,
        effect: &ResolvedEffect,
    ) -> Result<(Quantity, Quantity), String> {
        resolved_prevention_application(self, tx, d, effect)
    }

    /// CR 615.7: committed damage reduces each shield by what it prevented;
    /// a shield reduced to 0 is used up.
    #[inline]
    pub(super) fn consume_prevention_shields(&mut self, tx: &DamageGroup) -> Result<(), String> {
        consume_prevention_shields(self, tx)
    }
}

fn damage_rule(ability: &StaticAbility) -> Option<(&StaticRule, Option<&Cond>)> {
    let StaticEffect::Rule { rule, condition } = &ability.effect else {
        return None;
    };
    (ability.functioning_zone == FunctioningZone::Battlefield
        && matches!(
            rule,
            StaticRule::Replacement {
                replacement: Replacement {
                    event: ReplacedEvent::Damage(_),
                    ..
                }
            } | StaticRule::DamageCantBePrevented { .. }
        ))
    .then_some((rule, condition.as_ref()))
}
fn live_damage_rule(
    txn: &RulesTxn,
    source: ObjectId,
    index: u32,
) -> Result<Option<(&Object, &Replacement)>, String> {
    let Some(holder) = txn
        .battlefield_static_sources(None)
        .find(|o| o.id == source)
    else {
        return Ok(None);
    };
    let Some((StaticRule::Replacement { replacement }, condition)) = txn
        .copiable_definition(source)?
        .static_abilities
        .get(index as usize)
        .and_then(RulesTxn::damage_rule)
    else {
        return Ok(None);
    };
    Ok(
        (!txn.printed_abilities_lost(source)? && txn.rule_holds(holder, condition)?)
            .then_some((holder, replacement)),
    )
}
fn live_damage_rules(txn: &RulesTxn) -> Result<Vec<(ObjectId, u32, &Object, &StaticRule)>, String> {
    let mut rules = Vec::new();
    for holder in txn.battlefield_static_sources(None) {
        for (index, ability) in txn
            .copiable_definition(holder.id)?
            .static_abilities
            .iter()
            .enumerate()
        {
            if let Some((rule, condition)) = RulesTxn::damage_rule(ability)
                && !txn.printed_abilities_lost(holder.id)?
                && txn.rule_holds(holder, condition)?
            {
                rules.push((holder.id, index as u32, holder, rule));
            }
        }
    }
    Ok(rules)
}
fn static_damage_keys(txn: &RulesTxn) -> Result<Vec<EffectKey>, String> {
    Ok(txn
        .live_damage_rules()?
        .into_iter()
        .filter(|(.., rule)| matches!(rule, StaticRule::Replacement { .. }))
        .map(|(source, ability, ..)| EffectKey::StaticAbility { source, ability })
        .collect())
}
fn damage_fact_matches(
    txn: &RulesTxn,
    filter: &Pred,
    you: PlayerId,
    holder: Option<ObjectId>,
    fact: &ObjectBefore,
) -> bool {
    crate::query::matches_pred(&txn.before_facts(fact, holder), you, filter).is_yes()
}
fn damage_source_in(
    txn: &RulesTxn,
    scope: &Scope,
    holder: &Object,
    d: &PreparedDamage,
) -> Result<bool, String> {
    Ok(match scope {
        Scope::Source => same_incarnation(d.source.object, holder.id),
        Scope::Matching { filter, .. } => txn.damage_fact_matches(
            filter,
            holder.controller,
            Some(holder.id),
            &txn.damage_source_appearance(d)?,
        ),
    })
}
fn recipient_in(
    txn: &RulesTxn,
    recipients: &DamageRecipients,
    holder: &Object,
    recipient: &DamageRecipient,
) -> Result<bool, String> {
    match *recipient {
        DamageRecipient::Player { player } => Ok(recipients
            .players
            .as_ref()
            .is_some_and(|who| txn.static_player(who, holder.controller, player))),
        DamageRecipient::Permanent { object } => match &recipients.permanents {
            Some(scope) => txn.declaration_scope(scope, holder, object),
            None => Ok(false),
        },
    }
}
fn damage_event_matches(
    txn: &RulesTxn,
    event: &DamageEvent,
    holder: &Object,
    kind: DamageKind,
    d: &PreparedDamage,
) -> Result<bool, String> {
    if !kind_matches(event.kind, kind) {
        return Ok(false);
    }
    if let Some(by) = &event.by
        && !txn.damage_source_in(by, holder, d)?
    {
        return Ok(false);
    }
    if let Some(to) = &event.to
        && !txn.recipient_in(to, holder, &d.recipient)?
    {
        return Ok(false);
    }
    if let Some(scope) = &event.involving {
        let to = match d.recipient {
            DamageRecipient::Permanent { object } => {
                txn.declaration_scope(scope, holder, object)?
            }
            DamageRecipient::Player { .. } => false,
        };
        if !to && !txn.damage_source_in(scope, holder, d)? {
            return Ok(false);
        }
    }
    Ok(true)
}
/// CR 615.12: whether a static or resolved rule says this damage can't be
/// prevented. Both forms are read here and nowhere else.
fn damage_unpreventable(
    txn: &RulesTxn,
    kind: DamageKind,
    d: &PreparedDamage,
) -> Result<bool, String> {
    for (.., holder, rule) in txn.live_damage_rules()? {
        if let StaticRule::DamageCantBePrevented { event } = rule
            && txn.damage_event_matches(event, holder, kind, d)?
        {
            return Ok(true);
        }
    }
    // CR 611.2a: a resolved rule watches every damage event of its kind
    // until it ends (KIR checker `audit_installed_rule`).
    Ok(txn.state.rules.effects.iter().any(|effect| {
        matches!(effect.kind, ResolvedEffectKind::DamageCantBePrevented { kind: filter }
            if kind_matches(filter, kind))
    }))
}
fn static_damage_application(
    txn: &RulesTxn,
    kind: DamageKind,
    d: &PreparedDamage,
    source: ObjectId,
    ability: u32,
) -> Result<(Quantity, Quantity, Option<DamageRecipient>), String> {
    let (holder, replacement) = txn
        .live_damage_rule(source, ability)?
        .ok_or("static damage rule no longer applies")?;
    let ReplacedEvent::Damage(event) = &replacement.event else {
        return Err("not a damage candidate".into());
    };
    if !txn.damage_event_matches(event, holder, kind, d)? {
        return Err("static damage rule does not match".into());
    }
    if let EventChange::Redirect { to } = &replacement.change {
        let recipient = redirect_recipient(to, holder.id, holder.attached_to)
            .ok_or("redirect has no recipient")?;
        // CR 614.9: an impossible redirect has no effect and is not offered.
        if recipient == d.recipient
            || !txn
                .recipient_chooser(&recipient)?
                .is_some_and(|player| txn.is_live(player))
        {
            return Err("redirect recipient cannot receive damage".into());
        }
        return Ok((d.amount.clone(), Quantity::zero(), Some(recipient)));
    }
    let (after, prevented) = RulesTxn::static_rule_amounts(&replacement.change, &d.amount)?;
    Ok((after, prevented, None))
}

/// CR 301.5f, 303.4m, 614.9: the exact source or attached incarnation.
pub(super) fn redirect_recipient(
    to: &Ref,
    source: ObjectId,
    attached_to: Option<AttachmentHost>,
) -> Option<DamageRecipient> {
    let object = match to {
        Ref::Source => source,
        Ref::AttachedTo => attached_to.and_then(AttachmentHost::object)?,
        _ => return None,
    };
    Some(DamageRecipient::Permanent { object })
}

fn static_rule_amounts(
    change: &EventChange,
    before: &Quantity,
) -> Result<(Quantity, Quantity), String> {
    match change {
        EventChange::Prevent { amount } => {
            let prevented = static_prevented(amount, before)?;
            if prevented <= Quantity::zero() {
                return Err("static prevention prevents nothing".into());
            }
            let mut after = before.clone();
            after.subtract(&prevented);
            Ok((after, prevented))
        }
        EventChange::Amount { change } => Ok((change.apply(before), Quantity::zero())),
        _ => Err("not a damage candidate".into()),
    }
}
fn shield_used(tx: &DamageGroup, key: &EffectKey) -> Quantity {
    let mut used = Quantity::zero();
    for a in tx.applications.iter().filter(|a| a.effect == *key) {
        used.add(&a.prevented);
    }
    used
}
fn resolved_prevention_application(
    txn: &RulesTxn,
    tx: &DamageGroup,
    d: &PreparedDamage,
    effect: &ResolvedEffect,
) -> Result<(Quantity, Quantity), String> {
    let ResolvedEffectKind::Replacement {
        replacement,
        bound,
        remaining,
    } = &effect.kind
    else {
        return Err("not a prevention effect".into());
    };
    let (
        ReplacedEvent::Damage(event),
        EventChange::Prevent {
            amount: PreventionAmount::All,
        },
    ) = (&replacement.event, &replacement.change)
    else {
        return Err("not a prevention effect".into());
    };
    if !kind_matches(event.kind, tx.kind) || !resolved_recipient_matches(event, bound, &d.recipient)
    {
        return Err("prevention does not match".into());
    }
    let source = match event.by.as_ref().map(|by| (by, by.named())) {
        None => true,
        Some((_, Some((of, [])))) => matches!(
            bound.get(of),
            Some(Bound::One { entity: TargetEntity::Object { object } })
                if same_incarnation(*object, d.source.object)
        ),
        Some((Scope::Matching { filter, .. }, None)) => txn.damage_fact_matches(
            filter,
            effect.origin.controller,
            None,
            &txn.damage_source_appearance(d)?,
        ),
        Some(_) => return Err("unchecked prevented source".into()),
    };
    if !source {
        return Err("prevention does not apply".into());
    }
    let prevented = match remaining {
        None => d.amount.clone(),
        Some(remaining) => {
            let mut left = remaining.clone();
            left.subtract(&RulesTxn::shield_used(
                tx,
                &EffectKey::Resolved { id: effect.id },
            ));
            left.min(d.amount.clone())
        }
    };
    if prevented <= Quantity::zero() {
        return Err("prevention shield is used up".into());
    }
    let mut after = d.amount.clone();
    after.subtract(&prevented);
    Ok((after, prevented))
}
/// The entity an installed damage effect's recipients name, if one.
pub(super) fn bound_recipient(event: &DamageEvent, bound: &Bindings) -> Option<TargetEntity> {
    let to = event.to.as_ref()?;
    let of = match (&to.players, &to.permanents) {
        (Some(PlayerExpr::Is { who }), _) => who,
        (_, Some(scope)) => scope.named()?.0,
        _ => return None,
    };
    match bound.get(of)? {
        Bound::One { entity } => Some(*entity),
        Bound::Objects { .. } => None,
    }
}

/// CR 615.1: whether an installed damage effect watches damage to
/// `recipient`: every player, or the one player or permanent it bound.
pub(super) fn resolved_recipient_matches(
    event: &DamageEvent,
    bound: &Bindings,
    recipient: &DamageRecipient,
) -> bool {
    match &event.to {
        None => true,
        Some(DamageRecipients {
            players: Some(PlayerExpr::EachPlayer),
            ..
        }) if matches!(recipient, DamageRecipient::Player { .. }) => true,
        Some(_) => bound_recipient(event, bound) == Some(recipient.entity()),
    }
}
fn consume_prevention_shields(txn: &mut RulesTxn, tx: &DamageGroup) -> Result<(), String> {
    let mut used: BTreeMap<EffectId, Quantity> = BTreeMap::new();
    let mut shielded = BTreeSet::new();
    for a in &tx.applications {
        match a.effect {
            EffectKey::Resolved { id } => used.entry(id).or_default().add(&a.prevented),
            EffectKey::ShieldCounter { object } => {
                shielded.insert(object);
            }
            _ => {}
        }
    }
    // CR 122.1c: the counters' one prevention effect removes one counter
    // per damage event, however many hits to the permanent it prevented.
    for object in shielded {
        txn.rules_mut()
            .objects
            .get_mut(&object.card)
            .ok_or("missing shielded object")?
            .remove_counters(&mtg_contracts::kir::CounterKind::Shield, &Quantity::from(1));
    }
    for (id, amount) in used {
        let effect = txn
            .rules_mut()
            .effects
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or("missing applied prevention effect")?;
        if let ResolvedEffectKind::Replacement {
            remaining: Some(remaining),
            ..
        } = &mut effect.kind
        {
            remaining.subtract(&amount);
            if remaining.is_negative() {
                return Err("prevention shield overdrawn".into());
            }
        }
    }
    txn.rules_mut().effects.retain(|e| {
        !matches!(&e.kind, ResolvedEffectKind::Replacement { remaining: Some(r), .. }
                if *r == Quantity::zero())
    });
    Ok(())
}
