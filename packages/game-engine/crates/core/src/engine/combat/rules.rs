//! CR 508-510, 611.3a, 613.11: the one reading of live combat rules, printed
//! or set by a resolved effect.
use super::*;
use effects::Holder;
use mtg_contracts::CreatureRestriction;
use mtg_contracts::kir::{
    CombatOther, CombatRule, CombatSays, PlayerExpr, Ref, Resolved, Scope, StaticRule,
};

/// A combat rule as play reads it.
pub(crate) type LiveRule = CombatRule<BoundPlayer, ObjectId>;

/// CR 109.5, 611.2c: the players a live combat rule names.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum BoundPlayer {
    Is(PlayerId),
    AllBut(PlayerId),
}

impl BoundPlayer {
    /// The players `printed` names, given the one player it is said of.
    pub fn bind<E>(
        printed: &PlayerExpr,
        one: impl FnOnce(&PlayerExpr) -> Result<PlayerId, E>,
    ) -> Result<Self, E> {
        let (player, others) = printed.all_but();
        let player = one(player)?;
        Ok(if others {
            Self::AllBut(player)
        } else {
            Self::Is(player)
        })
    }

    fn names(self, player: PlayerId) -> bool {
        match self {
            Self::Is(named) => named == player,
            Self::AllBut(named) => named != player,
        }
    }
}

/// CR 508.1b: whether the rule speaks of attacking `defender` or, with
/// `walker`, a planeswalker they control.
pub(crate) fn attacked(
    other: &CombatOther<BoundPlayer, ObjectId>,
    defender: PlayerId,
    walker: bool,
) -> bool {
    match other {
        CombatOther::Any => true,
        CombatOther::Defender { player, walkers_of } => {
            let named = if walker { walkers_of } else { player };
            named.is_some_and(|who| who.names(defender))
        }
        CombatOther::Creatures { .. } | CombatOther::Creature { .. } => false,
    }
}

/// Who imposes a combat rule: a static ability's source, an emblem, or the
/// resolved effect's source and the face whose program created it.
#[derive(Clone, Copy)]
pub(crate) enum RuleSource {
    Static(ObjectId),
    Emblem,
    Effect(ObjectId, copiable_identity::ValuesKey),
}

/// What a reader asks of the live rules. The others are left unread, so
/// their conditions and scopes are never settled for it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The whole-creature bans a permanent's published row shows.
    Restrictions,
    /// Every declaration rule but costs.
    Declaration,
    Price,
    /// The optional costs of attacking (CR 508.1g).
    Options,
    Damage,
}

impl Asked {
    pub(crate) fn wants<P, O>(self, rule: &CombatRule<P, O>) -> bool {
        match rule {
            CombatRule::Assign { .. } => self == Self::Damage,
            CombatRule::Declare {
                says: CombatSays::Price { .. },
                ..
            } => self == Self::Price,
            rule if rule.optional() => self == Self::Options,
            CombatRule::Declare { .. } => {
                self == Self::Declaration || self == Self::Restrictions && rule.banned().is_some()
            }
        }
    }

    /// The static rules that say something the reader asked for.
    pub(crate) fn wanted(self) -> fn(&StaticRule) -> bool {
        fn any(rule: &StaticRule, asked: Asked) -> bool {
            matches!(rule, StaticRule::Combat { rules, .. }
                if rules.iter().any(|rule| asked.wants(rule)))
        }
        match self {
            Self::Restrictions => |rule| any(rule, Self::Restrictions),
            Self::Declaration => |rule| any(rule, Self::Declaration),
            Self::Price => |rule| any(rule, Self::Price),
            Self::Options => |rule| any(rule, Self::Options),
            Self::Damage => |rule| any(rule, Self::Damage),
        }
    }
}

enum Affects<'a> {
    Printed(&'a Scope),
    Set(&'a CombatScope<ObjectId, PlayerId, ObjectId>),
}

/// What one static ability or resolved effect says, as far as it was asked.
pub(crate) struct LiveRules<'a> {
    pub(crate) source: RuleSource,
    pub(crate) holder: Holder<'a>,
    affects: Affects<'a>,
    pub(crate) rules: Vec<LiveRule>,
}

