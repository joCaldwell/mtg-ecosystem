//! Layer 4: type, subtype and supertype changes, ordered by dependency
//! (CR 205.1a, 305.6-7, 613.1d, 613.6-613.8).
//!
//! Layer 4 is resolved per object: a resolved effect, a self static and an
//! attachment have fixed recipients, while a global filter reads card types
//! another layer-4 effect can change, so such an effect waits until every
//! effect that would change whether it applies has applied (CR 613.8a-c). An
//! effect exists while its source keeps the abilities its rules text
//! generates: a basic land type set on a land source removes them (CR 305.7),
//! except for the effect doing so (an effect never depends on itself).
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::Binder;
use super::super::ability_layers::{StaticKey, first_layer};
use super::super::*;
use mtg_contracts::kir::{
    Change, ChangeOp, Cond, Lasting, Layer, Open, Scope, SubtypeFamily, SubtypesValue, Supertype,
    ZoneExpr,
};
use std::borrow::Cow;

/// The layer-4 result of one object.
pub(in crate::engine) struct TypeLayer<'a> {
    pub facts: Cow<'a, Characteristics>,
    /// CR 305.7: the abilities its rules text generates are gone.
    pub rules_text_removed: bool,
    /// The layer-4-first statics that applied, which fixes their recipients
    /// in later layers (CR 613.6).
    pub applied: Vec<StaticKey>,
}

/// CR 205.1a: removing a card type also removes its unshared subtypes.
fn retain_correlated_subtypes(facts: &mut Characteristics) {
    let keeps = |facts: &Characteristics, s: &str| match mtg_contracts::kir::subtype_card_type(s) {
        None => true,
        Some(CardKind::Creature) => facts.can_have_creature_types(),
        Some(CardKind::Instant | CardKind::Sorcery) => {
            facts.has_type(CardKind::Instant) || facts.has_type(CardKind::Sorcery)
        }
        Some(kind) => facts.has_type(kind),
    };
    let subtypes = std::mem::take(&mut facts.subtypes);
    facts.subtypes = subtypes.into_iter().filter(|s| keeps(facts, s)).collect();
    if !facts.can_have_creature_types() {
        facts.all_creature_types = false;
    }
}

/// CR 205.3i,m: a subtype setter replaces only its own family.
fn family_contains(family: SubtypeFamily, subtype: &str) -> bool {
    match family {
        SubtypeFamily::Creature => mtg_contracts::kir::is_creature_subtype(subtype),
        SubtypeFamily::Land => mtg_contracts::kir::is_land_subtype(subtype),
        SubtypeFamily::Artifact => {
            mtg_contracts::kir::subtype_card_type(subtype) == Some(CardKind::Artifact)
        }
    }
}

/// CR 702.103b: it becomes an Aura enchantment and loses its other card types.
pub(in crate::engine) fn become_aura(facts: &mut Characteristics, printed: &Characteristics) {
    set_card_types(facts, &[CardKind::Enchantment], printed);
    facts.subtypes.push("Aura".into());
}

/// CR 205.1a: canonical primary type, then the others in order.
pub(in crate::engine) fn set_card_types(
    facts: &mut Characteristics,
    kinds: &[CardKind],
    printed: &Characteristics,
) {
    let had_creature = facts.has_type(CardKind::Creature);
    let Some(primary) = [
        CardKind::Creature,
        CardKind::Land,
        CardKind::Artifact,
        CardKind::Enchantment,
        CardKind::Instant,
        CardKind::Sorcery,
    ]
    .into_iter()
    .find(|k| kinds.contains(k)) else {
        return;
    };
    facts.kind = primary;
    facts.additional_types = kinds.iter().copied().filter(|k| *k != primary).collect();
    facts.additional_types.sort_unstable();
    facts.additional_types.dedup();
    retain_correlated_subtypes(facts);
    if facts.has_type(CardKind::Creature) {
        // CR 208.1: a creature has power and toughness; a later 7b setter of
        // the same effect supplies them for a card printed without.
        if !had_creature {
            facts.power = Some(printed.power.clone().unwrap_or_default());
            facts.toughness = Some(printed.toughness.clone().unwrap_or_default());
        }
    } else {
        facts.power = None;
        facts.toughness = None;
    }
}

