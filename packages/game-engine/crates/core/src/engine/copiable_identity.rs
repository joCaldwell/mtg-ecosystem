//! CR 400.7 and 707.2 (2026-11-06): every incarnation's copiable values are
//! its immutable physical (or generated token) definition and, for two-part
//! cards, the face chosen for that incarnation (CR 712.6a,e, 716.3b) or the
//! face a transforming permanent currently has up (CR 712.6c-d, 712.15).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
mod merged;
use super::*;
pub(in crate::engine) use merged::MergedPool;
pub(crate) use merged::{AbilityList, ComponentValues, MergedDefinition};
use mtg_contracts::ClauseAt;
use mtg_contracts::kir::{Change, CopyException, GrantedAbility, Supertype};

/// What a copiable-values read is about (CR 707.2). Every view answers the
/// face-down, transform and two-face questions in `copiable_values`.
#[derive(Clone, Copy, Debug)]
pub(crate) enum CopiableView<'a> {
    /// A present incarnation: the face it has up now (CR 712.15), or its
    /// face-down characteristics (CR 708.2).
    Live(ObjectId),
    /// Captured facts (CR 608.2h): the incarnation, how many times it had
    /// transformed, whether it was face down and, on the battlefield, a
    /// Room's lock state (CR 709.5); `None` reads a Room's whole card.
    Fact {
        source: ObjectId,
        transforms: u32,
        face_down: Option<FaceDown>,
        copy: Option<&'a CopiedValues>,
        lock: Option<rooms::LockState>,
    },
    /// A stack item: a spell's object, or the face an ability came from
    /// (CR 113.7a, 712.15).
    Stack(&'a StackInstance),
    /// The spell a copy is made from (CR 707.10, 707.10g): its incarnation,
    /// and whether it was cast face down.
    Spell { original: ObjectId, face_down: bool },
}

/// CR 707.2, 113.7a: whose printed values a read takes, a card (or token)
/// and one of its faces. Only the values reader ([`CopiableValues::key`])
/// makes one, so no reader reaches a printed face through a physical card
/// id it holds; a card that is no object, or the physical card behind one,
/// is read through [`RulesTxn::card_definition`] or
/// [`RulesTxn::physical_definition`]. A saved record of an activated or
/// triggered ability, of what one made as it resolved, or of a cast under
/// a static permission keeps the key it was made with (CR 113.7a,
/// 603.2-3, 601.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValuesKey<C = CardId> {
    card: C,
    #[serde(default, skip_serializing_if = "CardFace::is_front")]
    face: CardFace,
    /// CR 709.5: a battlefield Room's lock state; a copy keeps the Room's
    /// key without one and selects by its own designations (CR 709.5b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lock: Option<rooms::LockState>,
    /// CR 702.140e: in a merged permanent, how many earlier components have
    /// these same values, so each one's abilities stay its own.
    #[serde(default, skip_serializing_if = "is_first")]
    twin: u8,
}

fn is_first(twin: &u8) -> bool {
    *twin == 0
}

/// CR 707.2, 707.3, 708.2: the copiable values a permanent is a copy of: a
/// card's face (a copy of a copy names the original's) with the
/// abilities copy exceptions added to them (CR 707.9a), or the face-down
/// characteristics; either way with the characteristics its exceptions
/// changed (CR 707.9b).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CopiedValues<C = CardId> {
    Card {
        key: ValuesKey<C>,
        #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
        gained: Vec<AbilityKey<C>>,
        /// CR 707.9b: the characteristics its exceptions changed, in order.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        changes: Vec<CopyException>,
    },
    FaceDown {
        origin: FaceDown,
        #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
        gained: Vec<AbilityKey<C>>,
        /// CR 707.9b: a copy of face-down values keeps its exceptions.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        changes: Vec<CopyException>,
    },
    /// CR 613.2a, 731.2a: a permanent's values since an object merged with
    /// it, or a copy of them.
    Merged {
        /// The copy it had just before; `None` while it had its own values.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<Box<CopiedValues<C>>>,
        /// CR 731.2e: how it was face down when a face-up object covered it;
        /// that component keeps its face-down values.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        covered: Option<FaceDown>,
        component: ValuesKey<C>,
        /// Whether the object merged on top of it.
        over: bool,
        /// CR 731.2a: when they merged.
        timestamp: u64,
        #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
        gained: Vec<AbilityKey<C>>,
        /// CR 707.9b: what a copy's exceptions changed in merged values.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        changes: Vec<CopyException>,
    },
}

/// CR 611.2a, 514.2, 613.7: an entry copy that ends in the next cleanup
/// step; `then` is the copy in effect after it ends, if any.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyEnd {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<CopiedValues>,
}

/// CR 707.9a, 113.7a: the immutable origin of a copy-gained ability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AbilityKey<C = CardId> {
    pub(crate) key: ValuesKey<C>,
    pub(crate) location: GainedAbilityLocation,
}

pub(super) enum Gained<'a> {
    Activated(&'a ActivatedAbility),
    Triggered(&'a mtg_contracts::TriggeredAbility),
}

impl AbilityKey {
    pub(super) fn resolve(self, txn: &RulesTxn) -> Result<Gained<'_>, String> {
        if self.key.lock.is_some()
            && matches!(self.location, GainedAbilityLocation::Exception { .. })
        {
            return Err("locked copy exception face".into());
        }
        let face = txn.face_definition(self.key)?;
        match self.location {
            GainedAbilityLocation::Printed { index } => face
                .activated
                .get(index as usize)
                .map(Gained::Activated)
                .ok_or_else(|| "missing gained activation".into()),
            GainedAbilityLocation::Exception {
                static_index,
                exception_index,
            } => match exception_ability(face, static_index, exception_index)? {
                GrantedAbility::Activated(a) => Ok(Gained::Activated(a)),
                GrantedAbility::Triggered(a) => Ok(Gained::Triggered(a)),
                GrantedAbility::Mana(_) => Err("copy exception mana ability".into()),
                GrantedAbility::Keywords(_) => Err("copy exception static ability".into()),
            },
        }
    }

    pub(super) fn triggered(
        self,
        txn: &RulesTxn,
    ) -> Result<&mtg_contracts::TriggeredAbility, String> {
        match self.resolve(txn)? {
            Gained::Triggered(a) => Ok(a),
            Gained::Activated(_) => Err("expected a gained trigger".into()),
        }
    }

    pub(super) fn text(self, txn: &RulesTxn) -> Option<&str> {
        match self.location {
            GainedAbilityLocation::Printed { .. } => None,
            GainedAbilityLocation::Exception {
                static_index,
                exception_index,
            } => {
                let labels = txn.face_definition(self.key).ok()?.source_labels.as_ref()?;
                decision_context::block_line(
                    labels,
                    Some(ClauseAt::Static {
                        static_ability: static_index,
                        change: exception_index,
                    }),
                    *labels.statics.get(static_index as usize)?,
                )
            }
        }
    }

    pub(super) fn visible(self, txn: &RulesTxn) -> Result<VisibleGainedAbility, String> {
        Ok(VisibleGainedAbility {
            oracle_id: txn.key_oracle_id(self.key)?.unwrap_or_default(),
            face: self.key.face().into(),
            location: self.location,
            text: self.text(txn).map(str::to_owned),
        })
    }
}

pub(super) fn exception_ability(
    face: &Definition,
    static_index: u32,
    exception_index: u32,
) -> Result<&GrantedAbility, String> {
    if let Some(StaticEffect::EnterAsCopy { exceptions, .. }) = face
        .static_abilities
        .get(static_index as usize)
        .map(|s| &s.effect)
        && let Some(CopyException::Ability { ability }) = exceptions.get(exception_index as usize)
    {
        return Ok(ability);
    }
    Err("unknown copy exception ability".into())
}

impl<C> CopiedValues<C> {
    /// CR 707.2, 707.9: change only the identity namespace of the frozen
    /// values, including each ability's own printed origin.
    pub(super) fn try_map_cards<T, E>(
        &self,
        card: impl Fn(&C) -> Result<T, E>,
    ) -> Result<CopiedValues<T>, E> {
        self.map_cards(&card)
    }

