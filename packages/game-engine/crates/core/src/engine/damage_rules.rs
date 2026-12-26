//! CR 609.7a, 614.1a, 615 and 616.1: static and installed damage effects as
//! candidates of a prepared damage transaction.
//!
//! One candidate per live static ability and per installed effect, both read
//! by [`damage_change`]. Each applies at most once to each damage event, in
//! the order the affected recipient's chooser picks (CR 616.1e-f). Matching
//! sources are read from the source's damage-time facts (CR 609.7a);
//! recipients from the current battlefield. A prevention still applies to
//! damage that can't be prevented (CR 615.12): it prevents nothing and uses
//! nothing up, so it is a candidate only when it does something else too.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{
    DamageEvent, DamageKindFilter, DestinationOfHit, EventChange, EventRecipients, GameRule,
    HitRole, PlayerExpr, Pred, PreventionAmount, Ref, ReplacedEvent, Replacement, ReplacementUses,
    Rule, Scope,
};
use replacement::{Bindings, Bound, Reader, unnamed_rest};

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

impl RulesTxn {
    /// The live static damage replacement `key`, if its condition holds
    /// (CR 604.1, 611.3a).
    #[inline]
    pub(super) fn live_damage_rule(
        &self,
        key: StaticKey,
    ) -> Result<Option<(Maker<'_>, &Replacement)>, String> {
        live_damage_rule(self, key)
    }

    #[inline]
    fn live_damage_rules(&self) -> Result<Vec<HeldRule<'_>>, String> {
        live_damage_rules(self)
    }

    /// The candidate keys of live static preventions and damage
    /// replacements (CR 616.1).
    #[inline]
    pub(super) fn static_damage_keys(&self) -> Result<Vec<EffectKey>, String> {
        static_damage_keys(self)
    }

    /// CR 609.7a, 400.7: choose each source by its own incarnation.
    pub(super) fn damage_sources(
        &self,
        filter: &Pred,
        you: PlayerId,
    ) -> Result<Vec<ObjectId>, String> {
        damage_sources(self, filter, you)
    }

    /// CR 113.7a, 608.2h: only facts of the old, publicly named object.
    pub(super) fn departed_source(&self, id: ObjectId) -> Option<&ObjectBefore> {
        last_known::departed(self, id)
            .or_else(|| {
                self.state.rules.stack.iter().find_map(|entry| {
                    entry
                        .source_facts
                        .as_ref()
                        .filter(|facts| facts.object == id)
                        .or_else(|| {
                            let StackKind::Triggered { binding, deed, .. } = &entry.kind else {
                                return None;
                            };
                            binding
                                .named_sources(deed)
                                .find_map(|(object, facts)| facts.filter(|_| object == id))
                        })
                })
            })
            .or_else(|| {
                resolution_triggers::named_objects(self)
                    .find_map(|(object, facts)| facts.filter(|_| object == id))
            })
            .filter(|facts| {
                !matches!(facts.zone, Zone::Hand { .. } | Zone::Library { .. })
                    && facts.exiled_face_down.is_none()
            })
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
        key: StaticKey,
    ) -> Result<Option<DamageChange>, String> {
        static_damage_application(self, kind, d, key)
    }

    /// CR 614.9, 615.1, 615.7: what an installed damage effect makes of `d`.
    #[inline]
    pub(super) fn installed_damage_application(
        &self,
        tx: &DamageGroup,
        d: &PreparedDamage,
        effect: &ResolvedEffect,
    ) -> Result<Option<DamageChange>, String> {
        installed_damage_application(self, tx, d, effect)
    }

    /// CR 615.7, 615.8: committed damage reduces each shield by what it
    /// prevented; a shield reduced to 0 is used up, and so is an effect that
    /// applies the next time only.
    #[inline]
    pub(super) fn consume_prevention_shields(&mut self, tx: &DamageGroup) -> Result<(), String> {
        consume_prevention_shields(self, tx)
    }
}