fn supertype_of(facts: &mut Characteristics, supertype: Supertype) -> &mut bool {
    match supertype {
        Supertype::Basic => &mut facts.basic,
        Supertype::Legendary => &mut facts.legendary,
        Supertype::Snow => &mut facts.snow,
    }
}

/// One layer-4 change in the order the effect lists them (CR 613.6).
pub fn apply_type_change(
    facts: &mut Characteristics,
    change: &Change,
    printed: &Characteristics,
    rules_text_removed: &mut bool,
) {
    match change {
        // CR 205.4b: a supertype comes and goes apart from every other type.
        Change::AddSupertype { supertype } => *supertype_of(facts, *supertype) = true,
        Change::RemoveSupertype { supertype } => *supertype_of(facts, *supertype) = false,
        Change::AddTypes { kinds } => {
            let had_creature = facts.has_type(CardKind::Creature);
            for kind in kinds {
                if !facts.has_type(*kind) {
                    facts.additional_types.push(*kind);
                    facts.additional_types.sort_unstable();
                }
            }
            // CR 208.3, 301.7b: a permanent that becomes a creature has its
            // printed power and toughness until a 7b setter replaces them.
            if !had_creature && facts.has_type(CardKind::Creature) && facts.power.is_none() {
                facts.power = printed.power.clone();
                facts.toughness = printed.toughness.clone();
            }
        }
        // CR 205.1a-b, 205.3d, 305.7: only replacement clears the
        // previous family and, for basic land types, the rules text.
        Change::Subtypes {
            op,
            family,
            subtypes: SubtypesValue::Listed { subtypes },
        } if change_takes_effect(change, facts) => {
            if *op == ChangeOp::Set {
                facts.subtypes.retain(|s| !family_contains(*family, s));
                match family {
                    SubtypeFamily::Creature => facts.all_creature_types = false,
                    // CR 305.7: only a basic land type takes the others.
                    SubtypeFamily::Land => *rules_text_removed |= !subtypes.is_empty(),
                    SubtypeFamily::Artifact => {}
                }
                facts.subtypes.extend(subtypes.iter().cloned());
            } else {
                for subtype in subtypes {
                    if !facts.subtypes.contains(subtype) {
                        facts.subtypes.push(subtype.clone());
                    }
                }
            }
        }
        Change::AllCreatureTypes if facts.can_have_creature_types() => {
            facts.all_creature_types = true
        }
        Change::SetCardTypes { kinds } => set_card_types(facts, kinds, printed),
        Change::RemoveCardTypes { kinds } => {
            let remaining: Vec<_> = std::iter::once(facts.kind)
                .chain(facts.additional_types.iter().copied())
                .filter(|k| !kinds.contains(k))
                .collect();
            if !remaining.is_empty() {
                set_card_types(facts, &remaining, printed);
            }
        }
        _ => {}
    }
}

/// Each recipient with whether each of the effect's layer-4 changes takes
/// effect there.
pub(in crate::engine) type Application = Vec<(ObjectId, Vec<bool>)>;

pub(in crate::engine) fn members(application: &Application) -> Vec<ObjectId> {
    application.iter().map(|(o, _)| *o).collect()
}

/// Whether a layer-4 change does anything to `facts` (CR 205.3d: only a
/// creature or a land can have that kind of subtype).
fn change_takes_effect(change: &Change, facts: &Characteristics) -> bool {
    match change {
        Change::Subtypes {
            family: SubtypeFamily::Creature,
            ..
        }
        | Change::AllCreatureTypes => facts.can_have_creature_types(),
        Change::Subtypes {
            family: SubtypeFamily::Land,
            ..
        } => facts.has_type(CardKind::Land),
        Change::Subtypes {
            family: SubtypeFamily::Artifact,
            ..
        } => facts.has_type(CardKind::Artifact),
        Change::RemoveCardTypes { kinds } => kinds.iter().any(|k| facts.has_type(*k)),
        _ => true,
    }
}

/// One layer-4 effect: a resolved animation with its captured
/// incarnations, or a static ability.
pub(in crate::engine) struct Eff<'a> {
    /// (timestamp, static before resolved (as in layer 6), APNAP rank,
    /// creation).
    order: (u64, u8, u8, usize),
    /// Its layer-4 changes, in the order it lists them.
    changes: Vec<Cow<'a, Change>>,
    kind: EffKind<'a>,
}

