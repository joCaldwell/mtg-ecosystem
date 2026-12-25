//! Per-viewer knowledge, object handle maps and rolling history digest.
use super::*;

fn is_zero(value: &u64) -> bool {
    *value == 0
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenDecklist {
    pub player: PlayerId,
    pub definitions: BTreeMap<String, u32>,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchContext {
    pub context_version: u32,
    pub observation: Observation,
    pub permitted_history: PermittedHistory,
    pub open_decklists: Vec<OpenDecklist>,
    pub catalog_digest: String,
    pub profile_id: String,
    pub sampling_seed: String,
}

// Only the forward map is authoritative. The reverse index preserves the old
// first-in-order lookup even for duplicate IDs in an untrusted snapshot; replay
// still proves whether that snapshot is reachable. Every mutation invalidates
// the derived index, and clones may share it while their maps remain unchanged.
// Staged forks and per-viewer publication copies share the forward map until
// one of them mints or retires a handle; the wire form is the map itself.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObjectHandles {
    #[serde(with = "shared_entries")]
    pub entries: Arc<BTreeMap<HandleId<b'o'>, ObjectId>>,
    #[serde(skip)]
    pub reverse: Arc<std::sync::OnceLock<BTreeMap<ObjectId, HandleId<b'o'>>>>,
    #[serde(skip)]
    canonical: Arc<std::sync::OnceLock<Result<Box<[u8]>, String>>>,
}
mod shared_entries {
    use super::*;
    pub(in crate::engine) fn serialize<S: serde::Serializer>(
        value: &Arc<BTreeMap<HandleId<b'o'>, ObjectId>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_ref().serialize(serializer)
    }
    pub(in crate::engine) fn deserialize<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Arc<BTreeMap<HandleId<b'o'>, ObjectId>>, D::Error> {
        BTreeMap::deserialize(deserializer).map(Arc::new)
    }
}
impl PartialEq for ObjectHandles {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries
    }
}
impl Eq for ObjectHandles {}
impl ObjectHandles {
    pub fn handle_for(&self, object: ObjectId) -> Option<&HandleId<b'o'>> {
        self.reverse
            .get_or_init(|| {
                let mut reverse = BTreeMap::new();
                for (handle, object) in self.entries.iter() {
                    reverse.entry(*object).or_insert_with(|| handle.clone());
                }
                reverse
            })
            .get(&object)
    }
    pub(super) fn get(&self, handle: &str) -> Option<&ObjectId> {
        self.entries.get(&HandleId::parse(handle))
    }
    pub fn insert(&mut self, handle: HandleId<b'o'>, object: ObjectId) {
        // An unchanged row leaves the shared map and its index alone.
        if self.entries.get(&handle) == Some(&object) {
            return;
        }
        let prev = Arc::make_mut(&mut self.entries).insert(handle.clone(), object);
        self.canonical = Arc::default();
        if prev.is_none() {
            if let Some(reverse) =
                Arc::get_mut(&mut self.reverse).and_then(std::sync::OnceLock::get_mut)
            {
                reverse
                    .entry(object)
                    .and_modify(|existing| {
                        if handle < *existing {
                            *existing = handle.clone();
                        }
                    })
                    .or_insert(handle);
                return;
            }
            if let Some(existing) = self.reverse.get() {
                let mut reverse = existing.clone();
                reverse
                    .entry(object)
                    .and_modify(|cur| {
                        if handle < *cur {
                            *cur = handle.clone();
                        }
                    })
                    .or_insert(handle);
                let lock = std::sync::OnceLock::new();
                let _ = lock.set(reverse);
                self.reverse = Arc::new(lock);
                return;
            }
        }
        self.reverse = Arc::default();
    }
    pub fn is_bijective(&self) -> bool {
        let reverse = self.reverse.get_or_init(|| {
            let mut reverse = BTreeMap::new();
            for (handle, object) in self.entries.iter() {
                reverse.entry(*object).or_insert_with(|| handle.clone());
            }
            reverse
        });
        reverse.len() == self.entries.len()
    }
    pub fn remove_object(&mut self, object: ObjectId) -> bool {
        let Some(handle) = self.handle_for(object).cloned() else {
            return false;
        };
        if !self.is_bijective() {
            self.retain_objects_with(|id| id != object);
            return true;
        }
        Arc::make_mut(&mut self.entries).remove(&handle);
        self.canonical = Arc::default();
        if let Some(reverse) =
            Arc::get_mut(&mut self.reverse).and_then(std::sync::OnceLock::get_mut)
        {
            reverse.remove(&object);
        } else if let Some(existing) = self.reverse.get() {
            let mut reverse = existing.clone();
            reverse.remove(&object);
            let lock = std::sync::OnceLock::new();
            let _ = lock.set(reverse);
            self.reverse = Arc::new(lock);
        }
        true
    }
    #[cfg(feature = "testkit")]
    pub fn retain_objects(&mut self, current: &BTreeSet<ObjectId>) {
        self.retain_objects_with(|object| current.contains(&object));
    }
    pub fn retain_objects_with(&mut self, mut keep: impl FnMut(ObjectId) -> bool) {
        // Unshare only when a row actually leaves.
        if self.entries.values().all(|&object| keep(object)) {
            return;
        }
        Arc::make_mut(&mut self.entries).retain(|_, &mut object| keep(object));
        self.reverse = Arc::default();
        self.canonical = Arc::default();
    }
    pub(in crate::engine) fn write_canonical(
        &self,
        writer: &mut dyn std::io::Write,
    ) -> Result<(), String> {
        let bytes = self
            .canonical
            .get_or_init(|| {
                canonical(self.entries.as_ref()).map(|s| s.into_bytes().into_boxed_slice())
            })
            .as_deref()
            .map_err(Clone::clone)?;
        writer.write_all(bytes).map_err(|e| e.to_string())
    }
}