fn is_damage_rule(rule: &Rule) -> bool {
    match rule {
        Rule::PlayerKeywords {
            protection: Some(_),
            ..
        } => true,
        Rule::Replacement { replacement } => {
            matches!(replacement.event, ReplacedEvent::Damage(_))
        }
        rule => matches!(
            rule,
            Rule::Off {
                what: GameRule::Prevention { .. }
            }
        ),
    }
}
fn live_damage_rule(
    txn: &RulesTxn,
    key: StaticKey,
) -> Result<Option<(Maker<'_>, &Replacement)>, String> {
    Ok(match replacement::live_rule(txn, key)? {
        Some(HeldRule {
            maker,
            rule: rule @ Rule::Replacement { replacement },
            ..
        }) if is_damage_rule(rule) => Some((maker, replacement)),
        _ => None,
    })
}
fn live_damage_rules(txn: &RulesTxn) -> Result<Vec<HeldRule<'_>>, String> {
    replacement::live_rules(txn, is_damage_rule)
}
fn static_damage_keys(txn: &RulesTxn) -> Result<Vec<EffectKey>, String> {
    Ok(txn
        .live_damage_rules()?
        .into_iter()
        .filter(|live| {
            matches!(
                live.rule,
                Rule::Replacement { .. } | Rule::PlayerKeywords { .. }
            )
        })
        .map(|live| live.effect())
        .collect())
}
fn damage_fact_matches(
    txn: &RulesTxn,
    filter: &Pred,
    you: PlayerId,
    holder: Option<ObjectId>,
    fact: &ObjectBefore,
) -> bool {
    let dealer = Dealer {
        facts: txn.before_facts(fact, holder),
        you,
        holder,
    };
    crate::query::try_matches_pred(&dealer, you.into(), filter).is_ok_and(crate::query::Tri::is_yes)
}

/// CR 609.7a: a source of damage or its recipient, with what the turn's
/// history says of it.
struct Dealer<'a> {
    facts: object_facts::BeforeFacts<'a>,
    you: PlayerId,
    holder: Option<ObjectId>,
}

impl<'a> crate::query::TryObjectFacts for Dealer<'a> {
    type Error = std::convert::Infallible;
    type Facts = object_facts::BeforeFacts<'a>;

    fn facts(&self) -> &object_facts::BeforeFacts<'a> {
        &self.facts
    }
    fn try_history(
        &self,
        query: &mtg_contracts::kir::HistoryQuery,
    ) -> Result<Option<Quantity>, Self::Error> {
        Ok(crate::query::ObjectFacts::did(
            &self.facts,
            query,
            self.you,
            self.holder,
        ))
    }
}

fn damage_sources(txn: &RulesTxn, filter: &Pred, you: PlayerId) -> Result<Vec<ObjectId>, String> {
    let rules = &txn.state.rules;
    let matches = |facts: &ObjectBefore| {
        filter.is_empty() || { damage_fact_matches(txn, filter, you, None, facts) }
    };
    let mut sources = BTreeSet::new();
    for card in rules.objects.outside_libraries() {
        let Some(object) = rules.objects.get(card) else {
            continue;
        };
        let offered = match object.zone {
            Zone::Battlefield => object.phased_out.is_none(),
            Zone::Stack => true,
            Zone::Command { .. } => !txn.is_face_down(object.id),
            _ => false,
        };
        if offered && matches(&txn.current_source_facts(object.id)?) {
            sources.insert(object.id);
        }
    }
    // What the stack, a waiting effect or a delayed trigger refers to.
    let mut named = BTreeSet::new();
    for entry in &rules.stack {
        named.extend(entry.targets.objects());
        named.extend(entry.source);
        if let StackKind::Triggered { binding, deed, .. } = &entry.kind {
            named.extend(binding.named_sources(deed).map(|(id, _)| id));
        }
    }
    for effect in &rules.effects {
        if let ResolvedEffectKind::Replacement { bound, .. } = &effect.kind {
            named.extend(bound.objects());
        }
    }
    named.extend(resolution_triggers::named_objects(txn).map(|(id, _)| id));
    for id in named {
        if let Ok(facts) = txn.current_source_facts(id) {
            let hidden = matches!(facts.zone, Zone::Hand { .. } | Zone::Library { .. });
            if !hidden && !txn.is_face_down(id) && matches(&facts) {
                sources.insert(id);
            }
        } else if txn.departed_source(id).is_some_and(matches) {
            sources.insert(id);
        }
    }
    Ok(sources.into_iter().collect())
}