/// The layer-4 changes of a static, in the order it lists them.
fn type_changes(changes: &[Change]) -> Vec<Cow<'_, Change>> {
    let layer4 = |c: &&Change| c.layer() == Layer::Type;
    changes.iter().filter(layer4).map(Cow::Borrowed).collect()
}

/// The layer-4 effect of `source`'s static `key`, `made` effects after the
/// first. CR 607.2d: a chosen type is the one `source` chose as it entered;
/// with none chosen that change is left out.
fn static_effect<'a>(
    txn: &RulesTxn,
    source: &'a Object,
    key: StaticKey,
    lasting: &'a Lasting<Open>,
    made: usize,
) -> Eff<'a> {
    let kept = txn.kept(source);
    let mut changes = type_changes(&lasting.changes);
    changes.retain_mut(|change| {
        let Change::Subtypes {
            op,
            family,
            subtypes: SubtypesValue::Chosen { of },
        } = &**change
        else {
            return true;
        };
        let chosen = of
            .answer_link()
            .and_then(|link| kept.value(link)?.subtype());
        let Some(subtype) = chosen else {
            return false;
        };
        *change = Cow::Owned(Change::Subtypes {
            op: *op,
            family: *family,
            subtypes: SubtypesValue::list([subtype]),
        });
        true
    });
    Eff {
        order: (
            source.keyword_timestamp.unwrap_or(0),
            0,
            source.keyword_rank,
            made,
        ),
        changes,
        kind: EffKind::Static {
            key,
            source,
            affects: &lasting.hold.scope,
            condition: lasting.hold.condition.as_ref(),
        },
    }
}

/// CR 613.3: `defining` (characteristic-defining abilities) apply before
/// every other effect. Each reads only its own object, so none depends on
/// another (CR 613.8a(c)).
fn apply_layer4(
    txn: &RulesTxn,
    defining: &[Eff<'_>],
    mut effects: Vec<Eff<'_>>,
    state: &mut Layer4<'_>,
) -> Result<(), String> {
    for effect in defining {
        let to = txn.layer4_application(effect, state)?;
        txn.apply_layer4_effect(effect, &members(&to), state)?;
    }
    effects.sort_by_key(|e| e.order);
    // An effect depends on another when applying that one changes its
    // existence, its recipients or what it does to them.
    super::apply_in_dependency_order(
        effects,
        state,
        |e, s| txn.layer4_application(e, s),
        Vec::is_empty,
        |e, app, s| txn.apply_layer4_effect(e, &members(app), s),
    )
}

pub(in crate::engine) enum EffKind<'a> {
    Resolved {
        targets: Vec<ObjectId>,
    },
    Emblem {
        owner: PlayerId,
        key: StaticKey,
        affects: &'a Scope,
    },
    Static {
        key: StaticKey,
        source: &'a Object,
        affects: &'a Scope,
        condition: Option<&'a Cond>,
    },
    /// CR 702.103b: it is bestowed.
    Bestowed {
        object: ObjectId,
    },
}

#[derive(Clone, Debug)]
pub(in crate::engine) struct Entry {
    facts: Characteristics,
    removed: bool,
    applied: Vec<StaticKey>,
}

/// Layer-4 state while effects apply; an absent object has its copiable
/// values.
#[derive(Clone)]
pub(in crate::engine) struct Layer4<'p> {
    entries: BTreeMap<ObjectId, Entry>,
    /// The one object off the battlefield whose layer 4 is read (a live
    /// object, or a proposed spell); `None` for the battlefield.
    off: Option<Object>,
    /// The proposed spell's printed values: `off` has no present object.
    proposed: Option<&'p Characteristics>,
}

/// The layer-4 result of every battlefield object a layer-4 effect reached.
#[derive(Debug)]
pub(in crate::engine) struct GlobalTypes {
    entries: BTreeMap<ObjectId, Entry>,
    /// Whether a battlefield static reaches another zone (`Scope::zone`).
    /// Without one, an object off the battlefield has its copiable values.
    pub(in crate::engine) zoned: bool,
}
impl GlobalTypes {
    /// Whether the static `key` applied to any permanent in layer 4.
    pub(in crate::engine) fn applied(&self, key: StaticKey) -> bool {
        (self.entries.values()).any(|entry| entry.applied.contains(&key))
    }