    fn map_cards<T, E>(&self, card: &impl Fn(&C) -> Result<T, E>) -> Result<CopiedValues<T>, E> {
        let remap = |key: &ValuesKey<C>| -> Result<_, E> {
            Ok(ValuesKey {
                card: card(&key.card)?,
                face: key.face,
                lock: key.lock,
                twin: key.twin,
            })
        };
        let gained = self
            .gained()
            .iter()
            .map(|ability| {
                Ok(AbilityKey {
                    key: remap(&ability.key)?,
                    location: ability.location,
                })
            })
            .collect::<Result<_, E>>()?;
        let changes = self.changes().to_vec();
        Ok(match self {
            Self::Card { key, .. } => CopiedValues::Card {
                key: remap(key)?,
                gained,
                changes,
            },
            Self::FaceDown { origin, .. } => CopiedValues::FaceDown {
                origin: *origin,
                gained,
                changes,
            },
            Self::Merged {
                host,
                covered,
                component,
                over,
                timestamp,
                ..
            } => CopiedValues::Merged {
                host: host
                    .as_ref()
                    .map(|host| host.map_cards(card).map(Box::new))
                    .transpose()?,
                covered: *covered,
                component: remap(component)?,
                over: *over,
                timestamp: *timestamp,
                gained,
                changes,
            },
        })
    }

    pub(super) fn gained(&self) -> &[AbilityKey<C>] {
        match self {
            Self::Card { gained, .. }
            | Self::FaceDown { gained, .. }
            | Self::Merged { gained, .. } => gained,
        }
    }

    pub(super) fn gain(&mut self, ability: AbilityKey<C>) {
        match self {
            Self::Card { gained, .. }
            | Self::FaceDown { gained, .. }
            | Self::Merged { gained, .. } => gained.push(ability),
        }
    }

    pub(crate) fn changes(&self) -> &[CopyException] {
        match self {
            Self::Card { changes, .. }
            | Self::FaceDown { changes, .. }
            | Self::Merged { changes, .. } => changes,
        }
    }
}

impl CopiedValues {
    /// CR 707.8: the values of the one face `key` names, with no exceptions.
    pub(in crate::engine) fn plain(key: ValuesKey) -> Self {
        Self::Card {
            key,
            gained: vec![],
            changes: vec![],
        }
    }

    /// CR 707.2, 707.3: the values `original` has now, which a copy of it
    /// takes, what its exceptions gained and changed included.
    pub(crate) fn of(txn: &RulesTxn, original: ObjectId) -> Result<Self, String> {
        let live = txn.current(original)?;
        Self::seen(
            txn,
            CopiableView::Live(original),
            (live.face_down, txn.effective_copy(live)),
            txn.gained_abilities(live).to_vec(),
        )
    }

    /// CR 608.2h: [`Self::of`], or for a permanent that has left, from the
    /// facts it had there.
    pub(in crate::engine) fn known(txn: &RulesTxn, original: ObjectId) -> Result<Self, String> {
        if txn.current(original).is_ok() {
            return Self::of(txn, original);
        }
        let facts = tokens::departed_original(txn, original)?;
        let gained = match (&facts.face_down, &facts.copy) {
            (Some(_), _) => &[],
            (None, Some(copy)) => copy.gained(),
            (None, None) => own_gained(txn, original.card),
        };
        let status = (facts.face_down, facts.copy.as_ref());
        Self::seen(txn, facts.view(), status, gained.to_vec())
    }

    /// The values `view` shows of an object with this status and copy effect.
    fn seen(
        txn: &RulesTxn,
        view: CopiableView<'_>,
        (face_down, copy): (Option<FaceDown>, Option<&Self>),
        gained: Vec<AbilityKey>,
    ) -> Result<Self, String> {
        if face_down.is_none()
            && let Some(copy @ Self::Merged { .. }) = copy
        {
            return txn.frozen_copy(view, copy);
        }
        let values = txn.copiable_values(view)?;
        let changes = values.changes.to_vec();
        Ok(match values.key {
            // CR 709.5b: a copy of a Room has both doors and its own marks.
            Some(key) => Self::Card {
                key: ValuesKey { lock: None, ..key },
                gained,
                changes,
            },
            None => {
                let origin = FaceDown::values(face_down, copy).ok_or("missing face-down values")?;
                Self::FaceDown {
                    origin,
                    gained,
                    changes,
                }
            }
        })
    }

    /// CR 707.9b: adds characteristic `changes` to these values.
    pub(crate) fn change(&mut self, changes: &[CopyException]) {
        match self {
            Self::Card { changes: own, .. }
            | Self::FaceDown { changes: own, .. }
            | Self::Merged { changes: own, .. } => own.extend_from_slice(changes),
        }
    }

    /// CR 707.9a-b: adds what `exceptions` gain and change, which is part of
    /// the copied values. They are those of the "enters as a copy" ability at
    /// `static_index` in the values of `key`.
    pub(in crate::engine) fn except(
        &mut self,
        (key, static_index): (ValuesKey, u32),
        exceptions: &[CopyException],
    ) -> Result<(), String> {
        for (index, exception) in exceptions.iter().enumerate() {
            match exception {
                CopyException::Ability { .. } => self.gain(AbilityKey {
                    key,
                    location: GainedAbilityLocation::Exception {
                        static_index,
                        exception_index: index
                            .try_into()
                            .map_err(|_| "copy exception index limit")?,
                    },
                }),
                CopyException::ThisAbility {} => {
                    return Err("entry copy cannot retain an activation".into());
                }
                change => self.change(std::slice::from_ref(change)),
            }
        }
        Ok(())
    }

    /// CR 707.2: the printed card these values came from, which a copy
    /// effect publishes; face-down values come from none (CR 708.2).
    pub(crate) fn oracle_id(&self, txn: &RulesTxn) -> Result<Option<String>, String> {
        card_oracle_id(txn, self.top_card())
    }

    /// CR 731.2a: the card whose values are these, a merged permanent's top
    /// component's; none for face-down values or the permanent's own.
    pub(crate) fn top_card(&self) -> Option<CardId> {
        match self {
            Self::Card { key, .. } => Some(key.card),
            Self::FaceDown { .. } => None,
            Self::Merged {
                over: true,
                component,
                ..
            } => Some(component.card),
            Self::Merged {
                covered: Some(_), ..
            } => None,
            Self::Merged { host, .. } => host.as_ref()?.top_card(),
        }
    }

    /// CR 707.9b: the copy exceptions in the values the object shows.
    pub(crate) fn shown_changes(&self) -> Vec<CopyException> {
        let mut shown = match self {
            Self::Merged {
                host: Some(host),
                over: false,
                ..
            } => host.shown_changes(),
            _ => vec![],
        };
        shown.extend_from_slice(self.changes());
        shown
    }

    /// CR 731.2e: how the component a face-up object merged over is face
    /// down, if it is.
    pub(crate) fn covered(&self) -> Option<FaceDown> {
        match self {
            Self::Merged { host, covered, .. } => {
                covered.or_else(|| host.as_deref().and_then(Self::covered))
            }
            _ => None,
        }
    }

    /// Check saved characteristics and all origin locations on restore.
    pub(crate) fn valid(&self, txn: &RulesTxn) -> bool {
        self.changes().iter().all(CopyException::valid_change)
            && self
                .gained()
                .iter()
                .all(|ability| ability.resolve(txn).is_ok())
            && match self {
                Self::Card { key, .. } => key.lock.is_none() && txn.face_definition(*key).is_ok(),
                Self::FaceDown { origin, .. } => origin.definition(txn).is_ok(),
                Self::Merged {
                    host,
                    covered,
                    component,
                    timestamp,
                    ..
                } => {
                    component.lock.is_none()
                        && txn.face_definition(*component).is_ok()
                        && host.as_ref().is_none_or(|host| host.valid(txn))
                        && covered.is_none_or(|origin| origin.definition(txn).is_ok())
                        && txn.state.rules.timestamps.contains(*timestamp)
                }
            }
    }
}

impl ValuesKey {
    pub(crate) fn card(self) -> CardId {
        self.card
    }

    /// The face these values are printed on (CR 712.15).
    #[inline]
    pub(crate) fn face(self) -> CardFace {
        self.face
    }
}

