use super::*;
use super::{HandleId, stored_history::StoredPermittedView};
use mtg_contracts::kir::{LookAudience, Pred};
fn is_zero(value: &u64) -> bool {
    *value == 0
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenDecklist {
    pub player: PlayerId,
    pub definitions: BTreeMap<String, u32>,
}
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
// lexical-first lookup even for duplicate IDs in an untrusted snapshot; replay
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
    fn get(&self, handle: &str) -> Option<&ObjectId> {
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

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Knowledge {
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
    /// CR 701.20e: library cards of another owner this seat alone looked
    /// at, known in place until their order may have changed.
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
    trigger_handles: BTreeMap<TriggerId, TriggerHandle>,
    #[serde(default, skip_serializing_if = "is_zero")]
    next_trigger_handle: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    ability_handles: BTreeMap<StackId, HandleId<b's'>>,
    #[serde(default, skip_serializing_if = "is_zero")]
    next_ability_handle: u64,
    pub handles: ObjectHandles,
    next_handle: u64,
    decision_key: Option<(u64, u8)>,
    pub(in crate::engine) decision_token: Option<DecisionToken>,
    next_decision: u64,
    /// Number of distinct permitted views published to this viewer so far.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub history_len: u64,
    /// Most recently published permitted view for this viewer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_view: Option<StoredPermittedView>,
}
/// Domain separator for the per-viewer rolling SHA-256 view-history chain.
pub const VIEW_HISTORY_DOMAIN: &[u8] = b"mtg-view-history\0";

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
fn scoped(namespace: &Option<String>, handle: String) -> String {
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
// Scratch for one publication or one query's Work. Rules are stable while the
// four observers' handles and histories are updated, and for as long as a
// Work's state token is current. Lists preserve object-table order.
#[derive(Default, Clone)]
pub struct ProjectionIndex {
    outside_libraries: Vec<CardId>,
    hand_counts: [usize; 4],
    library_counts: [usize; 4],
    attachments: BTreeMap<ObjectId, Vec<ObjectId>>,
    static_sources: Vec<CardId>,
    core_static_sources: Vec<CardId>,
    cda_cards: Vec<CardId>,
    self_dynamic_sources: Vec<CardId>,
}
// Derived publication data. The index and characteristics are shared by forks
// and by all four viewers. Each is carried forward only across its dependencies.
#[derive(Clone, Default)]
pub(super) struct ProjectionCache {
    layer_epoch: u64,
    index: Arc<ProjectionIndex>,
    static_summary: state::StaticSummary,
    cores: Arc<BTreeMap<ObjectId, Arc<ObjectCore>>>,
    has_visible_tops: bool,
}

type ObjectCores = std::cell::RefCell<Arc<BTreeMap<ObjectId, Arc<ObjectCore>>>>;
#[derive(Clone)]
struct ObjectCore {
    faces: Option<VisibleFaces>,
    keywords: Vec<KeywordAbility>,
    protection_qualities: Vec<mtg_contracts::kir::Pred>,
    keyword_changes: Option<mtg_view::VisibleKeywordChanges>,
    granted: Vec<(
        ability_layers::GrantKey,
        mtg_contracts::kir::GrantedAbility,
        Option<String>,
    )>,
    statics: Vec<mtg_view::VisibleStatic>,
    restrictions: Vec<CreatureRestriction>,
    activation_ban: Option<mtg_contracts::kir::ActivationBan>,
    token: Option<VisibleToken>,
    copied_oracle_id: Option<String>,
    copy_exceptions: Vec<mtg_contracts::kir::CopyException>,
    gained: Vec<mtg_view::VisibleGainedAbility>,
    mana_ability_used: Option<bool>,
    characteristics: Characteristics,
    names: Vec<String>,
    designations: mtg_view::ObjectDesignations,
}

impl RulesTxn {
    // Keep unresolved sources so the rules layer still decides when to skip
    // or propagate a lookup error.
    #[inline]
    fn indexed_static_source(&self, object: &Object) -> bool {
        indexed_static_source(self, object)
    }

    /// Object-table-ordered sources for `*_with_sources`, valid only while
    /// the rules state it was read from is unchanged.
    #[inline]
    pub(in crate::engine) fn static_source_index(&self) -> &[CardId] {
        static_source_index(self)
    }

    #[inline]
    pub(in crate::engine) fn projection_index(&self) -> ProjectionIndex {
        projection_index(self)
    }

    /// Update the projection index in table order. Tapping or damaging an
    /// existing permanent typically changes no index entry at all.
    #[inline]
    fn update_projection_index(
        &self,
        old: &Published,
        dirty: &BTreeSet<CardId>,
    ) -> Arc<ProjectionIndex> {
        update_projection_index(self, old, dirty)
    }

    #[inline]
    pub(crate) fn capture_trigger_source_handles(
        &mut self,
        object: ObjectId,
    ) -> Result<Vec<publish::StoredObjectHandle>, String> {
        capture_trigger_source_handles(self, object)
    }

    #[inline]
    pub(in crate::engine) fn reserve_object_handle(
        &mut self,
        viewer: PlayerId,
        object: ObjectId,
    ) -> Result<publish::StoredObjectHandle, String> {
        reserve_object_handle(self, viewer, object)
    }

    #[inline]
    pub(crate) fn resolve_trigger_handle(
        &self,
        viewer: PlayerId,
        handle: &TriggerHandle,
    ) -> Result<TriggerId, String> {
        resolve_trigger_handle(self, viewer, handle)
    }

    #[inline]
    pub(in crate::engine) fn trigger_handle(
        &self,
        viewer: PlayerId,
        id: TriggerId,
    ) -> Option<&TriggerHandle> {
        trigger_handle(self, viewer, id)
    }

    #[inline]
    pub(in crate::engine) fn disclosed_trigger_object(
        &self,
        viewer: PlayerId,
        object: ObjectId,
    ) -> Option<&StoredObjectHandle> {
        disclosed_trigger_object(self, viewer, object)
    }

    #[inline]
    pub(in crate::engine) fn published_trigger_stack(
        &self,
        viewer: PlayerId,
        id: StackId,
    ) -> Option<&HandleId<b's'>> {
        published_trigger_stack(self, viewer, id)
    }

    #[inline]
    pub(super) fn publish_trigger_options(
        &mut self,
        decider: Option<&Decider>,
    ) -> Result<(), String> {
        publish_trigger_options(self, decider)
    }

    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn visible_pending_trigger(
        &self,
        viewer: PlayerId,
        id: TriggerId,
    ) -> Result<VisiblePendingTrigger, String> {
        visible_pending_trigger(self, viewer, id)
    }

    #[inline]
    fn visible_trigger_ability<
        O: for<'a> From<&'a publish::StoredObjectHandle>,
        E: for<'a> From<&'a HandleId<b'e'>>,
    >(
        &self,
        ability: EffectiveTriggerAbility,
        grantor: Option<&actions::GrantorFacts>,
        viewer: PlayerId,
    ) -> Result<VisibleTriggerAbility<O, E>, String> {
        visible_trigger_ability(self, ability, grantor, viewer)
    }

    #[inline]
    pub(crate) fn player_entity(
        &self,
        viewer: PlayerId,
        target: TargetEntity,
    ) -> Result<PlayerTargetEntity, String> {
        player_entity(self, viewer, target)
    }

    // CR 401.5: privately record the current tops before announcing an action.
    #[inline]
    pub(in crate::engine) fn look_tops(
        &self,
        prior: Option<(PlayerId, ObjectId)>,
    ) -> Result<Vec<(PlayerId, ObjectId)>, String> {
        recorded_look_tops(self, prior)
    }

    /// CR 401.5: the live look-at-top grants, held at an announcement's
    /// recorded tops.
    #[inline]
    pub(in crate::engine) fn visible_tops(
        &self,
        viewer: PlayerId,
    ) -> Result<Vec<ObjectId>, String> {
        visible_tops_for(self, viewer)
    }

    #[inline]
    pub(in crate::engine) fn valid_look_tops(
        &self,
        saved: &[(PlayerId, ObjectId)],
        prior: Option<(PlayerId, ObjectId)>,
        mana: &[ManaActivationReceipt],
    ) -> Result<bool, String> {
        valid_look_tops(self, saved, prior, mana)
    }

    // CR 400.2, 401.2, 402.3: library and other hand cards need a disclosure.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(in crate::engine) fn visible_to(&self, viewer: PlayerId, object: &Object) -> bool {
        visible_to(self, viewer, object)
    }

    #[inline]
    pub(crate) fn stack_handle_for(
        &self,
        viewer: PlayerId,
        id: StackId,
    ) -> Result<StackHandle, String> {
        stack_handle_for(self, viewer, id)
    }

    #[inline]
    pub(in crate::engine) fn stack_handle_id(
        &self,
        viewer: PlayerId,
        id: StackId,
    ) -> Result<&HandleId<b's'>, String> {
        stack_handle_id(self, viewer, id)
    }

    // Unindexed reference projection, kept for the frozen query oracle.
    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn visible_player(&self, player: PlayerId) -> Result<VisiblePlayer, String> {
        visible_player(self, player)
    }

    /// Project a seat using the viewing player's handles.
    #[inline]
    pub(in crate::engine) fn visible_player_indexed(
        &self,
        viewer: PlayerId,
        player: PlayerId,
        index: &ProjectionIndex,
    ) -> Result<VisiblePlayer, String> {
        visible_player_indexed(self, viewer, player, index)
    }

    /// Keep only aliases already issued for this incarnation. CR 734.1:
    /// an exact reversal restores the old object and its disclosed identity.
    #[inline]
    pub fn issued_object_handles(
        &self,
        object: ObjectId,
    ) -> [Option<publish::StoredObjectHandle>; 4] {
        issued_object_handles(self, object)
    }

    #[inline]
    pub(in crate::engine) fn check_issued_object_handles(
        &self,
        object: ObjectId,
        handles: &[Option<publish::StoredObjectHandle>; 4],
    ) -> Result<(), String> {
        check_issued_object_handles(self, object, handles)
    }

    #[inline]
    pub fn restore_issued_object_handles(
        &mut self,
        object: ObjectId,
        handles: &[Option<publish::StoredObjectHandle>; 4],
    ) -> Result<(), String> {
        restore_issued_object_handles(self, object, handles)
    }

    #[inline]
    pub fn object_handle_id(
        &self,
        viewer: PlayerId,
        id: ObjectId,
    ) -> Result<&HandleId<b'o'>, String> {
        object_handle_id_impl(self, viewer, id)
    }

    #[inline]
    pub(crate) fn handle_for(
        &self,
        viewer: PlayerId,
        id: ObjectId,
    ) -> Result<ObjectHandle, String> {
        handle_for(self, viewer, id)
    }

    #[inline]
    pub(in crate::engine) fn visible_ability_oracle_id(
        &self,
        object: ObjectId,
    ) -> Result<&str, String> {
        visible_ability_oracle_id(self, object)
    }

    /// CR 111.4: the name of a token source whose published `oracle_id` is
    /// empty, read from its effective definition or, once it has left, from
    /// the last-known facts its ability kept (CR 113.7a, 608.2h). Publish it
    /// only beside that id, to the same viewers.
    #[inline]
    pub(in crate::engine) fn visible_ability_source_name(
        &self,
        oracle_id: &str,
        object: ObjectId,
        kept: Option<&ObjectBefore>,
    ) -> Result<Option<&str>, String> {
        visible_ability_source_name(self, oracle_id, object, kept)
    }

    #[inline]
    pub(in crate::engine) fn object_identity_visible(
        &self,
        viewer: PlayerId,
        object: &Object,
    ) -> bool {
        object_identity_visible(self, viewer, object)
    }

    // Unindexed reference projection, kept for the frozen query oracle.
    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn visible_object(
        &self,
        viewer: PlayerId,
        object: &Object,
    ) -> Result<Option<VisibleObject>, String> {
        visible_object(self, viewer, object)
    }

    /// `visible_object`, with an index of this unchanged state.
    #[inline]
    pub(in crate::engine) fn visible_object_indexed(
        &self,
        viewer: PlayerId,
        object: &Object,
        index: &ProjectionIndex,
    ) -> Result<Option<VisibleObject>, String> {
        visible_object_indexed(self, viewer, object, index)
    }

    #[inline]
    fn project_visible_object<H, E>(
        &self,
        viewer: PlayerId,
        object: &Object,
        index: Option<&ProjectionIndex>,
        cores: Option<&ObjectCores>,
    ) -> Result<VisibleObject<H, E>, String>
    where
        H: Clone + Ord + for<'a> From<&'a HandleId<b'o'>>,
        E: for<'a> From<&'a HandleId<b'e'>>,
    {
        project_visible_object_with_handles(self, viewer, object, index, cores)
    }

    #[inline]
    fn visible_faces(&self, object: &Object) -> Result<Option<VisibleFaces>, String> {
        visible_faces(self, object)
    }

    // Rows of a visible object that no viewer's handles enter, in the
    // projection's evaluation order. Rules-only: publication changes player
    // knowledge between viewers, never an input of these derivations.
    #[inline]
    fn object_core(
        &self,
        object: &Object,
        index: Option<&ProjectionIndex>,
    ) -> Result<ObjectCore, String> {
        object_core(self, object, index)
    }

    #[inline]
    pub(crate) fn visible_stack(
        &self,
        viewer: PlayerId,
        index: usize,
    ) -> Result<VisibleStackEntry, String> {
        visible_stack(self, viewer, index)
    }

    #[inline]
    fn project_stack_entry<
        H: for<'a> From<&'a HandleId<b's'>>,
        O: for<'a> From<&'a HandleId<b'o'>>,
        E: for<'a> From<&'a HandleId<b'e'>>,
    >(
        &self,
        viewer: PlayerId,
        index: usize,
    ) -> Result<VisibleStackEntry<H, O, E>, String> {
        project_stack_entry::<H, O, E>(self, viewer, index)
    }

    #[inline]
    pub(crate) fn blank_view(&self, viewer: PlayerId) -> Result<PermittedView, String> {
        blank_view(self, viewer)
    }

    #[inline]
    fn view_header<O: for<'a> From<&'a HandleId<b'o'>>>(
        &self,
        viewer: PlayerId,
        decider: Option<&Decider>,
    ) -> Result<PermittedView<O>, String> {
        view_header::<O>(self, viewer, decider)
    }

    #[inline]
    pub(super) fn view_choosing<O: for<'a> From<&'a HandleId<b'o'>>>(
        &self,
        viewer: PlayerId,
        decider: Option<&Decider>,
    ) -> Option<VisibleChoosing<O>> {
        view_choosing::<O>(self, viewer, decider)
    }

    #[inline]
    pub(in crate::engine) fn order_view_objects(view: &mut PermittedView) {
        order_view_objects(view)
    }

    /// The reference projection of one viewer's view: every row projected in
    /// table order, then ordered. Debug builds publish it for the complete
    /// projection that every publication is compared with.
    #[cfg(debug_assertions)]
    #[inline]
    fn permitted_view(
        &self,
        viewer: PlayerId,
        index: &ProjectionIndex,
        effects: &[EffectKey],
        visible: &[&Object],
    ) -> Result<PermittedView, String> {
        permitted_view(self, viewer, index, effects, visible)
    }

    /// One viewer's view, built as it is stored. Rows are projected in handle
    /// order, which is the order a view lists them in, and each row that
    /// equals the previous view's row shares its allocation. The result
    /// equals `permitted_view` converted and shared with its predecessor.
    #[inline]
    fn stored_view(
        &self,
        viewer: PlayerId,
        arg1: (&ProjectionIndex, &ObjectCores),
        effects: &[EffectKey],
        visible_len: usize,
        reuse: ViewReuse<'_>,
        decider: Option<&Decider>,
    ) -> Result<StoredPermittedView, String> {
        stored_view(self, viewer, arg1, effects, visible_len, reuse, decider)
    }

    /// The complete projection: every handle, decision token and view row is
    /// derived again from the current rules. This is the definition that the
    /// incremental path in `publish.rs` must equal. `reference` selects the
    /// plain row-by-row view construction that debug builds compare with.
    #[inline]
    pub(super) fn publish_full(
        &mut self,
        decider: Option<&Decider>,
        reference: bool,
    ) -> Result<ProjectionCache, String> {
        publish_full(self, decider, reference)
    }

    #[inline]
    pub(crate) fn resolve_handle(
        &self,
        viewer: PlayerId,
        handle: &ObjectHandle,
    ) -> Result<ObjectId, String> {
        resolve_handle(self, viewer, handle)
    }

    #[inline]
    pub(crate) fn validate_player_token(
        &self,
        viewer: PlayerId,
        token: &DecisionToken,
    ) -> Result<(), String> {
        validate_player_token(self, viewer, token)
    }
}

#[inline]
fn issued_object_handles(
    txn: &RulesTxn,
    object: ObjectId,
) -> [Option<publish::StoredObjectHandle>; 4] {
    std::array::from_fn(|seat| {
        txn.object_handle_id(PlayerId(seat as u8), object)
            .ok()
            .cloned()
    })
}
fn check_issued_object_handles(
    txn: &RulesTxn,
    object: ObjectId,
    handles: &[Option<publish::StoredObjectHandle>; 4],
) -> Result<(), String> {
    for (seat, (knowledge, handle)) in txn
        .state
        .knowledge
        .visibility
        .iter()
        .zip(handles)
        .enumerate()
    {
        let Some(handle) = handle else { continue };
        if !handle.issued_before(
            seat as u8,
            knowledge.next_handle,
            knowledge.namespace.as_deref(),
        ) || knowledge
            .handles
            .entries
            .get(handle)
            .is_some_and(|&id| id != object)
            || knowledge
                .handles
                .handle_for(object)
                .is_some_and(|current| current != handle)
        {
            return Err("invalid retired mana sacrifice alias".into());
        }
    }
    Ok(())
}
fn restore_issued_object_handles(
    txn: &mut RulesTxn,
    object: ObjectId,
    handles: &[Option<publish::StoredObjectHandle>; 4],
) -> Result<(), String> {
    txn.check_issued_object_handles(object, handles)?;
    for (knowledge, handle) in txn.state.knowledge.visibility.iter_mut().zip(handles) {
        if let Some(handle) = handle {
            knowledge.handles.insert(handle.clone(), object);
        }
    }
    Ok(())
}
fn object_handle_id_impl(
    txn: &RulesTxn,
    viewer: PlayerId,
    id: ObjectId,
) -> Result<&HandleId<b'o'>, String> {
    object_handle_id(txn, viewer, id)
}

fn trigger_handle(txn: &RulesTxn, viewer: PlayerId, id: TriggerId) -> Option<&TriggerHandle> {
    txn.state.knowledge.visibility[usize::from(viewer.0)]
        .trigger_handles
        .get(&id)
}

/// CR 400.2, 400.7: capture only aliases disclosed for this incarnation.
pub(in crate::engine) fn disclosed_object_handles(
    txn: &RulesTxn,
    object: ObjectId,
) -> [Option<StoredObjectHandle>; 4] {
    std::array::from_fn(|seat| disclosed_trigger_object(txn, PlayerId(seat as u8), object).cloned())
}

fn disclosed_trigger_object(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: ObjectId,
) -> Option<&StoredObjectHandle> {
    let knowledge = &txn.state.knowledge.visibility[usize::from(viewer.0)];
    let handle = knowledge.handles.handle_for(object)?;
    let live = txn
        .current(object)
        .is_ok_and(|object| txn.visible_to(viewer, object));
    let was_sent = || {
        knowledge
            .last_view
            .as_ref()
            .is_some_and(|view| view.objects.iter().any(|row| row.handle == *handle))
    };
    // CR 400.7: an alias reserved for a never-disclosed object is
    // not a permitted former reference.
    (live || was_sent()).then_some(handle)
}

fn published_trigger_stack(
    txn: &RulesTxn,
    viewer: PlayerId,
    id: StackId,
) -> Option<&HandleId<b's'>> {
    // The map is populated only when the publisher sends an invocation.
    // Until the next publish it can retain a departed invocation's alias.
    txn.state.knowledge.visibility[usize::from(viewer.0)]
        .ability_handles
        .get(&id)
}

fn publish_trigger_options(txn: &mut RulesTxn, decider: Option<&Decider>) -> Result<(), String> {
    txn.fill_trigger_order_reads();
    reserve_trigger_options(txn, decider)
}

fn indexed_static_source(txn: &RulesTxn, object: &Object) -> bool {
    if matches!(object.zone, Zone::Graveyard { .. }) {
        return txn
            .physical_definition(object.id.card)
            .is_ok_and(ability_layers::graveyard_grantor);
    }
    object.present_on_battlefield()
        && !txn
            .copiable_definition(object.id)
            .is_ok_and(|definition| definition.static_abilities.is_empty())
}
fn has_other_core_static(txn: &RulesTxn, object: &Object) -> bool {
    if matches!(object.zone, Zone::Graveyard { .. }) {
        return txn
            .physical_definition(object.id.card)
            .map_or(true, ability_layers::graveyard_grantor);
    }
    if !object.present_on_battlefield() {
        return false;
    }
    txn.copiable_definition(object.id).map_or(true, |def| {
        def.static_abilities.iter().any(|ability| {
            if ability.functioning_zone != FunctioningZone::Battlefield {
                return false;
            }
            match &ability.effect {
                mtg_contracts::kir::StaticEffect::Continuous {
                    affects, changes, ..
                } => {
                    !ability_layers::is_self_pt_only_continuous(affects, changes)
                        && !matches!(affects, mtg_contracts::kir::Scope::Source)
                }
                mtg_contracts::kir::StaticEffect::Rule { rule, .. } => match rule {
                    mtg_contracts::kir::StaticRule::Combat { affects, .. } => {
                        !matches!(affects, mtg_contracts::kir::Scope::Source)
                    }
                    mtg_contracts::kir::StaticRule::ActivationProhibition(ban) => {
                        !matches!(ban.affects, mtg_contracts::kir::Scope::Source)
                    }
                    mtg_contracts::kir::StaticRule::SpellAbility(_) => true,
                    _ => false,
                },
                _ => false,
            }
        })
    })
}
fn static_source_unchanged_for_others(old: &Object, now: &Object) -> bool {
    // Exhaustive destructure: every `Object` field is either verified equal
    // or explicitly known to be purely self-local when `!board_dependent_core_statics`.
    let Object {
        id: old_id,
        zone: old_zone,
        controller: old_controller,
        default_controller: old_default_controller,
        entry_selection: old_entry_selection,
        completion_costs: old_completion_costs,
        exiled_face_down: old_exiled_face_down,
        exile_permission: old_exile_permission,
        phased_out: old_phased_out,
        attached_to: old_attached_to,
        attachment_timestamp: old_attachment_timestamp,
        keyword_timestamp: old_keyword_timestamp,
        keyword_rank: old_keyword_rank,
        battlefield_entry_turn: old_battlefield_entry_turn,
        battlefield_entry_timestamp: old_battlefield_entry_timestamp,
        plus_one_counters: old_plus_one_counters,
        loyalty_counters: old_loyalty_counters,
        counters: old_counters,
        transforms: old_transforms,
        face_down: old_face_down,
        copy: old_copy,
        copy_ends: old_copy_ends,
        exile_on_leave: old_exile_on_leave,
        entry_haste: old_entry_haste,
        designations: old_designations,
        // Purely self-local state that cannot alter static effects on other
        // objects when no board-dependent static is active:
        control_upkeeps: _,
        loyalty_used_turn: _,
        marked_damage: _,
        deathtouch_damage: _,
        attack_ready: _,
        tapped: _,
    } = old;
    old.present_on_battlefield()
        && now.present_on_battlefield()
        && *old_id == now.id
        && *old_zone == now.zone
        && *old_controller == now.controller
        && *old_default_controller == now.default_controller
        && *old_entry_selection == now.entry_selection
        && *old_completion_costs == now.completion_costs
        && *old_exiled_face_down == now.exiled_face_down
        && *old_exile_permission == now.exile_permission
        && *old_phased_out == now.phased_out
        && *old_attached_to == now.attached_to
        && *old_attachment_timestamp == now.attachment_timestamp
        && *old_keyword_timestamp == now.keyword_timestamp
        && *old_keyword_rank == now.keyword_rank
        && *old_battlefield_entry_turn == now.battlefield_entry_turn
        && *old_battlefield_entry_timestamp == now.battlefield_entry_timestamp
        && *old_plus_one_counters == now.plus_one_counters
        && *old_loyalty_counters == now.loyalty_counters
        && *old_counters == now.counters
        && *old_transforms == now.transforms
        && *old_face_down == now.face_down
        && *old_copy == now.copy
        && *old_copy_ends == now.copy_ends
        && *old_exile_on_leave == now.exile_on_leave
        && *old_entry_haste == now.entry_haste
        && *old_designations == now.designations
}
fn has_cda_static(txn: &RulesTxn, object: &Object) -> bool {
    let def = if object.present_on_battlefield() {
        txn.copiable_definition(object.id)
    } else {
        txn.physical_definition(object.id.card)
    };
    !def.is_ok_and(|definition| {
        !definition.static_abilities.iter().any(|ability| {
            matches!(
                ability.effect,
                mtg_contracts::kir::StaticEffect::DefinePowerToughness { .. }
            )
        })
    })
}
fn has_self_dynamic_pt_static(txn: &RulesTxn, object: &Object) -> bool {
    if !object.present_on_battlefield() {
        return false;
    }
    txn.copiable_definition(object.id).is_ok_and(|definition| {
        definition.static_abilities.iter().any(|ability| {
            if ability.functioning_zone != FunctioningZone::Battlefield {
                return false;
            }
            let mtg_contracts::kir::StaticEffect::Continuous {
                affects,
                changes,
                condition,
            } = &ability.effect
            else {
                return false;
            };
            ability_layers::is_self_pt_only_continuous(affects, changes)
                && (condition.is_some()
                    || changes.iter().any(|change| match change {
                        mtg_contracts::kir::Change::PowerToughness { power, toughness } => {
                            power.as_fixed().is_none() || toughness.as_fixed().is_none()
                        }
                        mtg_contracts::kir::Change::SetPowerToughness { power, toughness } => {
                            power.as_ref().is_some_and(|a| a.as_fixed().is_none())
                                || toughness.as_ref().is_some_and(|a| a.as_fixed().is_none())
                        }
                        _ => false,
                    }))
        })
    })
}
/// One row per printed static line that can still apply after the source
/// has entered the battlefield (CR 604.1, 614.12).
fn static_rows(definition: &Definition) -> Vec<mtg_view::VisibleStatic> {
    let Some(labels) = definition.source_labels.as_ref() else {
        return vec![];
    };
    let mut rows: Vec<mtg_view::VisibleStatic> = Vec::new();
    let mut seen = Vec::new();
    for (index, ability) in definition.static_abilities.iter().enumerate() {
        if ability.functioning_zone != FunctioningZone::Battlefield
            || ability.effect.replaces_only_own_entry()
        {
            continue;
        }
        let Some(&block) = labels.statics.get(index) else {
            continue;
        };
        if seen.contains(&block) {
            continue;
        }
        seen.push(block);
        if let Some(text) = labels.blocks.get(block as usize) {
            rows.push(mtg_view::VisibleStatic {
                index: index as u32,
                text: text.clone(),
            });
        }
    }
    rows
}
fn static_source_index(txn: &RulesTxn) -> &[CardId] {
    txn.state.rules.static_source_cache().get_or_init(|| {
        txn.state
            .rules
            .objects
            .iter()
            .filter(|(_, object)| txn.indexed_static_source(object))
            .map(|(card, _)| card)
            .collect()
    })
}
fn projection_index(txn: &RulesTxn) -> ProjectionIndex {
    let mut index = ProjectionIndex::default();
    for (card, object) in &txn.state.rules.objects {
        if !matches!(object.zone, Zone::Library { .. }) {
            index.outside_libraries.push(card);
        }
        match object.zone {
            Zone::Hand { owner } => {
                if let Some(count) = index.hand_counts.get_mut(owner.0 as usize) {
                    *count += 1;
                }
            }
            Zone::Library { owner } if !txn.state.rules.tokens.contains_key(&card) => {
                if let Some(count) = index.library_counts.get_mut(owner.0 as usize) {
                    *count += 1;
                }
            }
            Zone::Battlefield => {
                // Phased-out attachments are still shown in the view.
                if let Some(host) = object.attached_to.and_then(AttachmentHost::object) {
                    index.attachments.entry(host).or_default().push(object.id);
                }
            }
            _ => {}
        }
        if txn.indexed_static_source(object) {
            index.static_sources.push(card);
        }
        if has_other_core_static(txn, object) {
            index.core_static_sources.push(card);
        }
        if has_cda_static(txn, object) {
            index.cda_cards.push(card);
        }
        if has_self_dynamic_pt_static(txn, object) {
            index.self_dynamic_sources.push(card);
        }
    }
    index
}
fn update_projection_index(
    txn: &RulesTxn,
    old: &Published,
    dirty: &BTreeSet<CardId>,
) -> Arc<ProjectionIndex> {
    fn member<T: Ord>(rows: &mut Vec<T>, value: T, present: bool) {
        match (rows.binary_search(&value), present) {
            (Err(i), true) => rows.insert(i, value),
            (Ok(i), false) => {
                rows.remove(i);
            }
            _ => {}
        }
    }
    fn count(index: &mut ProjectionIndex, zone: Zone, entering: bool) {
        let slot = match zone {
            Zone::Hand { owner } => index.hand_counts.get_mut(owner.0 as usize),
            Zone::Library { owner } => index.library_counts.get_mut(owner.0 as usize),
            _ => None,
        };
        if let Some(n) = slot {
            if entering {
                *n += 1;
            } else {
                *n -= 1;
            }
        }
    }
    let mut index = old.cache.index.clone();
    for card in dirty {
        let was = old.rules.objects.get(card);
        let now = txn.state.rules.objects.get(card);
        let old_zone = was.map(|o| o.zone);
        let new_zone = now.map(|o| o.zone);
        if old_zone != new_zone {
            let index = Arc::make_mut(&mut index);
            if let Some(zone) = old_zone
                && !(matches!(zone, Zone::Library { .. }) && old.rules.tokens.contains_key(card))
            {
                count(index, zone, false);
            }
            if let Some(zone) = new_zone
                && !(matches!(zone, Zone::Library { .. })
                    && txn.state.rules.tokens.contains_key(card))
            {
                count(index, zone, true);
            }
            member(
                &mut index.outside_libraries,
                *card,
                new_zone.is_some_and(|zone| !matches!(zone, Zone::Library { .. })),
            );
        }
        let link = |o: &Object| {
            if o.zone == Zone::Battlefield {
                o.attached_to
                    .and_then(AttachmentHost::object)
                    .map(|host| (host, o.id))
            } else {
                None
            }
        };
        let before = was.and_then(link);
        let after = now.and_then(link);
        if before != after {
            let attachments = &mut Arc::make_mut(&mut index).attachments;
            if let Some((host, id)) = before
                && let Some(rows) = attachments.get_mut(&host)
            {
                member(rows, id, false);
                if rows.is_empty() {
                    attachments.remove(&host);
                }
            }
            if let Some((host, id)) = after {
                member(attachments.entry(host).or_default(), id, true);
            }
        }
        let is_static = now.is_some_and(|object| txn.indexed_static_source(object));
        if index.static_sources.binary_search(card).is_ok() != is_static {
            member(
                &mut Arc::make_mut(&mut index).static_sources,
                *card,
                is_static,
            );
        }
        let is_core_static = now.is_some_and(|object| has_other_core_static(txn, object));
        if index.core_static_sources.binary_search(card).is_ok() != is_core_static {
            member(
                &mut Arc::make_mut(&mut index).core_static_sources,
                *card,
                is_core_static,
            );
        }
        let is_cda = now.is_some_and(|object| has_cda_static(txn, object));
        if index.cda_cards.binary_search(card).is_ok() != is_cda {
            member(&mut Arc::make_mut(&mut index).cda_cards, *card, is_cda);
        }
        let is_self_dyn = now.is_some_and(|object| has_self_dynamic_pt_static(txn, object));
        if index.self_dynamic_sources.binary_search(card).is_ok() != is_self_dyn {
            member(
                &mut Arc::make_mut(&mut index).self_dynamic_sources,
                *card,
                is_self_dyn,
            );
        }
    }
    index
}
fn capture_trigger_source_handles(
    txn: &mut RulesTxn,
    object: ObjectId,
) -> Result<Vec<publish::StoredObjectHandle>, String> {
    (0..4)
        .map(|viewer| txn.reserve_object_handle(PlayerId(viewer), object))
        .collect()
}

fn reserve_object_handle(
    txn: &mut RulesTxn,
    viewer: PlayerId,
    object: ObjectId,
) -> Result<publish::StoredObjectHandle, String> {
    let k = &mut txn.state.knowledge.visibility[usize::from(viewer.0)];
    if let Some(handle) = k.handles.handle_for(object) {
        return Ok(handle.clone());
    }
    let handle = HandleId::new(viewer.0, k.next_handle, k.namespace.as_deref());
    k.next_handle = k.next_handle.checked_add(1).ok_or("object handle limit")?;
    k.handles.insert(handle.clone(), object);
    Ok(handle)
}

fn resolve_trigger_handle(
    txn: &RulesTxn,
    viewer: PlayerId,
    handle: &TriggerHandle,
) -> Result<TriggerId, String> {
    txn.state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .and_then(|k| {
            k.trigger_handles
                .iter()
                .find(|(_, h)| *h == handle)
                .map(|(id, _)| *id)
        })
        .ok_or_else(|| "invalid trigger handle".into())
}
#[cfg(feature = "testkit")]
fn visible_pending_trigger(
    txn: &RulesTxn,
    viewer: PlayerId,
    id: TriggerId,
) -> Result<VisiblePendingTrigger, String> {
    let trigger = txn
        .state
        .rules
        .pending_triggers
        .iter()
        .find(|t| t.id == id)
        .ok_or("missing pending trigger")?;
    let source = trigger
        .source
        .map(|source| -> Result<_, String> {
            Ok(VisibleTarget {
                legal: None,
                announced: trigger
                    .source_handles
                    .get(viewer.0 as usize)
                    .ok_or("missing trigger source reference")?
                    .into(),
                current: txn.handle_for(viewer, source).ok(),
            })
        })
        .transpose()?;
    let label = match trigger.ability {
        EffectiveTriggerAbility::Rule { ability } => Some(ability.label().into()),
        _ => txn.trigger_source_label(trigger.source_key, trigger.ability, trigger.own_grant()),
    };
    let oracle_id = trigger
        .source
        .map(|source| txn.visible_ability_oracle_id(source))
        .transpose()?;
    let source_name = match (oracle_id, trigger.source) {
        (Some(oracle_id), Some(source)) => {
            txn.visible_ability_source_name(oracle_id, source, trigger.source_facts.as_ref())?
        }
        _ => None,
    };
    Ok(VisiblePendingTrigger {
        label: label.map(std::borrow::Cow::into_owned),
        handle: txn
            .state
            .knowledge
            .visibility
            .get(viewer.0 as usize)
            .and_then(|k| k.trigger_handles.get(&id))
            .ok_or("missing trigger handle")?
            .clone(),
        source,
        oracle_id: oracle_id.map(str::to_owned),
        source_name: source_name.map(str::to_owned),
        ability: txn.visible_trigger_ability(
            trigger.ability,
            trigger.grantor.as_deref(),
            viewer,
        )?,
    })
}
/// CR 113.7a: a granted ability's grant as announced, with the handles its
/// record kept: a static's grantor, or the granting effect. Either may be
/// gone since.
fn announced_grant<
    O: for<'a> From<&'a publish::StoredObjectHandle>,
    E: for<'a> From<&'a HandleId<b'e'>>,
>(
    grant: ability_layers::GrantKey,
    record: Option<&actions::GrantorFacts>,
    viewer: PlayerId,
) -> Result<mtg_view::GrantedAbilityId<O, E>, String> {
    let seat = viewer.0 as usize;
    grant
        .try_map_handles(
            |_| match record {
                Some(actions::GrantorFacts::Object { handles, .. }) => handles
                    .get(seat)
                    .map(O::from)
                    .ok_or("missing announced grantor"),
                _ => Err("missing announced grantor"),
            },
            |_| match record {
                Some(actions::GrantorFacts::Effect { handles, .. }) => handles
                    .get(seat)
                    .map(E::from)
                    .ok_or("missing announced granting effect"),
                _ => Err("missing announced granting effect"),
            },
        )
        .map_err(Into::into)
}
fn visible_trigger_ability<
    O: for<'a> From<&'a publish::StoredObjectHandle>,
    E: for<'a> From<&'a HandleId<b'e'>>,
>(
    txn: &RulesTxn,
    ability: EffectiveTriggerAbility,
    grantor: Option<&actions::GrantorFacts>,
    viewer: PlayerId,
) -> Result<VisibleTriggerAbility<O, E>, String> {
    Ok(match ability {
        EffectiveTriggerAbility::Intrinsic { index } => VisibleTriggerAbility::Intrinsic { index },
        // CR 113.7a: the grantor as announced when it triggered; it may
        // have left since.
        // CR 113.7a: an effect's grant also names the installer each seat
        // was given as the effect began.
        EffectiveTriggerAbility::Granted { grant, .. } => VisibleTriggerAbility::Granted {
            grant: announced_grant(grant, grantor, viewer)?,
            installer: match (grant, grantor) {
                (ability_layers::GrantKey::Static { .. }, _) => None,
                (
                    ability_layers::GrantKey::Effect { .. },
                    Some(actions::GrantorFacts::Effect { installers, .. }),
                ) => Some(O::from(
                    installers
                        .get(viewer.0 as usize)
                        .ok_or("missing announced installer")?,
                )),
                _ => return Err("missing announced installer".into()),
            },
        },
        EffectiveTriggerAbility::Followup { creator, cursor } => match txn
            .resolution_trigger_row(ResolutionTriggerKey { creator, cursor })
            .and_then(|row| row.emblem())
        {
            Some((grant, index)) => VisibleTriggerAbility::Emblem {
                label: txn.emblem_line(&grant, index)?.into(),
            },
            None => VisibleTriggerAbility::Followup {},
        },
        EffectiveTriggerAbility::Rule { ability } => VisibleTriggerAbility::Rule {
            label: ability.label().into(),
        },
        EffectiveTriggerAbility::Emblem { emblem, index } => VisibleTriggerAbility::Emblem {
            label: txn.emblem_line(&emblem, index)?.into(),
        },
    })
}
fn player_entity(
    txn: &RulesTxn,
    viewer: PlayerId,
    target: TargetEntity,
) -> Result<PlayerTargetEntity, String> {
    match target {
        TargetEntity::Player { player } => Ok(PlayerTargetEntity::Player { player }),
        TargetEntity::Object { object } => Ok(PlayerTargetEntity::Object {
            object: txn.handle_for(viewer, object)?,
        }),
    }
}
// The saved CR 401.5 boundary records identity only. The audience is live.
type LibraryTop = (PlayerId, ObjectId, LookAudience);

fn recorded_look_tops(
    txn: &RulesTxn,
    prior: Option<(PlayerId, ObjectId)>,
) -> Result<Vec<(PlayerId, ObjectId)>, String> {
    Ok(look_tops(txn, prior)?
        .into_iter()
        .map(|(owner, id, _)| (owner, id))
        .collect())
}

/// CR 401.5, 611.3a: read live grants. A public grant includes a private
/// look at that same top, regardless of which grant was installed first.
fn look_tops(
    txn: &RulesTxn,
    prior: Option<(PlayerId, ObjectId)>,
) -> Result<Vec<LibraryTop>, String> {
    use mtg_contracts::kir::{StaticEffect, StaticRule};
    fn grant(effect: &StaticEffect) -> Option<(&mtg_contracts::kir::PlayerExpr, LookAudience)> {
        match effect {
            StaticEffect::Rule {
                rule: StaticRule::LookPermission { player, audience },
                condition: None,
            } => Some((player, *audience)),
            _ => None,
        }
    }
    if !txn
        .indexed_battlefield_statics(None)
        .any(|(_, _, effect)| grant(effect).is_some())
    {
        return Ok(vec![]);
    }
    let mut owners = BTreeMap::new();
    let players = txn.live_players();
    for (source, effect) in txn.battlefield_statics(None)? {
        let Some((player, audience)) = grant(effect) else {
            continue;
        };
        for &owner in &players {
            if txn.static_player(player, source.controller, owner) {
                let visible = owners.entry(owner).or_insert(audience);
                if audience == LookAudience::AllPlayers {
                    *visible = audience;
                }
            }
        }
    }
    Ok(owners
        .into_iter()
        .filter_map(|(owner, audience)| {
            Some((owner, announcement_top(txn, owner, prior)?, audience))
        })
        .collect())
}

fn announcement_top(
    txn: &RulesTxn,
    player: PlayerId,
    prior: Option<(PlayerId, ObjectId)>,
) -> Option<ObjectId> {
    prior
        .filter(|(owner, _)| *owner == player)
        .map(|(_, id)| id)
        .or_else(|| {
            txn.top_library_card(player)
                .and_then(|card| txn.object_id(card))
        })
}

fn valid_look_tops(
    txn: &RulesTxn,
    saved: &[(PlayerId, ObjectId)],
    prior: Option<(PlayerId, ObjectId)>,
    mana: &[ManaActivationReceipt],
) -> Result<bool, String> {
    // A mana cost can sacrifice the look source or a permanent suppressing
    // it. The journal authenticates the original grant in that case. Its
    // saved boundary must still be the exact pre-announcement top.
    if mana
        .iter()
        .any(|r| r.sacrificed || r.chosen_sacrifice.is_some())
    {
        return Ok(saved.windows(2).all(|w| w[0].0 < w[1].0)
            && saved
                .iter()
                .all(|&(p, id)| announcement_top(txn, p, prior) == Some(id)));
    }
    Ok(saved == txn.look_tops(prior)?)
}

fn visible_tops(txn: &RulesTxn) -> Result<Vec<LibraryTop>, String> {
    if matches!(txn.state.rules.frame, Frame::Finished { .. }) {
        return Ok(vec![]);
    }
    let mut tops = look_tops(txn, None)?;
    if !tops.is_empty() {
        let frame = txn.underlying_mana_frame(&txn.state.rules.frame)?;
        let recorded = match frame {
            Frame::SpecialAction { payment } => Some(&payment.look_tops),
            _ => frame.announcement().map(|cast| &cast.look_tops),
        };
        if let Some(recorded) = recorded {
            tops.retain(|&(owner, id, _)| recorded.contains(&(owner, id)));
        }
    }
    Ok(tops)
}

fn tops_for(tops: &[LibraryTop], viewer: PlayerId) -> impl Iterator<Item = ObjectId> {
    tops.iter().filter_map(move |&(owner, id, audience)| {
        (owner == viewer || audience == LookAudience::AllPlayers).then_some(id)
    })
}

fn visible_tops_for(txn: &RulesTxn, viewer: PlayerId) -> Result<Vec<ObjectId>, String> {
    Ok(tops_for(&visible_tops(txn)?, viewer).collect())
}

fn visible_to(txn: &RulesTxn, viewer: PlayerId, object: &Object) -> bool {
    if match object.zone {
        Zone::Hand { owner } => owner == viewer,
        Zone::Library { .. } => false,
        _ => true,
    } {
        return true;
    }
    // CR602.2a/701.20a: the validated hand-source announcement reveals
    // this incarnation until its ability leaves the stack, including the
    // unpaid mana window. A successor or another hand card never inherits
    // this authority. Cancellation ends current visibility; the existing
    // public observation journal preserves legitimately announced identity.
    if txn.state.rules.stack.iter().any(|entry| {
        entry.source == Some(object.id)
            && entry.cast_from == object.zone
            && matches!(entry.cast_from, Zone::Hand { owner } if owner == entry.controller)
            && matches!(&entry.kind, StackKind::Activated { ability: ActivatedAbilityIdentity::Printed { index }, .. }
                    if txn.card_definition(object.id.card).is_ok_and(|d| d.activated.get(*index as usize).is_some_and(|a| a.functioning_zone == FunctioningZone::Hand)))
    }) {
        return true;
    }
    if txn.cost_revealed(object.id) {
        return true;
    }
    // CR 701.22a, 701.23a, 701.25a: only the player searching, scrying
    // or surveiling sees the library cards of their own choice, while it
    // waits; no position or other card is published.
    if let Zone::Library { owner } = object.zone
        && ((owner == viewer && txn.library_choice_visible(viewer, object.id))
            || (txn.top_library_card(owner) == Some(object.id.card)
                && visible_tops(txn)
                    .is_ok_and(|tops| tops_for(&tops, viewer).any(|id| id == object.id))))
    {
        return true;
    }
    // CR 701.20a, 701.20e: a card revealed to every player, or one a
    // player alone looks at, while the inspection's body is performed.
    if txn.inspection_visible(viewer, object.id) {
        return true;
    }
    // CR 614.1c: the entering card whose entry payment its controller
    // decides, wherever it enters from.
    if txn.battlefield_entry_visible(viewer, object.id) {
        return true;
    }
    false
}
fn stack_handle_for(txn: &RulesTxn, viewer: PlayerId, id: StackId) -> Result<StackHandle, String> {
    txn.stack_handle_id(viewer, id).map(StackHandle::from)
}
fn stack_handle_id(
    txn: &RulesTxn,
    viewer: PlayerId,
    id: StackId,
) -> Result<&HandleId<b's'>, String> {
    if !txn.state.rules.stack.iter().any(|entry| entry.id == id) {
        return Err("stale stack identity".into());
    }
    txn.state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .and_then(|knowledge| knowledge.ability_handles.get(&id))
        .ok_or_else(|| "stack object is not visible".into())
}
#[cfg(feature = "testkit")]
fn visible_player(txn: &RulesTxn, player: PlayerId) -> Result<VisiblePlayer, String> {
    project_player(txn, player, player, None)
}
fn visible_player_indexed(
    txn: &RulesTxn,
    viewer: PlayerId,
    player: PlayerId,
    index: &ProjectionIndex,
) -> Result<VisiblePlayer, String> {
    project_player(txn, viewer, player, Some(index))
}
fn project_player<O: for<'a> From<&'a HandleId<b'o'>>>(
    txn: &RulesTxn,
    viewer: PlayerId,
    player: PlayerId,
    index: Option<&ProjectionIndex>,
) -> Result<VisiblePlayer<O>, String> {
    let p = txn
        .state
        .rules
        .players
        .get(player.0 as usize)
        .ok_or("invalid viewer")?;
    let count = |zone| {
        txn.state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == zone
                    && !(matches!(zone, Zone::Library { .. })
                        && txn.state.rules.tokens.contains_key(&o.id.card))
            })
            .count()
    };
    let (hand_count, library_count) = match index {
        Some(index) => (
            index.hand_counts[player.0 as usize],
            index.library_counts[player.0 as usize],
        ),
        None => (
            count(Zone::Hand { owner: player }),
            count(Zone::Library { owner: player }),
        ),
    };
    let checked_count =
        |count| u32::try_from(count).map_err(|_| "zone count resource limit".to_string());
    let sources = index.map(|index| index.static_sources.as_slice());
    Ok(VisiblePlayer {
        monarch: txn.state.rules.monarch == Some(player),
        citys_blessing: txn.state.rules.citys_blessing.contains(&player),
        temptations: p.temptations.clone(),
        poison_counters: p.poison_counters.clone(),
        energy_counters: p.energy_counters.clone(),
        exile: vec![],
        graveyard: txn
            .graveyard(player)
            .iter()
            .map(|&id| txn.object_handle_id(viewer, id).map(O::from))
            .collect::<Result<_, _>>()?,
        library_shuffles: txn
            .state
            .rules
            .match_state
            .as_ref()
            .and_then(|m| m.library_shuffles.get(player.0 as usize))
            .copied()
            .unwrap_or_default(),
        player,
        status: p.status,
        life: p.life.clone(),
        mana: p.mana.clone(),
        restricted_mana: p.restricted_mana.clone(),
        emptying_mana: p.emptying_pool(txn.state.rules.turn.step),
        hand_count: checked_count(hand_count)?,
        library_count: checked_count(library_count)?,
        restrictions: txn.player_restrictions_with_sources(player, sources)?,
        keywords: txn.player_keywords(player, sources)?,
    })
}
fn object_handle_id(
    txn: &RulesTxn,
    viewer: PlayerId,
    id: ObjectId,
) -> Result<&HandleId<b'o'>, String> {
    txn.state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .and_then(|k| k.handles.handle_for(id))
        .ok_or_else(|| "object is not visible to this viewer".into())
}
fn handle_for(txn: &RulesTxn, viewer: PlayerId, id: ObjectId) -> Result<ObjectHandle, String> {
    txn.object_handle_id(viewer, id).map(ObjectHandle::from)
}
fn visible_ability_oracle_id(txn: &RulesTxn, object: ObjectId) -> Result<&str, String> {
    // CR 708.2a, 708.5: a present source shows its copiable values, so a
    // face-down one names no card and its card is not read. A source that
    // has left names its card, whichever face it had: CR 708.9 revealed a
    // face-down permanent as it left, and a face-down spell, which has no
    // abilities (CR 708.2), is never an ability's source.
    let effective = if txn.current(object).is_ok() {
        txn.copiable_definition(object)?
    } else {
        // CAP-73 1b: reads the kept key the caller's saved ability holds.
        txn.physical_definition(object.card)?
    };
    if !effective.oracle_id.starts_with("token:") {
        return Ok(&effective.oracle_id);
    }
    // CR 707.2, 707.10a: a copy, on the stack, on the battlefield or ceased
    // to exist, names the card its values came from as it was made; a
    // face-down one, or a copy of a face-down original, names none (CR 708.2).
    let copied = match txn.state.rules.tokens.get(&object.card) {
        _ if txn.is_face_down(object) => None,
        token => token.and_then(|token| token.spec.copied_oracle_id()),
    };
    if let Some(copied) = copied {
        return Ok(copied);
    }
    let original = txn.physical_definition(object.card)?;
    Ok(if original.oracle_id.starts_with("token:") {
        ""
    } else {
        &original.oracle_id
    })
}
fn visible_ability_source_name<'txn>(
    txn: &'txn RulesTxn,
    oracle_id: &str,
    object: ObjectId,
    kept: Option<&ObjectBefore>,
) -> Result<Option<&'txn str>, String> {
    if !oracle_id.is_empty() {
        return Ok(None);
    }
    // CR 708.2: face-down values are no token's, live or last known, so a
    // face-down token names nothing here.
    let effective = match kept {
        _ if txn.current(object).is_ok() => txn.copiable_definition(object)?,
        Some(facts) => txn.fact_definition(facts)?,
        None => return Ok(None),
    };
    let token = effective.oracle_id.starts_with("token:") && !effective.name.is_empty();
    Ok(token.then_some(effective.name.as_str()))
}
#[cfg(feature = "testkit")]
fn visible_object(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
) -> Result<Option<VisibleObject>, String> {
    if !txn.visible_to(viewer, object) {
        return Ok(None);
    }
    txn.project_visible_object(viewer, object, None, None)
        .map(Some)
}
fn visible_object_indexed(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
    index: &ProjectionIndex,
) -> Result<Option<VisibleObject>, String> {
    if !txn.visible_to(viewer, object) {
        return Ok(None);
    }
    txn.project_visible_object(viewer, object, Some(index), None)
        .map(Some)
}
fn object_identity_visible(txn: &RulesTxn, viewer: PlayerId, object: &Object) -> bool {
    // CR 406.3: only its lookers may look at a card exiled face down.
    if let Some(face_down) = &object.exiled_face_down {
        return txn.is_live(viewer) && face_down.may_look(viewer);
    }
    // CR 708.5, 708.9: only the controller may look at a face-down spell
    // or permanent during the game. All face-down cards are revealed at its end.
    // CR 701.40b: a manifested permanent turned face up for its mana cost
    // is shown to every player as it is paid, nested mana abilities included.
    object.face_down.is_none()
        || (viewer == object.controller && txn.is_live(viewer))
        || matches!(txn.state.rules.frame, Frame::Finished { .. })
        || face_down::turning_face_up(&txn.state.rules) == Some(object.id)
}

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd, Serialize)]
enum ArrivalHandle {
    Own,
    Known(HandleId<b'o'>),
    Peer(usize),
}

