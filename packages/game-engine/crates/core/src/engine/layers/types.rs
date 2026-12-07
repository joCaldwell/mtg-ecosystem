//! Layer 4: type, subtype and supertype changes, ordered by dependency
//! (CR 205.1a, 305.6-7, 613.1d, 613.6-613.8).
//!
//! Layer 4 is resolved per object: resolved animations and self statics have
//! fixed recipients, while an Aura's noun and a global filter read card types
//! another layer-4 effect can change, so such an effect waits until every
//! effect that would change whether it applies has applied (CR 613.8a-c). An
//! effect exists while its source keeps the abilities its rules text
//! generates: a basic land type set on a land source removes them (CR 305.7),
//! except for the effect doing so (an effect never depends on itself).
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::super::ability_layers::{StaticKey, first_layer};
use super::super::condition::CondCtx;
use super::super::*;
use mtg_contracts::kir::{Change, Cond, Layer, Scope, SubtypeFamily, SubtypeOp};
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
    // CR 205.1a: subtypes stay only with a correlated remaining card type.
    let keeps = |facts: &Characteristics, s: &str| match mtg_contracts::kir::subtype_card_type(s) {
        None => true,
        Some(CardKind::Instant | CardKind::Sorcery) => {
            facts.has_type(CardKind::Instant) || facts.has_type(CardKind::Sorcery)
        }
        Some(kind) => facts.has_type(kind),
    };
    let subtypes = std::mem::take(&mut facts.subtypes);
    facts.subtypes = subtypes.into_iter().filter(|s| keeps(facts, s)).collect();
    if facts.has_type(CardKind::Creature) {
        // CR 208.1: a creature has power and toughness; a later 7b setter of
        // the same effect supplies them for a card printed without.
        if !had_creature {
            facts.power = Some(printed.power.clone().unwrap_or_default());
            facts.toughness = Some(printed.toughness.clone().unwrap_or_default());
        }
    } else {
        facts.all_creature_types = false;
        facts.power = None;
        facts.toughness = None;
    }
}

/// CR 611.2c, 613.1d: a resolved layer-4 change, as the static change of
/// the same shape. A resolved effect that makes a noncreature a creature
/// gives it its printed power and toughness when it has none; a 7b setter
/// of the same effect can replace them (CR 208.3, 613.4b).
pub(in crate::engine) fn resolved_type_change(change: &ResolvedChange) -> Option<Change> {
    Some(match change {
        ResolvedChange::AddTypes { kinds } => Change::AddTypes {
            kinds: kinds.clone(),
        },
        ResolvedChange::Subtypes {
            op,
            family,
            subtypes,
        } => Change::Subtypes {
            op: *op,
            family: *family,
            subtypes: subtypes.clone(),
        },
        ResolvedChange::AllCreatureTypes => Change::AllCreatureTypes,
        _ => return None,
    })
}

pub(in crate::engine) fn apply_resolved_type_change(
    facts: &mut Characteristics,
    change: &Change,
    printed: &Characteristics,
    rules_text_removed: &mut bool,
) {
    // CR 208.3, 301.7b: a permanent that becomes a creature has its printed power and toughness.
    let had_creature = facts.has_type(CardKind::Creature);
    apply_type_change(facts, change, printed, rules_text_removed);
    if !had_creature && facts.has_type(CardKind::Creature) && facts.power.is_none() {
        facts.power = printed.power.clone();
        facts.toughness = printed.toughness.clone();
    }
}

