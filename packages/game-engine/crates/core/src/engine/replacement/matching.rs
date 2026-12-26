//! CR 604.1, 611.2a, 611.3a, 614.1: which replacement effects exist. Every
//! kind of event reads its static and installed effects here.
use super::*;
use mtg_contracts::kir::{
    PlayerExpr, Pred, Ref, ReplacedKind, Replacement, ReplacementUses, Scope, StaticRule,
};

/// One functioning static rule of a permanent.
#[derive(Clone, Copy)]
pub(in crate::engine) struct LiveRule<'a> {
    pub(in crate::engine) holder: &'a Object,
    pub(in crate::engine) ability: u32,
    pub(in crate::engine) rule: &'a StaticRule,
}

/// One functioning static replacement.
#[derive(Clone, Copy)]
pub(in crate::engine) struct LiveReplacement<'a> {
    pub(in crate::engine) key: ReplacementKey,
    pub(in crate::engine) holder: &'a Object,
    pub(in crate::engine) source: ObjectId,
    pub(in crate::engine) ability: u32,
    pub(in crate::engine) replacement: &'a Replacement,
}

impl<'a> LiveReplacement<'a> {
    fn of(live: LiveRule<'a>) -> Option<Self> {
        let StaticRule::Replacement { replacement } = live.rule else {
            return None;
        };
        Some(Self {
            key: ReplacementKey::static_ability(live.holder.id, live.ability),
            holder: live.holder,
            source: live.holder.id,
            ability: live.ability,
            replacement,
        })
    }
}

/// Whose "you" and names a replacement effect is read with.
#[derive(Clone, Copy)]
pub(in crate::engine) enum Reader<'a> {
    /// CR 611.3a: a static ability of this permanent, read as it is now.
    Static(&'a Object),
    /// CR 608.2h, 611.2c: an installed effect's "you", and what it named as
    /// it was created.
    Installed { you: PlayerId, bound: &'a Bindings },
}

impl Reader<'_> {
    pub(in crate::engine) fn you(self) -> PlayerId {
        match self {
            Self::Static(holder) => holder.controller,
            Self::Installed { you, .. } => you,
        }
    }

    /// Whether `player` is one of those the effect means by `who`.
    pub(in crate::engine) fn player_in(
        self,
        txn: &RulesTxn,
        who: &PlayerExpr,
        player: PlayerId,
    ) -> bool {
        if let (Self::Installed { bound, .. }, PlayerExpr::Is { who }) = (self, who) {
            return bound.player(who) == Some(player);
        }
        match self {
            Self::Static(holder) => txn.static_player(who, txn.seats(holder), player),
            Self::Installed { you, .. } => txn.static_player(who, you, player),
        }
    }

    /// Whether the permanent `object`, as it is now, is in `scope`.
    pub(in crate::engine) fn permanent_now(
        self,
        txn: &RulesTxn,
        scope: &Scope,
        object: ObjectId,
    ) -> Result<bool, String> {
        match self {
            Self::Static(holder) => txn.declaration_scope(scope, holder, object),
            Self::Installed { you, bound } => {
                let controller = txn.current(object)?.controller;
                match unnamed_rest(scope, bound, controller, |of| bound.names(of, object)) {
                    Some(rest) => txn.holder_matches(&rest, effects::Holder::resolved(you), object),
                    None => Ok(false),
                }
            }
        }
    }
}

/// CR 608.2h, 611.2c: what an installed effect's `scope` still asks of an
/// object that `controller` controls; none if the effect named other objects,
/// which `named` tells, or another player's.
pub(in crate::engine) fn unnamed_rest(
    scope: &Scope,
    bound: &Bindings,
    controller: PlayerId,
    named: impl FnOnce(&Ref) -> bool,
) -> Option<Pred> {
    let rest = match scope.named() {
        Some((of, rest)) if named(of) => Pred(rest.to_vec()),
        Some(_) => return None,
        None => scope.filter()?.into_owned(),
    };
    scope
        .controllers()
        .all(|who| bound.player(who) == Some(controller))
        .then(|| bound.told(&rest.without_named_controllers()))
}

/// One replacement effect that exists now: a functioning static ability's or
/// one an instruction created.
#[derive(Clone, Copy)]
pub(in crate::engine) struct ActiveReplacement<'a> {
    pub(in crate::engine) key: ReplacementKey,
    pub(in crate::engine) reader: Reader<'a>,
    pub(in crate::engine) source: ObjectId,
    pub(in crate::engine) replacement: &'a Replacement,
}

