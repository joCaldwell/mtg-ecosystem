//! CR 613.2a, 731.2a, 702.140e: a merged permanent's copiable values, the
//! top component's characteristics with every component's abilities.
//!
//! Abilities keep the order their components joined, the permanent's own
//! first, so a later merge on either side moves no ability a record names.
//! Unlocking a Room's door does move the abilities merged with it (CR 709.5),
//! so a record names an ability by its component and its index there.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::{SourceClause, SourceLabels};
use std::sync::OnceLock;

/// Which component's values printed an ability (CR 607.1, 702.140e).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ComponentValues {
    Printed(ValuesKey),
    FaceDown(FaceDown),
}

/// A merged permanent's one derived definition, and for each ability in it
/// the component that printed it and its index there.
#[derive(Clone, Debug)]
pub(crate) struct MergedDefinition {
    pub(crate) definition: Definition,
    top: Option<ValuesKey>,
    /// CR 702.140e, 709.5: the permanent's own values, or those it is a copy
    /// of, if they are a Room's: it keeps both doors under any card, as the
    /// shared type line's abilities are the Room's.
    room: Option<ValuesKey>,
    triggered: Vec<(ComponentValues, u32)>,
    activated: Vec<(ComponentValues, u32)>,
    mana: Vec<(ComponentValues, u32)>,
    statics: Vec<(ComponentValues, u32)>,
}

/// The ability lists a saved record can index.
#[derive(Clone, Copy, Debug)]
pub(crate) enum AbilityList {
    Triggered,
    Activated,
    Mana,
    Statics,
}

impl MergedDefinition {
    /// CR 731.2a: the key of the values on top; none while face down.
    pub(super) fn top(&self) -> Option<ValuesKey> {
        self.top
    }

    /// CR 709.5: the key of the Room whose doors this permanent has.
    pub(super) fn room(&self) -> Option<ValuesKey> {
        self.room
    }

    /// The component values that printed ability `index` of `list`, and its
    /// index among them.
    pub(crate) fn origin(&self, list: AbilityList, index: u32) -> Option<(ComponentValues, u32)> {
        self.origins(list).get(index as usize).copied()
    }

    /// Whether a component whose values `key` names printed an ability here.
    fn has_values(&self, key: ValuesKey) -> bool {
        self.all_origins()
            .any(|values| values == ComponentValues::Printed(key))
    }

    fn origins(&self, list: AbilityList) -> &[(ComponentValues, u32)] {
        match list {
            AbilityList::Triggered => &self.triggered,
            AbilityList::Activated => &self.activated,
            AbilityList::Mana => &self.mana,
            AbilityList::Statics => &self.statics,
        }
    }

    /// One component's values, or values nothing merged with.
    fn component(definition: Definition, values: ComponentValues) -> Self {
        let own = |count: usize| (0..count as u32).map(|index| (values, index)).collect();
        Self {
            top: match values {
                ComponentValues::Printed(key) => Some(key),
                ComponentValues::FaceDown(_) => None,
            },
            // Only a battlefield Room's key has a lock state, and a mutating
            // card is never a Room (CR 702.140a).
            room: match values {
                ComponentValues::Printed(key) => key.lock.map(|_| key),
                ComponentValues::FaceDown(_) => None,
            },
            triggered: own(definition.triggered.len()),
            activated: own(definition.activated.len()),
            mana: own(definition.mana_abilities.len()),
            statics: own(definition.static_abilities.len()),
            definition: Definition {
                layout: FaceLayout::Single,
                back_face: None,
                fused: None,
                room: None,
                ..definition
            },
        }
    }