/// What a damage effect reads besides what every replacement does.
impl Reader<'_> {
    /// Whether `object`, whose characteristics are `facts`, is in `scope`.
    fn reads(self, txn: &RulesTxn, scope: &Scope, object: ObjectId, facts: &ObjectBefore) -> bool {
        let fits =
            |filter: &Pred, holder| damage_fact_matches(txn, filter, self.you(), holder, facts);
        match self {
            Self::Static(holder) => match scope {
                Scope::Source => (holder.id()).is_some_and(|id| same_incarnation(object, id)),
                Scope::Matching { filter, .. } if filter.reads_kept_answer() => {
                    let kept = txn.kept(holder);
                    let filter = filter.with_kept(&|link| kept.value(link).cloned());
                    fits(&filter, holder.id())
                }
                Scope::Matching { filter, .. } => fits(filter, holder.id()),
            },
            Self::Installed { bound, .. } => {
                let named = |of: &Ref| match bound.get(of) {
                    Some(Bound::One {
                        entity: TargetEntity::Object { object: named },
                    }) => same_incarnation(*named, object),
                    Some(Bound::Objects { objects }) => {
                        objects.iter().any(|named| same_incarnation(*named, object))
                    }
                    _ => false,
                };
                unnamed_rest(scope, bound, facts.controller, named)
                    .is_some_and(|rest| rest.is_empty() || fits(&rest, None))
            }
        }
    }

    /// CR 609.7a: a source is wherever it is, but a spell is on the stack.
    fn source_in(self, txn: &RulesTxn, scope: &Scope, d: &PreparedDamage) -> Result<bool, String> {
        let facts = txn.damage_source_appearance(d)?;
        let there =
            scope.zone() != Some(&mtg_contracts::kir::ZoneExpr::Stack) || facts.zone == Zone::Stack;
        Ok(there && self.reads(txn, scope, d.source.object, &facts))
    }

    fn permanent_in(self, txn: &RulesTxn, scope: &Scope, object: ObjectId) -> Result<bool, String> {
        match self {
            Self::Static(holder) => txn.declaration_scope(scope, holder, object),
            Self::Installed { .. } => {
                Ok(self.reads(txn, scope, object, &txn.object_before(object)?))
            }
        }
    }

    /// CR 301.5f, 303.4m, 614.9: whom a redirection names.
    fn destination(self, to: &Ref) -> Option<DamageRecipient> {
        match self {
            Self::Static(maker) => {
                let holder = maker.object()?;
                redirect_recipient(to, holder.id, holder.attached_to)
            }
            Self::Installed { bound, .. } => captured_recipient(to, bound),
        }
    }
}

