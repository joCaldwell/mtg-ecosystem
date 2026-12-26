//! CR 113.3d, 604.1, 613.7a: the one list of static abilities that work now,
//! printed on a permanent or given to it, and those of emblems (CR 114.4).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::removals::{Removal, first_layer};
use super::*;
use copiable_identity::ValuesKey;
use emblems::Emblem;
use mtg_contracts::StaticAbility;
use mtg_contracts::kir::{Cond, Lasting, Open, Rule};
use std::sync::{Arc, OnceLock};

/// Who has a static ability: its "you", its "this" and what it keeps.
#[derive(Clone, Copy)]
pub(in crate::engine) enum Maker<'a> {
    Object(&'a Object),
    Emblem(&'a Emblem),
}

impl<'a> From<&'a Object> for Maker<'a> {
    fn from(object: &'a Object) -> Self {
        Self::Object(object)
    }
}

impl<'a> Maker<'a> {
    pub(in crate::engine) fn source(self) -> StaticSource {
        match self {
            Self::Object(object) => StaticSource::Object(object.id),
            Self::Emblem(emblem) => StaticSource::Emblem(emblem.timestamp),
        }
    }

    pub(in crate::engine) fn object(self) -> Option<&'a Object> {
        match self {
            Self::Object(object) => Some(object),
            Self::Emblem(_) => None,
        }
    }

    pub(in crate::engine) fn id(self) -> Option<ObjectId> {
        self.object().map(|object| object.id)
    }

    pub(in crate::engine) fn is(self, object: ObjectId) -> bool {
        self.id() == Some(object)
    }

    /// CR 109.5: "you", whom a permanent is controlled by or an emblem is
    /// owned by (CR 114.2). A card in a graveyard has no controller (CR
    /// 108.4a).
    pub(in crate::engine) fn you(self) -> PlayerId {
        match self {
            Self::Object(object) => match object.zone {
                Zone::Graveyard { owner } => owner,
                _ => object.controller,
            },
            Self::Emblem(emblem) => emblem.owner,
        }
    }

    /// CR 613.7m: the APNAP rank its timestamp was given. An emblem's
    /// timestamp is its own, so it ties nothing.
    pub(in crate::engine) fn rank(self) -> u8 {
        self.object().map_or(0, |object| object.keyword_rank)
    }
}

/// One static ability of a permanent, a card or an emblem.
#[derive(Clone, Copy)]
pub(in crate::engine) struct HeldStatic<'a> {
    pub key: StaticKey,
    pub maker: Maker<'a>,
    /// CR 613.7a: the later of its holder's timestamp and that of what gave it.
    pub time: u64,
    pub ability: &'a StaticAbility,
}

impl<'a> HeldStatic<'a> {
    pub(in crate::engine) fn effect(&self) -> &'a StaticEffect {
        &self.ability.effect
    }

    pub(in crate::engine) fn lasting(&self) -> Option<&'a Lasting<Open>> {
        match &self.ability.effect {
            StaticEffect::Continuous(lasting) => Some(lasting),
            _ => None,
        }
    }

    pub(in crate::engine) fn rule(&self) -> Option<(&'a Rule, Option<&'a Cond>)> {
        match &self.ability.effect {
            StaticEffect::Rule { rule, condition } => Some((rule, condition.as_ref())),
            _ => None,
        }
    }

    /// CR 613.8b: whether whom it affects depends on their abilities, so it
    /// waits for everything else that changes those.
    pub(super) fn waits(&self) -> bool {
        self.lasting().is_some_and(waits)
    }
}

pub(super) fn waits(lasting: &Lasting<Open>) -> bool {
    first_layer(&lasting.changes) == Some(Layer::Ability)
        && (lasting.hold.scope.filter())
            .is_some_and(|filter| filter.needs().waits_for(Layer::Ability))
}

/// A rule of a static ability that works now, its condition true.
#[derive(Clone, Copy)]
pub(in crate::engine) struct HeldRule<'a> {
    pub key: StaticKey,
    pub maker: Maker<'a>,
    pub time: u64,
    pub rule: &'a Rule,
}

impl HeldRule<'_> {
    pub(in crate::engine) fn effect(&self) -> EffectKey {
        EffectKey::StaticAbility { ability: self.key }
    }
}