/// CR 707.2, 707.8a, 707.10g, 708.2: an object's copiable values.
/// `definition.face(face)` is the face that is up. `definition` is the whole
/// double-faced card when a copy of the object has both faces (a
/// transforming or modal double-faced permanent, or such a permanent
/// spell). A copy effect selects only one face, even when its front
/// definition also stores the back. Face-down values are face up.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CopiableValues<'d, 'c> {
    pub(crate) definition: &'d Definition,
    pub(crate) face: CardFace,
    /// The card whose printed values these are; `None` for face-down
    /// characteristics, which come from no card (CR 708.2). A copy effect
    /// in layer 1 that changes the values must change this with them, so
    /// [`RulesTxn::copied_oracle_id`] names the card the values came from.
    pub(crate) card: Option<CardId>,
    /// The card and the face whose printed values these are; `None` with
    /// `card`.
    key: Option<ValuesKey>,
    /// CR 707.8: the definition comes from a face selected by a copy effect.
    copied_face: bool,
    /// CR 707.9b: what the copy effect's exceptions change in them.
    pub(crate) changes: &'c [CopyException],
    /// CR 709.5: the lock state selecting a battlefield Room's values
    /// from `definition`, its whole card.
    lock: Option<rooms::LockState>,
    /// CR 702.140e: a merged permanent's components, each keeping its own
    /// abilities' identity; `definition` is theirs together, and no one key
    /// names it.
    merged: Option<&'d MergedDefinition>,
}

impl<'d> CopiableValues<'d, '_> {
    /// The key of these values, for a reader that takes one; face-down
    /// characteristics have none (CR 708.2).
    #[inline]
    pub(crate) fn key(&self) -> Result<ValuesKey, String> {
        self.key
            .ok_or_else(|| "face-down characteristics have no values key".into())
    }

    /// The key that names these values: a merged permanent is its topmost
    /// component (CR 731.2a), and face-down ones have none (CR 708.2).
    pub(crate) fn naming_key(&self) -> Option<ValuesKey> {
        let top = |card| ValuesKey::printed(card, CardFace::Front);
        self.key.or_else(|| self.card.map(top))
    }

    /// The values of the face that is up.
    pub(crate) fn current(&self) -> Result<&'d Definition, String> {
        match self.lock {
            Some(lock) => lock.values(self.definition),
            None => self.definition.face(self.face),
        }
        .ok_or_else(|| "card has no selected face".into())
    }

    /// CR 709.5: a battlefield Room's lock state, if these values are one.
    pub(crate) fn lock(&self) -> Option<rooms::LockState> {
        self.lock
    }

    /// CR 709.5, 731.2a: the whole card, and the lock state if kept, of the Room
    /// that gives these values, itself or on top of a merged permanent.
    pub(super) fn room<'t: 'd>(
        &self,
        txn: &'t RulesTxn,
    ) -> Result<Option<(&'d Definition, Option<rooms::LockState>)>, String> {
        let (root, lock) = match self.merged.and_then(MergedDefinition::top) {
            Some(key) => (definition(txn, key.card)?, key.lock),
            None => (self.definition, self.lock),
        };
        Ok(root.room.is_some().then_some((root, lock)))
    }

    /// CR 709.5, 702.140e: the whole card of the Room whose doors a permanent
    /// of these values has: itself, or a merged permanent's own wherever it
    /// lies. [`Self::room`] asks only what is on top.
    pub(super) fn doors<'t: 'd>(
        &self,
        txn: &'t RulesTxn,
    ) -> Result<Option<&'d Definition>, String> {
        let root = match self.merged {
            Some(merged) => match merged.room() {
                Some(key) => definition(txn, key.card)?,
                None => return Ok(None),
            },
            None => self.definition,
        };
        Ok(root.room.is_some().then_some(root))
    }

    /// CR 201.2, 707.2: the names these values give a permanent, whatever its
    /// own card's layout.
    fn names<'t: 'd>(&self, txn: &'t RulesTxn) -> Result<Vec<&'d str>, String> {
        let mut names = match self.room(txn)? {
            Some((root, Some(lock))) => lock.names(root),
            _ => vec![self.current()?.name.as_str()],
        };
        names.retain(|name| !name.is_empty());
        Ok(names)
    }

    /// CR 202.3b, 712.6d: only a copy of the back face alone overrides
    /// the transforming card's front-face mana value.
    fn mana_value_override(&self) -> Option<Quantity> {
        (self.copied_face
            && self
                .definition
                .characteristics
                .front_face_mana_value
                .is_some())
        .then(Quantity::zero)
    }

    /// CR 707.9b: the characteristics of the face that is up, as the copy
    /// exceptions changed them.
    pub(crate) fn characteristics(&self) -> Result<std::borrow::Cow<'d, Characteristics>, String> {
        let face = self.current()?;
        let mut characteristics = std::borrow::Cow::Borrowed(&face.characteristics);
        if let Some(value) = self.mana_value_override() {
            characteristics.to_mut().front_face_mana_value = Some(value);
        }
        if !self.changes.is_empty() {
            change_characteristics(characteristics.to_mut(), self.changes);
        }
        Ok(characteristics)
    }

    /// CR 707.9a: the keywords of the face that is up and those the copy
    /// exceptions added.
    pub(crate) fn keywords(&self) -> Result<std::borrow::Cow<'d, [KeywordAbility]>, String> {
        let face = self.current()?;
        if self.changes.is_empty() {
            return Ok(std::borrow::Cow::Borrowed(&face.keywords));
        }
        let mut keywords = face.keywords.clone();
        change_keywords(&mut keywords, self.changes);
        Ok(std::borrow::Cow::Owned(keywords))
    }

    /// CR 707.2, 707.9: the whole definition a token copy of these values
    /// keeps, its exceptions applied.
    pub(crate) fn changed_definition(&self) -> Definition {
        let mut definition = self.definition.clone();
        // CR 707.8a: copying a Clone does not give the token the other
        // face of the card Clone copied. A double-faced copier would
        // instead give the token two faces with the same copied values,
        // a transformable status we do not yet model.
        if self.copied_face && definition.transforms() {
            definition.layout = FaceLayout::Single;
            definition.back_face = None;
        }
        if let Some(value) = self.mana_value_override() {
            definition.characteristics.front_face_mana_value = Some(value);
        }
        change_definition(&mut definition, self.changes);
        definition
    }
}

/// CR 707.8a, 707.9b: a double-faced token keeps the modified copiable
/// values of both faces, regardless of which face enters face up.
pub(crate) fn change_definition(definition: &mut Definition, changes: &[CopyException]) {
    change_face(definition, changes);
    // CR 709.5b: a Room token keeps every lock state's values.
    if let Some(room) = definition.room.as_deref_mut() {
        change_face(&mut room.locked, changes);
        change_face(&mut room.unlocked, changes);
    }
    if (definition.room.is_some() || definition.transforms())
        && let Some(back) = definition.back_face.as_deref_mut()
    {
        change_face(back, changes);
    }
}

/// CR 707.9a, 707.9b, 707.9d: one face with copy exceptions applied:
/// its characteristics and keywords changed, and a characteristic-defining
/// ability that defines a value an exception sets is not copied.
fn change_face(definition: &mut Definition, changes: &[CopyException]) {
    change_characteristics(&mut definition.characteristics, changes);
    change_keywords(&mut definition.keywords, changes);
    let replaced =
        |effect: &mtg_contracts::kir::StaticEffect| changes.iter().any(|c| c.replaces(effect));
    if (definition.static_abilities.iter()).any(|a| replaced(&a.effect)) {
        // Work backwards so each removal uses the original ability and label index.
        let statics = &mut definition.static_abilities;
        for index in (0..statics.len()).rev() {
            if !replaced(&statics[index].effect) {
                continue;
            }
            statics.remove(index);
            let Some(labels) = &mut definition.source_labels else {
                continue;
            };
            if index < labels.statics.len() {
                labels.statics.remove(index);
            }
            // Only continuous effects grant abilities, so only later grants move.
            for clause in &mut labels.clauses {
                if let ClauseAt::Static { static_ability, .. } = &mut clause.at
                    && *static_ability as usize > index
                {
                    *static_ability -= 1;
                }
            }
        }
    }
}