/// CR 609.7a, 120.1: whether a damage effect's event matches one prepared
/// damage event now.
fn damage_event_matches(
    txn: &RulesTxn,
    event: &DamageEvent,
    reader: Reader<'_>,
    kind: DamageKind,
    d: &PreparedDamage,
) -> Result<bool, String> {
    if !kind_matches(event.kind, kind)
        || event
            .incoming
            .as_ref()
            .is_some_and(|(cmp, n)| !condition::compare(&d.amount, *cmp, n))
    {
        return Ok(false);
    }
    if let Some(by) = &event.by
        && !reader.source_in(txn, by, d)?
    {
        return Ok(false);
    }
    let permanent = |scope: Option<&Scope>| match (scope, d.recipient) {
        (Some(scope), DamageRecipient::Permanent { object }) => {
            reader.permanent_in(txn, scope, object)
        }
        _ => Ok(false),
    };
    if let Some(EventRecipients {
        players,
        permanents,
    }) = &event.to
    {
        let to = match (d.recipient, players) {
            (DamageRecipient::Player { player }, Some(who)) => reader.player_in(txn, who, player),
            _ => permanent(permanents.as_ref())?,
        };
        if !to {
            return Ok(false);
        }
    }
    match &event.involving {
        None => Ok(true),
        Some(scope) => Ok(permanent(Some(scope))? || reader.source_in(txn, scope, d)?),
    }
}
/// CR 615.12: whether what deals this damage, or a static or resolved rule,
/// says it can't be prevented. All forms are read here and nowhere else.
fn damage_unpreventable(
    txn: &RulesTxn,
    kind: DamageKind,
    d: &PreparedDamage,
) -> Result<bool, String> {
    if d.unpreventable {
        return Ok(true);
    }
    for HeldRule { maker, rule, .. } in txn.live_damage_rules()? {
        if let Rule::Off {
            what: GameRule::Prevention { event },
        } = rule
            && damage_event_matches(txn, event, Reader::Static(maker), kind, d)?
        {
            return Ok(true);
        }
    }
    // CR 611.2a: a resolved rule watches every damage event of its kind
    // until it ends (`Rule::admits`).
    Ok(txn.state.rules.effects.iter().any(|effect| {
        matches!(effect.rule(), Some((Rule::Off { what: GameRule::Prevention { event } }, _))
            if kind_matches(event.kind, kind))
    }))
}
/// The new amount of one damage event, how much of it was prevented, and its
/// new recipient if that changes.
pub(super) struct DamageChange {
    pub after: Quantity,
    pub prevented: Quantity,
    pub recipient: Option<DamageRecipient>,
    pub limit: Option<Quantity>,
    pub relative: Option<Box<ObjectBefore>>,
}

/// CR 614.9, 608.2h: project only facts of the exact incoming role.
pub(super) fn project(
    to: &DestinationOfHit,
    fact: Option<&ObjectBefore>,
    bound: impl FnOnce(&Ref) -> Option<DamageRecipient>,
) -> Option<DamageRecipient> {
    match to {
        DestinationOfHit::Bound(name) => bound(name),
        DestinationOfHit::Controller(_) => Some(DamageRecipient::Player {
            player: fact?.controller,
        }),
        DestinationOfHit::Object(_) => Some(DamageRecipient::Permanent {
            object: fact?.object,
        }),
    }
}

/// CR 614.1a, 614.9, 615.1: what `replacement` makes of `d`; None when it
/// doesn't apply. `left` is what remains of a shield (CR 615.7).
fn damage_change(
    txn: &RulesTxn,
    replacement: &Replacement,
    reader: Reader<'_>,
    left: Option<Quantity>,
    kind: DamageKind,
    d: &PreparedDamage,
) -> Result<Option<DamageChange>, String> {
    let ReplacedEvent::Damage(event) = &replacement.event else {
        return Ok(None);
    };
    if !damage_event_matches(txn, event, reader, kind, d)? {
        return Ok(None);
    }
    match &replacement.change {
        EventChange::Redirect { to } => {
            // CR 614.9: an impossible redirect has no effect and is not
            // offered.
            let relative = match to {
                DestinationOfHit::Bound(_) => None,
                DestinationOfHit::Controller(HitRole::Source)
                | DestinationOfHit::Object(HitRole::Source) => {
                    Some(Box::new(txn.damage_source_appearance(d)?))
                }
                _ => {
                    let DamageRecipient::Permanent { object } = d.recipient else {
                        return Ok(None);
                    };
                    Some(Box::new(txn.object_before(object)?))
                }
            };
            let Some(recipient) = project(to, relative.as_deref(), |name| reader.destination(name))
            else {
                return Ok(None);
            };
            if recipient == d.recipient
                || !txn
                    .recipient_chooser(&recipient)?
                    .is_some_and(|player| txn.is_live(player))
            {
                return Ok(None);
            }
            Ok(Some(DamageChange {
                after: d.amount.clone(),
                prevented: Quantity::zero(),
                recipient: Some(recipient),
                relative,
                limit: None,
            }))
        }
        change => {
            let limit = match change {
                EventChange::Prevent {
                    amount: PreventionAmount::UpTo { amount } | PreventionAmount::AllBut { amount },
                } => {
                    let Reader::Static(maker) = reader else {
                        return Err("installed per-hit maximum".into());
                    };
                    Some(Binder::holding(maker, effects::ReadAt::Now).amount(txn, amount)?)
                }
                _ => None,
            };
            let Some((mut after, mut prevented)) =
                changed_amounts(change, &d.amount, left, limit.as_ref())?
            else {
                return Ok(None);
            };
            // CR 615.12: only what else a prevention does happens.
            if prevented > Quantity::zero() && txn.damage_unpreventable(kind, d)? {
                if replacement.then.is_none() {
                    return Ok(None);
                }
                after = d.amount.clone();
                prevented = Quantity::zero();
            }
            Ok(Some(DamageChange {
                after,
                prevented,
                recipient: None,
                limit,
                relative: None,
            }))
        }
    }
}