    fn all_origins(&self) -> impl Iterator<Item = ComponentValues> + '_ {
        [&self.triggered, &self.activated, &self.mana, &self.statics]
            .into_iter()
            .flatten()
            .map(|(values, _)| *values)
    }

    /// How many components here have `component`'s values.
    fn twins_of(&self, component: &Self) -> u8 {
        let Some(ComponentValues::Printed(new)) = component.all_origins().next() else {
            return 0;
        };
        let twins = self.all_origins().filter_map(|values| match values {
            ComponentValues::Printed(key) if (ValuesKey { twin: 0, ..key }) == new => {
                Some(key.twin + 1)
            }
            _ => None,
        });
        twins.max().unwrap_or(0)
    }

    fn set_twin(&mut self, twin: u8) {
        let lists = [
            &mut self.triggered,
            &mut self.activated,
            &mut self.mana,
            &mut self.statics,
        ];
        for (values, _) in lists.into_iter().flatten() {
            if let ComponentValues::Printed(key) = values {
                key.twin = twin;
            }
        }
    }

    /// CR 702.140e: `self` with `component` merged over or under it.
    fn with(mut self, mut component: Self, over: bool) -> Self {
        component.set_twin(self.twins_of(&component));
        let labels = labels(&self.definition, &component.definition);
        let mut added = component.definition;
        let base = &mut self.definition;
        let characteristics = merged_characteristics(
            if over { &added } else { base },
            if over { base } else { &added },
        );
        if over {
            self.top = component.top;
            base.oracle_id = std::mem::take(&mut added.oracle_id);
            base.name = std::mem::take(&mut added.name);
            base.provenance = added.provenance;
            base.spell = added.spell;
        }
        base.characteristics = characteristics;
        base.source_labels = labels;
        base.triggered.append(&mut added.triggered);
        base.activated.append(&mut added.activated);
        base.mana_abilities.append(&mut added.mana_abilities);
        base.static_abilities.append(&mut added.static_abilities);
        base.protection_qualities
            .append(&mut added.protection_qualities);
        base.capabilities.append(&mut added.capabilities);
        for keyword in added.keywords {
            if keyword.joins(&base.keywords) {
                base.keywords.push(keyword);
            }
        }
        base.face_down = base.face_down.take().or(added.face_down);
        self.triggered.extend(component.triggered);
        self.activated.extend(component.activated);
        self.mana.extend(component.mana);
        self.statics.extend(component.statics);
        self
    }

    /// CR 707.9b, 707.9d: a copy of merged values as its exceptions change
    /// them.
    fn change(&mut self, changes: &[CopyException]) {
        if changes.is_empty() {
            return;
        }
        let kept = (self.definition.static_abilities.iter())
            .map(|ability| !changes.iter().any(|c| c.replaces(&ability.effect)));
        let mut kept = kept.collect::<Vec<_>>().into_iter();
        self.statics.retain(|_| kept.next().unwrap_or(true));
        change_face(&mut self.definition, changes);
    }
}

/// CR 731.2a: the top component's characteristics. A characteristic-defining
/// ability of the other component read as its card was compiled still applies
/// (CR 702.140e, 604.3): changeling (CR 702.73a) and devoid (CR 702.114a).
fn merged_characteristics(top: &Definition, other: &Definition) -> Characteristics {
    let mut merged = top.characteristics.clone();
    let below = &other.characteristics;
    merged.all_creature_types |= below.all_creature_types;
    if below.colors.is_empty()
        && (!below.hybrid_mana.is_empty()
            || below
                .mana_cost
                .colored
                .iter()
                .any(|color| *color != Color::C))
    {
        merged.colors.clear();
    }
    merged
}