/// CR 707.9b, 707.9d: added card types join the others in canonical order
/// (as layer 4 adds them); removed supertypes are gone; an added subtype
/// joins only an object of its correlated card type (CR 205.3d), so it is
/// read after the types, and set creature types replace only creature types
/// (CR 205.1a); a set base power and toughness replace the
/// copied ones; set colors replace the copied ones (CR 105.1); no mana
/// cost leaves mana value 0 (CR 202.3a).
fn change_characteristics(characteristics: &mut Characteristics, changes: &[CopyException]) {
    for change in changes {
        if let CopyException::Types {
            add,
            remove_supertypes,
        } = change
        {
            let printed = characteristics.clone();
            layers::types::apply_type_change(
                characteristics,
                &Change::AddTypes { kinds: add.clone() },
                &printed,
                &mut false,
            );
            for supertype in remove_supertypes {
                match supertype {
                    Supertype::Legendary => characteristics.legendary = false,
                    Supertype::Basic => characteristics.basic = false,
                    Supertype::Snow => characteristics.snow = false,
                }
            }
        }
    }
    for change in changes {
        match change {
            CopyException::Subtypes {
                add,
                set_creature_types,
            } => {
                if *set_creature_types {
                    characteristics.all_creature_types = false;
                    characteristics.subtypes.retain(|subtype| {
                        mtg_contracts::kir::subtype_card_type(subtype) != Some(CardKind::Creature)
                    });
                }
                for subtype in add {
                    if mtg_contracts::kir::subtype_card_type(subtype)
                        .is_some_and(|kind| characteristics.has_type(kind))
                        && !characteristics.subtypes.contains(subtype)
                    {
                        characteristics.subtypes.push(subtype.clone());
                    }
                }
            }
            CopyException::BasePowerToughness { power, toughness } => {
                characteristics.power = Some(power.clone());
                characteristics.toughness = Some(toughness.clone());
            }
            CopyException::Colors { colors } => characteristics.colors = colors.clone(),
            CopyException::NoManaCost {} => {
                characteristics.mana_cost = ManaCost {
                    generic: Quantity::zero(),
                    colored: Vec::new(),
                };
                characteristics.hybrid_mana.clear();
                characteristics.mana_cost_x = 0;
                characteristics.front_face_mana_value = None;
            }
            _ => {}
        }
    }
}

/// CR 707.9a: each added keyword once.
fn change_keywords(keywords: &mut Vec<KeywordAbility>, changes: &[CopyException]) {
    for change in changes {
        if let CopyException::Keywords { keywords: added } = change {
            for keyword in added {
                if !keywords.contains(keyword) {
                    keywords.push(*keyword);
                }
            }
        }
    }
}

impl ValuesKey {
    /// CR 601.2a: a spell's own card and the face it was cast as; a spell
    /// is no copy of a permanent.
    pub(crate) fn of_spell(spell: ObjectId) -> Self {
        Self::printed(spell.card, spell.face)
    }

    /// The key of a permanent's own values, whatever copies them.
    fn own(
        txn: &RulesTxn,
        card: CardId,
        face: CardFace,
        lock: Option<rooms::LockState>,
    ) -> Result<Self, String> {
        let lock = lock.filter(|_| definition(txn, card).is_ok_and(|root| root.room.is_some()));
        Ok(Self {
            lock,
            ..Self::printed(card, face)
        })
    }

    /// CR 712.8a: a card outside the battlefield and the stack has only its
    /// front face's characteristics.
    pub(in crate::engine) fn of_card(card: ObjectId) -> Self {
        Self::printed(card.card, CardFace::Front)
    }

    /// A definition key independent of any live incarnation (CR 114.3).
    pub(in crate::engine) fn printed(card: CardId, face: CardFace) -> Self {
        Self {
            card,
            face,
            lock: None,
            twin: 0,
        }
    }
}

impl StackInstance {
    /// CR 113.7a: the values whose program this spell or ability runs: a
    /// granted ability's grantor values (CR 113.10a), which a face-down
    /// source never replaces (CR 708.2); another ability's saved key; or the
    /// spell's own (CR 601.2a).
    pub(crate) fn program_key(&self) -> Result<ValuesKey, String> {
        if let Some(key) = self.kind.grantor_key() {
            return Ok(key);
        }
        if !self.kind.is_spell() {
            return self
                .source_key
                .ok_or_else(|| "this ability has no values key".into());
        }
        Ok(ValuesKey::of_spell(self.source_id()?))
    }
}

impl RulesTxn {
    /// CR 113.7a, 603.2-3: the key of `object`'s values now, which a record
    /// of an ability it activates or triggers keeps from then on.
    #[inline]
    pub(crate) fn values_key(&self, object: ObjectId) -> Result<ValuesKey, String> {
        values_key(self, object)
    }

    /// CR 603.10, 608.2h: the key of the values `fact` last had; face-down
    /// characteristics have none (CR 708.2).
    #[inline]
    pub(crate) fn fact_key(&self, fact: &ObjectBefore) -> Result<Option<ValuesKey>, String> {
        fact_key(self, fact)
    }

    /// CR 113.7a, 702.140e: whether the values `fact` last had have
    /// abilities `key` names; with no key, whether no one key names them.
    #[inline]
    pub(crate) fn fact_has_values(
        &self,
        fact: &ObjectBefore,
        key: Option<ValuesKey>,
    ) -> Result<bool, String> {
        fact_has_values(self, fact, key)
    }

    /// CR 113.7a, 702.140e: the values that print static ability `index` of
    /// the live `object`, and its index among them.
    #[inline]
    pub(crate) fn static_origin(
        &self,
        object: ObjectId,
        index: u32,
    ) -> Result<(ValuesKey, u32), String> {
        static_origin(self, object, index)
    }

    /// CR 613.2a, 613.7b: the copy effect `object` has now: its latest
    /// resolved copy effect, otherwise the values it entered as a copy of
    /// (CR 707.5). Every live copiable read takes it first; face-down
    /// characteristics apply after it (CR 613.2b).
    #[inline]
    pub(crate) fn effective_copy<'a>(&'a self, object: &'a Object) -> Option<&'a CopiedValues> {
        effective_copy(self, object)
    }

    /// CR 707.9a, 707.3: the activated abilities `object`'s copiable values
    /// gained from copy exceptions: its effective copy's, or a token copy's
    /// original's. A face-down object has none (CR 708.2).
    #[inline]
    pub(crate) fn gained_abilities<'a>(&'a self, object: &'a Object) -> &'a [AbilityKey] {
        gained_abilities(self, object)
    }

