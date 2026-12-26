//! CR 604.1, 611.2a, 611.3a, 614.1: which replacement effects exist. Every
//! kind of event reads its static and installed effects here.
use super::*;
use mtg_contracts::kir::{
    PlayerExpr, Pred, Ref, ReplacedKind, Replacement, ReplacementUses, Rule, Scope,
};

/// One functioning static replacement.
#[derive(Clone, Copy)]
pub(in crate::engine) struct LiveReplacement<'a> {
    pub(in crate::engine) key: ReplacementKey,
    pub(in crate::engine) ability: StaticKey,
    pub(in crate::engine) maker: Maker<'a>,
    pub(in crate::engine) source: ObjectId,
    pub(in crate::engine) replacement: &'a Replacement,
}

impl<'a> LiveReplacement<'a> {
    /// No emblem replaces an event (`kir::given`).
    fn of(held: HeldRule<'a>) -> Option<Self> {
        let Rule::Replacement { replacement } = held.rule else {
            return None;
        };
        Some(Self {
            key: ReplacementKey::static_ability(held.key),
            ability: held.key,
            maker: held.maker,
            source: held.maker.id()?,
            replacement,
        })
    }
}

/// Whose "you" and names a replacement effect is read with.
#[derive(Clone, Copy)]
pub(in crate::engine) enum Reader<'a> {
    /// CR 611.3a: a static ability of this, read as it is now.
    Static(Maker<'a>),
    /// CR 608.2h, 611.2c: an installed effect's "you", and what it named as
    /// it was created.
    Installed { you: PlayerId, bound: &'a Bindings },
}

impl Reader<'_> {
    pub(in crate::engine) fn you(self) -> PlayerId {
        match self {
            Self::Static(holder) => holder.you(),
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
            reader: Reader::Static(live.maker),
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

/// The rules `watches` selects of static abilities whose condition holds, by
/// source and printed order.
pub(in crate::engine) fn live_rules<'t>(
    txn: &'t RulesTxn,
    watches: impl Fn(&Rule) -> bool,
) -> Result<Vec<HeldRule<'t>>, String> {
    let mut rules = txn.static_rules(None, watches)?;
    rules.sort_by_key(|held| held.key);
    Ok(rules)
}

/// The rule of the static ability `key`, if it functions.
pub(in crate::engine) fn live_rule(
    txn: &RulesTxn,
    key: StaticKey,
) -> Result<Option<HeldRule<'_>>, String> {
    match txn.held_static(key)? {
        Some(held) => txn.rule_now(&held),
        None => Ok(None),
    }
}

/// The functioning replacements of events of these `kinds`, in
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
        |rule| matches!(rule, Rule::Replacement { replacement } if kinds.contains(&replacement.event.kind())),
    )?;
    Ok(rules.into_iter().filter_map(LiveReplacement::of).collect())
}

/// CR 614.1: whether an effect of `maker` watches what
/// happens to the permanent `object`.
pub(in crate::engine) fn watches_permanent(
    txn: &RulesTxn,
    scope: &Scope,
    maker: Maker<'_>,
    object: ObjectId,
) -> Result<bool, String> {
    let Some(filter) = scope.filter() else {
        return Ok(maker.is(object));
    };
    if scope.attachment().is_some()
        && !(maker.object()).is_some_and(|holder| holder.is_attached_to(object))
    {
        return Ok(false);
    }
    if filter.0.is_empty() {
        return Ok(true);
    }
    permanent_meets(txn, &filter, effects::Holder::of(txn, maker), object)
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

/// The effect the damage change `a` applied. CR 615.5, 800.4a: a static
/// ability is read as it was then, since its holder may have left while a
/// later choice was open.
pub(in crate::engine) fn damage_replacement<'t>(
    txn: &'t RulesTxn,
    a: &'t effects::DamageApplication,
) -> Result<Option<AppliedReplacement<'t>>, String> {
    let EffectKey::StaticAbility { ability } = a.effect else {
        return applied_replacement(txn, &ReplacementKey::Effect { effect: a.effect });
    };
    let kept = (a.qualification.as_deref()).ok_or("missing consumed static damage facts")?;
    let holder = &kept.effect_source;
    let used = ability_layers::used_static(txn, ability.at, holder, kept.given.as_ref())?
        .ok_or("static damage change names no rule")?;
    let StaticEffect::Rule {
        rule: Rule::Replacement { replacement },
        ..
    } = &used.ability.effect
    else {
        return Ok(None);
    };
    Ok(Some(AppliedReplacement {
        replacement,
        controller: holder.controller,
        source: holder.object,
        source_facts: Some(holder),
        values: used.values,
        source_block: used.block.unwrap_or(0),
    }))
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
            effect: EffectKey::StaticAbility { ability },
        } => {
            let StaticEffect::Rule {
                rule: Rule::Replacement { replacement },
                ..
            } = &txn.static_ability(*ability)?.effect
            else {
                return Err("an applied replacement is not a static ability".into());
            };
            let source = (ability.source.object()).ok_or("an emblem replaces no event")?;
            let holder = txn.current(source)?;
            Ok(Some(AppliedReplacement {
                replacement,
                // CR 108.4a, 109.5: a card outside the battlefield and the
                // stack has no controller; its owner is "you".
                controller: match holder.zone {
                    Zone::Battlefield | Zone::Stack => holder.controller,
                    _ => txn.state.rules.cards[&source.card].owner,
                },
                source,
                source_facts: None,
                values: match ability.at {
                    StaticAt::Given { .. } => Some(txn.static_origin(*ability)?.key),
                    _ => txn.values_key(source).ok(),
                },
                source_block: txn.static_block(*ability).unwrap_or(0),
            }))
        }
        _ => Ok(None),
    }
}