/// The printed text of both components, `added` after `base`; none when a
/// component with abilities has none.
fn labels(base: &Definition, added: &Definition) -> Option<SourceLabels> {
    let own = |definition: &Definition| match &definition.source_labels {
        Some(labels) => Some(labels.clone()),
        None => (definition.triggered.is_empty()
            && definition.activated.is_empty()
            && definition.mana_abilities.is_empty()
            && definition.static_abilities.is_empty())
        .then(|| SourceLabels {
            text: String::new(),
            blocks: vec![],
            activated: vec![],
            triggered: vec![],
            mana: vec![],
            statics: vec![],
            clauses: vec![],
        }),
    };
    let (mut merged, added_labels) = (own(base)?, own(added)?);
    let blocks = merged.blocks.len() as u32;
    let statics = base.static_abilities.len() as u32;
    if !merged.text.is_empty() && !added_labels.text.is_empty() {
        merged.text.push('\n');
    }
    merged.text.push_str(&added_labels.text);
    merged.blocks.extend(added_labels.blocks);
    for (into, from) in [
        (&mut merged.activated, added_labels.activated),
        (&mut merged.triggered, added_labels.triggered),
        (&mut merged.mana, added_labels.mana),
        (&mut merged.statics, added_labels.statics),
    ] {
        into.extend(from.into_iter().map(|block| block + blocks));
    }
    // A grant step belongs to a resolving program, read from its own card.
    let shifted = added_labels.clauses.into_iter().filter_map(|clause| {
        Some(SourceClause {
            at: match clause.at {
                ClauseAt::Followup { block } => ClauseAt::Followup {
                    block: block + blocks,
                },
                ClauseAt::Static {
                    static_ability,
                    change,
                } => ClauseAt::Static {
                    static_ability: static_ability + statics,
                    change,
                },
                ClauseAt::Step { .. } => return None,
            },
            ..clause
        })
    });
    merged.clauses.extend(shifted);
    merged.clauses.sort_by_key(|clause| clause.at);
    Some(merged)
}

pub(super) fn frozen_copy(
    txn: &RulesTxn,
    view: CopiableView<'_>,
    copy: &CopiedValues,
) -> Result<CopiedValues, String> {
    let (card, face) = match view {
        CopiableView::Live(id) => (id.card, txn.current(id)?.face()),
        CopiableView::Fact {
            source, transforms, ..
        } => (source.card, face_after(source.face, transforms)),
        _ => return Err("a spell has no copy effect".into()),
    };
    // CR 709.5b-c: which doors of a Room are open is not copied.
    Ok(copy.frozen(ValuesKey::printed(card, face)))
}

/// Every merged definition this state has read, each built once. A token's
/// definition never changes within a state, so an entry never goes stale.
#[derive(Clone, Default)]
pub(in crate::engine) struct MergedPool(OnceLock<Box<PoolEntry>>);

#[derive(Clone)]
struct PoolEntry {
    own: ValuesKey,
    lock: Option<rooms::LockState>,
    values: CopiedValues,
    merged: Arc<MergedDefinition>,
    next: MergedPool,
}

impl PartialEq for MergedPool {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for MergedPool {}
impl std::fmt::Debug for MergedPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MergedPool")
    }
}

/// The merged definition of `values`, whose permanent's own values are `own`
/// and whose unlocked doors are `lock`.
pub(super) fn definition<'txn>(
    txn: &'txn RulesTxn,
    own: ValuesKey,
    lock: Option<rooms::LockState>,
    values: &CopiedValues,
) -> Result<&'txn MergedDefinition, String> {
    let mut slot = txn.state.rules.merged_pool();
    let mut built = None;
    loop {
        let entry = match slot.0.get() {
            Some(entry) => entry,
            None => {
                let merged = match built.take() {
                    Some(merged) => merged,
                    None => Arc::new(build(txn, own, lock, Some(values))?),
                };
                built = Some(Arc::clone(&merged));
                slot.0.get_or_init(|| {
                    Box::new(PoolEntry {
                        own,
                        lock,
                        values: values.clone(),
                        merged,
                        next: MergedPool::default(),
                    })
                })
            }
        };
        if entry.own == own && entry.lock == lock && entry.values == *values {
            return Ok(&entry.merged);
        }
        slot = &entry.next;
    }
}