    /// CR 707.2: the one reader of copiable values. The projections below
    /// (`copiable_definition`, `stack_definition`, `fact_definition`) and
    /// token and spell copies all read through it.
    #[inline]
    pub(crate) fn copiable_values<'t: 'c, 'c>(
        &'t self,
        view: CopiableView<'c>,
    ) -> Result<CopiableValues<'t, 'c>, String> {
        copiable_values(self, view)
    }

    /// CR 707.2: `copy`, the copy effect of the permanent `view` reads, as
    /// a copy of it keeps it once that permanent is gone.
    #[inline]
    pub(in crate::engine) fn frozen_copy(
        &self,
        view: CopiableView<'_>,
        copy: &CopiedValues,
    ) -> Result<CopiedValues, String> {
        frozen_copy(self, view, copy)
    }

    /// Printed face for this incarnation, including after departure. A split
    /// card off the stack combines both halves in `copiable_characteristics`.
    /// This lookup alone does not establish presence
    /// or authorize an action. The observer/stack/event owns its ObjectId.
    #[inline]
    pub(crate) fn copiable_definition(
        &self,
        object: impl std::borrow::Borrow<ObjectId>,
    ) -> Result<&Definition, String> {
        copiable_definition(self, object)
    }

    /// The printed definition of a permanent that shows its own front face;
    /// `None` when face-down status, a copy, a merge or a turn may change its
    /// copiable values, and for a Room.
    #[inline]
    pub(super) fn printed_front(&self, live: &Object) -> Result<Option<&Definition>, String> {
        printed_front(self, live)
    }

    /// CR 709.3b–4: an identified split card has both halves' copiable
    /// characteristics everywhere except the stack.
    #[inline]
    pub(super) fn copiable_characteristics(
        &self,
        object: &Object,
    ) -> Result<std::borrow::Cow<'_, Characteristics>, String> {
        copiable_characteristics(self, object)
    }

    /// CR 613.1f, 707.9a: the keywords `object`'s copiable values give it,
    /// those its copy exceptions added included.
    #[inline]
    pub(crate) fn copiable_keywords(
        &self,
        object: ObjectId,
    ) -> Result<Vec<KeywordAbility>, String> {
        copiable_keywords(self, object)
    }

    /// CR 602.2: the activated ability `ability` of `object`, as its
    /// copiable values now give it. Its presence and permission are the
    /// caller's to check.
    #[inline]
    pub(crate) fn object_activated(
        &self,
        object: ObjectId,
        ability: ability_layers::ActivatedKey,
    ) -> Result<&ActivatedAbility, String> {
        object_activated(self, object, ability)
    }

    /// CR 113.7a, 602.2a, 707.9a: the values that define `ability` of
    /// `object` and the identity its stack item keeps: a printed ability
    /// keeps `object`'s values, a granted one its grantor's, and a gained one
    /// the face it is printed on, as that printed ability. No stack item
    /// holds a gained identity.
    #[inline]
    pub(crate) fn activated_origin(
        &self,
        object: ObjectId,
        ability: ability_layers::ActivatedKey,
    ) -> Result<(ValuesKey, ability_layers::ActivatedKey), String> {
        activated_origin(self, object, ability)
    }

    /// CR 113.7a, 602.2: the activated ability a stack item came from, read
    /// from the face it was activated from, so it resolves after its source
    /// leaves or transforms.
    #[inline]
    pub(crate) fn entry_activated(
        &self,
        entry: &StackInstance,
    ) -> Result<&ActivatedAbility, String> {
        entry_activated(self, entry)
    }

    #[inline]
    pub(crate) fn kind_activated(
        &self,
        kind: &StackKind,
        source: ValuesKey,
    ) -> Result<&ActivatedAbility, String> {
        kind_activated(self, kind, source)
    }

    /// CR 113.7a, 712.15: an activated or triggered ability on the stack is
    /// the ability of the face it was activated or triggered from, even after
    /// its source transforms; a spell has the characteristics of its object.
    #[inline]
    pub(crate) fn stack_definition(&self, entry: &StackInstance) -> Result<&Definition, String> {
        stack_definition(self, entry)
    }

    /// CR 707.2, 707.8a, 708.2: the definition a token copy of `original`
    /// has, with no face. A copy of a transforming or modal double-faced
    /// permanent has the whole card whichever face was up, and any other
    /// permanent has one face that never changes, so the definition does
    /// not depend on how often `original` had transformed; the face that
    /// was up is the token's own (`ObjectId::face`). Restoring a token copy
    /// reads this and no face of `original`.
    #[inline]
    pub(crate) fn copied_definition<'t: 'c, 'c>(
        &'t self,
        original: ObjectId,
        face_down: Option<FaceDown>,
        copy: Option<&'c CopiedValues>,
    ) -> Result<CopiableValues<'t, 'c>, String> {
        copied_definition(self, original, face_down, copy)
    }

    /// The Oracle ID of the printed card `key` names; a token's is what it
    /// saved as it was made (`copied_oracle_id`). Display only (CR 203.1).
    #[inline]
    pub(crate) fn key_oracle_id(&self, key: ValuesKey) -> Result<Option<String>, String> {
        key_oracle_id(self, key)
    }

    /// Whether `key` does not name `token` or a token created after it.
    #[inline]
    pub(crate) fn earlier_key(&self, key: ValuesKey, token: CardId) -> bool {
        earlier_key(self, key, token)
    }

    /// The printed card whose Related Card Objects list a recipe token
    /// (Scryfall `all_parts`): the card whose replacement recipe made it
    /// (CR 614.6), else the one whose program created it (its origin's key,
    /// CR 111.1, 113.7a), or, for a token made by a recipe token, that
    /// token's creator. A copy of a recipe token names its
    /// original's (CR 707.2). A key names face-up values only (CR 708.2), so
    /// a face-down creator names none. Display only (CR 203.1).
    #[inline]
    pub(crate) fn token_creator_oracle_id<'t>(
        &'t self,
        token: &'t tokens::TokenIdentity,
    ) -> Result<Option<String>, String> {
        token_creator_oracle_id(self, token)
    }

    /// The creator ([`RulesTxn::token_creator_oracle_id`]) of the token whose
    /// values `object` has, or last had in `kept` once it left (CR 608.2h);
    /// none for a card's values. Only for an object those values name.
    #[inline]
    pub(crate) fn source_creator_oracle_id(
        &self,
        object: ObjectId,
        kept: Option<&ObjectBefore>,
    ) -> Result<Option<String>, String> {
        source_creator_oracle_id(self, object, kept)
    }

    /// CR 707.2, 707.3, 708.2: the Oracle ID of the printed card a copy made
    /// from `values` shows, read from that one copiable-values read. Values
    /// from no card (face down) name none. Values from a token name what
    /// that token saved as it was made: a recipe token or a copy of a
    /// face-down original names none, so nothing unknown when a copy was
    /// made is learned later. Display only (CR 203.1).
    #[inline]
    pub(crate) fn copied_oracle_id(
        &self,
        values: &CopiableValues<'_, '_>,
    ) -> Result<Option<String>, String> {
        copied_oracle_id(self, values)
    }

    /// The definition captured facts were taken from: the face-down
    /// characteristics, or the face a transforming permanent had up.
    #[inline]
    pub(crate) fn fact_definition(&self, fact: &ObjectBefore) -> Result<&Definition, String> {
        fact_definition(self, fact)
    }

    /// CR 201.2: the names of `object`, the one reader every name
    /// comparison uses (the name atoms, the legend rule, "share a name" and
    /// "different names").
    #[inline]
    pub(crate) fn object_names<'txn>(
        &'txn self,
        object: &Object,
    ) -> Result<Vec<&'txn str>, String> {
        object_names(self, object)
    }

    /// CR 201.2, 609.7a, 708.2a, 709.3b: the names of a frozen `ObjectBefore`
    /// appearance, following the same face-down and split-card rules as
    /// [`Self::object_names`].
    #[inline]
    pub(crate) fn fact_names<'txn>(
        &'txn self,
        fact: &ObjectBefore,
    ) -> Result<Vec<&'txn str>, String> {
        fact_names(self, fact)
    }

    /// The printed face `key` names.
    #[inline]
    pub(crate) fn face_definition(&self, key: ValuesKey) -> Result<&Definition, String> {
        face_definition(self, key)
    }

    /// CR 707.2: the printed definition of a card that is no object on the
    /// battlefield or the stack, which no copy effect changes: a card in a
    /// hand, library, graveyard, exile or the command zone, a card proposed
    /// to be cast or played before it is a spell (CR 601.2a, 305.1), and the
    /// setup configuration.
    #[inline]
    pub(crate) fn card_definition(&self, card: CardId) -> Result<&Definition, String> {
        definition(self, card)
    }

    /// The physical card (or generated token) that represents an object,
    /// whatever its copiable values: whether it can transform
    /// (CR 701.27d, 712.7), the hidden card of a face-down object (CR 708.8),
    /// layout gates, and invariants that a saved id names a card face.
    #[inline]
    pub(crate) fn physical_definition(&self, card: CardId) -> Result<&Definition, String> {
        definition(self, card)
    }
}

#[inline]
fn frozen_copy(
    txn: &RulesTxn,
    view: CopiableView<'_>,
    copy: &CopiedValues,
) -> Result<CopiedValues, String> {
    merged::frozen_copy(txn, view, copy)
}

fn effective_copy<'a>(txn: &'a RulesTxn, object: &'a Object) -> Option<&'a CopiedValues> {
    txn.state
        .rules
        .copy_effects()
        .get(&object.id)
        .or(object.copy.as_ref())
}
fn gained_abilities<'a>(txn: &'a RulesTxn, object: &'a Object) -> &'a [AbilityKey] {
    if object.face_down.is_some() {
        return &[];
    }
    if let Some(copy) = txn.effective_copy(object) {
        return copy.gained();
    }
    own_gained(txn, object.id.card)
}

/// CR 613.2a, 731.2a: the values of the permanent `host` once `spell` has
/// merged over or under it.
pub(in crate::engine) fn merge_values(
    txn: &RulesTxn,
    host: &Object,
    spell: ObjectId,
    over: bool,
    covered: Option<FaceDown>,
    timestamp: u64,
) -> Result<CopiedValues, String> {
    let gained = match (&covered, &host.copy) {
        (Some(_), _) => vec![],
        (None, Some(copy)) => copy.gained().to_vec(),
        (None, None) => own_gained(txn, host.id.card).to_vec(),
    };
    let component = ValuesKey::own(txn, spell.card, spell.face, None)?;
    Ok(CopiedValues::merged(
        host.copy.clone(),
        gained,
        covered,
        component,
        over,
        timestamp,
    ))
}