/// CR 400.2, 400.7: new public incarnations from one hidden wave.
/// Compute each seat's order using the same object projection the seat
/// receives. Refine peer references by their row classes before issuing
/// any of the handles the order is meant to choose.
pub(in crate::engine) fn reserve_battlefield_arrivals(
    txn: &mut RulesTxn,
    arrivals: &[ObjectId],
) -> Result<(), String> {
    let index = txn.projection_index();
    let cores = ObjectCores::default();
    for seat in 0..4 {
        let viewer = PlayerId(seat);
        let mut peers = arrivals
            .iter()
            .copied()
            .filter(|id| txn.object_handle_id(viewer, *id).is_err())
            .map(|id| (id, 0))
            .collect::<BTreeMap<_, _>>();
        while !peers.is_empty() {
            let mut ranked = peers
                .iter()
                .map(|(&id, &rank)| {
                    let handle = |linked| {
                        if linked == id {
                            Ok(ArrivalHandle::Own)
                        } else if let Some(&rank) = peers.get(&linked) {
                            Ok(ArrivalHandle::Peer(rank))
                        } else {
                            txn.object_handle_id(viewer, linked)
                                .cloned()
                                .map(ArrivalHandle::Known)
                        }
                    };
                    let row = project_visible_object(
                        txn,
                        viewer,
                        txn.current(id)?,
                        Some(&index),
                        Some(&cores),
                        (handle, |key: EffectKey| {
                            txn.effect_handle_id(viewer, &key).cloned()
                        }),
                    )?;
                    let key = serde_json::to_vec(&row).map_err(|e| e.to_string())?;
                    Ok(((rank, key), id))
                })
                .collect::<Result<Vec<_>, String>>()?;
            ranked.sort_by(|(a, _), (b, _)| a.cmp(b));
            let mut rank = 0;
            for index in 0..ranked.len() {
                if index > 0 && ranked[index - 1].0 != ranked[index].0 {
                    rank += 1;
                }
                peers.insert(ranked[index].1, rank);
            }
            // Refinement can only split classes. Stable classes leave only
            // equal rows and equal public peer descriptions in this wave.
            if rank == ranked.last().expect("nonempty wave").0.0 {
                for (_, id) in ranked {
                    txn.reserve_object_handle(viewer, id)?;
                }
                break;
            }
        }
    }
    Ok(())
}

