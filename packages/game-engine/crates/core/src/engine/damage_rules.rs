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
    Atom, Cmp, Cond, DamageEvent, DamageKindFilter, DamageModification, DamageRecipients, DamageTo,
    PlayerExpr, Pred, PreventionAmount, PreventionShield, PreventionSources, Ref,
    ResolvedPrevention, Scope, StaticRule,
};

/// CR 609.7a, 615.1: the sources whose damage a resolved prevention
/// prevents: one announced incarnation, or every source matching `filter`
/// when the damage would be dealt.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "sources", rename_all = "snake_case", deny_unknown_fields)]
pub enum PreventedSources {
    One { object: ObjectId },
    Matching { filter: Pred },
}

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

fn compare(left: &Quantity, cmp: Cmp, right: &Quantity) -> bool {
    match cmp {
        Cmp::Exactly => left == right,
        Cmp::AtMost => left <= right,
        Cmp::AtLeast => left >= right,
    }
}

/// CR 615.1, 615.10: the damage a static prevention prevents from one event.
pub(super) fn static_prevented(
    prevent: &PreventionAmount,
    before: &Quantity,
) -> Result<Quantity, String> {
    Ok(match prevent {
        PreventionAmount::All => before.clone(),
        PreventionAmount::UpTo { amount } => before.clone().min(amount.clone()),
        PreventionAmount::Half { round_up } => before.halved(*round_up),
    })
}

/// CR 614.1a: the replaced amount of one damage event.
pub(super) fn modified_damage(change: &DamageModification, before: &Quantity) -> Quantity {
    let mut after = before.clone();
    match change {
        DamageModification::Multiply { factor } => after.multiply(factor),
        DamageModification::Add { amount } => after.add(amount),
    }
    after
}

impl RulesTxn {
    /// The live static damage rule at `index` of a battlefield permanent's
    /// static abilities, if its condition holds (CR 604.1, 611.3a).
    #[inline]
    fn damage_rule(ability: &StaticAbility) -> Option<(&StaticRule, Option<&Cond>)> {
        damage_rule(ability)
    }