/// Infrequently written viewer handle tables and hand/library memory kept
/// behind one `Shared` allocation so hot priority-pass updates to `last_view`
/// and `decision_key` bump a single `Arc`.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize)]
pub struct KnowledgeCold {
    /// CR 701.23e: the minimum number of publicly revealed copies of each
    /// Oracle identity known to be in each owner's hand.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub revealed_hand: BTreeMap<PlayerId, BTreeMap<String, u32>>,
    /// CR 701.20e, 402.3: the minimum number of copies of each Oracle
    /// identity this seat alone looked at in another owner's hand.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub looked_hand: BTreeMap<PlayerId, BTreeMap<String, u32>>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub public_tucked_cards: BTreeSet<ObjectId>,
    /// CR 701.20e, 701.23a: library cards this seat alone looked at, or put
    /// on top of its own library unrevealed, known in place until their order
    /// may have changed.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub looked_library: BTreeSet<ObjectId>,
    /// CR 708.9: face-down cards revealed as their owner left the game.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revealed_face_down: Vec<RevealedFaceDown>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_knowledge: Shared<Vec<OwnKnowledgeAction>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::engine) effect_handles: Vec<(EffectKey, HandleId<b'e'>)>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(in crate::engine) next_effect_handle: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::engine) damage_handles: Vec<((DamageTransactionId, DamageId), DamageHandle)>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(in crate::engine) next_damage_handle: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) trigger_handles: BTreeMap<TriggerId, TriggerHandle>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(super) next_trigger_handle: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) ability_handles: BTreeMap<StackId, HandleId<b's'>>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(super) next_ability_handle: u64,
    pub handles: ObjectHandles,
    pub(super) next_handle: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize)]
pub struct Knowledge {
    #[serde(flatten)]
    pub(in crate::engine) cold: Shared<KnowledgeCold>,
    pub(super) decision_key: Option<(u64, u8)>,
    pub(in crate::engine) decision_token: Option<DecisionToken>,
    pub(super) next_decision: u64,
    /// Number of distinct permitted views published to this viewer so far.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub history_len: u64,
    /// Most recently published permitted view for this viewer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_view: Option<StoredPermittedView>,
}
impl std::ops::Deref for Knowledge {
    type Target = KnowledgeCold;
    #[inline]
    fn deref(&self) -> &KnowledgeCold {
        &self.cold
    }
}
impl std::ops::DerefMut for Knowledge {
    #[inline]
    fn deref_mut(&mut self) -> &mut KnowledgeCold {
        &mut self.cold
    }
}
impl<'de> Deserialize<'de> for Knowledge {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[mtg_de::via_value]
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct FlatKnowledge {
            #[serde(default)]
            revealed_hand: BTreeMap<PlayerId, BTreeMap<String, u32>>,
            #[serde(default)]
            looked_hand: BTreeMap<PlayerId, BTreeMap<String, u32>>,
            #[serde(default)]
            public_tucked_cards: BTreeSet<ObjectId>,
            #[serde(default)]
            looked_library: BTreeSet<ObjectId>,
            #[serde(default)]
            revealed_face_down: Vec<RevealedFaceDown>,
            #[serde(default)]
            own_knowledge: Shared<Vec<OwnKnowledgeAction>>,
            #[serde(default)]
            namespace: Option<String>,
            #[serde(default)]
            effect_handles: Vec<(EffectKey, HandleId<b'e'>)>,
            #[serde(default)]
            next_effect_handle: u64,
            #[serde(default)]
            damage_handles: Vec<((DamageTransactionId, DamageId), DamageHandle)>,
            #[serde(default)]
            next_damage_handle: u64,
            #[serde(default)]
            trigger_handles: BTreeMap<TriggerId, TriggerHandle>,
            #[serde(default)]
            next_trigger_handle: u64,
            #[serde(default)]
            ability_handles: BTreeMap<StackId, HandleId<b's'>>,
            #[serde(default)]
            next_ability_handle: u64,
            handles: ObjectHandles,
            next_handle: u64,
            decision_key: Option<(u64, u8)>,
            decision_token: Option<DecisionToken>,
            next_decision: u64,
            #[serde(default)]
            history_len: u64,
            #[serde(default)]
            last_view: Option<StoredPermittedView>,
        }
        let flat = FlatKnowledge::deserialize(deserializer)?;
        Ok(Self {
            cold: Shared::new(KnowledgeCold {
                revealed_hand: flat.revealed_hand,
                looked_hand: flat.looked_hand,
                public_tucked_cards: flat.public_tucked_cards,
                looked_library: flat.looked_library,
                revealed_face_down: flat.revealed_face_down,
                own_knowledge: flat.own_knowledge,
                namespace: flat.namespace,
                effect_handles: flat.effect_handles,
                next_effect_handle: flat.next_effect_handle,
                damage_handles: flat.damage_handles,
                next_damage_handle: flat.next_damage_handle,
                trigger_handles: flat.trigger_handles,
                next_trigger_handle: flat.next_trigger_handle,
                ability_handles: flat.ability_handles,
                next_ability_handle: flat.next_ability_handle,
                handles: flat.handles,
                next_handle: flat.next_handle,
            }),
            decision_key: flat.decision_key,
            decision_token: flat.decision_token,
            next_decision: flat.next_decision,
            history_len: flat.history_len,
            last_view: flat.last_view,
        })
    }
}
struct StackHashWriter<'a> {
    sink: &'a mut Sha256Sink,
    buf: [u8; 4096],
    len: usize,
}
impl std::io::Write for StackHashWriter<'_> {
    #[inline]
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if self.len + data.len() > self.buf.len() {
            if self.len > 0 {
                self.sink.update(&self.buf[..self.len]);
                self.len = 0;
            }
            if data.len() >= self.buf.len() {
                self.sink.update(data);
                return Ok(data.len());
            }
        }
        self.buf[self.len..self.len + data.len()].copy_from_slice(data);
        self.len += data.len();
        Ok(data.len())
    }
    #[inline]
    fn flush(&mut self) -> std::io::Result<()> {
        if self.len > 0 {
            self.sink.update(&self.buf[..self.len]);
            self.len = 0;
        }
        Ok(())
    }
}