fn project_visible_object_with_handles<H, E>(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
    index: Option<&ProjectionIndex>,
    cores: Option<&ObjectCores>,
) -> Result<VisibleObject<H, E>, String>
where
    H: Clone + Ord + for<'a> From<&'a HandleId<b'o'>>,
    E: for<'a> From<&'a HandleId<b'e'>>,
{
    project_visible_object(
        txn,
        viewer,
        object,
        index,
        cores,
        (
            |id| txn.object_handle_id(viewer, id).map(H::from),
            |key: EffectKey| txn.effect_handle_id(viewer, &key).map(E::from),
        ),
    )
}

fn cached_object_core(
    txn: &RulesTxn,
    object: &Object,
    index: Option<&ProjectionIndex>,
    cores: Option<&ObjectCores>,
) -> Result<Arc<ObjectCore>, String> {
    match cores {
        Some(cores) => {
            let mut cores = cores.borrow_mut();
            if let Some(core) = cores.get(&object.id) {
                Ok(Arc::clone(core))
            } else {
                let core = Arc::new(txn.object_core(object, index)?);
                Arc::make_mut(&mut cores).insert(object.id, Arc::clone(&core));
                Ok(core)
            }
        }
        None => Ok(Arc::new(txn.object_core(object, index)?)),
    }
}