/// The abilities the copy a token's definition was made from had gained.
fn own_gained(txn: &RulesTxn, mut card: CardId) -> &[AbilityKey] {
    // CR 707.3: a token's generated definition holds only the base face.
    // Follow earlier tokens until the first saved copy, never past a face-down original.
    while let Some(token) = txn.state.rules.tokens.get(&card) {
        let tokens::TokenTemplate::TokenCopy {
            original,
            original_face_down: None,
            original_copy,
            ..
        } = &token.spec
        else {
            break;
        };
        if let Some(copy) = original_copy {
            return copy.gained();
        }
        if original.card >= card {
            break;
        }
        card = original.card;
    }
    &[]
}

/// CR 707.2, 707.3, 731.2a: whether a permanent's copiable values are those
/// of a merged permanent, its own or, through any copies, another's.
pub(in crate::engine) fn has_merged_values(
    txn: &RulesTxn,
    object: &Object,
) -> Result<bool, String> {
    let values = txn.copiable_values(CopiableView::Live(object.id))?;
    if values.merged.is_some() {
        return Ok(true);
    }
    // CR 708.2: like [`own_gained`], never past a face-down original.
    let mut next = values.card;
    while let Some(card) = next
        && let Some(token) = txn.state.rules.tokens.get(&card)
        && let tokens::TokenTemplate::TokenCopy {
            original,
            original_face_down: None,
            original_copy,
            ..
        } = &token.spec
    {
        next = match original_copy {
            None => Some(original.card),
            Some(CopiedValues::Card { key, .. }) => Some(key.card),
            Some(CopiedValues::FaceDown { .. }) => None,
            Some(CopiedValues::Merged { .. }) => return Ok(true),
        }
        .filter(|original| *original < card);
    }
    Ok(false)
}

fn values_key(txn: &RulesTxn, object: ObjectId) -> Result<ValuesKey, String> {
    txn.copiable_values(CopiableView::Live(object))?.key()
}
fn fact_key(txn: &RulesTxn, fact: &ObjectBefore) -> Result<Option<ValuesKey>, String> {
    Ok(txn.copiable_values(fact.view())?.key)
}

fn fact_has_values(
    txn: &RulesTxn,
    fact: &ObjectBefore,
    key: Option<ValuesKey>,
) -> Result<bool, String> {
    let values = txn.copiable_values(fact.view())?;
    Ok(match key {
        Some(key) => values.has_values(key),
        None => values.key.is_none(),
    })
}

fn static_origin(txn: &RulesTxn, object: ObjectId, index: u32) -> Result<(ValuesKey, u32), String> {
    txn.copiable_values(CopiableView::Live(object))?
        .origin(AbilityList::Statics, index)
}

fn copied_oracle_id(
    txn: &RulesTxn,
    values: &CopiableValues<'_, '_>,
) -> Result<Option<String>, String> {
    card_oracle_id(txn, values.card)
}
fn key_oracle_id(txn: &RulesTxn, key: ValuesKey) -> Result<Option<String>, String> {
    card_oracle_id(txn, Some(key.card))
}
fn token_creator_oracle_id<'t>(
    txn: &'t RulesTxn,
    mut token: &'t tokens::TokenIdentity,
) -> Result<Option<String>, String> {
    // Each step reads another token identity; a consistent state never
    // repeats one, so a longer walk is a corrupt state, not a creator.
    for _ in 0..=txn.state.rules.tokens.len() {
        let next = match &token.spec {
            tokens::TokenTemplate::Recipe(_) => {
                let key = if let Some(key) = token.replaced_by {
                    key
                } else {
                    let (Some(origin), Some(recipe)) =
                        (&token.origin, token.spec.creation_recipe())
                    else {
                        let board = txn.prepared.loaded_board();
                        let loaded = board.and_then(|board| board.token(token.source.card));
                        return Ok(loaded.and_then(|loaded| loaded.maker.clone()));
                    };
                    // CR 113.10a: a granted ability's key is its grantor's,
                    // whose programs include the ones it grants; a program
                    // that does not hold the recipe names no creator.
                    if !tokens::creator_program_holds(txn, Some(origin), &mut |program| {
                        tokens::matches_origin_recipe(program, origin, &recipe)
                    })? {
                        return Ok(None);
                    }
                    origin.key
                };
                match txn.state.rules.tokens.get(&key.card) {
                    Some(maker) if maker.spec.copied_oracle_id().is_none() => maker,
                    _ => return key_oracle_id(txn, key),
                }
            }
            // CR 707.2, 707.3: a copy of values a recipe token had names
            // that token's creator, through any copy effect it had.
            tokens::TokenTemplate::TokenCopy {
                original,
                original_face_down: None,
                original_copy,
                copied_oracle_id: None,
            } => {
                let values = match original_copy {
                    None => original.card,
                    Some(copy) => match copy.top_card() {
                        Some(card) => card,
                        None => return Ok(None),
                    },
                };
                match txn.state.rules.tokens.get(&values) {
                    Some(prior) => prior,
                    None => return Ok(None),
                }
            }
            _ => return Ok(None),
        };
        token = next;
    }
    Err("token creator walk exceeds the token history".into())
}

fn earlier_key(txn: &RulesTxn, key: ValuesKey, token: CardId) -> bool {
    key.card < token || !txn.state.rules.tokens.contains_key(&key.card)
}

fn source_creator_oracle_id(
    txn: &RulesTxn,
    object: ObjectId,
    kept: Option<&ObjectBefore>,
) -> Result<Option<String>, String> {
    let view = match kept {
        _ if txn.current(object).is_ok() => CopiableView::Live(object),
        Some(facts) => facts.view(),
        None => return Ok(None),
    };
    let card = txn.copiable_values(view)?.card;
    match card.and_then(|card| txn.state.rules.tokens.get(&card)) {
        Some(token) => txn.token_creator_oracle_id(token),
        None => Ok(None),
    }
}

fn card_oracle_id(txn: &RulesTxn, card: Option<CardId>) -> Result<Option<String>, String> {
    let Some(card) = card else {
        return Ok(None);
    };
    Ok(match txn.state.rules.tokens.get(&card) {
        Some(token) => token.spec.copied_oracle_id().map(str::to_owned),
        None => Some(
            txn.state
                .rules
                .cards
                .get(&card)
                .ok_or("copied card has no physical identity")?
                .oracle_id
                .clone(),
        ),
    })
}

#[inline]
fn copied_definition<'txn: 'c, 'c>(
    txn: &'txn RulesTxn,
    original: ObjectId,
    face_down: Option<FaceDown>,
    copy: Option<&'c CopiedValues>,
) -> Result<CopiableValues<'txn, 'c>, String> {
    copiable_values(
        txn,
        CopiableView::Fact {
            source: original,
            transforms: 0,
            face_down,
            copy,
            lock: None,
        },
    )
}