/// Advance a viewer's rolling view-history commitment with one canonical
/// `StoredPermittedView`. `previous` is empty iff `history_len == 0` and a
/// 64-char lowercase hex SHA-256 digest otherwise; `\0` never appears unescaped
/// in JSON or hex, so `(previous, canonical_json(view))` is uniquely framed.
pub fn next_history_digest(previous: &str, view: &StoredPermittedView) -> Result<String, String> {
    use std::io::Write;
    let mut sink = Sha256Sink::new();
    sink.update(VIEW_HISTORY_DOMAIN);
    sink.update(previous.as_bytes());
    sink.update(b"\0");
    let mut writer = StackHashWriter {
        sink: &mut sink,
        buf: [0u8; 4096],
        len: 0,
    };
    view.write_canonical(&mut writer)?;
    writer.flush().map_err(|e| e.to_string())?;
    Ok(sink.finalize_hex())
}
pub(super) fn scoped(namespace: &Option<String>, handle: String) -> String {
    namespace.as_ref().map_or_else(
        || handle.clone(),
        |namespace| format!("{namespace}:{handle}"),
    )
}
impl Knowledge {
    /// The key of this viewer's current decision token, if they owe one.
    pub(in crate::engine) fn decision_key(&self) -> Option<(u64, u8)> {
        self.decision_key
    }
    /// Mints a fresh token when the viewer's decision changes, and retires it
    /// when they owe none. An unchanged key keeps its token.
    pub(in crate::engine) fn set_decision_key(
        &mut self,
        viewer: usize,
        key: Option<(u64, u8)>,
    ) -> Result<(), String> {
        if key != self.decision_key {
            self.decision_token = if key.is_some() {
                let token =
                    DecisionToken(self.scoped(format!("v{viewer}-d{}", self.next_decision)));
                self.next_decision = self
                    .next_decision
                    .checked_add(1)
                    .ok_or("decision token resource limit")?;
                Some(token)
            } else {
                None
            };
            self.decision_key = key;
        }
        Ok(())
    }
    pub(in crate::engine) fn scoped(&self, handle: String) -> String {
        self.namespace.as_ref().map_or_else(
            || handle.clone(),
            |namespace| format!("{namespace}:{handle}"),
        )
    }
    /// Commits a newly projected view when it differs from `last_view`.
    pub fn record_view(&mut self, view: StoredPermittedView) -> Result<bool, String> {
        if self
            .last_view
            .as_ref()
            .is_some_and(|previous| *previous == view)
        {
            return Ok(false);
        }
        self.history_len = self
            .history_len
            .checked_add(1)
            .ok_or("visibility history count limit")?;
        self.last_view = Some(view);
        Ok(true)
    }
    /// Commits a public view when it differs from `last_view`, reusing equal
    /// rows from `last_view`.
    #[cfg(any(debug_assertions, test, feature = "testkit"))]
    pub fn record_public_view(&mut self, view: PermittedView) -> Result<bool, String> {
        if self
            .last_view
            .as_ref()
            .is_some_and(|previous| previous.matches_public(&view))
        {
            return Ok(false);
        }
        let mut stored: StoredPermittedView = view.into();
        stored.reuse_previous(self.last_view.as_ref());
        self.record_view(stored)
    }
}