/// A static ability something gave a permanent, by the grant.
#[derive(Clone, Copy, Debug)]
pub(in crate::engine) struct GivenStatic {
    holder: ObjectId,
    grant: GrantKey,
    time: u64,
}

/// The static abilities given now, found once for each state of the rules:
/// those that nothing about abilities decides, then all.
#[derive(Default)]
pub(in crate::engine) struct GivenStatics {
    // Only identities, never references into the live transaction.
    pub(super) loans: OnceLock<BTreeMap<ObjectId, Vec<GrantKey>>>,
    early: OnceLock<Arc<[GivenStatic]>>,
    all: OnceLock<Arc<[GivenStatic]>>,
}

/// CR 305.7, 613.6, 613.8a: what can end a printed static ability now.
struct Screen<'a> {
    setters: bool,
    alive: Vec<Removal<'a>>,
}

impl RulesTxn {
    /// Every static ability that is a permanent's own or an emblem's, before
    /// any existence check; with `graveyard`, those that work in a graveyard
    /// too.
    pub(in crate::engine) fn own_statics<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
        graveyard: bool,
    ) -> impl Iterator<Item = HeldStatic<'a>> + 'a {
        printed_statics(self, sources, graveyard).chain(emblem_statics(self))
    }

    /// CR 113.10a: the static abilities permanents were given and still have.
    pub(in crate::engine) fn given_statics(
        &self,
    ) -> Result<impl Iterator<Item = HeldStatic<'_>>, String> {
        Ok(read_given(self, given(self)?)?.into_iter())
    }

    /// CR 614.12: the entrant isn't in the battlefield index yet. Fold
    /// its own rows for static abilities only, as for a permanent in play.
    pub(in crate::engine) fn given_to_entrant(
        &self,
        entrant: &Object,
    ) -> Result<Vec<HeldStatic<'_>>, String> {
        let rows = abilities::all_rows(self, entrant.id, None)?.0;
        read_given(self, &survivors(entrant, &rows)?)
    }

    /// Those given by what doesn't wait for other abilities: only they may
    /// change abilities themselves (CR 613.8b).
    pub(super) fn early_statics(&self) -> Result<Vec<HeldStatic<'_>>, String> {
        read_given(self, early(self)?)
    }

    /// Every static ability that works on the battlefield or in the command
    /// zone now: those that exist after ability removal (CR 305.7, 613.6,
    /// 613.8a), whatever they came from.
    pub(in crate::engine) fn held_statics<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<HeldStatic<'a>>, String> {
        held_where(self, sources, false, |_| true)
    }

    /// Those of [`Self::held_statics`] that are `wanted`.
    pub(in crate::engine) fn statics_where<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
        wanted: impl Fn(&HeldStatic<'a>) -> bool,
    ) -> Result<Vec<HeldStatic<'a>>, String> {
        held_where(self, sources, false, wanted)
    }

    /// The line that says the static ability `key`, by its place on the face
    /// that has it.
    pub(in crate::engine) fn static_block(&self, key: StaticKey) -> Option<u32> {
        let face = match (key.at, key.source) {
            (StaticAt::Given { grant }, _) => grant_face(self, grant),
            (_, StaticSource::Object(id)) => self.copiable_definition(id),
            _ => return None,
        };
        block_on(face.ok()?, key.at)
    }

    /// CR 604.1, 611.3a: the rules `wanted` takes of the static abilities
    /// that work now and whose conditions hold, including those that
    /// function in the graveyard (CR 113.6, 702.52a).
    pub(in crate::engine) fn static_rules<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
        wanted: impl Fn(&Rule) -> bool,
    ) -> Result<Vec<HeldRule<'a>>, String> {
        let held = held_where(self, sources, true, |held| {
            held.rule().is_some_and(|(rule, _)| wanted(rule))
        })?;
        let mut rules = vec![];
        for held in held {
            rules.extend(self.rule_now(&held)?);
        }
        Ok(rules)
    }

    /// The rule of `held` if its condition holds.
    pub(in crate::engine) fn rule_now<'a>(
        &self,
        held: &HeldStatic<'a>,
    ) -> Result<Option<HeldRule<'a>>, String> {
        let Some((rule, condition)) = held.rule() else {
            return Ok(None);
        };
        Ok(self.rule_holds(held.maker, condition)?.then_some(HeldRule {
            key: held.key,
            maker: held.maker,
            time: held.time,
            rule,
        }))
    }

    /// The static ability `key` names, while it works.
    pub(in crate::engine) fn held_static(
        &self,
        key: StaticKey,
    ) -> Result<Option<HeldStatic<'_>>, String> {
        Ok(held_where(self, None, true, |held| held.key == key)?.pop())
    }

    /// The static abilities the values of `source` print that work in
    /// `zone`, before any loss. What it was given works on the battlefield.
    pub(in crate::engine) fn statics_in<'a>(
        &'a self,
        source: &'a Object,
        zone: FunctioningZone,
    ) -> Result<impl Iterator<Item = &'a StaticEffect> + 'a, String> {
        let printed = &self.copiable_definition(source.id)?.static_abilities;
        let given = match zone {
            FunctioningZone::Battlefield => given(self)?,
            _ => &[],
        };
        let given = read_given(self, given.iter().filter(|given| given.holder == source.id))?;
        Ok(printed
            .iter()
            .filter(move |ability| ability.functioning_zone == zone)
            .map(|ability| &ability.effect)
            .chain(given.into_iter().map(|held| held.effect())))
    }

    /// The text of the static ability `key` names, whether or not it works
    /// now.
    pub(in crate::engine) fn static_ability(
        &self,
        key: StaticKey,
    ) -> Result<&StaticAbility, String> {
        let list = match (key.at, key.source) {
            (StaticAt::Given { grant }, _) => return given_text(self, grant),
            (StaticAt::Step { .. }, _) => return Err("a place on a face is no ability".into()),
            (_, StaticSource::Object(id)) => &self.copiable_definition(id)?.static_abilities,
            (_, StaticSource::Emblem(time)) => self.emblem_abilities(self.emblem(time)?)?.1,
        };
        key.at
            .index()
            .and_then(|index| list.get(index as usize))
            .ok_or_else(|| "missing static ability".into())
    }

    /// CR 113.7a, 702.140e: the face that says the static ability `key`, and
    /// its place there.
    pub(in crate::engine) fn static_origin(&self, key: StaticKey) -> Result<StaticOrigin, String> {
        Ok(match (key.at, key.source) {
            (StaticAt::Given { grant }, _) => {
                let (key, grant) = grant_origin(self, grant)?;
                StaticOrigin {
                    key,
                    at: StaticAt::Given { grant },
                }
            }
            (StaticAt::Printed { index }, StaticSource::Object(id)) => {
                let (key, index) = self
                    .copiable_values(copiable_identity::CopiableView::Live(id))?
                    .origin(copiable_identity::AbilityList::Statics, index)?;
                StaticOrigin {
                    key,
                    at: StaticAt::Printed { index },
                }
            }
            (StaticAt::Printed { index }, StaticSource::Emblem(time)) => {
                let (key, step) = (self.emblem(time)?.source.granted())
                    .ok_or("a rules emblem is printed on no card")?;
                StaticOrigin {
                    key,
                    at: StaticAt::Step { step, index },
                }
            }
            (StaticAt::Step { .. }, _) => return Err("a place on a face is no ability".into()),
        })
    }

    /// CR 113.7a: the text `origin` names, after what had it may have left.
    pub(in crate::engine) fn static_text(
        &self,
        origin: &StaticOrigin,
    ) -> Result<&StaticAbility, String> {
        let face = self.face_definition(origin.key)?;
        match origin.at {
            StaticAt::Printed { index } => face.static_abilities.get(index as usize),
            StaticAt::Step { step, index } => match face.grant_steps().get(step as usize) {
                Some((_, mtg_contracts::kir::Verb::CreateEmblem { statics, .. })) => {
                    statics.get(index as usize)
                }
                _ => None,
            },
            StaticAt::Given { grant } => return quoted_static(face, grant),
        }
        .ok_or_else(|| "missing static ability on its face".into())
    }
}