/// Checks whether an existing `StoredObject` (already matching `handle`) equals
/// the current projection of `object` without allocating a new `VisibleObject`.
/// Falls back to constructing a fresh `StoredObject` only when any field differs.
fn project_or_reuse_stored_object(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
    index: &ProjectionIndex,
    cores: &ObjectCores,
    old: &stored_history::StoredObject,
) -> Result<stored_history::StoredObject, String> {
    if object.exiled_face_down.is_some() {
        let projected: VisibleObject<HandleId<b'o'>, HandleId<b'e'>> =
            txn.project_visible_object(viewer, object, Some(index), Some(cores))?;
        return Ok(if **old == projected {
            old.clone()
        } else {
            stored_history::StoredObject::new(projected)
        });
    }
    let physical = txn
        .state
        .rules
        .cards
        .get(&object.id.card)
        .ok_or("missing object definition")?;
    let core = cached_object_core(txn, object, Some(index), Some(cores))?;
    let row = &old.0.value;
    let turn_number = txn.state.rules.turn.number;
    let identified = txn.object_identity_visible(viewer, object);
    let expected_oracle_id: &str = match txn.state.rules.tokens.get(&object.id.card) {
        _ if !identified => "",
        None => physical.oracle_id.as_str(),
        Some(copy) if !copy.is_token(object) => copy.spec.copied_oracle_id().unwrap_or_default(),
        Some(_) => "",
    };
    let fast_fields_match = row.owner == physical.owner
        && row.controller == object.controller
        && row.zone == object.zone
        && row.tapped == object.tapped
        && row.attack_ready == object.attack_ready
        && row.face_down == object.face_down.is_some()
        && row.phased_out == object.phased_out.is_some()
        && row.entered_this_turn == (object.battlefield_entry_turn == Some(turn_number))
        && row.loyalty_used_this_turn == (object.loyalty_used_turn == Some(turn_number))
        && row.marked_damage == object.marked_damage
        && row.plus_one_counters == object.plus_one_counters
        && row.loyalty_counters == object.loyalty_counters
        && row.entry_selection == object.entry_selection
        && row.attached_player == object.attached_to.and_then(AttachmentHost::player)
        && row.exile_permission == visible_exile_permission(object)
        && row.oracle_id == expected_oracle_id
        && row.counters.len() == object.counters.len()
        && row
            .counters
            .iter()
            .zip(&object.counters)
            .all(|(a, b)| a.kind == b.kind && a.count == b.count)
        && row.mana_ability_used == core.mana_ability_used
        && row.keywords == core.keywords
        && row.protection_qualities == core.protection_qualities
        && row.keyword_changes == core.keyword_changes
        && row.statics == core.statics
        && row.restrictions == core.restrictions
        && row.activation_ban == core.activation_ban
        && row.token == core.token
        && row.designations == core.designations
        && row.characteristics.as_ref() == Some(&core.characteristics)
        && (if identified {
            row.faces == core.faces
                && row.names.as_deref() == Some(core.names.as_slice())
                && row.copied_oracle_id == core.copied_oracle_id
                && row.gained_abilities == core.gained
                && row.copy_exceptions == core.copy_exceptions
        } else {
            row.faces.is_none()
                && row.names.as_deref() == Some(&[][..])
                && row.copied_oracle_id.is_none()
                && row.gained_abilities.is_empty()
                && row.copy_exceptions.is_empty()
        });
    if fast_fields_match {
        let attached_to_matches = match object
            .attached_to
            .and_then(AttachmentHost::object)
            .filter(|t| txn.current(*t).is_ok())
        {
            None => row.attached_to.is_none(),
            Some(host_id) => {
                row.attached_to.as_ref() == Some(txn.object_handle_id(viewer, host_id)?)
            }
        };
        let attachments_match = match index.attachments.get(&object.id) {
            None => row.attachments.is_empty(),
            Some(ids) if ids.len() != row.attachments.len() => false,
            Some(ids) => {
                let mut handles = Vec::with_capacity(ids.len());
                for &id in ids {
                    handles.push(txn.object_handle_id(viewer, id)?.clone());
                }
                handles.sort_unstable();
                row.attachments == handles
            }
        };
        let exiled_by_matches =
            if object.zone == Zone::Exile && object.face_down.is_none() && identified {
                match txn.readable_link_source(object.id) {
                    None => row.exiled_by.is_none(),
                    Some(src) => row.exiled_by.as_ref() == Some(txn.object_handle_id(viewer, src)?),
                }
            } else {
                row.exiled_by.is_none()
            };
        let granted_match = if core.granted.is_empty() {
            row.granted_abilities.is_empty()
        } else {
            row.granted_abilities.len() == core.granted.len() && {
                let handle = |id| txn.object_handle_id(viewer, id).cloned();
                let effect_handle = |key: EffectKey| txn.effect_handle_id(viewer, &key).cloned();
                let mut offered = core
                    .granted
                    .iter()
                    .map(|(grant, ability, text)| {
                        let id = grant.try_map_handles(handle, effect_handle)?;
                        Ok((*grant, id, ability, text))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                ability_layers::order_grant_offers(txn, &mut offered, |(grant, id, _, _)| {
                    Some((*grant, id.grantor().cloned()))
                });
                row.granted_abilities.iter().zip(offered).all(
                    |(existing, (_, id, ability, text))| {
                        existing.id == id && existing.ability == *ability && existing.text == *text
                    },
                )
            }
        };
        if attached_to_matches && attachments_match && exiled_by_matches && granted_match {
            return Ok(old.clone());
        }
    }
    let projected: VisibleObject<HandleId<b'o'>, HandleId<b'e'>> =
        txn.project_visible_object(viewer, object, Some(index), Some(cores))?;
    Ok(if **old == projected {
        old.clone()
    } else {
        stored_history::StoredObject::new(projected)
    })
}

fn project_visible_object<H: Clone + Ord, E>(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: &Object,
    index: Option<&ProjectionIndex>,
    cores: Option<&ObjectCores>,
    (handle, effect_handle): (
        impl Fn(ObjectId) -> Result<H, String>,
        impl Fn(EffectKey) -> Result<E, String>,
    ),
) -> Result<VisibleObject<H, E>, String> {
    let physical = txn
        .state
        .rules
        .cards
        .get(&object.id.card)
        .ok_or("missing object definition")?;
    if object.exiled_face_down.is_some() {
        let identified = txn.object_identity_visible(viewer, object);
        return Ok(VisibleObject {
            entry_selection: None,
            entered_this_turn: false,
            faces: if identified {
                txn.visible_faces(object)?
            } else {
                None
            },
            face_down: true,
            exile_permission: visible_exile_permission(object),
            // CR 607.2a, 406.3: the permanent it is linked to is public.
            exiled_by: txn
                .readable_link_source(object.id)
                .map(&handle)
                .transpose()?,
            oracle_id: if identified {
                physical.oracle_id.clone()
            } else {
                String::new()
            },
            copied_oracle_id: None,
            handle: handle(object.id)?,
            owner: physical.owner,
            controller: object.controller,
            zone: object.zone,
            characteristics: None,
            // CR 406.3a, 702.75a, 702.143a: a card exiled face down has no
            // name.
            names: Some(vec![]),
            mana_ability_used: None,
            token: None,
            keywords: vec![],
            protection_qualities: vec![],
            keyword_changes: None,
            granted_abilities: vec![],
            statics: vec![],
            gained_abilities: vec![],
            copy_exceptions: vec![],
            restrictions: vec![],
            activation_ban: None,
            attachments: vec![],
            attached_to: None,
            attached_player: None,
            marked_damage: Quantity::zero(),
            plus_one_counters: Quantity::zero(),
            loyalty_counters: Quantity::zero(),
            loyalty_used_this_turn: false,
            counters: vec![],
            attack_ready: false,
            designations: Default::default(),
            tapped: false,
            phased_out: false,
        });
    }
    let attached_to = object
        .attached_to
        .and_then(AttachmentHost::object)
        .filter(|t| txn.current(*t).is_ok())
        .map(&handle)
        .transpose()?;
    let mut attachments: Vec<_> = match index {
        Some(index) if index.attachments.is_empty() => Vec::new(),
        Some(index) => index
            .attachments
            .get(&object.id)
            .into_iter()
            .flatten()
            .map(|id| handle(*id))
            .collect::<Result<_, _>>()?,
        None => txn
            .state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == Zone::Battlefield
                    && o.attached_to == Some(AttachmentHost::Object(object.id))
            })
            .map(|o| handle(o.id))
            .collect::<Result<_, _>>()?,
    };
    attachments.sort_unstable();
    // Same position as the unshared projection: after this viewer's
    // attachment handles and before its own handle.
    let ObjectCore {
        faces,
        keywords,
        protection_qualities,
        keyword_changes,
        granted,
        statics,
        restrictions,
        activation_ban,
        token,
        copied_oracle_id,
        copy_exceptions,
        gained,
        mana_ability_used,
        characteristics,
        names,
        designations,
    } = match cores {
        Some(cores) => {
            let mut cores = cores.borrow_mut();
            if let Some(core) = cores.get(&object.id) {
                core.as_ref().clone()
            } else {
                let core = txn.object_core(object, index)?;
                Arc::make_mut(&mut cores).insert(object.id, Arc::new(core.clone()));
                core
            }
        }
        None => txn.object_core(object, index)?,
    };
    let mut offered = granted
        .into_iter()
        .map(|(grant, ability, text)| {
            let id = grant.try_map_handles(&handle, &effect_handle)?;
            Ok((grant, id, ability, text))
        })
        .collect::<Result<Vec<_>, String>>()?;
    ability_layers::order_grant_offers(txn, &mut offered, |(grant, id, _, _)| {
        Some((*grant, id.grantor().cloned()))
    });
    let identified = txn.object_identity_visible(viewer, object);
    // CR 607.2a, 406.3: a face-up exiled card names the permanent it is
    // linked to; a face-down or unidentified row leaks nothing.
    let exiled_by = if object.zone == Zone::Exile && object.face_down.is_none() && identified {
        txn.readable_link_source(object.id)
            .map(&handle)
            .transpose()?
    } else {
        None
    };
    Ok(VisibleObject {
        entry_selection: object.entry_selection.clone(),
        faces: faces.filter(|_| identified),
        face_down: object.face_down.is_some(),
        exiled_by,
        exile_permission: visible_exile_permission(object),
        phased_out: object.phased_out.is_some(),
        entered_this_turn: object.battlefield_entry_turn == Some(txn.state.rules.turn.number),
        attached_to,
        attached_player: object.attached_to.and_then(AttachmentHost::player),
        attachments,
        keywords,
        protection_qualities,
        keyword_changes,
        granted_abilities: offered
            .into_iter()
            .map(|(_, id, ability, text)| mtg_view::VisibleGrantedAbility { id, ability, text })
            .collect(),
        statics,
        restrictions,
        activation_ban,
        token,
        // CR 708.2a: the printed card a copy shows goes with identity, like
        // `oracle_id` and `faces`.
        copied_oracle_id: copied_oracle_id.filter(|_| identified),
        gained_abilities: gained.into_iter().filter(|_| identified).collect(),
        copy_exceptions: copy_exceptions.into_iter().filter(|_| identified).collect(),
        mana_ability_used,
        plus_one_counters: object.plus_one_counters.clone(),
        loyalty_counters: object.loyalty_counters.clone(),
        loyalty_used_this_turn: object.loyalty_used_turn == Some(txn.state.rules.turn.number),
        counters: object
            .counters
            .iter()
            .map(|stack| mtg_view::VisibleCounter {
                kind: stack.kind.clone(),
                count: stack.count.clone(),
            })
            .collect(),
        characteristics: Some(characteristics),
        // CR 201.2, 708.5: names are published with identity. An
        // unidentified object is face down and has none (CR 708.2a).
        names: Some(if identified { names } else { vec![] }),
        marked_damage: object.marked_damage.clone(),
        attack_ready: object.attack_ready,
        handle: handle(object.id)?,
        // CR 707.2, 111.13: a copy of a spell is not a token until it becomes
        // a permanent, so while `token` is unpublished its row names the
        // printed card whose values it has; none for a copy of a face-down
        // spell (CR 708.2). Where `token` is published it alone names the
        // copied card, and a token's own made-up id is never published.
        oracle_id: match txn.state.rules.tokens.get(&object.id.card) {
            _ if !identified => String::new(),
            None => physical.oracle_id.clone(),
            Some(copy) if !copy.is_token(object) => {
                copy.spec.copied_oracle_id().unwrap_or_default().to_owned()
            }
            Some(_) => String::new(),
        },
        owner: physical.owner,
        controller: object.controller,
        zone: object.zone,
        designations,
        tapped: object.tapped,
    })
}
fn visible_exile_permission(object: &Object) -> Option<mtg_view::VisibleExilePermission> {
    object
        .exile_permission
        .map(|grant| mtg_view::VisibleExilePermission {
            player: grant.player,
            designation: grant.designation,
            after_turn: grant.after_turn,
        })
}
fn visible_faces(txn: &RulesTxn, object: &Object) -> Result<Option<VisibleFaces>, String> {
    // CR 707.8: an entry copy has one face, which `names` and
    // `copied_oracle_id` identify; the physical card's faces stay its own.
    let definition = txn.physical_definition(object.id.card)?;
    Ok(definition.back_face.as_ref().map(|back| VisibleFaces {
        layout: definition.layout,
        front_name: definition.name.clone(),
        back_name: back.name.clone(),
        active_face: (definition.layout != FaceLayout::Split || object.zone == Zone::Stack)
            .then(|| object.face()),
    }))
}
/// CR 613.1f, 707.2: compare membership without disturbing the layer order.
fn keyword_difference(left: &[KeywordAbility], right: &[KeywordAbility]) -> Vec<KeywordAbility> {
    let mut difference: Vec<_> = left
        .iter()
        .copied()
        .filter(|k| !right.contains(k))
        .collect();
    difference.sort_unstable();
    difference.dedup();
    difference
}