fn copiable_values<'txn: 'c, 'c>(
    txn: &'txn RulesTxn,
    view: CopiableView<'c>,
) -> Result<CopiableValues<'txn, 'c>, String> {
    // `permanent`: the object is not a spell, so a two-faced card keeps both
    // faces (CR 707.8a); a spell keeps them only as a permanent spell
    // (CR 707.10g).
    // `copy`: the values a permanent entered as a copy of (CR 707.5).
    // `lock`: a battlefield Room's own unlocked doors (CR 709.5).
    let (card, face, face_down, permanent, copy, lock) = match view {
        CopiableView::Live(id) => {
            let live = txn
                .state
                .rules
                .objects
                .get(&id.card)
                .filter(|live| live.id == id)
                .ok_or("copiable values of an incarnation that is not present")?;
            (
                id.card,
                live.face(),
                live.face_down,
                live.zone != Zone::Stack,
                txn.effective_copy(live),
                (live.zone == Zone::Battlefield).then(|| rooms::LockState::of(&live.designations)),
            )
        }
        CopiableView::Fact {
            source,
            transforms,
            face_down,
            copy,
            lock,
        } => (
            source.card,
            face_after(source.face, transforms),
            face_down,
            true,
            copy,
            lock,
        ),
        CopiableView::Stack(entry) => {
            let source = entry.source_id()?;
            if let StackKind::Triggered {
                ability: EffectiveTriggerAbility::FaceDown { origin, .. },
                ..
            } = entry.kind
            {
                return Ok(CopiableValues {
                    copied_face: false,
                    definition: origin.definition(txn)?,
                    face: CardFace::Front,
                    card: None,
                    key: None,
                    changes: &[],
                    lock: None,
                    merged: None,
                });
            }
            if !entry.kind.is_spell() {
                // CR 113.7a: an ability is read from the face it came from.
                let key = entry.program_key()?;
                return Ok(CopiableValues {
                    copied_face: false,
                    definition: txn.face_definition(key)?,
                    face: CardFace::Front,
                    card: Some(source.card),
                    key: Some(key),
                    changes: &[],
                    lock: None,
                    merged: None,
                });
            }
            (
                source.card,
                entry.program_face(),
                FaceDown::cast(txn, source.card, txn.is_face_down(source))?,
                false,
                None,
                None,
            )
        }
        CopiableView::Spell {
            original,
            face_down,
        } => (
            original.card,
            original.face,
            FaceDown::cast(txn, original.card, face_down)?,
            false,
            None,
            None,
        ),
    };
    // CR 708.2: a face-down permanent has no exceptions; a copy of
    // face-down values keeps its own (CR 707.9b).
    if let Some(origin) = FaceDown::values(face_down, copy) {
        return Ok(CopiableValues {
            copied_face: false,
            definition: origin.definition(txn)?,
            face: CardFace::Front,
            card: None,
            key: None,
            changes: match copy {
                Some(copy) if face_down.is_none() => copy.changes(),
                _ => &[],
            },
            lock: None,
            merged: None,
        });
    }
    // CR 707.8: a copy of a permanent has the values of the face that was
    // up; only a token copy, made by `create_tokens`, keeps both faces
    // (CR 707.8a).
    if let Some(CopiedValues::Card { key, changes, .. }) = copy {
        return Ok(room_values(
            CopiableValues {
                copied_face: true,
                definition: face_definition(txn, *key)?,
                face: CardFace::Front,
                card: Some(key.card),
                key: Some(*key),
                changes,
                lock: None,
                merged: None,
            },
            lock,
        ));
    }
    if let Some(values @ CopiedValues::Merged { .. }) = copy {
        // CR 709.5b-d: a fact that kept no lock state reads both doors locked.
        let lock = Some(lock.unwrap_or(rooms::LockState::Locked));
        let merged = merged::definition(txn, ValuesKey::own(txn, card, face, lock)?, lock, values)?;
        return Ok(CopiableValues {
            copied_face: false,
            definition: &merged.definition,
            face: CardFace::Front,
            card: merged.top().map(|key| key.card),
            key: None,
            changes: &[],
            lock: None,
            merged: Some(merged),
        });
    }
    let root = definition(txn, card)?;
    let key = Some(ValuesKey {
        card,
        face,
        lock: None,
        twin: 0,
    });
    let selected = root.face(face).ok_or("card has no selected face")?;
    if root.room.is_some() && permanent && lock.is_some() {
        return Ok(room_values(
            CopiableValues {
                copied_face: false,
                definition: root,
                face: CardFace::Front,
                card: Some(card),
                key,
                changes: &[],
                lock: None,
                merged: None,
            },
            lock,
        ));
    }
    let keeps_faces = root.transforms()
        && (permanent
            || selected
                .spell
                .as_ref()
                .is_some_and(|spell| spell.resolution == SpellResolution::Permanent));
    Ok(if keeps_faces {
        CopiableValues {
            copied_face: false,
            definition: root,
            face,
            card: Some(card),
            key,
            changes: &[],
            lock: None,
            merged: None,
        }
    } else {
        CopiableValues {
            copied_face: false,
            definition: selected,
            face: CardFace::Front,
            card: Some(card),
            key,
            changes: &[],
            lock: None,
            merged: None,
        }
    })
}