    #[inline]
    pub(super) fn live_damage_rule(
        &self,
        source: ObjectId,
        index: u32,
    ) -> Result<Option<(&Object, &StaticRule)>, String> {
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
        rule: &StaticRule,
        before: &Quantity,
    ) -> Result<(Quantity, Quantity), String> {
        static_rule_amounts(rule, before)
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

    /// CR 615.1, 615.7, 608.2b: the prevention effect a resolving
    /// instruction creates, or none when its announced target is no longer
    /// legal. The slot's own domain is the only recipient or source test:
    /// a legal "any target" is a live player or a battlefield creature,
    /// planeswalker or battle (CR 115.4, 120.1), and a legal "target
    /// creature" is a battlefield creature. No rule narrows a shielded
    /// recipient or a prevented source by card type.
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn prevention_kind(
        &self,
        frame: &Resolving,
        prevention: &ResolvedPrevention,
    ) -> Result<Option<ResolvedEffectKind>, String> {
        prevention_kind(self, frame, prevention)
    }

    /// The announced object a prevention effect records handles for.
    #[inline]
    pub(super) fn prevention_object(kind: &ResolvedEffectKind) -> Option<ObjectId> {
        prevention_object(kind)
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
            StaticRule::PreventDamage { .. }
                | StaticRule::RedirectDamage { .. }
                | StaticRule::ModifyDamage { .. }
                | StaticRule::DamageCantBePrevented { .. }
        ))
    .then_some((rule, condition.as_ref()))
}
fn live_damage_rule(
    txn: &RulesTxn,
    source: ObjectId,
    index: u32,
) -> Result<Option<(&Object, &StaticRule)>, String> {
    let Some(holder) = txn
        .battlefield_static_sources(None)
        .find(|o| o.id == source)
    else {
        return Ok(None);
    };
    let Some((rule, condition)) = txn
        .copiable_definition(source)?
        .static_abilities
        .get(index as usize)
        .and_then(RulesTxn::damage_rule)
    else {
        return Ok(None);
    };
    Ok(
        (!txn.printed_abilities_lost(source)? && txn.rule_holds(holder, condition)?)
            .then_some((holder, rule)),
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
        .filter(|(.., rule)| {
            matches!(
                rule,
                StaticRule::PreventDamage { .. }
                    | StaticRule::RedirectDamage { .. }
                    | StaticRule::ModifyDamage { .. }
            )
        })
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
    let c = &fact.characteristics;
    let stat = |value: &Option<Quantity>, cmp: &Cmp, bound: &mtg_contracts::kir::Amount| {
        value
            .as_ref()
            .zip(bound.as_fixed())
            .is_some_and(|(value, bound)| compare(value, *cmp, bound))
    };
    filter.0.iter().all(|atom| match atom {
        Atom::Type { kind } => c.has_type(*kind),
        Atom::NotType { kind } => !c.has_type(*kind),
        Atom::AnyType { kinds } => kinds.iter().any(|k| c.has_type(*k)),
        Atom::Subtype { subtype } => c.has_subtype(subtype),
        Atom::NotSubtype { subtype } => !c.has_subtype(subtype),
        Atom::Basic => c.basic,
        Atom::NotBasic => !c.basic,
        Atom::ManaCostX {} => c.mana_cost_x > 0,
        Atom::Legendary => c.legendary,
        Atom::NotLegendary => !c.legendary,
        Atom::Color { color } => c.colors.contains(color),
        Atom::NotColor { color } => !c.colors.contains(color),
        Atom::ControlledBy { player } => txn.static_player(player, you, fact.controller),
        Atom::OwnedBy { player } => txn.static_player(player, you, fact.owner),
        Atom::Token => txn.state.rules.tokens.contains_key(&fact.object.card),
        Atom::NotToken => !txn.state.rules.tokens.contains_key(&fact.object.card),
        Atom::ClassLevel { cmp, level } => fact.designations.level_matches(*cmp, *level),
        Atom::Designated { designation } => fact.effective_designations.has(*designation),
        Atom::Tapped => fact.tapped,
        Atom::Untapped => !fact.tapped,
        Atom::Attacking { defender } => {
            crate::query::attacking_matches(
                Some(
                    txn.state
                        .rules
                        .combat
                        .iter()
                        .find(|attack| same_incarnation(attack.attacker, fact.object))
                        .map(Attacker::attacked),
                ),
                defender.as_ref(),
                you,
            ) == crate::query::Tri::Yes
        }
        Atom::Unblocked => {
            txn.unblocked_attacker(|attacker| same_incarnation(attacker, fact.object))
        }
        Atom::Blocking => txn
            .state
            .rules
            .blocking_creatures
            .iter()
            .any(|blocker| same_incarnation(*blocker, fact.object)),
        Atom::ManaValue { cmp, value } => value
            .as_fixed()
            .is_some_and(|bound| compare(&txn.mana_value_of(fact.object, c), *cmp, bound)),
        Atom::Power { cmp, value } => stat(&c.power, cmp, value),
        Atom::Toughness { cmp, value } => stat(&c.toughness, cmp, value),
        Atom::Keyword { keyword } => fact.keywords.contains(keyword),
        Atom::NotKeyword { keyword } => !fact.keywords.contains(keyword),
        Atom::IsNot { object } => {
            *object == Ref::Source
                && holder.is_some_and(|holder| !same_incarnation(holder, fact.object))
        }
        // CR 301.5, 303.4: the object the rule's holder is attached to.
        Atom::Is {
            object: Ref::AttachedTo,
        } => holder
            .and_then(|holder| txn.current(holder).ok())
            .and_then(|holder| holder.attached_to)
            .and_then(AttachmentHost::object)
            .is_some_and(|host| same_incarnation(host, fact.object)),
        // CR 903.3: commander designation belongs to the card.
        Atom::CommanderOf { player } => txn
            .state
            .rules
            .commanders
            .history(fact.object.card)
            .is_some_and(|history| txn.static_player(player, you, history.owner)),
        // CR 122.1, 608.2h: the counters it had when the damage was dealt.
        Atom::Counters {
            counter,
            cmp,
            value,
        } => compare(
            &fact.restored_object().counters_of(counter.as_ref()),
            *cmp,
            value,
        ),
        Atom::AnyOf { alternatives } => alternatives
            .iter()
            .any(|p| txn.damage_fact_matches(p, you, holder, fact)),
        // CR 700.9: the damage-time facts keep no attachments.
        Atom::Is { .. }
        | Atom::AttachedTo { .. }
        | Atom::Equipped
        | Atom::Modified
        | Atom::SourceChosenColor {}
        | Atom::SourceChosenCreatureType {}
        | Atom::ChosenValue { .. }
        | Atom::SharesValue { .. }
        | Atom::History { .. } => false,
        // The checker admits no name in a damage filter (CR 609.7a: the
        // damage-time facts carry no names).
        Atom::Named { .. } | Atom::NotNamed { .. } => false,
    })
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
    let (holder, rule) = txn
        .live_damage_rule(source, ability)?
        .ok_or("static damage rule no longer applies")?;
    let event = match rule {
        StaticRule::PreventDamage { event, .. }
        | StaticRule::RedirectDamage { event, .. }
        | StaticRule::ModifyDamage { event, .. } => event,
        _ => return Err("not a damage candidate".into()),
    };
    if !txn.damage_event_matches(event, holder, kind, d)? {
        return Err("static damage rule does not match".into());
    }
    if let StaticRule::RedirectDamage { to, .. } = rule {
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
    let (after, prevented) = RulesTxn::static_rule_amounts(rule, &d.amount)?;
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
    rule: &StaticRule,
    before: &Quantity,
) -> Result<(Quantity, Quantity), String> {
    match rule {
        StaticRule::PreventDamage { prevent, .. } => {
            let prevented = static_prevented(prevent, before)?;
            if prevented <= Quantity::zero() {
                return Err("static prevention prevents nothing".into());
            }
            let mut after = before.clone();
            after.subtract(&prevented);
            Ok((after, prevented))
        }
        StaticRule::ModifyDamage { change, .. } => {
            Ok((modified_damage(change, before), Quantity::zero()))
        }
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
    let ResolvedEffectKind::PreventDamage {
        kind,
        to,
        by,
        remaining,
        ..
    } = &effect.kind
    else {
        return Err("not a prevention effect".into());
    };
    if !kind_matches(*kind, tx.kind)
        || to
            .as_ref()
            .is_some_and(|to| !to.contains(&d.recipient.entity()))
    {
        return Err("prevention does not match".into());
    }
    let source = match by {
        None => true,
        Some(PreventedSources::One { object }) => same_incarnation(*object, d.source.object),
        Some(PreventedSources::Matching { filter }) => txn.damage_fact_matches(
            filter,
            effect.origin.controller,
            None,
            &txn.damage_source_appearance(d)?,
        ),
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
fn prevention_kind(
    txn: &RulesTxn,
    frame: &Resolving,
    prevention: &ResolvedPrevention,
) -> Result<Option<ResolvedEffectKind>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let legal = |slot: u32| frame.legal_targets.get(slot as usize) == Some(&true);
    let to = match &prevention.to {
        None => None,
        Some(DamageTo::Ref {
            who: Ref::Target { slot },
        }) => {
            if !legal(*slot) {
                return Ok(None);
            }
            Some(vec![txn.directed_damage_target(entry, *slot)?])
        }
        Some(
            to @ (DamageTo::Players {
                players: PlayerExpr::EachPlayer,
            }
            | DamageTo::Ref {
                who: Ref::Controller { .. },
            }),
        ) => {
            let mut seats = match to {
                DamageTo::Ref { .. } => vec![entry.controller],
                _ => txn.live_players(),
            };
            seats.retain(|player| txn.is_live(*player));
            seats.sort_unstable();
            Some(
                seats
                    .into_iter()
                    .map(|player| TargetEntity::Player { player })
                    .collect(),
            )
        }
        Some(DamageTo::Attacked { .. }) => return Err("attacked prevention recipient".into()),
        Some(_) => return Err("unaudited shielded recipient".into()),
    };
    let by = match &prevention.by {
        None => None,
        Some(PreventionSources::One {
            object: Ref::Target { slot },
        }) => {
            let object = *entry
                .targets
                .get(*slot as usize)
                .ok_or("missing prevented source target")?;
            if !legal(*slot) {
                return Ok(None);
            }
            Some(PreventedSources::One { object })
        }
        Some(PreventionSources::Matching { filter }) => Some(PreventedSources::Matching {
            filter: filter.clone(),
        }),
        Some(_) => return Err("unaudited prevented source".into()),
    };
    Ok(Some(ResolvedEffectKind::PreventDamage {
        kind: prevention.kind,
        to,
        by,
        remaining: match &prevention.shield {
            PreventionShield::All => None,
            PreventionShield::Next { amount } => Some(amount.clone()),
        },
        after: prevention.after.clone(),
    }))
}
fn prevention_object(kind: &ResolvedEffectKind) -> Option<ObjectId> {
    match kind {
        ResolvedEffectKind::PreventDamage {
            to: Some(recipients),
            ..
        } if let [TargetEntity::Object { object }] = recipients.as_slice() => Some(*object),
        ResolvedEffectKind::PreventDamage {
            by: Some(PreventedSources::One { object }),
            ..
        } => Some(*object),
        _ => None,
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
        if let ResolvedEffectKind::PreventDamage {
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
        !matches!(&e.kind, ResolvedEffectKind::PreventDamage { remaining: Some(r), .. }
                if *r == Quantity::zero())
    });
    Ok(())
}