    pub(in crate::engine) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// CR 109.2a-b, 611.3a: whether a static scope's zone reaches `object`. A
/// card exiled face down has no characteristics to change (CR 406.3a).
pub(in crate::engine) fn zone_reaches(zone: &ZoneExpr, object: &Object) -> bool {
    match zone {
        ZoneExpr::Battlefield => object.present_on_battlefield(),
        ZoneExpr::Stack => object.zone == Zone::Stack,
        ZoneExpr::NotBattlefield => {
            object.zone != Zone::Battlefield && object.exiled_face_down.is_none()
        }
        _ => false,
    }
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn type_layer(&self, object: ObjectId) -> Result<TypeLayer<'_>, String> {
        type_layer(self, object)
    }

    /// CR 305.7: whether `source` keeps the abilities its rules text
    /// generates after layer 4.
    #[inline]
    pub(in crate::engine) fn keeps_rules_text(&self, source: ObjectId) -> Result<bool, String> {
        keeps_rules_text(self, source)
    }

    /// The layer-4 result of the whole battlefield, cached until the next
    /// rules write (`RulesState`).
    #[inline]
    pub(in crate::engine) fn global_types(&self) -> Result<&GlobalTypes, String> {
        global_types(self)
    }

    /// A proposed spell's types as it would be on the stack (CR 601.3e).
    #[inline]
    pub(in crate::engine) fn proposal_types<'a>(
        &self,
        object: &Object,
        printed: &'a Characteristics,
    ) -> Result<Cow<'a, Characteristics>, String> {
        proposal_types(self, object, printed)
    }

    #[inline]
    pub(in crate::engine) fn compute_global_types(&self) -> Result<GlobalTypes, String> {
        compute_global_types(self)
    }

    /// An object's characteristics in the in-progress layer-4 `state`: its
    /// copiable values until a layer-4 effect reaches it.
    #[inline]
    pub(in crate::engine) fn layer4_facts<'s>(
        &'s self,
        state: &'s Layer4<'_>,
        target: ObjectId,
    ) -> Result<Cow<'s, Characteristics>, String> {
        layer4_facts(self, state, target)
    }

    /// What `effect` does in `state` (CR 613.8a): each recipient with,
    /// for each of its layer-4 changes in order, whether that change takes
    /// effect there. Empty when its source no longer has the ability
    /// (CR 305.7) or its condition is false in `state`: the condition is
    /// read with the layer-4 state the effect would apply to, so an effect
    /// that changes what it counts is a dependency (CR 613.1, 613.8a). The
    /// recipients fixed here keep the effect in its later layers without
    /// re-reading the condition (CR 613.6).
    #[inline]
    pub(in crate::engine) fn layer4_application(
        &self,
        effect: &Eff<'_>,
        state: &Layer4<'_>,
    ) -> Result<Application, String> {
        layer4_application(self, effect, state)
    }

    #[inline]
    pub(in crate::engine) fn apply_layer4_effect(
        &self,
        effect: &Eff<'_>,
        members: &[ObjectId],
        state: &mut Layer4<'_>,
    ) -> Result<(), String> {
        apply_layer4_effect(self, effect, members, state)
    }
}