/// One layer-4 change in the order the effect lists them (CR 613.6).
pub(in crate::engine) fn apply_type_change(
    facts: &mut Characteristics,
    change: &Change,
    printed: &Characteristics,
    rules_text_removed: &mut bool,
) {
    match change {
        Change::AddTypes { kinds } => {
            for kind in kinds {
                if !facts.has_type(*kind) {
                    facts.additional_types.push(*kind);
                    facts.additional_types.sort_unstable();
                }
            }
        }
        // CR 205.3d: only a creature can gain a creature type.
        Change::Subtypes {
            op: SubtypeOp::Add,
            family: SubtypeFamily::Creature,
            subtypes,
        } if facts.has_type(CardKind::Creature) => {
            for subtype in subtypes {
                if !facts.subtypes.contains(subtype) {
                    facts.subtypes.push(subtype.clone());
                }
            }
        }
        // CR 205.1b, 205.3d, 305.6: a land gains land types in addition to
        // its others and keeps its abilities (unlike CR 305.7).
        Change::Subtypes {
            op: SubtypeOp::Add,
            family: SubtypeFamily::Land,
            subtypes,
        } if facts.has_type(CardKind::Land) => {
            for subtype in subtypes {
                if !facts.subtypes.contains(subtype) {
                    facts.subtypes.push(subtype.clone());
                }
            }
        }
        // CR 205.3d: a noncreature recipient keeps no creature types.
        Change::AllCreatureTypes if facts.has_type(CardKind::Creature) => {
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
        // CR 205.1a, 205.3d: only a creature can have a creature type.
        Change::Subtypes {
            op: SubtypeOp::Set,
            family: SubtypeFamily::Creature,
            subtypes,
        } if facts.has_type(CardKind::Creature) => {
            facts
                .subtypes
                .retain(|s| !mtg_contracts::kir::is_creature_subtype(s));
            facts.all_creature_types = false;
            facts.subtypes.extend(subtypes.iter().cloned());
        }
        Change::Subtypes {
            op: SubtypeOp::Set,
            family: SubtypeFamily::Land,
            subtypes,
        } if facts.has_type(CardKind::Land) => {
            facts
                .subtypes
                .retain(|s| !mtg_contracts::kir::is_land_subtype(s));
            facts.subtypes.extend(subtypes.iter().cloned());
            *rules_text_removed = true;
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
pub(in crate::engine) fn change_takes_effect(change: &Change, facts: &Characteristics) -> bool {
    match change {
        Change::Subtypes {
            family: SubtypeFamily::Creature,
            ..
        }
        | Change::AllCreatureTypes => facts.has_type(CardKind::Creature),
        Change::Subtypes {
            family: SubtypeFamily::Land,
            ..
        } => facts.has_type(CardKind::Land),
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
    kind: EffKind<'a>,
}

pub(in crate::engine) enum EffKind<'a> {
    Resolved {
        targets: Vec<ObjectId>,
        changes: Vec<Change>,
    },
    Static {
        key: StaticKey,
        source: &'a Object,
        affects: &'a Scope,
        changes: &'a [Change],
        condition: Option<&'a Cond>,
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
pub(in crate::engine) struct Layer4 {
    entries: BTreeMap<ObjectId, Entry>,
}

/// The layer-4 result of every battlefield object a layer-4 effect reached.
#[derive(Debug)]
pub(in crate::engine) struct GlobalTypes {
    entries: BTreeMap<ObjectId, Entry>,
    pub(in crate::engine) ambiguous: bool,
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

    #[inline]
    pub(in crate::engine) fn compute_global_types(&self) -> Result<GlobalTypes, String> {
        compute_global_types(self)
    }

    /// CR 613.7m: two ready statics with one timestamp and one APNAP rank
    /// (one controller's simultaneous objects) unless both orders give the
    /// same whole layer-4 state, including the recipients later layers use.
    #[inline]
    pub(in crate::engine) fn order_matters(
        &self,
        effects: &[Eff<'_>],
        a: usize,
        b: usize,
        apps: &[Application],
        state: &Layer4,
    ) -> Result<bool, String> {
        order_matters(self, effects, a, b, apps, state)
    }

    /// An object's characteristics in the in-progress layer-4 `state`: its
    /// copiable values until a layer-4 effect reaches it.
    #[inline]
    pub(in crate::engine) fn layer4_facts<'s>(
        &'s self,
        state: &'s Layer4,
        target: ObjectId,
    ) -> Result<&'s Characteristics, String> {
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
        state: &Layer4,
    ) -> Result<Application, String> {
        layer4_application(self, effect, state)
    }

    #[inline]
    pub(in crate::engine) fn apply_layer4_effect(
        &self,
        effect: &Eff<'_>,
        members: &[ObjectId],
        state: &mut Layer4,
    ) -> Result<(), String> {
        apply_layer4_effect(self, effect, members, state)
    }
}

fn type_layer(txn: &RulesTxn, object: ObjectId) -> Result<TypeLayer<'_>, String> {
    let live = txn.current(object).ok();
    let entry = if live.is_some_and(Object::present_on_battlefield) {
        txn.global_types()?.entries.get(&object)
    } else {
        None
    };
    Ok(match entry {
        Some(e) => TypeLayer {
            facts: Cow::Borrowed(&e.facts),
            rules_text_removed: e.removed,
            applied: e.applied.clone(),
        },
        None => TypeLayer {
            facts: match live {
                Some(live) => txn.copiable_characteristics(live)?,
                // No present object: the printed face the id names, with
                // both halves of a split card off the stack (CR 709.4). No
                // engine path asks this of an object that has left; the
                // COR-20 error flip settles this branch.
                None => txn
                    .face_definition(object.card, object.face)?
                    .card_characteristics(),
            },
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
    let mut effects: Vec<Eff<'_>> = vec![];
    for effect in &txn.state.rules.effects {
        if let ResolvedEffectKind::Continuous {
            targets, changes, ..
        } = &effect.kind
            && let changes = changes
                .iter()
                .filter_map(resolved_type_change)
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
                kind: EffKind::Resolved { targets, changes },
            });
        }
    }
    for (source, key, effect) in txn.indexed_battlefield_statics(None) {
        let StaticEffect::Continuous {
            affects,
            changes,
            condition,
        } = effect
        else {
            continue;
        };
        // A condition is read with the effect's recipients, in
        // `layer4_application`.
        if first_layer(changes) != Some(Layer::Type) {
            continue;
        }
        effects.push(Eff {
            order: (
                source.keyword_timestamp.unwrap_or(0),
                0,
                source.keyword_rank,
                effects.len(),
            ),
            kind: EffKind::Static {
                key,
                source,
                affects,
                changes,
                condition: condition.as_ref(),
            },
        });
    }
    let mut state = Layer4 {
        entries: BTreeMap::new(),
    };
    effects.sort_by_key(|e| e.order);
    // CR 613.8a(c) never applies: no admitted layer-4 effect is a
    // characteristic-defining ability (changeling is a copiable value,
    // CR 604.3, 613.3), and `cda-types` rejects. An effect depends on
    // another when applying that one changes its existence, its
    // recipients or what it does to them.
    let ambiguous = super::apply_in_dependency_order(
        effects,
        &mut state,
        |e, s| txn.layer4_application(e, s),
        Vec::is_empty,
        |e, app, s| txn.apply_layer4_effect(e, &members(app), s),
        |effects, a, b, apps, s| txn.order_matters(effects, a, b, apps, s),
    )?;
    Ok(GlobalTypes {
        entries: state.entries,
        ambiguous,
    })
}
fn order_matters(
    txn: &RulesTxn,
    effects: &[Eff<'_>],
    a: usize,
    b: usize,
    apps: &[Application],
    state: &Layer4,
) -> Result<bool, String> {
    let (x, y) = (&effects[a], &effects[b]);
    let (EffKind::Static { key: kx, .. }, EffKind::Static { key: ky, .. }) = (&x.kind, &y.kind)
    else {
        return Ok(false);
    };
    if (x.order.0, x.order.1, x.order.2) != (y.order.0, y.order.1, y.order.2)
        || kx.source == ky.source
    {
        return Ok(false);
    }
    let run = |first: usize, second: usize| -> Result<Layer4, String> {
        let mut s = state.clone();
        txn.apply_layer4_effect(&effects[first], &members(&apps[first]), &mut s)?;
        let next = txn.layer4_application(&effects[second], &s)?;
        txn.apply_layer4_effect(&effects[second], &members(&next), &mut s)?;
        Ok(s)
    };
    let normal = |s: Layer4| {
        s.entries
            .into_iter()
            .map(|(o, mut e)| {
                e.applied.sort_by_key(|k| (k.source, k.index));
                (o, e.facts, e.removed, e.applied)
            })
            .collect::<Vec<_>>()
    };
    Ok(normal(run(a, b)?) != normal(run(b, a)?))
}
fn layer4_facts<'s>(
    txn: &'s RulesTxn,
    state: &'s Layer4,
    target: ObjectId,
) -> Result<&'s Characteristics, String> {
    Ok(match state.entries.get(&target) {
        Some(e) => &e.facts,
        None => &txn.copiable_definition(target)?.characteristics,
    })
}
fn layer4_application(
    txn: &RulesTxn,
    effect: &Eff<'_>,
    state: &Layer4,
) -> Result<Application, String> {
    let facts = |target: ObjectId| txn.layer4_facts(state, target);
    let (source, affects, changes, condition) = match &effect.kind {
        EffKind::Resolved { targets, .. } => {
            return Ok(targets.iter().map(|t| (*t, vec![])).collect());
        }
        EffKind::Static {
            source,
            affects,
            changes,
            condition,
            ..
        } => (*source, *affects, *changes, *condition),
    };
    if state.entries.get(&source.id).is_some_and(|e| e.removed) {
        return Ok(vec![]);
    }
    if let Some(condition) = condition
        && !txn.evaluate_condition(
            &CondCtx::Static {
                source,
                types: Some(state),
            },
            condition,
        )?
    {
        return Ok(vec![]);
    }
    let mut recipients = vec![];
    match affects {
        Scope::Source => recipients.push(source.id),
        // CR 301.5, 303.4: an attachment scope has at most one member, the
        // object the source is attached to.
        Scope::Matching { .. } if affects.attachment().is_some() => {
            if let Some(target) = source
                .attached_to
                .and_then(AttachmentHost::object)
                .and_then(|t| txn.current(t).ok())
                .filter(|t| t.present_on_battlefield())
                && txn.static_matches(
                    affects,
                    source,
                    target,
                    facts(target.id)?,
                    target.controller,
                )
            {
                recipients.push(target.id);
            }
        }
        Scope::Matching { .. } => {
            for target in txn
                .state
                .rules
                .objects
                .values()
                .filter(|o| o.present_on_battlefield())
            {
                if txn.static_matches(
                    affects,
                    source,
                    target,
                    facts(target.id)?,
                    target.controller,
                ) {
                    recipients.push(target.id);
                }
            }
        }
    }
    let mut out = vec![];
    for object in recipients {
        let printed = &txn.copiable_definition(object)?.characteristics;
        let mut now = facts(object)?.clone();
        let effective = changes
            .iter()
            .filter(|c| c.layer() == Layer::Type)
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
fn apply_layer4_effect(
    txn: &RulesTxn,
    effect: &Eff<'_>,
    members: &[ObjectId],
    state: &mut Layer4,
) -> Result<(), String> {
    for object in members {
        let printed = &txn.copiable_definition(*object)?.characteristics;
        let entry = state.entries.entry(*object).or_insert_with(|| Entry {
            facts: printed.clone(),
            removed: false,
            applied: vec![],
        });
        match &effect.kind {
            EffKind::Resolved { changes, .. } => {
                for change in changes {
                    apply_resolved_type_change(
                        &mut entry.facts,
                        change,
                        printed,
                        &mut entry.removed,
                    );
                }
            }
            EffKind::Static { key, changes, .. } => {
                for change in changes.iter().filter(|c| c.layer() == Layer::Type) {
                    apply_type_change(&mut entry.facts, change, printed, &mut entry.removed);
                }
                entry.applied.push(*key);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CR 613.8a: what a land- or creature-subtype setter does depends on
    /// the recipient's card types, so the scheduler compares it.
    #[test]
    fn subtype_setters_take_effect_only_on_matching_types() {
        let mut facts = Characteristics {
            kind: CardKind::Land,
            additional_types: vec![],
            subtypes: vec!["Forest".into()],
            all_creature_types: false,
            basic: false,
            legendary: false,
            snow: false,
            hybrid_mana: vec![],
            mana_cost: ManaCost {
                generic: Quantity::zero(),
                colored: vec![],
            },
            colors: vec![],
            color_identity: vec![],
            power: None,
            toughness: None,
            loyalty: None,
            front_face_mana_value: None,
        };
        let mountain = Change::Subtypes {
            op: SubtypeOp::Set,
            family: SubtypeFamily::Land,
            subtypes: vec!["Mountain".into()],
        };
        let elk = Change::Subtypes {
            op: SubtypeOp::Set,
            family: SubtypeFamily::Creature,
            subtypes: vec!["Elk".into()],
        };
        assert!(change_takes_effect(&mountain, &facts));
        assert!(!change_takes_effect(&elk, &facts));
        let printed = facts.clone();
        apply_type_change(
            &mut facts,
            &Change::SetCardTypes {
                kinds: vec![CardKind::Creature],
            },
            &printed,
            &mut false,
        );
        assert!(facts.subtypes.is_empty() && facts.power.is_some());
        assert!(!change_takes_effect(&mountain, &facts));
        assert!(change_takes_effect(&elk, &facts));
        assert!(!change_takes_effect(
            &Change::RemoveCardTypes {
                kinds: vec![CardKind::Land]
            },
            &facts
        ));
    }
}
