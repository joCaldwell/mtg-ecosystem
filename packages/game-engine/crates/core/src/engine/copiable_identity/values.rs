//! Live, fact, and stack copiable-values projection, names, and merged-values helpers.
use mtg_contracts::{
    CardFace, Characteristics, Definition, FaceLayout, Keyword, Quantity, SpellResolution,
};

use crate::engine::{
    CardId, EffectiveTriggerAbility, FaceDown, Object, ObjectBefore, ObjectId, RulesTxn,
    StackInstance, StackKind, Zone, face_after, rooms, tokens,
};

use super::changes::{change_characteristics, change_definition, change_keywords};
use super::{
    AbilityKey, AbilityList, CopiableValues, CopiableView, CopiedValues, MergedDefinition,
    ValuesKey, definition, face_definition, merged,
};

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
    pub(in crate::engine) fn room<'t: 'd>(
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
    pub(in crate::engine) fn doors<'t: 'd>(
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
    pub(crate) fn keywords(&self) -> Result<std::borrow::Cow<'d, [Keyword]>, String> {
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
    pub(in crate::engine) fn printed_front(
        &self,
        live: &Object,
    ) -> Result<Option<&Definition>, String> {
        printed_front(self, live)
    }

    /// CR 709.3b–4: an identified split card has both halves' copiable
    /// characteristics everywhere except the stack.
    #[inline]
    pub(in crate::engine) fn copiable_characteristics(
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
    ) -> Result<std::borrow::Cow<'_, [Keyword]>, String> {
        copiable_keywords(self, object)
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
pub(in crate::engine) fn own_gained(txn: &RulesTxn, mut card: CardId) -> &[AbilityKey] {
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

enum UnpackedView<'txn, 'c> {
    Direct(CopiableValues<'txn, 'c>),
    Subject {
        card: CardId,
        face: CardFace,
        face_down: Option<FaceDown>,
        permanent: bool,
        copy: Option<&'c CopiedValues>,
        lock: Option<rooms::LockState>,
    },
}

fn unpack_view<'txn: 'c, 'c>(
    txn: &'txn RulesTxn,
    view: CopiableView<'c>,
) -> Result<UnpackedView<'txn, 'c>, String> {
    // `permanent`: the object is not a spell, so a two-faced card keeps both
    // faces (CR 707.8a); a spell keeps them only as a permanent spell
    // (CR 707.10g).
    // `copy`: the values a permanent entered as a copy of (CR 707.5).
    // `lock`: a battlefield Room's own unlocked doors (CR 709.5).
    Ok(match view {
        CopiableView::Live(id) => {
            let live = txn
                .state
                .rules
                .objects
                .get(&id.card)
                .filter(|live| live.id == id)
                .ok_or("copiable values of an incarnation that is not present")?;
            UnpackedView::Subject {
                card: id.card,
                face: live.face(),
                face_down: live.face_down,
                permanent: live.zone != Zone::Stack,
                copy: txn.effective_copy(live),
                lock: (live.zone == Zone::Battlefield).then(|| rooms::LockState::of(&live.marks)),
            }
        }
        CopiableView::Fact {
            source,
            transforms,
            face_down,
            copy,
            lock,
        } => UnpackedView::Subject {
            card: source.card,
            face: face_after(source.face, transforms),
            face_down,
            permanent: true,
            copy,
            lock,
        },
        CopiableView::Stack(entry) => {
            let source = entry.source_id()?;
            if let StackKind::Triggered {
                ability: EffectiveTriggerAbility::FaceDown { origin, .. },
                ..
            } = entry.kind
            {
                return Ok(UnpackedView::Direct(CopiableValues {
                    copied_face: false,
                    definition: origin.definition(txn)?,
                    face: CardFace::Front,
                    card: None,
                    key: None,
                    changes: &[],
                    lock: None,
                    merged: None,
                }));
            }
            if !entry.kind.is_spell() {
                // CR 113.7a: an ability is read from the face it came from.
                let key = entry.program_key()?;
                return Ok(UnpackedView::Direct(CopiableValues {
                    copied_face: false,
                    definition: txn.face_definition(key)?,
                    face: CardFace::Front,
                    card: Some(source.card),
                    key: Some(key),
                    changes: &[],
                    lock: None,
                    merged: None,
                }));
            }
            UnpackedView::Subject {
                card: source.card,
                face: entry.program_face(),
                face_down: FaceDown::cast(txn, source.card, txn.is_face_down(source))?,
                permanent: false,
                copy: None,
                lock: None,
            }
        }
        CopiableView::Spell {
            original,
            face_down,
        } => UnpackedView::Subject {
            card: original.card,
            face: original.face,
            face_down: FaceDown::cast(txn, original.card, face_down)?,
            permanent: false,
            copy: None,
            lock: None,
        },
    })
}

fn copiable_values<'txn: 'c, 'c>(
    txn: &'txn RulesTxn,
    view: CopiableView<'c>,
) -> Result<CopiableValues<'txn, 'c>, String> {
    let (card, face, face_down, permanent, copy, lock) = match unpack_view(txn, view)? {
        UnpackedView::Direct(values) => return Ok(values),
        UnpackedView::Subject {
            card,
            face,
            face_down,
            permanent,
            copy,
            lock,
        } => (card, face, face_down, permanent, copy, lock),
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
    // CR 707.10, 719.3c–d, 721.3c: a copy must retain the selected
    // inset for its characteristics and its spell completion.
    let keeps_faces = face == CardFace::Back
        && (root.layout.prototype() || root.layout.finish().is_some())
        || root.transforms()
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

fn copiable_keywords(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<std::borrow::Cow<'_, [Keyword]>, String> {
    txn.copiable_values(CopiableView::Live(object))?.keywords()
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