/// A static ability as it worked when it was used, whatever its holder has
/// become since (CR 113.7a, 800.4a).
pub(in crate::engine) struct UsedStatic<'a> {
    pub(in crate::engine) ability: &'a StaticAbility,
    pub(in crate::engine) values: Option<ValuesKey>,
    pub(in crate::engine) block: Option<u32>,
}

/// The ability at `at` of the object `holder` describes, or the one `given`
/// says something gave it.
pub(in crate::engine) fn used_static<'a>(
    txn: &'a RulesTxn,
    at: StaticAt,
    holder: &ObjectBefore,
    given: Option<&StaticOrigin>,
) -> Result<Option<UsedStatic<'a>>, String> {
    let (face, values, ability) = match (at, given) {
        (StaticAt::Printed { index }, None) => {
            let face = txn.fact_definition(holder)?;
            let ability = face.static_abilities.get(index as usize);
            (face, txn.fact_key(holder)?, ability)
        }
        (StaticAt::Given { .. }, Some(origin)) => (
            txn.face_definition(origin.key)?,
            Some(origin.key),
            Some(txn.static_text(origin)?),
        ),
        _ => return Ok(None),
    };
    let block = block_on(face, at);
    Ok(ability.map(|ability| UsedStatic {
        ability,
        values,
        block,
    }))
}

