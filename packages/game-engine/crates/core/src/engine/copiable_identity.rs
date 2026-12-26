//! CR 400.7 and 707.2 (2026-11-06): every incarnation's copiable values are
//! its immutable physical (or generated token) definition and, for two-part
//! cards, the face chosen for that incarnation (CR 712.6a,e, 716.3b) or the
//! face a transforming permanent currently has up (CR 712.6c-d, 712.15).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `merged`: merged-permanent derived definitions and component ability origins.
//! - `changes`: `CopiedValues` helpers and copy-exception characteristic/keyword transforms.
//! - `values`: live/fact/stack `CopiableValues` projection, names, and merged-value helpers.
//! - `abilities`: copy-gained `AbilityKey` and activated-ability origin resolution.
//! - `oracle`: Oracle ID and token-creator Oracle ID display resolution.
mod abilities;
mod changes;
mod merged;
mod oracle;
mod values;

use super::*;
pub(super) use abilities::{exception_ability, exception_activation};
pub(crate) use changes::change_definition;
use changes::change_face;
pub(in crate::engine) use changes::static_clause;
pub(in crate::engine) use merged::MergedPool;
pub(crate) use merged::{AbilityList, ComponentValues, MergedDefinition};
use mtg_contracts::kir::CopyChange;
pub(in crate::engine) use values::{has_merged_values, merge_values, own_gained};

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

impl ValuesKey {
    pub(crate) fn card(self) -> CardId {
        self.card
    }

    /// The face these values are printed on (CR 712.15).
    #[inline]
    pub(crate) fn face(self) -> CardFace {
        self.face
    }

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
        changes: Vec<CopyChange>,
    },
    FaceDown {
        origin: FaceDown,
        #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
        gained: Vec<AbilityKey<C>>,
        /// CR 707.9b: a copy of face-down values keeps its exceptions.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        changes: Vec<CopyChange>,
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
        /// CR 731.2f: whether that component was then turned face down with
        /// the whole permanent.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        down: bool,
        /// Whether the object merged on top of it.
        over: bool,
        /// CR 731.2a: when they merged.
        timestamp: u64,
        #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
        gained: Vec<AbilityKey<C>>,
        /// CR 707.9b: what a copy's exceptions changed in merged values.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        changes: Vec<CopyChange>,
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
    pub(crate) changes: &'c [CopyChange],
    /// CR 709.5: the lock state selecting a battlefield Room's values
    /// from `definition`, its whole card.
    lock: Option<rooms::LockState>,
    /// CR 702.140e: a merged permanent's components, each keeping its own
    /// abilities' identity; `definition` is theirs together, and no one key
    /// names it.
    merged: Option<&'d MergedDefinition>,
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
    /// The printed face `key` names.
    #[inline]
    pub(crate) fn face_definition(&self, key: ValuesKey) -> Result<&Definition, String> {
        face_definition(self, key)
    }

    /// CR 707.2, 712.1, 716.2: how the card these are values of is printed.
    pub(crate) fn card_layout(&self, key: ValuesKey) -> Result<mtg_contracts::FaceLayout, String> {
        Ok(definition(self, key.card)?.layout)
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

/// The immutable physical card or generated token definition, which no
/// copy effect changes. Read only through the doors above.
#[inline]
pub(in crate::engine) fn definition(txn: &RulesTxn, card: CardId) -> Result<&Definition, String> {
    if !txn.state.rules.tokens.is_empty()
        && card.0 >= txn.state.rules.min_token_id()
        && let Some(token) = txn.state.rules.tokens.get(&card)
    {
        if let tokens::TokenTemplate::PrepareCopy { prepare_oracle_id } = &token.spec {
            return txn
                .prepared
                .catalog
                .definition_by_oracle_id(prepare_oracle_id)
                .filter(|d| d.layout == FaceLayout::Inset(mtg_contracts::Inset::Preparation))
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