impl RulesTxn {
    #[inline]
    pub(crate) fn combat_rules<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
        asked: Asked,
    ) -> Result<Vec<LiveRules<'a>>, String> {
        combat_rules(self, sources, asked)
    }

    #[inline]
    pub(crate) fn combat_rules_on<'r, 'a>(
        &self,
        live: impl IntoIterator<Item = &'r LiveRules<'a>>,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<&'r LiveRules<'a>>, String> {
        combat_rules_on(self, live, object, sources)
    }

    /// CR 508.1c, 509.1b: the bans in force on a battlefield permanent.
    #[inline]
    pub(crate) fn creature_restrictions(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<CreatureRestriction>, String> {
        creature_restrictions(self, object, sources)
    }
}

/// The live rules `asked` for: those of permanents, of emblems (CR 114.4)
/// and of resolved effects.
fn combat_rules<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
    asked: Asked,
) -> Result<Vec<LiveRules<'a>>, String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let mut live = vec![];
    let summary = txn.static_summary();
    if summary.unresolved || summary.combat_rules {
        let wanted = asked.wanted();
        let printed = |source, holder: Holder<'a>, rule: &'a StaticRule| {
            let StaticRule::Combat { affects, rules } = rule else {
                return Err("not a combat rule".to_owned());
            };
            let you = holder.you();
            let mut bound = vec![];
            for rule in rules.iter().filter(|rule| asked.wants(rule)) {
                let object = |_: &Ref| Err("unbound combat rule object".to_owned());
                if let Some(players) = rule.tells_apart() {
                    let binder = match source {
                        RuleSource::Static(id) => {
                            Binder::holding(txn.current(id)?, effects::ReadAt::Now)
                        }
                        _ => Binder::you(you),
                    };
                    let named = match binder.named(txn, players)? {
                        Resolved::Present(named) => named,
                        Resolved::Absent(_) => vec![],
                    };
                    for player in named {
                        bound.push(rule.bind(|_| Ok(BoundPlayer::Is(player)), object)?);
                    }
                    continue;
                }
                let one = |one: &PlayerExpr| {
                    (*one == PlayerExpr::static_controller())
                        .then_some(you)
                        .ok_or("unbound combat rule player".to_owned())
                };
                bound.push(rule.bind(|player| BoundPlayer::bind(player, one), object)?);
            }
            Ok(LiveRules {
                source,
                holder,
                affects: Affects::Printed(affects),
                rules: bound,
            })
        };
        for (source, rule) in txn.static_declaration_rules_with_sources(sources, wanted)? {
            live.push(printed(
                RuleSource::Static(source.id),
                Holder::of(txn, source),
                rule,
            )?);
        }
        // An emblem's rule has no condition (`kir::emblem_static_supported`).
        for (emblem, _, effect) in txn.emblem_statics()? {
            if let mtg_contracts::kir::StaticEffect::Rule {
                rule,
                condition: None,
            } = effect
                && wanted(rule)
            {
                let holder = Holder::resolved(emblem.owner);
                live.push(printed(RuleSource::Emblem, holder, rule)?);
            }
        }
    }
    for effect in &txn.state.rules.effects {
        let ResolvedEffectKind::Combat { affects, rules } = &effect.kind else {
            continue;
        };
        let rules: Vec<_> = rules
            .iter()
            .filter(|rule| asked.wants(rule))
            .cloned()
            .collect();
        if !rules.is_empty() {
            live.push(LiveRules {
                // CR 113.7a: the source's own values, not those that lent it
                // the ability; while it is face down (CR 708.2), those that
                // printed the ability.
                source: match effect.origin.source.zip(effect.origin.source_key.face()) {
                    Some((source, key)) => RuleSource::Effect(
                        source,
                        effect
                            .origin
                            .own_key
                            .filter(|_| !txn.is_face_down(source))
                            .unwrap_or(key),
                    ),
                    None => RuleSource::Emblem,
                },
                holder: Holder::resolved(effect.origin.controller),
                affects: Affects::Set(affects),
                rules,
            });
        }
    }
    Ok(live)
}

/// Those of `live` that affect `object`. CR 508.1c, 509.1b, 510.1, 611.2c: a
/// class is read as creatures are declared or damage is assigned, on the
/// creature's values then, so it takes in creatures that arrived later. No
/// layer application reads a combat rule.
fn combat_rules_on<'r, 'a>(
    txn: &RulesTxn,
    live: impl IntoIterator<Item = &'r LiveRules<'a>>,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Vec<&'r LiveRules<'a>>, String> {
    let mut on = vec![];
    let mut live = live.into_iter().peekable();
    if live.peek().is_none() {
        return Ok(on);
    }
    let Ok(target) = txn.current(object) else {
        return Ok(on);
    };
    if !target.present_on_battlefield() {
        return Ok(on);
    }
    let mut creature = None;
    let mut values = None;
    for rules in live {
        let filter = match rules.affects {
            Affects::Printed(Scope::Source) => {
                if matches!(rules.source, RuleSource::Static(source) if source == object) {
                    on.push(rules);
                }
                continue;
            }
            Affects::Printed(Scope::Matching { filter, .. }) => filter,
            Affects::Set(scope) => {
                let is_creature = match creature {
                    Some(value) => value,
                    None => *creature.insert(
                        txn.structural_characteristics(object)?
                            .has_type(CardKind::Creature),
                    ),
                };
                match scope {
                    _ if !is_creature => continue,
                    CombatScope::Target { target } => {
                        if *target == object {
                            on.push(rules);
                        }
                        continue;
                    }
                    CombatScope::Matching { of, except, .. }
                        if of.is_some_and(|player| player != target.controller)
                            || *except == Some(object) =>
                    {
                        continue;
                    }
                    CombatScope::Matching { filter, .. } => filter,
                }
            }
        };
        if values.is_none() {
            values = Some(txn.facts_now(target, sources)?);
        }
        let Some(facts) = &values else {
            return Err("class values unread".into());
        };
        if txn.static_predicate(filter, rules.holder.clone(), facts)? {
            on.push(rules);
        }
    }
    Ok(on)
}

fn creature_restrictions(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Vec<CreatureRestriction>, String> {
    let live = combat_rules(txn, sources, Asked::Restrictions)?;
    Ok(combat_rules_on(txn, &live, object, sources)?
        .into_iter()
        .flat_map(|live| CombatRule::restrictions(&live.rules))
        .collect())
}
