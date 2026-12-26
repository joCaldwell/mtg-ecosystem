//! CR 508-510, 611.3a, 613.11: the one reading of live combat rules, printed
//! or set by a resolved effect.
use super::*;
use effects::Holder;
use effects::{AskedObject, RuleBy, RuleNow};
use mtg_contracts::CreatureRestriction;
use mtg_contracts::kir::{CombatOther, CombatRule, CombatSays, PlayerExpr, Ref, Resolved, Rule};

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

/// Who imposes a combat rule: what has the static ability, or the resolved
/// effect's source and the face whose program created it.
#[derive(Clone, Copy)]
pub(in crate::engine) enum RuleSource<'a> {
    Static(Maker<'a>),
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
    pub(crate) fn wanted(self) -> fn(&Rule) -> bool {
        fn any(rule: &Rule, asked: Asked) -> bool {
            matches!(rule, Rule::Combat { rules, .. }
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

/// What one static ability or resolved effect says, as far as it was asked.
pub(crate) struct LiveRules<'a> {
    pub(in crate::engine) by: RuleNow<'a>,
    pub(crate) holder: Holder<'a>,
    pub(crate) rules: Vec<LiveRule>,
}

impl<'a> LiveRules<'a> {
    pub(in crate::engine) fn source(&self, txn: &RulesTxn) -> RuleSource<'a> {
        match self.by.by {
            RuleBy::Static(held) => RuleSource::Static(held.maker),
            // CR 113.7a: the source's own values, not those that lent it
            // the ability; while it is face down (CR 708.2), those that
            // printed the ability.
            RuleBy::Effect(effect, _) => {
                match effect.origin.source.zip(effect.origin.source_key.face()) {
                    Some((source, key)) => RuleSource::Effect(
                        source,
                        effect
                            .origin
                            .own_key
                            .filter(|_| !txn.is_face_down(source))
                            .unwrap_or(key),
                    ),
                    None => RuleSource::Emblem,
                }
            }
        }
    }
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
        &'a self,
        live: impl IntoIterator<Item = &'r LiveRules<'a>>,
        object: ObjectId,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<&'r LiveRules<'a>>, String>
    where
        'a: 'r,
    {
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
    let mut live = vec![];
    for by in txn.rules_now(sources, |s| s.combat_rules, asked.wanted())? {
        let Rule::Combat { rules, .. } = by.rule else {
            return Err("not a combat rule".into());
        };
        let mut said = vec![];
        match by.by {
            RuleBy::Static(held) => {
                for rule in rules.iter().filter(|rule| asked.wants(rule)) {
                    bind_static(txn, held.maker, rule, &mut said)?;
                }
            }
            RuleBy::Effect(_, bound) => {
                said.extend(
                    (bound.combat.iter())
                        .filter(|rule| asked.wants(rule))
                        .cloned(),
                );
            }
        }
        if !said.is_empty() {
            live.push(LiveRules {
                by,
                holder: by.holder(txn),
                rules: said,
            });
        }
    }
    Ok(live)
}

/// CR 109.5, 611.3a: a combat rule of a static ability with the players it
/// names now, one for each it tells apart.
fn bind_static(
    txn: &RulesTxn,
    maker: Maker<'_>,
    rule: &CombatRule,
    said: &mut Vec<LiveRule>,
) -> Result<(), String> {
    let object = |_: &Ref| Err("unbound combat rule object".to_owned());
    if let Some(players) = rule.tells_apart() {
        let binder = Binder::holding(maker, effects::ReadAt::Now);
        if let Resolved::Present(named) = binder.named(txn, players)? {
            for player in named {
                said.push(rule.bind(|_| Ok(BoundPlayer::Is(player)), object)?);
            }
        }
        return Ok(());
    }
    let one = |one: &PlayerExpr| {
        (*one == PlayerExpr::static_controller())
            .then_some(maker.you())
            .ok_or("unbound combat rule player".to_owned())
    };
    said.push(rule.bind(|player| BoundPlayer::bind(player, one), object)?);
    Ok(())
}

/// Those of `live` that affect `object`. CR 508.1c, 509.1b, 510.1, 611.2c: a
/// class is read as creatures are declared or damage is assigned, on the
/// creature's values then, so it takes in creatures that arrived later. No
/// layer application reads a combat rule.
fn combat_rules_on<'r, 'a>(
    txn: &'a RulesTxn,
    live: impl IntoIterator<Item = &'r LiveRules<'a>>,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<&'r LiveRules<'a>>, String>
where
    'a: 'r,
{
    let mut on = vec![];
    let Some(target) = (txn.current(object).ok()).filter(|o| o.present_on_battlefield()) else {
        return Ok(on);
    };
    let asked = &mut AskedObject::now(target, sources);
    let mut creature = None;
    for rules in live {
        // A resolved rule may hold a permanent that is no creature now.
        if matches!(rules.by.by, RuleBy::Effect(..)) {
            let is_creature = match creature {
                Some(value) => value,
                None => *creature.insert(
                    txn.structural_characteristics(object)?
                        .has_type(CardKind::Creature),
                ),
            };
            if !is_creature {
                continue;
            }
        }
        if rules.by.reaches(txn, asked)? {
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