fn build(
    txn: &RulesTxn,
    own: ValuesKey,
    lock: Option<rooms::LockState>,
    values: Option<&CopiedValues>,
) -> Result<MergedDefinition, String> {
    let printed = |key: ValuesKey| -> Result<_, String> {
        Ok(MergedDefinition::component(
            txn.face_definition(key)?.clone(),
            ComponentValues::Printed(key),
        ))
    };
    let face_down = |origin: FaceDown| -> Result<_, String> {
        Ok(MergedDefinition::component(
            origin.definition(txn)?.clone(),
            ComponentValues::FaceDown(origin),
        ))
    };
    let mut built = match values {
        None => return printed(own),
        Some(CopiedValues::Card { key, .. }) => {
            // CR 709.5b: a copy of a Room has its own doors' values.
            let mut built = printed(ValuesKey::own(txn, key.card, key.face, lock)?)?;
            // CR 202.3b, 712.6d: as `CopiableValues::mana_value_override`.
            let value = &mut built.definition.characteristics.front_face_mana_value;
            if value.is_some() {
                *value = Some(Quantity::zero());
            }
            built
        }
        Some(CopiedValues::FaceDown { origin, .. }) => face_down(*origin)?,
        Some(CopiedValues::Merged {
            host,
            covered,
            component,
            over,
            ..
        }) => match covered {
            Some(origin) => {
                let host = CopiedValues::while_face_down(host.as_deref(), *origin);
                build(txn, own, lock, Some(&host))?
            }
            None => build(txn, own, lock, host.as_deref())?,
        }
        .with(printed(*component)?, *over),
    };
    built.change(values.map_or(&[], CopiedValues::changes));
    Ok(built)
}

/// A merged permanent's cards, topmost first, and the copy it entered as.
type Components<'a> = (
    std::collections::VecDeque<(CardId, CardFace)>,
    Option<&'a CopiedValues>,
);

impl CopiedValues {
    /// CR 613.2a, 731.2a: the values of a permanent that had `copy` (its own
    /// while `None`) and `gained` just before `component` merged with it.
    pub(in crate::engine) fn merged(
        copy: Option<Self>,
        gained: Vec<AbilityKey>,
        covered: Option<FaceDown>,
        component: ValuesKey,
        over: bool,
        timestamp: u64,
    ) -> Self {
        Self::Merged {
            host: copy.map(Box::new),
            covered,
            component,
            down: false,
            over,
            timestamp,
            gained,
            changes: vec![],
        }
    }

    /// CR 702.140e, 708.2: the values `host` gives a permanent that is face
    /// down as `origin`: its own are the face-down ones, and each card merged
    /// under it face up keeps its abilities. Only the first card over it
    /// covers it, and turning it face down again clears that, so no merge in
    /// `host` has `covered` set.
    fn while_face_down(host: Option<&Self>, origin: FaceDown) -> Self {
        match host {
            // A component that is face down too has no abilities.
            Some(Self::Merged {
                host, down: true, ..
            }) => Self::while_face_down(host.as_deref(), origin),
            Some(Self::Merged {
                host,
                component,
                over,
                timestamp,
                ..
            }) => Self::Merged {
                host: Some(Box::new(Self::while_face_down(host.as_deref(), origin))),
                covered: None,
                component: *component,
                down: false,
                over: *over,
                timestamp: *timestamp,
                gained: vec![],
                changes: vec![],
            },
            _ => Self::FaceDown {
                origin,
                gained: vec![],
                changes: vec![],
            },
        }
    }

    /// CR 613.2a, 613.7: these values with a copy effect of `timestamp`
    /// applied: under every later merge, in place of everything earlier.
    /// Under a card that covered a face-down one, that one's face-down
    /// values take the effect's place (CR 708.10).
    pub(in crate::engine) fn under_effect(
        copy: Option<&Self>,
        effect: &Self,
        timestamp: u64,
    ) -> Self {
        match copy {
            Some(Self::Merged {
                host,
                covered,
                component,
                down,
                over,
                timestamp: at,
                changes,
                ..
            }) if *at > timestamp => {
                let face_down = covered.map(|origin| Self::while_face_down(None, origin));
                let effect = face_down.as_ref().unwrap_or(effect);
                let host = Self::under_effect(host.as_deref(), effect, timestamp);
                Self::Merged {
                    gained: match covered {
                        Some(_) => vec![],
                        None => host.gained().to_vec(),
                    },
                    host: Some(Box::new(host)),
                    covered: *covered,
                    component: *component,
                    down: *down,
                    over: *over,
                    timestamp: *at,
                    changes: changes.clone(),
                }
            }
            _ => effect.clone(),
        }
    }