impl ActiveReplacement<'_> {
    /// Whether either could be the one used up: "the next time" effects of
    /// one source that say the same.
    pub(in crate::engine) fn interchangeable(&self, other: &Self) -> bool {
        match (self.reader, other.reader) {
            (Reader::Installed { you: a, bound: x }, Reader::Installed { you: b, bound: y }) => {
                self.replacement.uses == ReplacementUses::Next
                    && (a, x, self.source, self.replacement)
                        == (b, y, other.source, other.replacement)
            }
            _ => false,
        }
    }
}

/// Every effect that replaces events of these `kinds`: the static abilities
/// in instance order, then the installed effects by age.
pub(in crate::engine) fn active_replacements<'t>(
    txn: &'t RulesTxn,
    kinds: &[ReplacedKind],
) -> Result<Vec<ActiveReplacement<'t>>, String> {
    let printed = live_replacements(txn, kinds)?
        .into_iter()
        .map(|live| ActiveReplacement {
            key: live.key,
            reader: Reader::Static(live.holder),
            source: live.source,
            replacement: live.replacement,
        });
    let installed = installed_replacements(txn)
        .filter(|(_, replacement, _)| kinds.contains(&replacement.event.kind()))
        .filter_map(|(effect, replacement, bound)| {
            Some(ActiveReplacement {
                key: ReplacementKey::Effect {
                    effect: EffectKey::Resolved { id: effect.id },
                },
                reader: Reader::Installed {
                    you: effect.origin.controller,
                    bound,
                },
                source: effect.origin.source?,
                replacement,
            })
        });
    Ok(printed.chain(installed).collect())
}

/// The battlefield statics `watches` selects whose condition holds, by
/// source and printed order.
pub(in crate::engine) fn live_rules<'t>(
    txn: &'t RulesTxn,
    watches: impl Fn(&StaticRule) -> bool,
) -> Result<Vec<LiveRule<'t>>, String> {
    let mut rules = vec![];
    for holder in txn.battlefield_static_sources(None) {
        let mut functions = None;
        for (index, ability) in (0u32..).zip(&txn.copiable_definition(holder.id)?.static_abilities)
        {
            let StaticEffect::Rule { rule, condition } = &ability.effect else {
                continue;
            };
            if ability.functioning_zone != FunctioningZone::Battlefield || !watches(rule) {
                continue;
            }
            let functions = match functions {
                Some(functions) => functions,
                None => *functions.insert(!txn.printed_abilities_lost(holder.id)?),
            };
            if functions && txn.rule_holds(holder, condition.as_ref())? {
                rules.push(LiveRule {
                    holder,
                    ability: index,
                    rule,
                });
            }
        }
    }
    rules.sort_by_key(|live| (live.holder.id, live.ability));
    Ok(rules)
}

/// The static rule `ability` of the permanent `source`, if it functions.
pub(in crate::engine) fn live_rule(
    txn: &RulesTxn,
    source: ObjectId,
    ability: u32,
) -> Result<Option<LiveRule<'_>>, String> {
    let Some(holder) = txn
        .battlefield_static_sources(None)
        .find(|holder| holder.id == source)
    else {
        return Ok(None);
    };
    let definition = txn.copiable_definition(source)?;
    let Some(StaticAbility {
        effect: StaticEffect::Rule { rule, condition },
        functioning_zone: FunctioningZone::Battlefield,
        ..
    }) = definition.static_abilities.get(ability as usize)
    else {
        return Ok(None);
    };
    let functions =
        !txn.printed_abilities_lost(source)? && txn.rule_holds(holder, condition.as_ref())?;
    Ok(functions.then_some(LiveRule {
        holder,
        ability,
        rule,
    }))
}

/// The functioning battlefield replacements of events of these `kinds`, in
/// instance order.
pub(in crate::engine) fn live_replacements<'t>(
    txn: &'t RulesTxn,
    kinds: &[ReplacedKind],
) -> Result<Vec<LiveReplacement<'t>>, String> {
    // Most boards replace none of them, and most events ask.
    let summary = txn.static_summary();
    let watched = |kind: &ReplacedKind| summary.replaced_events & (1 << *kind as u16) != 0;
    if !summary.unresolved && !kinds.iter().any(watched) {
        return Ok(vec![]);
    }
    let rules = live_rules(
        txn,
        |rule| matches!(rule, StaticRule::Replacement { replacement } if kinds.contains(&replacement.event.kind())),
    )?;
    Ok(rules.into_iter().filter_map(LiveReplacement::of).collect())
}