/// CR 702.16a, 613.1f, 707.2: `left`'s qualities absent from `right`, in
/// `left`'s order.
fn quality_difference(left: &[Pred], right: &[Pred]) -> Vec<Pred> {
    let mut difference: Vec<Pred> = vec![];
    for quality in left {
        if !right.contains(quality) && !difference.contains(quality) {
            difference.push(quality.clone());
        }
    }
    difference
}

fn object_core(
    txn: &RulesTxn,
    object: &Object,
    index: Option<&ProjectionIndex>,
) -> Result<ObjectCore, String> {
    let static_sources = index.map(|index| index.static_sources.as_slice());
    let definition = txn.copiable_definition(object.id)?;
    // CR 702.26b, 708.2, 613.1f: the same active printed text feeds
    // static rows and the public token proofs for every viewer.
    let printed_active = object.present_on_battlefield()
        && object.face_down.is_none()
        && !txn.printed_abilities_lost_with_sources(object.id, static_sources)?;
    let token = if let Some(token) = txn
        .state
        .rules
        .tokens
        .get(&object.id.card)
        .filter(|t| t.is_token(object))
    {
        let printed_recipe = match &token.spec {
            super::super::tokens::TokenTemplate::Recipe(recipe)
                if printed_active && recipe.abilities.matches(definition) =>
            {
                Some(recipe)
            }
            _ => None,
        };
        Some(VisibleToken {
            name: token.generated_definition()?.name.clone(),
            keywords: token.generated_definition()?.keywords.clone(),
            quiet: printed_recipe.is_some_and(|recipe| {
                recipe.abilities.static_abilities.is_empty()
                    && recipe.abilities.triggered.is_empty()
            }),
            mana_template: printed_recipe
                .filter(|recipe| !recipe.abilities.mana_abilities.is_empty())
                .and_then(mtg_contracts::PredefinedToken::of),
            // CR 708.2: a face-down token shows no printing.
            creator_oracle_id: if object.face_down.is_some() {
                None
            } else {
                txn.token_creator_oracle_id(token)?
            },
        })
    } else {
        None
    };
    // CR 707.2, 707.3, 613.2a: the printed card a copy's values came from:
    // what a copy effect it has now reads, or a token or spell copy's saved
    // card.
    let copied_oracle_id = if txn.effective_copy(object).is_some() {
        txn.copied_oracle_id(&txn.copiable_values(CopiableView::Live(object.id))?)?
    } else {
        txn.state
            .rules
            .tokens
            .get(&object.id.card)
            .and_then(|copy| copy.spec.copied_oracle_id().map(str::to_owned))
    };
    // CR 707.9: a copy effect's exceptions, or a token copy's inherited
    // and own ones.
    let copy_exceptions = match txn.effective_copy(object) {
        Some(copy) => copy.changes().to_vec(),
        None => match txn.state.rules.tokens.get(&object.id.card) {
            Some(token) => tokens::token_copy_exceptions(txn, object.id.card, token)?,
            None => vec![],
        },
    };
    // CR 708.2a, 707.9a: both reads use the face-down values or the
    // copied face with its exceptions, even for a viewer who knows the card.
    let (keywords, protection_qualities, keyword_changes) = if object.zone == Zone::Battlefield {
        let held = attachments::current_abilities(txn, object.id, static_sources)?;
        let current = held.keywords;
        let copiable = txn.copiable_keywords(object.id)?;
        // CR 702.16a, 708.2: a face-down permanent shows no quality.
        let qualities = if object.face_down.is_some() {
            vec![]
        } else {
            held.qualities
        };
        let printed: &[_] = match object.face_down {
            Some(_) => &[],
            None => &txn.copiable_definition(object.id)?.protection_qualities,
        };
        let changes = mtg_view::VisibleKeywordChanges {
            gained: keyword_difference(&current, &copiable),
            lost: keyword_difference(&copiable, &current),
            gained_qualities: quality_difference(&qualities, printed),
            lost_qualities: quality_difference(printed, &qualities),
        };
        let changed = !(changes.gained.is_empty()
            && changes.lost.is_empty()
            && changes.gained_qualities.is_empty()
            && changes.lost_qualities.is_empty());
        (current, qualities, changed.then_some(changes))
    } else {
        (vec![], vec![], None)
    };
    Ok(ObjectCore {
        copy_exceptions,
        names: txn
            .object_names(object)?
            .into_iter()
            .map(str::to_owned)
            .collect(),
        faces: txn.visible_faces(object)?,
        keywords,
        protection_qualities,
        keyword_changes,
        restrictions: if object.present_on_battlefield() {
            let current: Vec<_> = txn
                .creature_restrictions_with_sources(object.id, static_sources)?
                .collect();
            [
                CreatureRestriction::CantAttack,
                CreatureRestriction::CantBeBlocked,
                CreatureRestriction::CantAttackOrBlock,
                CreatureRestriction::CantBlock,
            ]
            .into_iter()
            .filter(|r| current.contains(r))
            .collect()
        } else {
            vec![]
        },
        // CR 602.5, 109.2: battlefield permanents only; the reader returns
        // none elsewhere.
        activation_ban: txn.activation_ban_with_sources(object.id, static_sources)?,
        token,
        copied_oracle_id,
        // CR 707.9a: abilities copy exceptions added, by their printed card.
        gained: txn
            .gained_abilities(object)
            .iter()
            .map(|ability| {
                Ok(mtg_view::VisibleGainedAbility {
                    oracle_id: txn.key_oracle_id(ability.key)?.unwrap_or_default(),
                    face: ability.key.face(),
                    index: ability.index,
                })
            })
            .collect::<Result<_, String>>()?,
        granted: txn
            .granted_abilities(object.id, static_sources)?
            .into_iter()
            .map(|(grant, ability)| {
                let own = ability_layers::grant_source(txn, grant) == Some(object.id);
                (grant, ability.clone(), txn.granted_line(grant, None, own))
            })
            .collect(),
        statics: if printed_active {
            static_rows(definition)
        } else {
            vec![]
        },
        mana_ability_used: definition
            .mana_abilities
            .first()
            .and_then(|a| a.restriction.map(|_| txn.mana_ability_used(object.id))),
        characteristics: txn.characteristics_with_sources(object.id, static_sources)?,
        designations: txn.object_designations_with_sources(object, static_sources)?,
    })
}
fn visible_stack(
    txn: &RulesTxn,
    viewer: PlayerId,
    index: usize,
) -> Result<VisibleStackEntry, String> {
    txn.project_stack_entry(viewer, index)
}

type StackIdentity<H, O, E> = (
    Option<O>,
    Option<VisibleAbility<H, O, E>>,
    Option<VisibleTriggered<H, O, E>>,
    bool,
);

/// How a stack item names its ability's source; nothing for a spell or a
/// sourceless ability.
#[derive(Default)]
pub(in crate::engine) struct AbilitySource {
    pub(in crate::engine) oracle_id: Option<String>,
    /// A token source's name, when `oracle_id` names no printed card.
    pub(in crate::engine) name: Option<String>,
    /// The creator of the token whose values gave `name`.
    creator_oracle_id: Option<String>,
}

pub(in crate::engine) fn stack_ability_source(
    txn: &RulesTxn,
    instance: &StackInstance,
) -> Result<AbilitySource, String> {
    let Some(source) = instance.source.filter(|_| !instance.kind.is_spell()) else {
        return Ok(AbilitySource::default());
    };
    let oracle_id = match instance.kind {
        // CR 113.7a, 707.9a: a printed ability names the card whose values
        // it was activated from, which a copy exception's ability is
        // printed on.
        StackKind::Activated {
            ability: ActivatedAbilityIdentity::Printed { .. },
            ..
        } => txn
            .key_oracle_id(instance.program_key()?)?
            .unwrap_or_default(),
        _ => txn.visible_ability_oracle_id(source)?.into(),
    };
    let kept = instance.source_facts.as_ref();
    let name = txn.visible_ability_source_name(&oracle_id, source, kept)?;
    Ok(AbilitySource {
        // CR 708.2: only values that name a token name its creator.
        creator_oracle_id: match name {
            Some(_) => txn.source_creator_oracle_id(source, kept)?,
            None => None,
        },
        name: name.map(str::to_owned),
        oracle_id: Some(oracle_id),
    })
}

/// CR 602.2a, 603.3: the viewer's stack identity is available before targets and costs are chosen.
pub(super) fn stack_identity<
    H: for<'a> From<&'a HandleId<b's'>>,
    O: for<'a> From<&'a HandleId<b'o'>>,
    E: for<'a> From<&'a HandleId<b'e'>>,
>(
    txn: &RulesTxn,
    viewer: PlayerId,
    instance: &StackInstance,
) -> Result<StackIdentity<H, O, E>, String> {
    let AbilitySource {
        oracle_id,
        name: source_name,
        creator_oracle_id,
    } = stack_ability_source(txn, instance)?;
    let (spell, ability, triggered) = match &instance.kind {
        StackKind::Spell => (
            Some(
                txn.object_handle_id(viewer, instance.source_id()?)
                    .map(O::from)?,
            ),
            None,
            None,
        ),
        StackKind::Triggered {
            ability,
            source_handles,
            grantor,
            ..
        } => (
            None,
            None,
            Some(VisibleTriggered {
                handle: H::from(txn.stack_handle_id(viewer, instance.id)?),
                source: instance
                    .source
                    .map(|source| -> Result<_, String> {
                        Ok(VisibleTarget {
                            legal: None,
                            announced: source_handles
                                .get(viewer.0 as usize)
                                .ok_or("missing triggered source reference")?
                                .into(),
                            current: txn.object_handle_id(viewer, source).map(O::from).ok(),
                        })
                    })
                    .transpose()?,
                oracle_id,
                source_name,
                creator_oracle_id,
                ability: txn.visible_trigger_ability(*ability, grantor.as_deref(), viewer)?,
                text: txn.stack_ability_line(instance).map(Into::into),
            }),
        ),
        StackKind::Activated {
            ability,
            source_handles,
            grantor,
            ..
        } => (
            None,
            Some(VisibleAbility {
                handle: H::from(txn.stack_handle_id(viewer, instance.id)?),
                source: VisibleTarget {
                    legal: None,
                    announced: source_handles
                        .get(viewer.0 as usize)
                        .ok_or("missing announced ability source")?
                        .into(),
                    current: txn
                        .object_handle_id(viewer, instance.source_id()?)
                        .map(O::from)
                        .ok(),
                },
                oracle_id: oracle_id.ok_or("this ability has no source")?,
                source_name,
                creator_oracle_id,
                // CR 113.7a: the grantor as announced; it may have left.
                ability: match ability {
                    ActivatedAbilityIdentity::Printed { index } => {
                        ActivatedAbilityIdentity::Printed { index: *index }
                    }
                    ActivatedAbilityIdentity::Granted { grant } => {
                        ActivatedAbilityIdentity::Granted {
                            grant: announced_grant(
                                *grant,
                                grantor.as_deref().map(|record| &record.grantor),
                                viewer,
                            )?,
                        }
                    }
                    ActivatedAbilityIdentity::Gained { .. } => {
                        return Err("a stack item holds a gained ability".into());
                    }
                },
                text: txn.stack_ability_line(instance).map(Into::into),
            }),
            None,
        ),
    };
    // CR 707.10: neither spell nor ability copies are cast or activated.
    let copy = txn.is_spell_copy(instance) || instance.copy_of.is_some();
    Ok((spell, ability, triggered, copy))
}

fn project_stack_entry<
    H: for<'a> From<&'a HandleId<b's'>>,
    O: for<'a> From<&'a HandleId<b'o'>>,
    E: for<'a> From<&'a HandleId<b'e'>>,