/// The `(after, prevented)` pair of a change that deals the damage to the
/// same recipient; None for a prevention that prevents nothing. `left` is what remains of a shield (CR 615.7).
pub(super) fn changed_amounts(
    change: &EventChange,
    before: &Quantity,
    left: Option<Quantity>,
    limit: Option<&Quantity>,
) -> Result<Option<(Quantity, Quantity)>, String> {
    match change {
        EventChange::Prevent { amount } => {
            let mut prevented = match amount {
                PreventionAmount::All => before.clone(),
                PreventionAmount::UpTo { .. } => {
                    before.min(limit.ok_or("missing prevention limit")?).clone()
                }
                PreventionAmount::AllBut { .. } => {
                    let mut prevented = before.clone();
                    prevented.subtract(
                        limit
                            .ok_or("missing prevention remainder")?
                            .max(&Quantity::zero()),
                    );
                    prevented
                }
                PreventionAmount::Half { round_up } => before.divided(2, *round_up),
            };
            if let Some(left) = left {
                prevented = prevented.min(left);
            }
            if prevented <= Quantity::zero() {
                return Ok(None);
            }
            let mut after = before.clone();
            after.subtract(&prevented);
            Ok(Some((after, prevented)))
        }
        EventChange::Amount { change } => Ok(Some((change.apply(before), Quantity::zero()))),
        // CR 614.6, 615.1: damage replaced by instructions is never dealt,
        // and none of it is prevented.
        EventChange::Nothing => Ok(Some((Quantity::zero(), Quantity::zero()))),
        _ => Err("damage has no such change".into()),
    }
}

/// CR 614.9: whom an installed redirection names.
pub(super) fn captured_recipient(to: &Ref, bound: &Bindings) -> Option<DamageRecipient> {
    match bound.get(to)? {
        Bound::One {
            entity: TargetEntity::Object { object },
        } => Some(DamageRecipient::Permanent { object: *object }),
        Bound::One {
            entity: TargetEntity::Player { player },
        } => Some(DamageRecipient::Player { player: *player }),
        Bound::Objects { .. } | Bound::Value { .. } => None,
    }
}

/// Whether an installed damage effect could have watched damage to
/// `recipient`: the players or permanents it bound, or any its filter
/// described then.
pub(super) fn may_watch(
    event: &DamageEvent,
    bound: &Bindings,
    recipient: &DamageRecipient,
) -> bool {
    let Some(to) = &event.to else {
        return true;
    };
    match (recipient, &to.players, &to.permanents) {
        (DamageRecipient::Player { player }, Some(PlayerExpr::Is { who }), _) => {
            bound.player(who) == Some(*player)
        }
        (DamageRecipient::Player { .. }, players, _) => players.is_some(),
        (DamageRecipient::Permanent { object }, _, Some(scope)) => match scope.named() {
            Some((of, _)) => bound.names(of, *object),
            None => true,
        },
        (DamageRecipient::Permanent { .. }, _, None) => false,
    }
}