fn printed_statics<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
    graveyard: bool,
) -> impl Iterator<Item = HeldStatic<'a>> + 'a {
    let sources = sources.unwrap_or_else(|| txn.static_source_index());
    sources
        .iter()
        .filter_map(move |id| {
            let source = txn.state.rules.objects.get(id)?;
            let (zone, definition) = if source.present_on_battlefield() {
                (
                    FunctioningZone::Battlefield,
                    txn.copiable_definition(source.id).ok()?,
                )
            } else if graveyard
                && let Some(zone) = super::public_zone(source.zone)
                && source.exiled_face_down.is_none()
            {
                (zone, txn.physical_definition(*id).ok()?)
            } else {
                return None;
            };
            Some((source, zone, definition))
        })
        .flat_map(|(source, zone, definition)| {
            (0u32..)
                .zip(&definition.static_abilities)
                .filter(move |(_, ability)| ability.functioning_zone == zone)
                .map(move |(index, ability)| HeldStatic {
                    key: StaticKey::printed(source.id, index),
                    maker: source.into(),
                    time: source.keyword_timestamp.unwrap_or(0),
                    ability,
                })
        })
}

/// CR 114.4: each emblem's static abilities, in creation order. The save
/// check reports an emblem that can't be read.
fn emblem_statics(txn: &RulesTxn) -> impl Iterator<Item = HeldStatic<'_>> {
    txn.state.rules.emblems.iter().flat_map(|emblem| {
        let statics = (txn.emblem_abilities(emblem)).map_or(&[][..], |(_, statics)| statics);
        (0u32..).zip(statics).map(|(index, ability)| HeldStatic {
            key: StaticKey {
                source: StaticSource::Emblem(emblem.timestamp),
                at: StaticAt::Printed { index },
            },
            maker: Maker::Emblem(emblem),
            time: emblem.timestamp,
            ability,
        })
    })
}

impl<'a> Screen<'a> {
    fn read(txn: &'a RulesTxn, sources: Option<&'a [CardId]>) -> Result<Self, String> {
        Ok(Self {
            setters: txn.land_type_setters(sources),
            alive: txn.alive_removals(sources)?,
        })
    }

    /// Whether `held` exists. The lists of given abilities hold only those
    /// that do, and nothing removes an emblem's.
    fn passes(&self, txn: &RulesTxn, held: &HeldStatic<'a>) -> Result<bool, String> {
        let first = held.lasting().and_then(|l| first_layer(&l.changes));
        txn.static_exists(held, first, &self.alive, self.setters)
    }
}

fn held_where<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
    graveyard: bool,
    wanted: impl Fn(&HeldStatic<'a>) -> bool,
) -> Result<Vec<HeldStatic<'a>>, String> {
    let mut statics = vec![];
    let mut screen = None;
    for held in printed_statics(txn, sources, graveyard).filter(&wanted) {
        let screen = match &mut screen {
            Some(screen) => screen,
            None => screen.insert(Screen::read(txn, sources)?),
        };
        if screen.passes(txn, &held)? {
            statics.push(held);
        }
    }
    statics.extend(txn.given_statics()?.filter(&wanted));
    statics.extend(emblem_statics(txn).filter(wanted));
    Ok(statics)
}