/// CR 614.1: whether an effect of the permanent `holder` watches what
/// happens to the permanent `object`.
pub(in crate::engine) fn watches_permanent(
    txn: &RulesTxn,
    scope: &Scope,
    holder: &Object,
    object: ObjectId,
) -> Result<bool, String> {
    let Some(filter) = scope.filter() else {
        return Ok(holder.id == object);
    };
    if scope.attachment().is_some() && !holder.is_attached_to(object) {
        return Ok(false);
    }
    if filter.0.is_empty() {
        return Ok(true);
    }
    permanent_meets(txn, &filter, effects::Holder::of(txn, holder), object)
}

/// CR 611.2c: whether an installed effect watches what happens to the
/// permanent `object`: one of those its instruction named, as the rest of
/// what it says about them still describes it.
pub(in crate::engine) fn binds_permanent(
    txn: &RulesTxn,
    scope: &Scope,
    effect: &effects::ResolvedEffect,
    bound: &Bindings,
    object: ObjectId,
) -> Result<bool, String> {
    match scope.named() {
        Some((of, rest)) if bound.names(of, object) => {
            let you = effects::Holder::resolved(effect.origin.controller);
            Ok(rest.is_empty() || permanent_meets(txn, &Pred(rest.to_vec()), you, object)?)
        }
        _ => Ok(false),
    }
}

fn permanent_meets(
    txn: &RulesTxn,
    filter: &Pred,
    holder: effects::Holder<'_>,
    object: ObjectId,
) -> Result<bool, String> {
    let before = txn.object_before(object)?;
    txn.static_predicate(filter, holder, &effects::Facts::was(&before))
}

/// The replacement effects instructions installed, by age, with what each
/// one's names meant.
pub(in crate::engine) fn installed_replacements(
    txn: &RulesTxn,
) -> impl Iterator<Item = (&effects::ResolvedEffect, &Replacement, &Bindings)> {
    txn.state.rules.effects.iter().filter_map(|effect| {
        let ResolvedEffectKind::Replacement {
            replacement, bound, ..
        } = &effect.kind
        else {
            return None;
        };
        Some((effect, &**replacement, bound))
    })
}

/// An effect as it applies: what it says, who controls it and where its
/// instructions are printed.
pub(in crate::engine) struct AppliedReplacement<'a> {
    pub(in crate::engine) replacement: &'a Replacement,
    pub(in crate::engine) controller: PlayerId,
    pub(in crate::engine) source: ObjectId,
    pub(in crate::engine) source_facts: Option<&'a ObjectBefore>,
    pub(in crate::engine) values: Option<copiable_identity::ValuesKey>,
    pub(in crate::engine) source_block: u32,
}

/// The effect `key` names in the state it applied to; none for a game rule
/// or an intrinsic one.
pub(in crate::engine) fn applied_replacement<'t>(
    txn: &'t RulesTxn,
    key: &ReplacementKey,
) -> Result<Option<AppliedReplacement<'t>>, String> {
    match key {
        ReplacementKey::Effect {
            effect: EffectKey::Resolved { id },
        } => {
            let installed = installed_replacements(txn).find(|(effect, ..)| effect.id == *id);
            Ok(installed.and_then(|(effect, replacement, _)| {
                let origin = &effect.origin;
                Some(AppliedReplacement {
                    replacement,
                    controller: origin.controller,
                    source: origin.source?,
                    source_facts: origin.source_facts.as_deref(),
                    values: origin.face_key(),
                    source_block: origin.source_block,
                })
            }))
        }
        ReplacementKey::Effect {
            effect: EffectKey::StaticAbility { source, ability },
        } => {
            let definition = txn.copiable_definition(*source)?;
            let index = *ability as usize;
            let Some(StaticEffect::Rule {
                rule: StaticRule::Replacement { replacement },
                ..
            }) = (definition.static_abilities.get(index)).map(|ability| &ability.effect)
            else {
                return Err("an applied replacement is not a static ability".into());
            };
            let blocks = definition.source_labels.as_ref();
            let holder = txn.current(*source)?;
            Ok(Some(AppliedReplacement {
                replacement,
                // CR 108.4a, 109.5: a card outside the battlefield and the
                // stack has no controller; its owner is "you".
                controller: match holder.zone {
                    Zone::Battlefield | Zone::Stack => holder.controller,
                    _ => txn.state.rules.cards[&source.card].owner,
                },
                source: *source,
                source_facts: None,
                values: txn.values_key(*source).ok(),
                source_block: blocks
                    .and_then(|labels| labels.statics.get(index))
                    .copied()
                    .unwrap_or(0),
            }))
        }
        _ => Ok(None),
    }
}