fn type_layer(txn: &RulesTxn, object: ObjectId) -> Result<TypeLayer<'_>, String> {
    // COR-20 rule 1: an id with no present object has no type layer.
    let live = txn.current(object)?;
    let global = txn.global_types()?;
    let entry = if live.present_on_battlefield() {
        global.entries.get(&object).map(Cow::Borrowed)
    } else if live.id == object && (global.zoned || attachments::bestowed(txn, live)) {
        off_battlefield_types(txn, live, None)?.map(Cow::Owned)
    } else {
        None
    };
    Ok(match entry {
        Some(Cow::Borrowed(e)) => TypeLayer {
            facts: Cow::Borrowed(&e.facts),
            rules_text_removed: e.removed,
            applied: e.applied.clone(),
        },
        Some(Cow::Owned(e)) => TypeLayer {
            facts: Cow::Owned(e.facts),
            rules_text_removed: e.removed,
            applied: e.applied,
        },
        None => TypeLayer {
            facts: txn.copiable_characteristics(live)?,
            rules_text_removed: false,
            applied: vec![],
        },
    })
}
fn keeps_rules_text(txn: &RulesTxn, source: ObjectId) -> Result<bool, String> {
    Ok(!txn
        .global_types()?
        .entries
        .get(&source)
        .is_some_and(|e| e.removed))
}
fn global_types(txn: &RulesTxn) -> Result<&GlobalTypes, String> {
    let cache = txn.state.rules.layer_cache();
    if let Some(types) = cache.get() {
        return Ok(types);
    }
    let types = std::sync::Arc::new(txn.compute_global_types()?);
    let _ = cache.set(types);
    Ok(cache.get().expect("layer cache was just set"))
}
fn compute_global_types(txn: &RulesTxn) -> Result<GlobalTypes, String> {
    let summary = txn.static_summary();
    if txn.state.rules.effects.is_empty()
        && txn.state.rules.emblems.is_empty()
        && !summary.unresolved
        && !summary.layer_type
        && !summary.bestowed
        && !summary.reconfigured
        && !summary.zoned_continuous
    {
        return Ok(GlobalTypes {
            entries: BTreeMap::new(),
            zoned: false,
        });
    }
    let mut effects: Vec<Eff<'_>> = vec![];
    for effect in &txn.state.rules.effects {
        if let ResolvedEffectKind::Continuous {
            targets, changes, ..
        } = &effect.kind
            && let changes = changes
                .iter()
                .filter_map(ResolvedChange::type_change)
                .collect::<Vec<_>>()
            && !changes.is_empty()
        {
            let targets: Vec<ObjectId> = targets
                .iter()
                .copied()
                .filter(|t| {
                    txn.current(*t)
                        .is_ok_and(|o| o.id == *t && o.present_on_battlefield())
                })
                .collect();
            effects.push(Eff {
                order: (effect.timestamp, 1, 0, effects.len()),
                changes: changes.into_iter().map(Cow::Borrowed).collect(),
                kind: EffKind::Resolved { targets },
            });
        }
    }
    // CR 114.4, 613.7a: independent command-zone effects participate in
    // the same timestamp and dependency order as other type changes.
    for (emblem, key, effect) in txn.emblem_statics()? {
        if let mtg_contracts::kir::StaticEffect::Continuous(mtg_contracts::kir::Lasting {
            hold: mtg_contracts::kir::Open { scope: affects, .. },
            changes,
        }) = effect
            && first_layer(changes) == Some(Layer::Type)
        {
            effects.push(Eff {
                order: (emblem.timestamp, 0, 0, effects.len()),
                changes: type_changes(changes),
                kind: EffKind::Emblem {
                    owner: emblem.owner,
                    key,
                    affects,
                },
            });
        }
    }
    if summary.bestowed {
        for card in txn.static_source_index() {
            let Some(aura) = (txn.state.rules.objects.get(card))
                .filter(|o| o.bestowed && o.present_on_battlefield())
            else {
                continue;
            };
            let since = aura.battlefield_entry_timestamp.unwrap_or(0);
            effects.push(Eff {
                order: (since, 0, 0, effects.len()),
                changes: vec![],
                kind: EffKind::Bestowed { object: aura.id },
            });
        }
    }
    // CR 702.151b, 613.7e: it starts as the Equipment is attached.
    if summary.reconfigured {
        for card in txn.static_source_index() {
            let Some(equipment) = (txn.state.rules.objects.get(card))
                .filter(|o| o.reconfigured && o.present_on_battlefield())
            else {
                continue;
            };
            effects.push(Eff {
                order: (
                    equipment.attachment_timestamp.unwrap_or(0),
                    0,
                    0,
                    effects.len(),
                ),
                changes: vec![Cow::Owned(Change::RemoveCardTypes {
                    kinds: vec![CardKind::Creature],
                })],
                kind: EffKind::Resolved {
                    targets: vec![equipment.id],
                },
            });
        }
    }
    let mut zoned = false;
    let mut defining = vec![];
    for (source, key, effect) in txn.indexed_battlefield_statics(None) {
        let StaticEffect::Continuous(lasting) = effect else {
            continue;
        };
        let zone = lasting.hold.scope.zone();
        if zone.is_some_and(|zone| !zone.is_battlefield()) {
            zoned = true;
            continue;
        }
        // A condition is read with the effect's recipients, in
        // `layer4_application`.
        if first_layer(&lasting.changes) != Some(Layer::Type) {
            continue;
        }
        let effect = static_effect(txn, source, key, lasting, effects.len());
        match lasting.defines() {
            true => defining.push(effect),
            false => effects.push(effect),
        }
    }
    let mut state = Layer4 {
        entries: BTreeMap::new(),
        off: None,
        proposed: None,
    };
    apply_layer4(txn, &defining, effects, &mut state)?;
    Ok(GlobalTypes {
        entries: state.entries,
        zoned,
    })
}