fn static_damage_application(
    txn: &RulesTxn,
    kind: DamageKind,
    d: &PreparedDamage,
    key: StaticKey,
) -> Result<Option<DamageChange>, String> {
    let Some((maker, replacement)) = txn.live_damage_rule(key)? else {
        return Ok(None);
    };
    damage_change(txn, replacement, Reader::Static(maker), None, kind, d)
}
fn installed_damage_application(
    txn: &RulesTxn,
    tx: &DamageGroup,
    d: &PreparedDamage,
    effect: &ResolvedEffect,
) -> Result<Option<DamageChange>, String> {
    let ResolvedEffectKind::Replacement {
        replacement,
        bound,
        remaining,
        ..
    } = &effect.kind
    else {
        return Err("not a damage effect".into());
    };
    let left = remaining.as_ref().map(|remaining| {
        let mut left = remaining.clone();
        let key = EffectKey::Resolved { id: effect.id };
        for a in tx.applications.iter().filter(|a| a.effect == key) {
            left.subtract(&a.prevented);
        }
        left
    });
    // CR 615.8: "the next time" is used up by one source's damage.
    if replacement.uses == ReplacementUses::Next {
        let key = EffectKey::Resolved { id: effect.id };
        let other = |a: &DamageApplication| {
            a.effect == key
                && (tx.entries.iter())
                    .any(|e| e.id == a.damage && e.source.object != d.source.object)
        };
        if tx.applications.iter().any(other) {
            return Ok(None);
        }
    }
    let reader = Reader::Installed {
        you: effect.origin.controller,
        bound,
    };
    damage_change(txn, replacement, reader, left, tx.kind, d)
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

fn consume_prevention_shields(txn: &mut RulesTxn, tx: &DamageGroup) -> Result<(), String> {
    let mut used: BTreeMap<EffectId, Quantity> = BTreeMap::new();
    let mut shielded = BTreeSet::new();
    let mut applied = BTreeSet::new();
    for a in &tx.applications {
        match a.effect {
            EffectKey::Resolved { id } => {
                used.entry(id).or_default().add(&a.prevented);
                // CR 609.7b: one that changed nothing isn't used up.
                if a.prevented > Quantity::zero() || a.recipient_after.is_some() {
                    applied.insert(id);
                }
            }
            EffectKey::ShieldCounter { object } => {
                shielded.insert(object);
            }
            _ => {}
        }
    }
    // CR 122.1c: the counters' one prevention effect removes one counter
    // per damage event, however many hits to the permanent it prevented.
    // CR 800.4a: a permanent that left took its counters with it.
    for object in shielded {
        if txn.current(object).is_err() {
            continue;
        }
        txn.rules_mut()
            .objects
            .get_mut(&object.card)
            .ok_or("missing shielded object")?
            .remove_counters(&mtg_contracts::kir::CounterKind::Shield, &Quantity::from(1));
    }
    for (id, amount) in used {
        let left = txn.someone_left();
        let Some(effect) = txn.rules_mut().effects.iter_mut().find(|e| e.id == id) else {
            // CR 611.2b, 800.4a: a player's leaving ended it, nothing else.
            if left {
                continue;
            }
            return Err("missing applied prevention effect".into());
        };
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
    txn.rules_mut().effects.retain(|e| match &e.kind {
        ResolvedEffectKind::Replacement {
            remaining: Some(left),
            ..
        } => *left != Quantity::zero(),
        ResolvedEffectKind::Replacement { replacement, .. } => {
            replacement.uses != ReplacementUses::Next || !applied.contains(&e.id)
        }
        _ => true,
    });
    Ok(())
}