>(
    txn: &RulesTxn,
    viewer: PlayerId,
    index: usize,
) -> Result<VisibleStackEntry<H, O, E>, String> {
    let instance = txn
        .state
        .rules
        .stack
        .get(index)
        .ok_or("missing stack projection row")?;
    let announced = instance
        .announced_targets
        .get(viewer.0 as usize)
        .ok_or("missing announcement viewer")?;
    // CR 608.2b. Reuse the resolution predicates, keeping presence separate
    // from legality. Mixed announcements interleave two dense columns.
    let (mut stack_legal, mut entity_legal) = (Vec::new(), Vec::new());
    if !instance.stack_targets.is_empty() || !instance.entity_targets.is_empty() {
        let bindings =
            choices::target_bindings(txn.program_for(instance)?, txn.bound_target_count(instance))?;
        for ((_, route, _), legal) in bindings.zip(txn.announced_target_legality(instance)?) {
            if matches!(route, TargetRoute::Stack | TargetRoute::StackOrBattlefield) {
                stack_legal.push(legal);
            } else {
                entity_legal.push(legal);
            }
        }
    }
    let targets = instance
        .targets
        .iter()
        .enumerate()
        .map(|(slot, target)| {
            Ok(VisibleTarget {
                legal: Some(txn.object_target_legal(instance, slot, *target)?),
                announced: announced
                    .get(slot)
                    .ok_or("missing announced target handle")?
                    .into(),
                current: txn.object_handle_id(viewer, *target).map(O::from).ok(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let (spell, ability, triggered, copy) = stack_identity(txn, viewer, instance)?;
    let stack_targets = instance
        .stack_targets
        .iter()
        .enumerate()
        .map(|(slot, target)| {
            Ok(VisibleStackTarget {
                legal: *stack_legal
                    .get(slot)
                    .ok_or("missing stack target legality")?,
                announced: H::from(
                    instance
                        .announced_stack_targets
                        .get(viewer.0 as usize)
                        .and_then(|entries| entries.get(slot))
                        .ok_or("missing announced stack target")?,
                ),
                current: txn.stack_handle_id(viewer, *target).ok().map(H::from),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let entity_targets = instance
        .entity_targets
        .iter()
        .enumerate()
        .map(|(slot, target)| match target {
            TargetEntity::Player { player } => Ok(VisibleEntityTarget::Player { player: *player }),
            TargetEntity::Object { object } => Ok(VisibleEntityTarget::Object {
                object: VisibleTarget {
                    legal: Some(
                        *entity_legal
                            .get(slot)
                            .ok_or("missing entity target legality")?,
                    ),
                    announced: instance
                        .announced_entity_targets
                        .get(viewer.0 as usize)
                        .and_then(|row| row.get(slot))
                        .and_then(Option::as_ref)
                        .ok_or("missing entity announcement")?
                        .into(),
                    current: txn.object_handle_id(viewer, *object).map(O::from).ok(),
                },
            }),
        })
        .collect::<Result<Vec<_>, String>>()?;
    let (chosen_modes, chosen_mode_labels) = txn.announced_modes(instance)?.unzip();
    let paid = |item: &PaidPermanent| -> Result<_, String> {
        Ok(VisiblePaidObject {
            handle: O::from(
                item.handles[viewer.0 as usize]
                    .as_ref()
                    .ok_or("missing payment handle")?,
            ),
            name: item.name.clone(),
        })
    };
    let rows = |items: &[PaidPermanent]| items.iter().map(paid).collect::<Result<_, String>>();
    // CR 707.10: a copy keeps the creatures that convoked the original, but
    // nothing was paid for it.
    let convoked =
        !instance.convoked_by.is_empty() && instance.paid.is_some() && !txn.is_spell_copy(instance);
    let paid_costs = if convoked || instance.paid_costs.is_some() {
        let costs = instance.paid_costs.as_deref();
        Some(VisiblePaidCosts {
            convoked_by: if convoked {
                rows(&instance.convoked_by)?
            } else {
                vec![]
            },
            returned: rows(costs.map_or(&[], |costs| &costs.returned))?,
            sacrificed: rows(costs.map_or(&[], |costs| &costs.sacrificed))?,
        })
    } else {
        None
    };
    let (tax, cost_changes) = instance
        .cost_lock
        .as_ref()
        .map(|lock| {
            let (increases, changes) = lock.reasons();
            let tax = (*increases != Quantity::zero()).then(|| increases.clone());
            let rows = changes
                .iter()
                .map(|row| VisibleCostChange {
                    source: row.handles[viewer.0 as usize].as_ref().map(O::from),
                    gone: txn.current(row.source).is_err(),
                    change: row.change.clone(),
                })
                .collect();
            (tax, rows)
        })
        .unwrap_or_default();
    Ok(VisibleStackEntry {
        bound: instance
            .bound
            .as_deref()
            .and_then(publish::StackBound::payment)
            .and_then(|bound| bound.project(txn, viewer, instance)),
        event_reads: match instance.bound.as_deref() {
            Some(publish::StackBound::Trigger(reads)) => reads.project(txn, viewer),
            _ => vec![],
        },
        cost_changes,
        tax,
        paid_costs,
        mode_mask: chosen_modes
            .as_ref()
            .map(|modes| modes.iter().fold(0, |mask, &index| mask | (1 << index))),
        chosen_modes,
        chosen_mode_labels: chosen_mode_labels.unwrap_or_default(),
        selected_additional_costs: decision_context::announced_costs(txn, instance)?,
        x: instance.x.clone(),
        divided: instance.divided.clone(),
        hybrid_colors: instance.hybrid_colors.clone(),
        mana_value: (instance.kind.is_spell()
            && !txn.is_face_down(instance.source_id()?)
            && (instance.x.is_some()
                || txn
                    .physical_definition(instance.source_id()?.card)?
                    .back_face
                    .is_some()))
        .then(|| txn.stack_mana_value(instance))
        .transpose()?,
        triggered,
        entity_targets,
        handle: { Some(H::from(txn.stack_handle_id(viewer, instance.id)?)) },
        stack_targets,
        spell,
        ability,
        player_targets: instance.player_targets.clone(),
        controller: instance.controller,
        cast_complete: txn.stack_entry_complete(instance),
        copy,
        flashback: casting::cast_with_flashback(txn, instance),
        permission_oracle_id: if instance.kind.is_spell() && !copy {
            casting::permission_oracle_id(
                txn,
                instance.play_permission.as_ref(),
                Some(instance.source_id()?.card),
            )
        } else {
            None
        },
        cant_be_countered: txn.spell_cannot_be_countered(instance)?,
        targets,
    })
}
fn blank_view(txn: &RulesTxn, viewer: PlayerId) -> Result<PermittedView, String> {
    let decider = txn.state.rules.frame.decider(txn)?;
    txn.view_header(viewer, decider.as_ref())
}
/// CR 101.4, 608.2d: an open APNAP choice among public objects, shown only
/// while chooser and member are live and every announced pick is a current
/// object the viewer can see; else the seat that owes a decision whose
/// existence is public, choosing for themselves. An unseen pick drops the
/// whole kernel answer, so `fate` is present only with picks. `paying` is
/// read from the frame alone, the same in both answers.
fn view_choosing<O: for<'a> From<&'a HandleId<b'o'>>>(
    txn: &RulesTxn,
    viewer: PlayerId,
    decider: Option<&Decider>,
) -> Option<VisibleChoosing<O>> {
    let rules = &txn.state.rules;
    let paying = rules.frame.pays_cost(&rules.frames);
    let kernel = || {
        let Frame::Kernel { task } = &txn.state.rules.frame else {
            return None;
        };
        let choice = task.public_choice()?;
        let (chooser, member) = (choice.chooser, choice.member);
        (txn.is_live(chooser) && txn.is_live(member)).then_some(())?;
        let picks = choice
            .picks
            .iter()
            .map(|&(p, o)| {
                let seen =
                    txn.is_live(p) && txn.current(o).is_ok_and(|ob| txn.visible_to(viewer, ob));
                seen.then_some(())?;
                Some((p, O::from(txn.object_handle_id(viewer, o).ok()?)))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(VisibleChoosing {
            chooser,
            member,
            fate: (!picks.is_empty()).then_some(choice.fate),
            answers: choice.answers,
            picks,
            paying,
        })
    };
    kernel().or_else(|| {
        let decider = decider.filter(|_| txn.state.rules.frame.announces_decider())?;
        Some(VisibleChoosing {
            chooser: decider.player,
            member: decider.player,
            answers: vec![],
            picks: vec![],
            fate: None,
            paying,
        })
    })
}
fn view_header<O: for<'a> From<&'a HandleId<b'o'>>>(
    txn: &RulesTxn,
    viewer: PlayerId,
    decider: Option<&Decider>,
) -> Result<PermittedView<O>, String> {
    view_header_with(txn, viewer, decider, txn.live_players(), true)
}
fn view_header_with<O: for<'a> From<&'a HandleId<b'o'>>>(
    txn: &RulesTxn,
    viewer: PlayerId,
    decider: Option<&Decider>,
    live_turn_order: Vec<PlayerId>,
    include_commanders: bool,
) -> Result<PermittedView<O>, String> {
    if viewer.0 >= 4 {
        return Err("invalid viewer".into());
    }
    Ok(PermittedView {
        known_searched_hand: txn.known_hand_rows(viewer)?,
        known_library_positions: txn.known_library_positions(viewer)?,
        revealed_library_cards: txn.revealed_library_cards()?,
        revealed_face_down: txn.state.knowledge.visibility[viewer.0 as usize]
            .revealed_face_down
            .clone(),
        choosing: txn.view_choosing(viewer, decider),
        setup: txn.visible_setup(),
        effects: vec![],
        random_outcomes: txn.random_outcomes(viewer)?,
        votes: txn.votes(viewer),
        emblems: txn
            .state
            .rules
            .emblems
            .iter()
            .map(|emblem| emblems::visible(txn, emblem))
            .collect::<Result<_, String>>()?,
        combat: txn
            .state
            .rules
            .combat
            .iter()
            .map(|a| {
                Ok(VisibleAttacker {
                    attacker: txn.object_handle_id(viewer, a.attacker).map(O::from)?,
                    defender: a.defender,
                    defender_removed: a.defender_removed
                        || a.planeswalker
                            .is_some_and(|target| !txn.is_battlefield_planeswalker(target)),
                    planeswalker: a
                        .planeswalker
                        .filter(|target| {
                            !a.defender_removed && txn.is_battlefield_planeswalker(*target)
                        })
                        .map(|target| txn.object_handle_id(viewer, target).map(O::from))
                        .transpose()?,
                    blocked: a.blocked,
                    blockers: a
                        .blockers
                        .iter()
                        .map(|b| txn.object_handle_id(viewer, *b).map(O::from))
                        .collect::<Result<_, _>>()?,
                })
            })
            .collect::<Result<_, String>>()?,
        viewer,
        active: txn.state.rules.active,
        turn_owner: txn.state.rules.turn_owner,
        turn: txn.state.rules.turn.clone(),
        live_turn_order,
        commanders: if include_commanders {
            txn.state
                .rules
                .commanders
                .records
                .iter()
                .enumerate()
                .map(|(index, (card, history))| {
                    Ok(VisibleCommander {
                        designation: format!("v{}-c{index}", viewer.0),
                        oracle_id: txn.state.rules.cards[card].oracle_id.clone(),
                        next_tax: txn.state.rules.commanders.tax(*card, history.owner)?,
                        history: history.clone(),
                    })
                })
                .collect::<Result<_, String>>()?
        } else {
            vec![]
        },
        passed: txn.state.rules.passes.clone(),
        priority: matches!(txn.state.rules.frame, Frame::Priority)
            .then_some(txn.state.rules.priority),
        players: vec![],
        objects: vec![],
        stack: vec![],
    })
}
fn order_view_objects(view: &mut PermittedView) {
    // CR 406.3: this index groups exiled cards by owner without giving
    // their positions in the physical object table.
    for player in &mut view.players {
        player.exile.sort_by(|a, b| a.0.cmp(&b.0));
    }
    view.objects.sort_by(|a, b| a.handle.0.cmp(&b.handle.0));
}
#[cfg(debug_assertions)]
fn permitted_view(
    txn: &RulesTxn,
    viewer: PlayerId,
    index: &ProjectionIndex,
    effects: &[EffectKey],
    visible: &[&Object],
) -> Result<PermittedView, String> {
    let mut view = txn.blank_view(viewer)?;
    view.effects = txn.visible_effects_from(viewer, effects)?;
    for player in 0..4 {
        view.players
            .push(project_player(txn, viewer, PlayerId(player), Some(index))?);
    }
    for object in visible {
        let object: VisibleObject =
            txn.project_visible_object(viewer, object, Some(index), None)?;
        if object.zone == Zone::Exile {
            view.players[object.owner.0 as usize]
                .exile
                .push(object.handle.clone());
        }
        view.objects.push(object);
    }
    for index in 0..txn.state.rules.stack.len() {
        view.stack.push(txn.visible_stack(viewer, index)?);
    }
    RulesTxn::order_view_objects(&mut view);
    Ok(view)
}
/// True when `row` caches no foreign object or effect handles (any `H` other
/// than `row.handle`, or any `E`). Exhaustive over `VisibleObject` so any new
/// handle field must be classified before it can bypass CR 400.7 invalidation.
fn row_has_no_foreign_handles(row: &VisibleObject<HandleId<b'o'>, HandleId<b'e'>>) -> bool {
    let VisibleObject {
        exiled_by,
        attached_to,
        attachments,
        granted_abilities,
        handle: _,
        faces: _,
        face_down: _,
        exile_permission: _,
        phased_out: _,
        entry_selection: _,
        entered_this_turn: _,
        mana_ability_used: _,
        attached_player: _,
        keywords: _,
        protection_qualities: _,
        keyword_changes: _,
        statics: _,
        gained_abilities: _,
        copy_exceptions: _,
        restrictions: _,
        activation_ban: _,
        token: _,
        plus_one_counters: _,
        loyalty_counters: _,
        loyalty_used_this_turn: _,
        counters: _,
        characteristics: _,
        names: _,
        marked_damage: _,
        attack_ready: _,
        oracle_id: _,
        copied_oracle_id: _,
        owner: _,
        controller: _,
        zone: _,
        designations: _,
        tapped: _,
    } = row;
    exiled_by.is_none()
        && attached_to.is_none()
        && attachments.is_empty()
        && granted_abilities.is_empty()
}
struct ViewReuse<'a> {
    clean_except: Option<&'a BTreeSet<CardId>>,
    turn_changed: bool,
    same_handles: bool,
    reuse_commanders: bool,
    player_clean: [bool; 4],
    live_turn_order: &'a [PlayerId],
}
fn stored_view(
    txn: &RulesTxn,
    viewer: PlayerId,
    (index, cores): (&ProjectionIndex, &ObjectCores),
    effects: &[EffectKey],
    visible_len: usize,
    reuse: ViewReuse<'_>,
    decider: Option<&Decider>,
) -> Result<StoredPermittedView, String> {
    let knowledge = txn
        .state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .ok_or("invalid viewer")?;
    let last_view = knowledge
        .last_view
        .as_ref()
        .filter(|last| last.viewer == viewer);
    let reuse_commanders = reuse.reuse_commanders && last_view.is_some();
    let mut header = view_header_with(
        txn,
        viewer,
        decider,
        reuse.live_turn_order.to_vec(),
        !reuse_commanders,
    )?;
    let commanders = if let Some(last) = last_view.filter(|_| reuse_commanders) {
        stored_history::StoredCommanders::Reused(last.commanders.clone())
    } else {
        stored_history::StoredCommanders::Fresh(std::mem::take(&mut header.commanders))
    };
    let effects = txn.visible_effects_from(viewer, effects)?;
    let linked_exile_empty = txn.state.rules.linked_exile.is_empty();
    let fast_objects = if let Some(dirty) = reuse.clean_except
        && !reuse.turn_changed
        && reuse.same_handles
        && linked_exile_empty
        && let Some(last) = last_view
        && last.objects.len() == visible_len
        && last.objects.len() == knowledge.handles.entries.len()
        && last.players.len() == 4
        && dirty.len() * 2 <= last.objects.len().max(1)
    {
        if dirty.is_empty() {
            Some(stored_history::StoredObjects::Reused(last.objects.clone()))
        } else {
            let mut patches: Vec<(usize, stored_history::StoredObject)> = Vec::new();
            let mut fallback = false;
            for &card in dirty {
                let Some(object) = txn.state.rules.objects.get(&card) else {
                    continue;
                };
                let Some(handle) = knowledge.handles.handle_for(object.id) else {
                    continue;
                };
                let Ok(pos) = last.objects.binary_search_by(|row| row.handle.cmp(handle)) else {
                    fallback = true;
                    break;
                };
                let old_row = &last.objects[pos];
                let updated =
                    project_or_reuse_stored_object(txn, viewer, object, index, cores, old_row)?;
                if !Arc::ptr_eq(&updated.0, &old_row.0) {
                    if (old_row.zone == Zone::Exile) != (updated.zone == Zone::Exile)
                        || (updated.zone == Zone::Exile && old_row.owner != updated.owner)
                    {
                        fallback = true;
                        break;
                    }
                    patches.push((pos, updated));
                }
            }
            if fallback {
                None
            } else if patches.is_empty() {
                Some(stored_history::StoredObjects::Reused(last.objects.clone()))
            } else {
                let mut objects = last.objects.rows.clone();
                for (pos, row) in patches {
                    objects[pos] = row;
                }
                Some(stored_history::StoredObjects::Fresh(objects))
            }
        }
    } else {
        None
    };
    let (players, objects) = if let Some(objects) = fast_objects {
        let last = last_view.expect("fast_objects requires last_view");
        let players = if reuse.player_clean.iter().all(|&clean| clean) {
            stored_history::StoredPlayers::Reused(last.players.clone())
        } else {
            let mut stored = Vec::with_capacity(4);
            let mut all_reused = true;
            for seat in 0..4usize {
                let old_row = &last.players[seat];
                if reuse.player_clean[seat] {
                    stored.push(old_row.clone());
                } else {
                    let mut projected =
                        project_player(txn, viewer, PlayerId(seat as u8), Some(index))?;
                    projected.exile = old_row.exile.clone();
                    if old_row.0.value == projected {
                        stored.push(old_row.clone());
                    } else {
                        all_reused = false;
                        stored.push(stored_history::StoredPlayer::new(projected));
                    }
                }
            }
            if all_reused {
                stored_history::StoredPlayers::Reused(last.players.clone())
            } else {
                stored_history::StoredPlayers::Fresh(stored)
            }
        };
        (players, objects)
    } else {
        let mut raw_players = Vec::with_capacity(4);
        for player in 0..4 {
            raw_players.push(project_player(txn, viewer, PlayerId(player), Some(index))?);
        }
        // The handle map is ordered by handle and names every visible
        // object, so walking it yields the rows already in view order.
        let mut objects = Vec::with_capacity(visible_len);
        let mut previous = last_view
            .into_iter()
            .flat_map(|view| view.objects.iter())
            .peekable();
        let turn_number = txn.state.rules.turn.number;
        for (handle, id) in knowledge.handles.entries.iter() {
            let Some(object) = txn
                .state
                .rules
                .objects
                .get(&id.card)
                .filter(|object| object.id == *id)
            else {
                continue;
            };
            while previous.peek().is_some_and(|row| row.handle < *handle) {
                previous.next();
            }
            let old = previous.next_if(|row| row.handle == *handle);
            let row = match old {
                Some(row)
                    if reuse
                        .clean_except
                        .is_some_and(|dirty| !dirty.contains(&id.card))
                        && (!reuse.turn_changed
                            || (!row.entered_this_turn
                                && !row.loyalty_used_this_turn
                                && object.battlefield_entry_turn != Some(turn_number)
                                && object.loyalty_used_turn != Some(turn_number)))
                        && row_has_no_foreign_handles(row)
                        && object.attached_to.is_none()
                        && !index.attachments.contains_key(id)
                        && (object.zone != Zone::Exile || linked_exile_empty)
                        && object.exiled_face_down.is_none()
                        && object.face_down.is_none() =>
                {
                    row.clone()
                }
                Some(row) => {
                    project_or_reuse_stored_object(txn, viewer, object, index, cores, row)?
                }
                None => {
                    let projected: VisibleObject<HandleId<b'o'>, HandleId<b'e'>> =
                        txn.project_visible_object(viewer, object, Some(index), Some(cores))?;
                    stored_history::StoredObject::new(projected)
                }
            };
            if row.zone == Zone::Exile {
                raw_players
                    .get_mut(row.owner.0 as usize)
                    .ok_or("invalid exile owner")?
                    .exile
                    .push(handle.clone());
            }
            objects.push(row);
        }
        if objects.len() != visible_len {
            return Err("object is not visible to this viewer".into());
        }
        let players = match last_view {
            Some(last)
                if last.players.len() == raw_players.len()
                    && last
                        .players
                        .iter()
                        .zip(&raw_players)
                        .all(|(old, new)| old.0.value == *new) =>
            {
                stored_history::StoredPlayers::Reused(last.players.clone())
            }
            Some(last) => {
                let mut stored = Vec::with_capacity(raw_players.len());
                for (seat, player) in raw_players.into_iter().enumerate() {
                    match last.players.get(seat) {
                        Some(old) if old.0.value == player => stored.push(old.clone()),
                        _ => stored.push(stored_history::StoredPlayer::new(player)),
                    }
                }
                stored_history::StoredPlayers::Fresh(stored)
            }
            None => stored_history::StoredPlayers::Fresh(
                raw_players
                    .into_iter()
                    .map(stored_history::StoredPlayer::new)
                    .collect(),
            ),
        };
        (players, stored_history::StoredObjects::Fresh(objects))
    };
    let mut stack = Vec::with_capacity(txn.state.rules.stack.len());
    for index in 0..txn.state.rules.stack.len() {
        stack.push(txn.project_stack_entry(viewer, index)?);
    }
    Ok(StoredPermittedView::from_rows(
        header, effects, commanders, players, objects, stack, last_view,
    ))
}
fn mark_effect_dirty(
    effect: &ResolvedEffect,
    dirty: &mut BTreeSet<CardId>,
    effect_dirty: &mut BTreeSet<CardId>,
) -> bool {
    match &effect.kind {
        ResolvedEffectKind::Continuous { targets, .. } => {
            for id in targets {
                dirty.insert(id.card);
                effect_dirty.insert(id.card);
            }
            false
        }
        // CR 707.2, 613.2a: a copy effect changes layer-1 copiable values and
        // can add, remove, or replace any static ability on the recipient.
        ResolvedEffectKind::Copy { target, .. } => {
            dirty.insert(target.card);
            effect_dirty.insert(target.card);
            true
        }
        ResolvedEffectKind::ActivationProhibition { target, .. }
        | ResolvedEffectKind::CombatProhibition {
            affects: mtg_contracts::kir::CombatProhibitionScope::Target { target },
            ..
        } => {
            dirty.insert(target.card);
            effect_dirty.insert(target.card);
            false
        }
        ResolvedEffectKind::CombatProhibition {
            affects: mtg_contracts::kir::CombatProhibitionScope::Matching { .. },
            ..
        }
        | ResolvedEffectKind::PlayerRestriction { .. }
        | ResolvedEffectKind::PlayerKeywords { .. }
        | ResolvedEffectKind::MaximumHandSize { .. }
        | ResolvedEffectKind::SpellRule { .. } => true,
        ResolvedEffectKind::RegenerationShield { .. }
        | ResolvedEffectKind::MoveReplacement { .. }
        | ResolvedEffectKind::PreventDamage { .. }
        | ResolvedEffectKind::AdditionalLandPlays { .. }
        | ResolvedEffectKind::DamageCantBePrevented { .. }
        | ResolvedEffectKind::UntapSkip { .. }
        | ResolvedEffectKind::PlayPermission { .. } => false,
    }
}
fn publish_full(
    _txn: &mut RulesTxn,
    decider: Option<&Decider>,
    reference: bool,
) -> Result<ProjectionCache, String> {
    let previous = _txn.published.clone();
    let rules = &_txn.state.rules;
    let mut global_effects_changed = false;
    let mut effect_dirty = BTreeSet::new();
    let raw_dirty = previous
        .as_ref()
        .map(|old| rules.objects.changed_cards(&old.rules.objects));
    let mut dirty = previous.as_ref().zip(raw_dirty.as_ref()).map(|(old, raw)| {
        let mut dirty = raw.clone();
        // CR 701.40b: a manifested permanent's identity is shown while its
        // mana cost is paid to turn it face up.
        dirty.extend(
            [rules, &old.rules]
                .into_iter()
                .filter_map(|rules| face_down::turning_face_up(rules).map(|id| id.card)),
        );
        if rules.mana_ability_uses != old.rules.mana_ability_uses {
            for entry in rules
                .mana_ability_uses
                .symmetric_difference(&old.rules.mana_ability_uses)
            {
                dirty.insert(entry.source.card);
            }
        }
        // CR 613.2a / 611.2c: a resolved effect that begins or ends marks its
        // targeted objects in `effect_dirty` so any static source whose derived
        // layers changed invalidates the layer/row cache; copy, spell-rule, and
        // global prohibition/restriction effects invalidate globally.
        if !Shared::same(&rules.effects, &old.rules.effects) {
            for effect in rules.effects.iter() {
                if !old.rules.effects.contains(effect) {
                    global_effects_changed |=
                        mark_effect_dirty(effect, &mut dirty, &mut effect_dirty);
                }
            }
            for effect in old.rules.effects.iter() {
                if !rules.effects.contains(effect) {
                    global_effects_changed |=
                        mark_effect_dirty(effect, &mut dirty, &mut effect_dirty);
                }
            }
        }
        dirty
    });
    let same_definitions = previous.as_ref().is_some_and(|old| {
        Arc::ptr_eq(&rules.cards, &old.rules.cards) && Arc::ptr_eq(&rules.tokens, &old.rules.tokens)
    });
    let projection = match previous.as_ref().zip(dirty.as_ref()) {
        Some((old, dirty)) if same_definitions => _txn.update_projection_index(old, dirty),
        _ => Arc::new(_txn.projection_index()),
    };
    if _txn.prospective_entry.is_none() {
        let _ = _txn
            .state
            .rules
            .static_source_cache()
            .set(Arc::from(projection.static_sources.as_slice()));
    }
    let summary = _txn.static_summary();
    let tops = visible_tops(_txn)?;
    let has_visible_tops = !tops.is_empty();
    let rules = &_txn.state.rules;
    let turn_changed = previous
        .as_ref()
        .is_none_or(|old| rules.turn.number != old.rules.turn.number);
    let frame_clean = |f: &Frame| {
        !matches!(
            f,
            Frame::Kernel { .. }
                | Frame::ReplacementOrder { .. }
                | Frame::BattlefieldEntry { .. }
                | Frame::ResolutionChoice { .. }
                | Frame::SettleBatch { .. }
        )
    };
    let stack_clean = |r: &RulesTables| {
        r.detached.is_empty()
            && r.stack.iter().all(|e| {
                !(matches!(e.cast_from, Zone::Hand { .. })
                    && matches!(e.kind, StackKind::Activated { .. }))
                    && !e
                        .chosen_payment
                        .iter()
                        .any(chosen_cost::PaidObject::is_revealed)
            })
    };
    // Dependencies of project_visible_object, its derived characteristics and
    // ability restrictions: physical definitions, emblems, global effects,
    // finished state, player live status, linked exile, and for board-dependent
    // statics (conditions, dynamic amounts, layer-2 control, or P/T-filtered
    // statics paired with CDAs/self-dynamic P/T) also stack, turn, active,
    // monarch, life, combat, and dirty cards. A blessing change also
    // invalidates self-only bonuses on otherwise clean permanents.
    // Reusing a viewer row without re-checking handles also requires unchanged
    // viewer knowledge, the same issued handle, no cached foreign handles
    // (CR 400.7), no active attachment or exile link, and no face-down card
    // (see stored_view).
    let mut pt_dependent_others = false;
    let clean = previous.as_ref().is_some_and(|old| {
        let mut matching_combat_reads_pt = false;
        let mut matching_combat_reads_board = false;
        for effect in rules.effects.iter().chain(old.rules.effects.iter()) {
            if let ResolvedEffectKind::CombatProhibition {
                affects: mtg_contracts::kir::CombatProhibitionScope::Matching { filter },
                ..
            } = &effect.kind
            {
                matching_combat_reads_pt |= ability_layers::pred_reads_pt(filter);
                matching_combat_reads_board |= ability_layers::pred_reads_board(filter);
            }
        }
        pt_dependent_others =
            summary.reads_pt || old.cache.static_summary.reads_pt || matching_combat_reads_pt;
        let has_cda_or_self_dyn = !old.cache.index.cda_cards.is_empty()
            || !projection.cda_cards.is_empty()
            || !old.cache.index.self_dynamic_sources.is_empty()
            || !projection.self_dynamic_sources.is_empty();
        let has_board_dep_statics = !rules.emblems.is_empty()
            || summary.unresolved
            || summary.board_dependent_core_statics
            || old.cache.static_summary.unresolved
            || old.cache.static_summary.board_dependent_core_statics
            || matching_combat_reads_board
            || (pt_dependent_others && has_cda_or_self_dyn);
        let combat_dep_statics = summary.combat_dependent_core_statics
            || old.cache.static_summary.combat_dependent_core_statics
            || rules.effects.iter().any(|effect| {
                matches!(
                    effect.kind,
                    ResolvedEffectKind::CombatProhibition {
                        affects: mtg_contracts::kir::CombatProhibitionScope::Matching { .. },
                        ..
                    }
                )
            });
        let board_clean = if has_board_dep_statics {
            Shared::same(&rules.stack, &old.rules.stack)
                && rules.turn.number == old.rules.turn.number
                && rules.active == old.rules.active
                && rules.monarch == old.rules.monarch
                && rules
                    .players
                    .iter()
                    .zip(old.rules.players.iter())
                    .all(|(new, old)| new.life == old.life)
                && rules.combat == old.rules.combat
                && rules.blocking_creatures == old.rules.blocking_creatures
                && dirty.as_ref().is_some_and(BTreeSet::is_empty)
        } else {
            (!combat_dep_statics
                || (rules.combat == old.rules.combat
                    && rules.blocking_creatures == old.rules.blocking_creatures))
                && dirty.as_ref().is_some_and(|dirty| {
                    dirty.iter().all(|card| {
                        let affects_other_statics = old
                            .cache
                            .index
                            .core_static_sources
                            .binary_search(card)
                            .is_ok()
                            || projection.core_static_sources.binary_search(card).is_ok();
                        let static_ok = !affects_other_statics
                            || (!effect_dirty.contains(card)
                                && old
                                    .rules
                                    .objects
                                    .get(card)
                                    .zip(rules.objects.get(card))
                                    .is_some_and(|(o, n)| {
                                        static_source_unchanged_for_others(o, n)
                                    }));
                        static_ok
                            && old
                                .rules
                                .objects
                                .get(card)
                                .is_none_or(|o| o.attached_to.is_none())
                            && rules
                                .objects
                                .get(card)
                                .is_none_or(|o| o.attached_to.is_none())
                    })
                })
        };
        same_definitions
            && rules.citys_blessing == old.rules.citys_blessing
            && rules.emblems == old.rules.emblems
            && !global_effects_changed
            && matches!(rules.frame, Frame::Finished { .. })
                == matches!(old.rules.frame, Frame::Finished { .. })
            && rules
                .players
                .iter()
                .zip(old.rules.players.iter())
                .all(|(new, old)| new.status == old.status)
            && rules.linked_exile == old.rules.linked_exile
            && board_clean
    });
    if clean && let (Some(old), Some(dirty)) = (previous.as_ref(), dirty.as_mut()) {
        let mut extra = Vec::new();
        if !old.cache.index.attachments.is_empty() {
            for card in dirty.iter() {
                if let Some(old_obj) = old.rules.objects.get(card)
                    && let Some(attached) = old.cache.index.attachments.get(&old_obj.id)
                {
                    extra.extend(attached.iter().map(|id| id.card));
                }
            }
        }
        if !pt_dependent_others {
            extra.extend(projection.self_dynamic_sources.iter().copied());
            extra.extend(old.cache.index.self_dynamic_sources.iter().copied());
            let include_library_cdas =
                has_visible_tops || old.cache.has_visible_tops || !frame_clean(&rules.frame);
            for card in projection
                .cda_cards
                .iter()
                .chain(old.cache.index.cda_cards.iter())
            {
                if include_library_cdas
                    || projection.outside_libraries.binary_search(card).is_ok()
                    || old
                        .cache
                        .index
                        .outside_libraries
                        .binary_search(card)
                        .is_ok()
                {
                    extra.push(*card);
                }
            }
        }
        dirty.extend(extra);
    }
    let clean_except = clean.then_some(()).and(dirty.as_ref());
    let layer_epoch = previous.as_ref().map_or(0, |old| {
        if clean_except.is_some() {
            old.cache.layer_epoch
        } else {
            old.cache.layer_epoch.wrapping_add(1)
        }
    });
    let cached = if let Some(old) = previous.as_ref() {
        if old.cache.layer_epoch == layer_epoch {
            let mut c = old.cache.cores.clone();
            if let Some(dirty) = clean_except
                && !dirty.is_empty()
            {
                Arc::make_mut(&mut c).retain(|id, _| !dirty.contains(&id.card));
            }
            c
        } else if same_definitions
            && rules.emblems.is_empty()
            && old.rules.emblems.is_empty()
            && Shared::same(&rules.effects, &old.rules.effects)
            && rules.effects.is_empty()
            && !summary.unresolved
            && !summary.zoned_continuous
            && !summary.spell_ability
            && !old.cache.static_summary.unresolved
            && !old.cache.static_summary.zoned_continuous
            && !old.cache.static_summary.spell_ability
            && let Some(dirty) = dirty.as_ref()
        {
            // Non-battlefield, non-stack cards without zone-spanning CDAs are
            // unaffected by battlefield layers, combat, or turn transitions.
            let mut c = old.cache.cores.clone();
            Arc::make_mut(&mut c).retain(|id, _| {
                !dirty.contains(&id.card)
                    && !rules.tokens.contains_key(&id.card)
                    && projection.cda_cards.binary_search(&id.card).is_err()
                    && old.cache.index.cda_cards.binary_search(&id.card).is_err()
                    && rules.objects.get(&id.card).is_some_and(|o| {
                        o.id == *id
                            && matches!(
                                o.zone,
                                Zone::Hand { .. }
                                    | Zone::Graveyard { .. }
                                    | Zone::Exile
                                    | Zone::Command { .. }
                            )
                    })
                    && _txn.physical_definition(id.card).is_ok_and(|def| {
                        !def.static_abilities
                            .iter()
                            .any(|a| a.functioning_zone == FunctioningZone::Any)
                            && def.back_face.as_ref().is_none_or(|b| {
                                !b.static_abilities
                                    .iter()
                                    .any(|a| a.functioning_zone == FunctioningZone::Any)
                            })
                    })
            });
            c
        } else {
            Arc::default()
        }
    } else {
        Arc::default()
    };
    let cores = ObjectCores::new(cached);
    let reuse_viewer: [bool; 4] = std::array::from_fn(|v| {
        previous
            .as_ref()
            .is_some_and(|old| old.same_viewer(v, &_txn.state))
    });
    let effects = _txn.refresh_effect_handles()?;
    let abilities: Vec<_> = _txn
        .state
        .rules
        .stack
        .iter()
        .map(|entry| entry.id)
        .collect();
    let revision = _txn.state.rules.revision;
    let live_turn_order = _txn.live_players();
    let commanders_unchanged = previous.as_ref().is_some_and(|old| {
        same_definitions && Shared::same(&_txn.state.rules.commanders, &old.rules.commanders)
    });
    let players_base_clean = previous.as_ref().is_some_and(|old| {
        let rules = &_txn.state.rules;
        rules.monarch == old.rules.monarch
            && rules.citys_blessing == old.rules.citys_blessing
            && rules.turn.step == old.rules.turn.step
            && Shared::same(&rules.effects, &old.rules.effects)
            && !summary.unresolved
            && !summary.player_restrictions
            && !summary.player_keywords
            && !old.cache.static_summary.unresolved
            && !old.cache.static_summary.player_restrictions
            && !old.cache.static_summary.player_keywords
    });
    let player_clean_global: [bool; 4] = if players_base_clean && let Some(old) = previous.as_ref()
    {
        let rules = &_txn.state.rules;
        let same_players = Shared::same(&rules.players, &old.rules.players);
        let same_graveyards = Shared::same(&rules.graveyards, &old.rules.graveyards);
        std::array::from_fn(|seat| {
            (same_players || rules.players.get(seat) == old.rules.players.get(seat))
                && (same_graveyards || rules.graveyards[seat] == old.rules.graveyards[seat])
                && projection.hand_counts[seat] == old.cache.index.hand_counts[seat]
                && projection.library_counts[seat] == old.cache.index.library_counts[seat]
                && rules
                    .match_state
                    .as_ref()
                    .and_then(|m| m.library_shuffles.get(seat))
                    == old
                        .rules
                        .match_state
                        .as_ref()
                        .and_then(|m| m.library_shuffles.get(seat))
        })
    } else {
        [false; 4]
    };
    // CR 701.44c, 701.50b: members of an open order question that have left
    // keep the handles their cost recorded until it closes. Those name the
    // old permanents, never the cards' new objects.
    let departed: Vec<_> = _txn.departed_offers()?.into_iter().cloned().collect();
    let fast_visibility_base = !reference
        && !has_visible_tops
        && frame_clean(&_txn.state.rules.frame)
        && stack_clean(&_txn.state.rules)
        && previous.as_ref().is_some_and(|old| {
            same_definitions
                && !old.cache.has_visible_tops
                && frame_clean(&old.rules.frame)
                && stack_clean(&old.rules)
        });
    let base_visible = |viewer: PlayerId, zone: Zone| match zone {
        Zone::Hand { owner } => owner == viewer,
        Zone::Library { .. } => false,
        _ => true,
    };
    for v in 0..4 {
        let viewer = PlayerId(v);
        let viewer_visibility_unchanged = fast_visibility_base
            && reuse_viewer[v as usize]
            && _txn.state.knowledge.visibility[v as usize]
                .last_view
                .is_some()
            && previous
                .as_ref()
                .zip(raw_dirty.as_ref())
                .is_some_and(|(old, raw_dirty)| {
                    raw_dirty.iter().all(|card| {
                        let old_vis = old
                            .rules
                            .objects
                            .get(card)
                            .filter(|o| base_visible(viewer, o.zone))
                            .map(|o| o.id);
                        let new_vis = _txn
                            .state
                            .rules
                            .objects
                            .get(card)
                            .filter(|o| base_visible(viewer, o.zone))
                            .map(|o| o.id);
                        old_vis == new_vis
                    })
                });
        let key = decider
            .as_ref()
            .filter(|decider| decider.player == viewer)
            .map(|decider| (revision, decider.reason.code()));
        let (visible_len, same_handles) = if viewer_visibility_unchanged {
            let k_ro = &_txn.state.knowledge.visibility[v as usize];
            let need_ability_update = if abilities.is_empty() {
                !k_ro.ability_handles.is_empty()
            } else {
                k_ro.ability_handles.len() != abilities.len()
                    || abilities
                        .iter()
                        .any(|id| !k_ro.ability_handles.contains_key(id))
            };
            if need_ability_update || k_ro.decision_key() != key {
                let k = &mut *_txn.state.knowledge.visibility[v as usize];
                if need_ability_update {
                    if abilities.is_empty() {
                        k.ability_handles.clear();
                    } else {
                        k.ability_handles.retain(|id, _| abilities.contains(id));
                        for &id in &abilities {
                            if !k.ability_handles.contains_key(&id) {
                                let handle =
                                    HandleId::new(v, k.next_ability_handle, k.namespace.as_deref());
                                k.next_ability_handle = k
                                    .next_ability_handle
                                    .checked_add(1)
                                    .ok_or("ability handle resource limit")?;
                                k.ability_handles.insert(id, handle);
                            }
                        }
                    }
                }
                k.set_decision_key(v as usize, key)?;
            }
            (
                _txn.state.knowledge.visibility[v as usize]
                    .handles
                    .entries
                    .len(),
                true,
            )
        } else {
            let searches = _txn.search_library_viewer() == Some(viewer);
            let inspects = _txn.inspection_viewer(viewer);
            let looked_prefix = _txn
                .active_private_library_prefix()
                .filter(|(chooser, _)| *chooser == viewer)
                .map(|(_, pool)| pool);
            // A continuing look shares the full scan with resolving looks.
            // Stored views require card order for binary search.
            let mut visible = tops_for(&tops, viewer).peekable();
            let has_tops = visible.peek().is_some();
            let current: Vec<_> = if reference
                || has_tops
                || looked_prefix.is_some()
                || searches
                || inspects
                || matches!(
                    _txn.state.rules.frame,
                    Frame::ResolutionChoice { .. }
                        | Frame::SettleBatch { .. }
                        | Frame::BattlefieldEntry { .. }
                ) {
                _txn.state
                    .rules
                    .objects
                    .values()
                    .filter(|o| _txn.visible_to(viewer, o))
                    .collect()
            } else {
                projection
                    .outside_libraries
                    .iter()
                    .filter_map(|card| _txn.state.rules.objects.get(card))
                    .filter(|o| _txn.visible_to(viewer, o))
                    .collect()
            };
            let in_current = |id: ObjectId| -> bool {
                current
                    .binary_search_by_key(&id.card, |object| object.id.card)
                    .is_ok_and(|pos| current[pos].id == id)
            };
            let kept = |id: ObjectId| in_current(id) || departed.iter().any(|row| row.object == id);
            let previous_handles = &_txn.state.knowledge.visibility[v as usize].handles;
            let has_extra_order = has_tops
                || looked_prefix.is_some()
                || searches
                || inspects
                || _txn.visible_inspected_cards(viewer).next().is_some();
            let (looked, looked_set, disclosed, disclosed_set) = if has_extra_order {
                // CR 701.20, 701.22, 701.25: the viewer sees the prefix in
                // its bound order. Use that order even if the current library
                // order has changed since the inspection.
                let mut looked_set = BTreeSet::new();
                let looked = looked_prefix
                    .into_iter()
                    .flatten()
                    .copied()
                    .chain(visible)
                    .chain(
                        _txn.visible_inspected_cards(viewer)
                            .filter(|id| matches!(_txn.zone(*id), Some(Zone::Library { .. }))),
                    )
                    .filter(|id| {
                        in_current(*id)
                            && previous_handles.handle_for(*id).is_none()
                            && looked_set.insert(*id)
                    })
                    .collect::<Vec<_>>();
                // CR 402.3, 701.20, 701.23: inspected hands and searched library
                // cards have identities but no disclosed order. A looked-at prefix
                // and a player-chosen order are separate from these groups.
                let unordered = current.iter().copied().filter(|object| {
                    (inspects
                        && matches!(object.zone, Zone::Hand { .. })
                        && _txn.inspection_visible(viewer, object.id)
                        || searches
                            && matches!(object.zone, Zone::Library { .. })
                            && _txn.search_library_visible(viewer, object.id))
                        && previous_handles.handle_for(object.id).is_none()
                        && !looked_set.contains(&object.id)
                });
                let disclosed =
                    actuals::unordered_visibility_order(_txn, unordered.map(|object| object.id));
                let disclosed_set = disclosed.iter().copied().collect::<BTreeSet<_>>();
                (looked, looked_set, disclosed, disclosed_set)
            } else {
                (Vec::new(), BTreeSet::new(), Vec::new(), BTreeSet::new())
            };
            let handles_before = _txn.state.knowledge.visibility[v as usize]
                .handles
                .entries
                .clone();
            {
                let k_ro = &_txn.state.knowledge.visibility[v as usize];
                let need_handle_retain = !k_ro.handles.entries.values().all(|&id| kept(id));
                let need_handle_insert = has_extra_order
                    || departed
                        .iter()
                        .any(|row| k_ro.handles.handle_for(row.object).is_none())
                    || current
                        .iter()
                        .any(|object| k_ro.handles.handle_for(object.id).is_none());
                let need_ability_update = if abilities.is_empty() {
                    !k_ro.ability_handles.is_empty()
                } else {
                    k_ro.ability_handles.len() != abilities.len()
                        || abilities
                            .iter()
                            .any(|id| !k_ro.ability_handles.contains_key(id))
                };
                if need_handle_retain
                    || need_handle_insert
                    || need_ability_update
                    || k_ro.decision_key() != key
                {
                    // Written in place: the table is copied only if a fork
                    // still shares it.
                    let k = &mut *_txn.state.knowledge.visibility[v as usize];
                    if need_handle_retain {
                        k.handles.retain_objects_with(kept);
                    }
                    if need_ability_update {
                        if abilities.is_empty() {
                            k.ability_handles.clear();
                        } else {
                            k.ability_handles.retain(|id, _| abilities.contains(id));
                            for &id in &abilities {
                                if !k.ability_handles.contains_key(&id) {
                                    let handle = HandleId::new(
                                        v,
                                        k.next_ability_handle,
                                        k.namespace.as_deref(),
                                    );
                                    k.next_ability_handle = k
                                        .next_ability_handle
                                        .checked_add(1)
                                        .ok_or("ability handle resource limit")?;
                                    k.ability_handles.insert(id, handle);
                                }
                            }
                        }
                    }
                    // Allocate from visible rows only; hidden IDs never enter a handle.
                    // Initial/global card order is internal, but hidden rows do not
                    // consume viewer counters. Equal permitted histories retain equal
                    // counters even when hidden cards/IDs differ.
                    if need_handle_insert {
                        for row in &departed {
                            let handle = row.handles[v as usize]
                                .clone()
                                .ok_or("missing handle of a departed permanent")?;
                            k.handles.insert(handle, row.object);
                        }
                        if !has_extra_order {
                            for object in &current {
                                let id = object.id;
                                if k.handles.handle_for(id).is_none() {
                                    let handle =
                                        HandleId::new(v, k.next_handle, k.namespace.as_deref());
                                    k.next_handle = k
                                        .next_handle
                                        .checked_add(1)
                                        .ok_or("visibility handle resource limit")?;
                                    k.handles.insert(handle, id);
                                }
                            }
                        } else {
                            // Allocate each disclosure group together. The physical slots
                            // occupied by its cards must not govern the aliases of other rows.
                            let ids = current
                                .iter()
                                .map(|object| object.id)
                                .filter(|id| {
                                    !disclosed_set.contains(id) && !looked_set.contains(id)
                                })
                                .chain(disclosed)
                                .chain(looked);
                            for id in ids {
                                if k.handles.handle_for(id).is_none() {
                                    let handle =
                                        HandleId::new(v, k.next_handle, k.namespace.as_deref());
                                    k.next_handle = k
                                        .next_handle
                                        .checked_add(1)
                                        .ok_or("visibility handle resource limit")?;
                                    k.handles.insert(handle, id);
                                }
                            }
                        }
                    }
                    k.set_decision_key(v as usize, key)?;
                }
            }
            let same_handles = Arc::ptr_eq(
                &_txn.state.knowledge.visibility[v as usize].handles.entries,
                &handles_before,
            );
            #[cfg(debug_assertions)]
            if reference {
                let view = _txn.permitted_view(viewer, &projection, &effects, &current)?;
                _txn.state.knowledge.visibility[v as usize].record_public_view(view)?;
                continue;
            }
            (current.len(), same_handles)
        };
        #[cfg(not(debug_assertions))]
        let _ = reference;
        let view = _txn.stored_view(
            viewer,
            (&projection, &cores),
            &effects,
            visible_len,
            ViewReuse {
                clean_except: clean_except.filter(|_| reuse_viewer[v as usize]),
                turn_changed,
                same_handles,
                reuse_commanders: commanders_unchanged && reuse_viewer[v as usize],
                player_clean: if reuse_viewer[v as usize] {
                    player_clean_global
                } else {
                    [false; 4]
                },
                live_turn_order: &live_turn_order,
            },
            decider,
        )?;
        let same_as_last = _txn.state.knowledge.visibility[v as usize]
            .last_view
            .as_ref()
            .is_some_and(|previous| *previous == view);
        if !same_as_last {
            _txn.state.knowledge.visibility[v as usize].record_view(view)?;
        }
    }
    Ok(ProjectionCache {
        layer_epoch,
        index: projection,
        static_summary: summary,
        cores: cores.into_inner(),
        has_visible_tops,
    })
}
fn reserve_trigger_options(txn: &mut RulesTxn, decider: Option<&Decider>) -> Result<(), String> {
    let pending = txn
        .state
        .rules
        .pending_triggers
        .iter()
        .map(|trigger| trigger.id)
        .collect::<BTreeSet<_>>();
    let offered = decider
        .filter(|decider| decider.reason == Reason::OrderTriggers)
        .map(|decider| (decider.player, txn.trigger_order_options(decider.player)));
    for k in &mut txn.state.knowledge.visibility {
        if k.trigger_handles.keys().any(|id| !pending.contains(id)) {
            k.trigger_handles.retain(|id, _| pending.contains(id));
        }
    }
    if let Some((viewer, options)) = offered {
        let k = &mut txn.state.knowledge.visibility[usize::from(viewer.0)];
        for id in options {
            if !k.trigger_handles.contains_key(&id) {
                let handle = TriggerHandle(scoped(
                    &k.namespace,
                    format!("v{}-t{}", viewer.0, k.next_trigger_handle),
                ));
                k.next_trigger_handle = k
                    .next_trigger_handle
                    .checked_add(1)
                    .ok_or("trigger handle limit")?;
                k.trigger_handles.insert(id, handle);
            }
        }
    }
    Ok(())
}

fn resolve_handle(
    txn: &RulesTxn,
    viewer: PlayerId,
    handle: &ObjectHandle,
) -> Result<ObjectId, String> {
    let id = *txn
        .state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .and_then(|k| k.handles.get(&handle.0))
        .ok_or("invalid player response")?;
    let object = txn.current(id).map_err(|_| "invalid player response")?;
    if !txn.visible_to(viewer, object) {
        return Err("invalid player response".into());
    }
    Ok(id)
}
fn validate_player_token(
    txn: &RulesTxn,
    viewer: PlayerId,
    token: &DecisionToken,
) -> Result<(), String> {
    if txn.state.rules.pending.is_some()
        || !txn.state.rules.pending_concessions.is_empty()
        || txn
            .state
            .knowledge
            .visibility
            .get(viewer.0 as usize)
            .and_then(|k| k.decision_token.as_ref())
            != Some(token)
    {
        return Err("stale or foreign decision token".into());
    }
    Ok(())
}