/// CR 601.3e, 601.2f: a proposed spell's layer 4: `printed` (its proposed
/// face's values) with the statics that reach spells, read as a spell its
/// caster controls (`object`, already under the caster).
fn proposal_types<'a>(
    txn: &RulesTxn,
    object: &Object,
    printed: &'a Characteristics,
) -> Result<Cow<'a, Characteristics>, String> {
    if !txn.global_types()?.zoned && !attachments::bestowed(txn, object) {
        return Ok(Cow::Borrowed(printed));
    }
    let spell = Object {
        zone: Zone::Stack,
        ..object.clone()
    };
    Ok(match off_battlefield_types(txn, &spell, Some(printed))? {
        Some(entry) => Cow::Owned(entry.facts),
        None => Cow::Borrowed(printed),
    })
}

/// CR 611.3a, 613.1d: the layer 4 of one object off the battlefield: its
/// copiable values (or `seed`, a proposal's) with the battlefield statics
/// whose zone reaches it, ordered as on the battlefield (CR 613.7-8). No
/// static functions off the battlefield, so this never feeds a battlefield
/// static. `None` when no static reaches it.
fn off_battlefield_types(
    txn: &RulesTxn,
    target: &Object,
    seed: Option<&Characteristics>,
) -> Result<Option<Entry>, String> {
    let mut effects: Vec<Eff<'_>> = vec![];
    for (source, key, effect) in txn.indexed_battlefield_statics(None) {
        let StaticEffect::Continuous(lasting) = effect else {
            continue;
        };
        let zone = lasting.hold.scope.zone();
        if first_layer(&lasting.changes) == Some(Layer::Type)
            && zone.is_some_and(|zone| zone_reaches(zone, target))
        {
            effects.push(static_effect(txn, source, key, lasting, effects.len()));
        }
    }
    // It became an Aura as it became a spell, after every permanent.
    if attachments::bestowed(txn, target) {
        effects.push(Eff {
            order: (u64::MAX, 0, 0, effects.len()),
            changes: vec![],
            kind: EffKind::Bestowed { object: target.id },
        });
    }
    if effects.is_empty() {
        return Ok(None);
    }
    let mut state = Layer4 {
        entries: seed
            .map(|facts| {
                (
                    target.id,
                    Entry {
                        facts: facts.clone(),
                        removed: false,
                        applied: vec![],
                    },
                )
            })
            .into_iter()
            .collect(),
        off: Some(target.clone()),
        proposed: seed,
    };
    apply_layer4(txn, &[], effects, &mut state)?;
    Ok(state.entries.remove(&target.id))
}
/// The values `object` has before layer 4: a proposed spell's are its own.
fn layer4_printed<'s>(
    txn: &'s RulesTxn,
    state: &Layer4<'s>,
    object: ObjectId,
) -> Result<Cow<'s, Characteristics>, String> {
    match state.proposed {
        Some(printed) => Ok(Cow::Borrowed(printed)),
        // CR 707.9b: the copiable values, copy exceptions applied.
        None => (txn.copiable_values(CopiableView::Live(object))?).characteristics(),
    }
}
fn layer4_facts<'s>(
    txn: &'s RulesTxn,
    state: &'s Layer4<'_>,
    target: ObjectId,
) -> Result<Cow<'s, Characteristics>, String> {
    Ok(match state.entries.get(&target) {
        Some(e) => Cow::Borrowed(&e.facts),
        // CR 707.9b: the copiable values, copy exceptions applied.
        None => txn
            .copiable_values(CopiableView::Live(target))?
            .characteristics()?,
    })
}
fn layer4_application(
    txn: &RulesTxn,
    effect: &Eff<'_>,
    state: &Layer4<'_>,
) -> Result<Application, String> {
    let facts = |target: ObjectId| txn.layer4_facts(state, target);
    let at = effects::ReadAt::InLayer4(state);
    let told = |target| txn.facts_at(at, target, mtg_contracts::kir::Needs::default(), None);
    let recipients = match &effect.kind {
        // CR 611.2c: fixed as the effect began.
        EffKind::Resolved { targets } => targets.clone(),
        EffKind::Bestowed { object } => vec![*object],
        // CR 114.4, 613.8: the checked scope is re-read with the other
        // layer-4 effects, with the emblem's owner as "you" (CR 109.5).
        EffKind::Emblem {
            owner,
            affects: Scope::Matching { filter, zone, .. },
            ..
        } => in_zone(txn, state, zone, |target| {
            txn.static_predicate(filter, effects::Holder::resolved(*owner), &told(target)?)
        })?,
        EffKind::Emblem { .. } => return Err("emblem static outside its admitted form".into()),
        EffKind::Static { source, .. }
            if state.entries.get(&source.id).is_some_and(|e| e.removed) =>
        {
            return Ok(vec![]);
        }
        EffKind::Static {
            source, condition, ..
        } if let Some(condition) = condition
            && !txn.evaluate_condition(&Binder::holding(source, at), condition)? =>
        {
            return Ok(vec![]);
        }
        EffKind::Static {
            source, affects, ..
        } => match affects {
            Scope::Source => vec![source.id],
            // CR 301.5f, 303.4m: "enchanted creature" is whatever the source
            // is attached to, so the noun is no test and nothing it reads
            // makes the effect wait (CR 613.8a).
            Scope::Matching { .. } if let Some(rest) = affects.attachment() => source
                .attached_to
                .and_then(AttachmentHost::object)
                .and_then(|t| txn.current(t).ok())
                .filter(|t| t.present_on_battlefield())
                .map(|target| {
                    let matches = txn.attachment_matches(rest, source, &told(target)?)?;
                    Ok::<_, String>(matches.then_some(target.id))
                })
                .transpose()?
                .flatten()
                .into_iter()
                .collect(),
            Scope::Matching { zone, .. } => in_zone(txn, state, zone, |target| {
                txn.static_matches(affects, source, &told(target)?)
            })?,
        },
    };
    let mut out = vec![];
    for object in recipients {
        let printed = &*layer4_printed(txn, state, object)?;
        let mut now = facts(object)?.into_owned();
        let effective = (effect.changes.iter())
            .map(|change| {
                let takes = change_takes_effect(change, &now);
                apply_type_change(&mut now, change, printed, &mut false);
                takes
            })
            .collect();
        out.push((object, effective));
    }
    Ok(out)
}