/// CR 709.5, 709.5b: a battlefield Room's values (its own, or a copy's)
/// are those of its lock state, keyed by that state (CR 113.7a).
fn room_values<'d, 'c>(
    mut values: CopiableValues<'d, 'c>,
    lock: Option<rooms::LockState>,
) -> CopiableValues<'d, 'c> {
    if values.definition.room.is_some()
        && let Some(lock) = lock
        && let Some(key) = &mut values.key
    {
        key.lock = Some(lock);
        values.lock = Some(lock);
    }
    values
}
fn copiable_definition(
    txn: &RulesTxn,
    object: impl std::borrow::Borrow<ObjectId>,
) -> Result<&Definition, String> {
    let id = *object.borrow();
    let Some(live) = txn
        .state
        .rules
        .objects
        .get(&id.card)
        .filter(|live| live.id == id)
    else {
        // COR-20 rule 1: an id that names no live object has no copiable values
        // of its own. A caller reads the moment it means: a proposal's face
        // (`proposal_definition`), facts kept as it was (`fact_definition`), or
        // a card's printed face (`face_definition`).
        return Err(format!("{id:?} names no live object"));
    };
    if let Some(printed) = printed_front(txn, live)? {
        return Ok(printed);
    }
    copiable_values(txn, CopiableView::Live(id))?.current()
}
fn printed_front<'txn>(
    txn: &'txn RulesTxn,
    live: &Object,
) -> Result<Option<&'txn Definition>, String> {
    if live.face_down.is_some()
        || live.copy.is_some()
        || live.id.face != CardFace::Front
        || live.transforms != 0
        || !txn.state.rules.copy_effects().is_empty()
    {
        return Ok(None);
    }
    Ok(Some(definition(txn, live.id.card)?).filter(|printed| printed.room.is_none()))
}
/// CR 201.2, 707.2, 613.1a: an object's names are copiable values. Rules
/// text compares the exact Oracle name: printings with another printed or
/// flavour name are the same Oracle card (CR 201.3, 201.6).
/// - CR 708.2a: a face-down object has no name. CR 406.3a, 702.75a: neither
///   has a card exiled face down.
/// - CR 709.3b, 709.4a: a split card has both halves' names except on the
///   stack, where it has the cast half's; a fused split spell has both
///   (CR 702.102b, 709.4d). On the battlefield a Room, or a permanent whose
///   copied or topmost merged values are one's, has the names of its unlocked
///   doors (CR 709.5a-b, 731.2a); a locked Room has none.
/// - CR 712.6a, 716.4: any other two-part card outside the battlefield and
///   stack has only its front face's (or normal) name, including an
///   adventurer exiled on an adventure.
/// - CR 712.6c-d, 716.3b-c: on the stack or battlefield, the face that is
///   up; an Adventure spell, and a copy of one, has the Adventure's name.
/// - Meld and flip layouts are rejected at ingest.
///
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
fn object_names<'txn>(txn: &'txn RulesTxn, object: &Object) -> Result<Vec<&'txn str>, String> {
    if object.face_down.is_some() || object.exiled_face_down.is_some() {
        return Ok(vec![]);
    }
    if object.zone == Zone::Battlefield {
        return copiable_values(txn, CopiableView::Live(object.id))?.names(txn);
    }
    let card = definition(txn, object.id.card)?;
    let names: Vec<&str> = match object.zone {
        // CR 601.2a, 707.2: a spell only proposed is no live object yet; it
        // has the name of the face it is cast as, read below.
        Zone::Stack if card.layout != FaceLayout::Split && txn.current(object.id).is_ok() => {
            vec![&txn.copiable_definition(object.id)?.name]
        }
        Zone::Stack if object.id.face != CardFace::Fused => vec![
            &card
                .face(object.id.face)
                .ok_or("card has no selected face")?
                .name,
        ],
        _ if card.layout == FaceLayout::Split => std::iter::once(&card.name)
            .chain(card.back_face.as_deref().map(|half| &half.name))
            .map(String::as_str)
            .collect(),
        _ => vec![&card.name],
    };
    Ok(names.into_iter().filter(|name| !name.is_empty()).collect())
}
fn fact_names<'txn>(txn: &'txn RulesTxn, fact: &ObjectBefore) -> Result<Vec<&'txn str>, String> {
    if fact.face_down.is_some() || fact.exiled_face_down.is_some() {
        return Ok(vec![]);
    }
    if fact.zone == Zone::Battlefield {
        return copiable_values(txn, fact.view())?.names(txn);
    }
    let card = definition(txn, fact.object.card)?;
    let names: Vec<&str> = match fact.zone {
        Zone::Stack if card.layout != FaceLayout::Split => {
            vec![&fact_definition(txn, fact)?.name]
        }
        Zone::Stack if fact.object.face != CardFace::Fused => vec![
            &card
                .face(fact.object.face)
                .ok_or("card has no selected face")?
                .name,
        ],
        _ if card.layout == FaceLayout::Split => std::iter::once(&card.name)
            .chain(card.back_face.as_deref().map(|half| &half.name))
            .map(String::as_str)
            .collect(),
        _ => vec![&card.name],
    };
    Ok(names.into_iter().filter(|name| !name.is_empty()).collect())
}
fn copiable_characteristics<'txn>(
    txn: &'txn RulesTxn,
    object: &Object,
) -> Result<std::borrow::Cow<'txn, Characteristics>, String> {
    let values = txn.copiable_values(CopiableView::Live(object.id))?;
    let definition = values.current()?;
    if object.zone != Zone::Stack
        && definition.layout == FaceLayout::Split
        && values.lock().is_none()
    {
        Ok(definition.card_characteristics())
    } else {
        values.characteristics()
    }
}
fn copiable_keywords(txn: &RulesTxn, object: ObjectId) -> Result<Vec<KeywordAbility>, String> {
    Ok(txn
        .copiable_values(CopiableView::Live(object))?
        .keywords()?
        .into_owned())
}
fn object_activated(
    txn: &RulesTxn,
    object: ObjectId,
    ability: ability_layers::ActivatedKey,
) -> Result<&ActivatedAbility, String> {
    match ability {
        ActivatedAbilityIdentity::Printed { index } => txn
            .copiable_definition(object)?
            .activated
            .get(index as usize)
            .ok_or_else(|| "unknown activated ability".into()),
        // CR 113.10a, 613.1f: a granted ability exists while its row does.
        ActivatedAbilityIdentity::Granted { grant } => txn
            .granted_activated_abilities(object)?
            .into_iter()
            .find_map(|(key, ability)| (key == grant).then_some(ability))
            .ok_or_else(|| "ability is not granted".into()),
        ActivatedAbilityIdentity::Gained { index } => {
            let gained = txn
                .gained_abilities(txn.current(object)?)
                .get(index as usize)
                .ok_or("unknown gained ability")?;
            match gained.resolve(txn)? {
                Gained::Activated(a) => Ok(a),
                Gained::Triggered(_) => Err("cannot activate a trigger".into()),
            }
        }
        ActivatedAbilityIdentity::Exception { .. } => Err("stack-only copy exception".into()),
    }
}
fn activated_origin(
    txn: &RulesTxn,
    object: ObjectId,
    ability: ability_layers::ActivatedKey,
) -> Result<(ValuesKey, ability_layers::ActivatedKey), String> {
    Ok(match ability {
        ActivatedAbilityIdentity::Printed { index } => {
            let (key, index) = txn
                .copiable_values(CopiableView::Live(object))?
                .origin(AbilityList::Activated, index)?;
            (key, ActivatedAbilityIdentity::Printed { index })
        }
        // CR 113.7a, 607.2a: a borrowed ability is the exiled card's printed
        // one, as a copy-gained ability is its giver's.
        ActivatedAbilityIdentity::Granted {
            grant:
                ability_layers::GrantKey::Borrowed {
                    member,
                    position: mtg_view::BorrowedPosition::Activated { index },
                    ..
                },
        } => (
            ValuesKey::of_card(member),
            ActivatedAbilityIdentity::Printed { index },
        ),
        ActivatedAbilityIdentity::Granted { grant } => {
            let (key, grant) = ability_layers::grant_origin(txn, grant)?;
            (key, ActivatedAbilityIdentity::Granted { grant })
        }
        ActivatedAbilityIdentity::Gained { index } => {
            let gained = *txn
                .gained_abilities(txn.current(object)?)
                .get(index as usize)
                .ok_or("unknown gained ability")?;
            let stacked = match gained.location {
                GainedAbilityLocation::Printed { index } => {
                    ActivatedAbilityIdentity::Printed { index }
                }
                GainedAbilityLocation::Exception {
                    static_index,
                    exception_index,
                } => ActivatedAbilityIdentity::Exception {
                    static_index,
                    exception_index,
                },
            };
            (gained.key, stacked)
        }
        ActivatedAbilityIdentity::Exception { .. } => {
            return Err("stack-only copy exception".into());
        }
    })
}
fn entry_activated<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Result<&'txn ActivatedAbility, String> {
    kind_activated(txn, &entry.kind, entry.program_key()?)
}
/// CR 113.7a: the activated ability `kind` names, read from the face of
/// its source it was activated from (`source`), or from its grantor's face.
fn kind_activated<'txn>(
    txn: &'txn RulesTxn,
    kind: &StackKind,
    source: ValuesKey,
) -> Result<&'txn ActivatedAbility, String> {
    let StackKind::Activated { ability, .. } = kind else {
        return Err("stack item is not an activated ability".into());
    };
    match *ability {
        ActivatedAbilityIdentity::Printed { index } => txn
            .face_definition(source)?
            .activated
            .get(index as usize)
            .ok_or_else(|| "missing activated ability".into()),
        ActivatedAbilityIdentity::Granted { grant } => {
            let grantor = kind
                .grantor_key()
                .ok_or("granted ability without its grantor")?;
            ability_layers::granted_activated(txn.face_definition(grantor)?, grant)
        }
        ActivatedAbilityIdentity::Exception {
            static_index,
            exception_index,
        } => exception_activation(txn, source, static_index, exception_index),
        ActivatedAbilityIdentity::Gained { .. } => {
            Err("a stack item holds a gained ability".into())
        }
    }
}
pub(super) fn exception_activation(
    txn: &RulesTxn,
    key: ValuesKey,
    static_index: u32,
    exception_index: u32,
) -> Result<&ActivatedAbility, String> {
    let origin = AbilityKey {
        key,
        location: GainedAbilityLocation::Exception {
            static_index,
            exception_index,
        },
    };
    match origin.resolve(txn)? {
        Gained::Activated(a) => Ok(a),
        Gained::Triggered(_) => Err("expected a copy-gained activation".into()),
    }
}
fn stack_definition<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Result<&'txn Definition, String> {
    copiable_values(txn, CopiableView::Stack(entry))?.current()
}
fn fact_definition<'txn>(
    txn: &'txn RulesTxn,
    fact: &ObjectBefore,
) -> Result<&'txn Definition, String> {
    copiable_values(txn, fact.view())?.current()
}
/// The immutable physical card or generated token definition, which no
/// copy effect changes. Read only through the doors above.
#[inline]
fn definition(txn: &RulesTxn, card: CardId) -> Result<&Definition, String> {
    if !txn.state.rules.tokens.is_empty()
        && card.0 >= txn.state.rules.min_token_id()
        && let Some(token) = txn.state.rules.tokens.get(&card)
    {
        if let tokens::TokenTemplate::PrepareCopy { prepare_oracle_id } = &token.spec {
            return txn
                .prepared
                .catalog
                .definition_by_oracle_id(prepare_oracle_id)
                .filter(|d| d.layout == FaceLayout::Preparation)
                .and_then(|d| d.back_face.as_deref())
                .ok_or_else(|| "missing prepare spell".into());
        }
        return token.generated_definition();
    }
    if Arc::ptr_eq(&txn.state.rules.cards, &txn.card_index.cards)
        && let Some(&row) = txn.card_index.data.definitions.get(card.0 as usize)
        && let Some(definition) = txn.prepared.catalog.definitions.get(row as usize)
    {
        return Ok(definition);
    }
    let physical = txn
        .state
        .rules
        .cards
        .get(&card)
        .ok_or("unknown physical card")?;
    if let Some(&row) = txn.card_index.data.definitions.get(card.0 as usize)
        && let Some(definition) = txn.prepared.catalog.definitions.get(row as usize)
        && definition.oracle_id == physical.oracle_id
    {
        return Ok(definition);
    }
    txn.prepared
        .catalog
        .definition_by_oracle_id(&physical.oracle_id)
        .ok_or_else(|| "missing admitted definition".into())
}
fn face_definition(txn: &RulesTxn, key: ValuesKey) -> Result<&Definition, String> {
    let root = definition(txn, key.card)?;
    match key.lock {
        None => root.face(key.face),
        Some(lock) if key.face == CardFace::Front => lock.values(root),
        Some(_) => None,
    }
    .ok_or_else(|| "card has no selected face".into())
}