fn read_given<'a, 'g>(
    txn: &'a RulesTxn,
    given: impl IntoIterator<Item = &'g GivenStatic>,
) -> Result<Vec<HeldStatic<'a>>, String> {
    let read = |given: &GivenStatic| {
        Ok(HeldStatic {
            key: StaticKey {
                source: StaticSource::Object(given.holder),
                at: StaticAt::Given { grant: given.grant },
            },
            maker: txn.current(given.holder)?.into(),
            time: given.time,
            ability: given_text(txn, given.grant)?,
        })
    };
    given.into_iter().map(read).collect()
}

/// The line of `face` that says the static ability `at`.
fn block_on(face: &Definition, at: StaticAt) -> Option<u32> {
    match at {
        StaticAt::Given { grant } => match grant {
            GrantKey::Effect { step, .. } => Some(face.grant_steps().get(step as usize)?.0),
            GrantKey::Static { static_ability, .. } => line_of(face, static_ability),
            GrantKey::Borrowed { .. } => None,
        },
        StaticAt::Printed { index } => line_of(face, index),
        StaticAt::Step { .. } => None,
    }
}

fn line_of(face: &Definition, index: u32) -> Option<u32> {
    let labels = face.source_labels.as_ref()?;
    labels.statics.get(index as usize).copied()
}

/// The static ability the live grant `grant` gives.
fn given_text(txn: &RulesTxn, grant: GrantKey) -> Result<&StaticAbility, String> {
    quoted_static(grant_face(txn, grant)?, grant)
}

fn quoted_static(face: &Definition, grant: GrantKey) -> Result<&StaticAbility, String> {
    match crate::query::granted_ability(face, &grant)? {
        GrantedRef::Static(ability) => Ok(ability),
        _ => Err("grant names no static ability".into()),
    }
}

/// CR 613.7, 613.8a: what `rows` give `holder`, less what a later removal
/// took.
fn survivors(
    holder: &Object,
    rows: &[(abilities::AbilityPlace, AbilityRow<'_>)],
) -> Result<Vec<GivenStatic>, String> {
    let mut given = vec![];
    for (place, row) in rows {
        match row {
            AbilityRow::GrantAbility(grant, GrantedRef::Static(_)) => given.push(GivenStatic {
                holder: holder.id,
                grant: *grant,
                time: place.0.max(holder.keyword_timestamp.unwrap_or(0)),
            }),
            AbilityRow::RemoveAll => given.clear(),
            _ => {}
        }
    }
    Ok(given)
}

fn each_permanent<'t>(
    txn: &'t RulesTxn,
    rows: impl Fn(&'t Object) -> Result<abilities::Rows<'t>, String>,
) -> Result<Arc<[GivenStatic]>, String> {
    let mut given = vec![];
    for card in txn.state.rules.battlefield_cards() {
        let Some(holder) =
            (txn.state.rules.objects.get(card)).filter(|o| o.present_on_battlefield())
        else {
            continue;
        };
        given.extend(survivors(holder, &rows(holder)?.0)?);
    }
    Ok(given.into())
}

fn early(txn: &RulesTxn) -> Result<&[GivenStatic], String> {
    if !txn.static_summary().gives_statics {
        return Ok(&[]);
    }
    let cache = &txn.state.rules.given_cache().early;
    if cache.get().is_none() {
        let found = each_permanent(txn, |holder| abilities::first_rows(txn, holder.id, None))?;
        let _ = cache.set(found);
    }
    Ok(cache.get().expect("given statics were just set"))
}

fn given(txn: &RulesTxn) -> Result<&[GivenStatic], String> {
    let summary = txn.static_summary();
    if !summary.gives_statics {
        return Ok(&[]);
    }
    if !summary.waiting {
        return early(txn);
    }
    let cache = &txn.state.rules.given_cache().all;
    if cache.get().is_none() {
        let found = each_permanent(txn, |holder| abilities::all_rows(txn, holder.id, None))?;
        let _ = cache.set(found);
    }
    Ok(cache.get().expect("given statics were just set"))
}

/// The face a live grant's text is on.
fn grant_face(txn: &RulesTxn, grant: GrantKey) -> Result<&Definition, String> {
    match grant {
        GrantKey::Static { grantor, .. } => txn.copiable_definition(grantor),
        _ => {
            let key: ValuesKey = grant_origin(txn, grant)?.0;
            txn.face_definition(key)
        }
    }
}
