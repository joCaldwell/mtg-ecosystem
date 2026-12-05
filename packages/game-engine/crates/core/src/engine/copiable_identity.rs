//! CR 400.7 and 707.2 (2026-09-25): every incarnation's copiable values are
//! its immutable physical (or generated token) definition and, for two-part
//! cards, the face chosen for that incarnation (CR 712.8a,f, 715.3b) or the
//! face a transforming permanent currently has up (CR 712.8d-e, 712.18).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

impl RulesTxn {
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

    /// CR 709.3b–4: an identified split card has both halves' copiable
    /// characteristics everywhere except the stack.
    #[inline]
    pub(super) fn copiable_characteristics(
        &self,
        object: &Object,
    ) -> Result<std::borrow::Cow<'_, Characteristics>, String> {
        copiable_characteristics(self, object)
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

    /// CR 113.7a, 712.18: an activated or triggered ability on the stack is
    /// the ability of the face it was activated or triggered from, even after
    /// its source transforms; a spell has the characteristics of its object.
    #[inline]
    pub(crate) fn stack_definition(&self, entry: &StackInstance) -> Result<&Definition, String> {
        stack_definition(self, entry)
    }

    /// The definition captured facts were taken from: the face-down
    /// characteristics, or the face a transforming permanent had up.
    #[inline]
    pub(crate) fn fact_definition(
        &self,
        source: ObjectId,
        transforms: u32,
        face_down: bool,
    ) -> Result<&Definition, String> {
        fact_definition(self, source, transforms, face_down)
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

    #[inline]
    pub(super) fn face_definition(
        &self,
        card: CardId,
        face: CardFace,
    ) -> Result<&Definition, String> {
        face_definition(self, card, face)
    }
}

fn copiable_definition(
    txn: &RulesTxn,
    object: impl std::borrow::Borrow<ObjectId>,
) -> Result<&Definition, String> {
    let id = object.borrow();
    let definition = txn.definition(id.card)?;
    // CR 712.18: a transformed permanent is the same object with its
    // other face up. Only the current incarnation has transformed.
    let face = match txn.state.rules.objects.get(&id.card) {
        // CR 708.2, 707.2: a face-down object's copiable values are the
        // face-down characteristics until it is turned face up.
        Some(live) if live.face_down && live.id == *id => {
            return Ok(face_down::face_down_definition());
        }
        Some(live) if definition.transforms() && live.id == *id => live.face(),
        _ => id.face,
    };
    definition
        .face(face)
        .ok_or_else(|| "card has no selected face".into())
}
/// CR 201.2, 707.2, 613.1a: an object's names are copiable values. Rules
/// text compares the exact Oracle name: printings with another printed or
/// flavour name are the same Oracle card (CR 201.3, 201.6).
/// - CR 708.2a: a face-down object has no name. CR 406.3a, 702.75a: neither
///   has a card exiled face down by hideaway.
/// - CR 709.3b, 709.4a: a split card has both halves' names except on the
///   stack, where it has the cast half's. Fuse and Aftermath are rejected
///   when the card compiles, so no fused spell has both. Rooms (CR 709.5)
///   compile nowhere yet; supporting them must read their lock state here.
/// - CR 712.8a, 715.4: any other two-part card outside the battlefield and
///   stack has only its front face's (or normal) name, including an
///   adventurer exiled on an adventure.
/// - CR 712.8d-e, 715.3b-c: on the stack or battlefield, the face that is
///   up; an Adventure spell, and a copy of one, has the Adventure's name.
/// - Meld and flip layouts are rejected at ingest.
///
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
fn object_names<'txn>(txn: &'txn RulesTxn, object: &Object) -> Result<Vec<&'txn str>, String> {
    if object.face_down || object.hideaway.is_some() {
        return Ok(vec![]);
    }
    let card = txn.definition(object.id.card)?;
    let names: Vec<&str> = match object.zone {
        Zone::Stack | Zone::Battlefield if card.layout != FaceLayout::Split => {
            vec![&txn.copiable_definition(object.id)?.name]
        }
        Zone::Stack => vec![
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
fn copiable_characteristics<'txn>(
    txn: &'txn RulesTxn,
    object: &Object,
) -> Result<std::borrow::Cow<'txn, Characteristics>, String> {
    let definition = txn.copiable_definition(object.id)?;
    Ok(
        if object.zone != Zone::Stack && definition.layout == FaceLayout::Split {
            definition.card_characteristics()
        } else {
            std::borrow::Cow::Borrowed(&definition.characteristics)
        },
    )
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
    }
}
fn entry_activated<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Result<&'txn ActivatedAbility, String> {
    let StackKind::Activated { ability, .. } = entry.kind else {
        return Err("stack item is not an activated ability".into());
    };
    match ability {
        ActivatedAbilityIdentity::Printed { index } => txn
            .stack_definition(entry)?
            .activated
            .get(index as usize)
            .ok_or_else(|| "missing activated ability".into()),
        // CR 113.7a: read from the grantor's face as it was activated.
        ActivatedAbilityIdentity::Granted { grant } => {
            let face = entry
                .kind
                .grantor_face()
                .ok_or("granted ability without its grantor")?;
            ability_layers::granted_activated(txn.face_definition(grant.grantor.card, face)?, grant)
        }
    }
}
fn stack_definition<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Result<&'txn Definition, String> {
    if entry.kind.is_spell() && txn.is_face_down(entry.source_id()?) {
        return Ok(face_down::face_down_definition());
    }
    txn.face_definition(entry.source_id()?.card, entry.program_face())
}
fn fact_definition(
    txn: &RulesTxn,
    source: ObjectId,
    transforms: u32,
    face_down: bool,
) -> Result<&Definition, String> {
    if face_down {
        return Ok(face_down::face_down_definition());
    }
    txn.face_definition(source.card, face_after(source.face, transforms))
}
fn face_definition(txn: &RulesTxn, card: CardId, face: CardFace) -> Result<&Definition, String> {
    txn.definition(card)?
        .face(face)
        .ok_or_else(|| "card has no selected face".into())
}