    /// CR 514.2, 611.2a: these values, `merges` deep, once the entry copy
    /// beneath the merges ends and `then` covers it.
    pub(in crate::engine) fn rebased(
        copy: Option<Self>,
        merges: usize,
        then: Option<Self>,
    ) -> Option<Self> {
        match copy {
            Some(Self::Merged {
                host,
                covered,
                component,
                down,
                over,
                timestamp,
                changes,
                ..
            }) if merges > 0 => {
                let host = Self::rebased(host.map(|host| *host), merges - 1, then);
                Some(Self::Merged {
                    gained: match (&host, covered) {
                        (Some(host), None) => host.gained().to_vec(),
                        _ => vec![],
                    },
                    host: host.map(Box::new),
                    covered,
                    component,
                    down,
                    over,
                    timestamp,
                    changes,
                })
            }
            _ => then,
        }
    }

    /// CR 731.2: the cards of a permanent of `host` with `copy` after
    /// `merges` merges, topmost first, and the copy it entered as; none when
    /// `copy` records another number of merges.
    pub(in crate::engine) fn components(
        copy: Option<&Self>,
        host: (CardId, CardFace),
        merges: usize,
    ) -> Option<Components<'_>> {
        let Some(merges) = merges.checked_sub(1) else {
            return Some(([host].into(), copy));
        };
        let Some(Self::Merged {
            host: below,
            component,
            over,
            ..
        }) = copy
        else {
            return None;
        };
        let (mut cards, entered) = Self::components(below.as_deref(), host, merges)?;
        let component = (component.card(), component.face());
        if *over {
            cards.push_front(component);
        } else {
            cards.push_back(component);
        }
        Some((cards, entered))
    }

    /// CR 707.2: these values apart from the permanent whose own values
    /// (`own`) they may build on, for a copy that outlives it.
    fn frozen(&self, own: ValuesKey) -> Self {
        let Self::Merged {
            host,
            covered,
            component,
            down,
            over,
            timestamp,
            gained,
            changes,
        } = self
        else {
            return self.clone();
        };
        let host = match (covered, host) {
            (Some(origin), host) => Self::while_face_down(host.as_deref(), *origin),
            (None, Some(host)) => host.frozen(own),
            (None, None) => Self::Card {
                key: own,
                gained: vec![],
                changes: vec![],
            },
        };
        Self::Merged {
            host: Some(Box::new(host)),
            covered: None,
            component: *component,
            down: *down,
            over: *over,
            timestamp: *timestamp,
            gained: gained.clone(),
            changes: changes.clone(),
        }
    }
}

impl CopiableValues<'_, '_> {
    /// CR 113.7a, 702.140e: whether these values have abilities of `key`'s:
    /// their own, or a merged permanent's component's.
    pub(crate) fn has_values(&self, key: ValuesKey) -> bool {
        match self.merged {
            Some(merged) => merged.has_values(key),
            None => self.key == Some(key),
        }
    }

    /// CR 113.7a, 702.140e: the values that printed ability `index` of
    /// `list`, and its index there; a merged permanent's are its component's.
    pub(crate) fn origin(&self, list: AbilityList, index: u32) -> Result<(ValuesKey, u32), String> {
        match self.component(list, index)? {
            (ComponentValues::Printed(key), index) => Ok((key, index)),
            (ComponentValues::FaceDown(_), _) => {
                Err("face-down characteristics have no values key".into())
            }
        }
    }

    /// The component values that print ability `index` of `list`, face-down
    /// ones included, and its index there. Values nothing merged with are
    /// their own only component, and need a key.
    pub(crate) fn component(
        &self,
        list: AbilityList,
        index: u32,
    ) -> Result<(ComponentValues, u32), String> {
        match self.merged {
            None => Ok((ComponentValues::Printed(self.key()?), index)),
            Some(merged) => merged
                .origin(list, index)
                .ok_or_else(|| "merged permanent has no such ability".into()),
        }
    }
}