/// The objects `zone` reaches that `matches` takes, or the one object off
/// the battlefield whose layer 4 is read.
fn in_zone<'t>(
    txn: &'t RulesTxn,
    state: &'t Layer4<'_>,
    zone: &'t ZoneExpr,
    matches: impl Fn(&'t Object) -> Result<bool, String>,
) -> Result<Vec<ObjectId>, String> {
    let candidates: Box<dyn Iterator<Item = &'t Object> + 't> = match &state.off {
        Some(off) => Box::new(std::iter::once(off)),
        None => Box::new(txn.state.rules.objects.values()),
    };
    let mut out = vec![];
    for target in candidates.filter(|o| zone_reaches(zone, o)) {
        if matches(target)? {
            out.push(target.id);
        }
    }
    Ok(out)
}

fn apply_layer4_effect(
    txn: &RulesTxn,
    effect: &Eff<'_>,
    members: &[ObjectId],
    state: &mut Layer4<'_>,
) -> Result<(), String> {
    for object in members {
        let printed = &*layer4_printed(txn, state, *object)?;
        let entry = state.entries.entry(*object).or_insert_with(|| Entry {
            facts: printed.clone(),
            removed: false,
            applied: vec![],
        });
        for change in &effect.changes {
            apply_type_change(&mut entry.facts, change, printed, &mut entry.removed);
        }
        match &effect.kind {
            EffKind::Resolved { .. } => {}
            EffKind::Bestowed { .. } => become_aura(&mut entry.facts, printed),
            EffKind::Emblem { key, .. } | EffKind::Static { key, .. } => entry.applied.push(*key),
        }
    }
    Ok(())
}
