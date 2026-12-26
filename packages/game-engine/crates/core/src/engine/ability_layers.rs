//! Layer-4 type replacement and layer-6 ability removal (CR 205.1a, 305.6–7,
//! 613.1d, 613.1f, 613.6–613.8).
//!
//! Layer 4 is resolved per object: resolved animations and self statics have
//! fixed recipients, while an Aura's noun and a global filter read card types
//! another layer-4 effect can change, so such an effect waits until every
//! effect that would change whether it applies has applied (CR 613.8a–c). An
//! effect exists while its source keeps the abilities its rules text
//! generates: a basic land type set on a land source removes them (CR 305.7),
//! except for the effect doing so (an effect never depends on itself).
//!
//! Layer 6 removes abilities in timestamp order with grants (CR 613.7), but an
//! effect whose source loses its abilities depends on the removal (CR 613.8a),
//! so a removal applies before the grants and removals its recipients' own
//! abilities generate. Effects that started in an earlier layer continue
//! (CR 613.6). Printed abilities are always earlier than any removal.
//!
//! Battlefield statics use KIR scopes, predicates, conditions and
//! characteristic changes. The first applicable layer selects recipients
//! for the effect's later layers (CR 611.3, 613.6). Additive layer-4
//! effects support artifact and enchantment types and creature subtypes.
//! Layer 5 sets colors, layer 6 grants supported keywords and mana
//! abilities, and layer 7 applies base setters, anthems and counters.
//! A filter can exclude the source or read live controller and subtype
//! facts. Layer-4 subtype filters and layer-5 color filters reject.
//! Creature-subtype additions may depend on an earlier resolved animation.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `summary`: cached static summary, `pred_reads_*` classifiers, static source indexing, and fast-path checks.
//! - `removals`: layer-6 removal dependency ordering (CR 613.8), printed-ability loss, and static existence.
//! - `abilities`: layer-6 ability rows, granted abilities, and object/spell triggered and activated abilities.
//! - `grants`: grant identity, grantor records and validation, offer ordering, and definition lookup.
//! - `held`: every static ability that works now, printed, given or an emblem's.
//! - `borrowed`: CR 607.2a activated abilities borrowed from linked exiled cards.
mod abilities;
mod borrowed;
mod grants;
mod held;
mod removals;
mod summary;
use super::*;
use mtg_contracts::kir::{Change, Layer};

pub(in crate::engine) use crate::query::GrantedRef;
pub(super) use abilities::suspected_cant_block;
pub(super) use borrowed::lending_chain;
pub use grants::granted_triggered;
pub(super) use grants::order_grant_offers;
pub(in crate::engine) use grants::{
    GrantedBy, capture_grant, grant_origin, grant_place, grant_source, grant_zone,
    granted_activated, granted_programs, quoted_origin, valid_grant_record,
};
pub(in crate::engine) use held::{GivenStatics, HeldRule, HeldStatic, Maker, used_static};
pub(in crate::engine) use removals::{Removal, first_layer};
pub(in crate::engine) use summary::is_self_pt_only_continuous;
pub(super) use summary::{public_grantor, public_static, public_zone};

/// One static ability of one functioning object incarnation, or of one
/// emblem in the command zone (CR 114.4).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticKey {
    pub source: StaticSource,
    pub at: StaticAt,
}

/// What has a static ability: a battlefield incarnation, or the emblem
/// its timestamp names (CR 114.4, 613.7a).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaticSource {
    Object(ObjectId),
    Emblem(u64),
}

/// Whether a static ability is its source's own, by its place in the list,
/// or one that something gave it (CR 113.10a), by that grant.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case", deny_unknown_fields)]
pub enum StaticAt {
    Printed {
        index: u32,
    },
    Given {
        grant: GrantKey,
    },
    /// CR 114.2: on a face, the `index`th static ability of the emblem that
    /// its grant step `step` makes. The emblem itself has it at `index`.
    Step {
        step: u32,
        index: u32,
    },
}
impl StaticAt {
    pub(in crate::engine) fn index(self) -> Option<u32> {
        match self {
            Self::Printed { index } => Some(index),
            Self::Given { .. } | Self::Step { .. } => None,
        }
    }
}

/// CR 113.7a, 702.140e, 707.2: the face that says a static ability, and the
/// ability's place there. What outlives the ability's holder keeps this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticOrigin {
    pub key: copiable_identity::ValuesKey,
    pub at: StaticAt,
}

impl StaticSource {
    /// The incarnation, unless the source is an emblem.
    pub fn object(self) -> Option<ObjectId> {
        match self {
            Self::Object(id) => Some(id),
            Self::Emblem(_) => None,
        }
    }
}
impl StaticKey {
    pub fn printed(source: ObjectId, index: u32) -> Self {
        Self {
            source: StaticSource::Object(source),
            at: StaticAt::Printed { index },
        }
    }

    /// The grant this static's `change`th change makes.
    pub(in crate::engine) fn grant(self, txn: &RulesTxn, change: u32) -> Result<GrantKey, String> {
        grants::grant_by(txn, self, change)
    }
}

/// CR 611.2c, 114.4: what grants an ability and is no object's static: a
/// resolved effect, or the emblem its timestamp names.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "snake_case", deny_unknown_fields)]
pub enum GrantEffect {
    Resolved { id: EffectId },
    Emblem { timestamp: u64 },
}
impl From<GrantEffect> for EffectKey {
    fn from(effect: GrantEffect) -> Self {
        match effect {
            GrantEffect::Resolved { id } => Self::Resolved { id },
            GrantEffect::Emblem { timestamp } => Self::Emblem { timestamp },
        }
    }
}
impl TryFrom<EffectKey> for GrantEffect {
    type Error = String;
    fn try_from(key: EffectKey) -> Result<Self, String> {
        match key {
            EffectKey::Resolved { id } => Ok(Self::Resolved { id }),
            EffectKey::Emblem { timestamp } => Ok(Self::Emblem { timestamp }),
            _ => Err("this effect grants no ability".into()),
        }
    }
}

/// CR 113.10a, 613.1f: a granted ability, named by its granting
/// incarnation, static ability and change, or by the effect, the grant step
/// of its face and change (CR 611.2c), never by a position in the
/// recipient's current list.
pub(crate) type GrantKey = mtg_view::GrantedAbilityId<ObjectId, GrantEffect>;

/// A triggered ability an object or emblem has, as a trigger records it.
pub(in crate::engine) struct HeldTrigger<'a> {
    pub ability: EffectiveTriggerAbility,
    /// CR 113.7a: the values the ability is read from: for a printed one
    /// those of the merged component that prints it (CR 702.140e). A granted
    /// one names its grantor's itself, and here the holder's; face-down and
    /// merged holders and emblems have no one key.
    pub key: Option<copiable_identity::ValuesKey>,
    pub definition: &'a mtg_contracts::TriggeredAbility,
}

/// CR 602.1, 113.10a: an activated ability of an object, printed or
/// granted, with the grantor named by its incarnation.
pub(crate) type ActivatedKey = mtg_view::ActivatedAbilityIdentity<ObjectId, GrantEffect>;

/// One layer-6 change to an object's abilities (CR 613.1f).
pub(in crate::engine) enum AbilityRow<'a> {
    Grant(&'a [Keyword]),
    /// A keyword that is whole by its name.
    GrantName(KeywordAbility),
    Protection {
        qualities: std::borrow::Cow<'a, [mtg_contracts::kir::Pred]>,
        keeps: mtg_contracts::kir::Keeps,
        source: Option<ObjectId>,
    },
    /// CR 702.16k: protection from a player.
    FromPlayer(PlayerId),
    Remove(&'a [KeywordAbility]),
    RemoveAll,
    /// A quoted or borrowed ability and its grant (CR 113.10a, 607.2a).
    GrantAbility(GrantKey, GrantedRef<'a>),
    Borrow(StaticKey, u32, &'a mtg_contracts::kir::SetExpr),
    /// CR 701.60c: "This creature can't block".
    CantBlock,
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn static_summary(&self) -> &state::StaticSummary {
        summary::static_summary(self)
    }

    #[inline]
    pub(in crate::engine) fn any_static_change(
        &self,
        sources: Option<&[CardId]>,
        pred: impl Fn(&Change) -> bool,
    ) -> bool {
        summary::any_static_change(self, sources, pred)
    }

    /// CR 305.7: whether any static could remove rules-text abilities.
    #[inline]
    pub(in crate::engine) fn land_type_setters(&self, sources: Option<&[CardId]>) -> bool {
        summary::land_type_setters(self, sources)
    }

    /// Whether any static removes every ability of its recipients.
    #[inline]
    pub(in crate::engine) fn ability_removers(&self, sources: Option<&[CardId]>) -> bool {
        summary::ability_removers(self, sources)
    }

    /// CR 101.4, 613.7m, 800.4j: `player`'s place in turn order from whose
    /// turn it is, who may have left the game.
    #[inline]
    pub(in crate::engine) fn apnap_rank(&self, player: PlayerId) -> u8 {
        self.seating().distance(self.state.rules.turn_owner, player) as u8
    }

    /// Whether the layer-6 removal `r` applies to `target`, read in the
    /// removal's first layer (CR 613.6).
    #[inline]
    pub(in crate::engine) fn removal_applies(
        &self,
        r: &Removal<'_>,
        target: &Object,
    ) -> Result<bool, String> {
        removals::removal_applies(self, r, target)
    }

    /// The all-ability removals that exist once layer-6 dependency is
    /// ordered (CR 613.8). A removal that started in an earlier layer
    /// continues (CR 613.6); a layer-6 one that another existing removal
    /// strips from its source never applies; a loop goes by timestamp.
    #[inline]
    pub(in crate::engine) fn alive_removals<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<Removal<'a>>, String> {
        removals::alive_removals(self, sources)
    }

    /// The alive removals that apply to `object`, with their timestamps.
    #[inline]
    pub(in crate::engine) fn removals_on<'a>(
        &'a self,
        alive: &[Removal<'a>],
        object: ObjectId,
    ) -> Result<Vec<(u64, StaticKey)>, String> {
        removals::removals_on(self, alive, object)
    }

    /// CR 605.1, 602.1: whether the object has an ability of this kind.
    #[inline]
    pub(in crate::engine) fn has_ability(
        &self,
        object: ObjectId,
        ability: mtg_contracts::kir::AbilityTest,
    ) -> Result<bool, String> {
        abilities::has_ability(self, object, ability)
    }

    /// CR 113.10, 305.7, 613.1f: the object no longer has the abilities of
    /// its card (printed keywords, triggered, activated, mana and static
    /// abilities, and characteristic-defining abilities).
    #[inline]
    pub(crate) fn printed_abilities_lost(&self, object: ObjectId) -> Result<bool, String> {
        removals::printed_abilities_lost(self, object)
    }

    #[inline]
    pub(in crate::engine) fn printed_abilities_lost_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<bool, String> {
        removals::printed_abilities_lost_with_sources(self, object, sources)
    }

    /// CR 305.6, 613.1f: intrinsic land mana abilities come from the layer-4
    /// types, so only a layer-6 removal takes them away.
    #[inline]
    pub(in crate::engine) fn intrinsic_mana_lost(&self, object: ObjectId) -> Result<bool, String> {
        removals::intrinsic_mana_lost(self, object)
    }

    /// CR 611.2c, 613.1f: whether a resolved effect removes every ability
    /// of the captured incarnation `object`. Grants with a later timestamp,
    /// its own included, still apply (CR 613.7).
    #[inline]
    pub(in crate::engine) fn resolved_removal(&self, object: ObjectId) -> bool {
        removals::resolved_removal(self, object)
    }

    /// CR 613.1f, 613.7: every layer-6 change to `object` in the order it
    /// applies, and the keywords it can't have. Battlefield statics, keyword
    /// counters, granted entry haste and resolved effects share one
    /// timestamp order. At one timestamp statics go first, in APNAP order
    /// (CR 613.7m) and then in object-table order; a source's removals
    /// precede its grants, so a "loses all other abilities" effect keeps its
    /// own; resolved effects follow in creation order and in change order.
    /// Every reader of the object's abilities after layer 6 folds these rows.
    #[inline]
    pub(in crate::engine) fn ability_rows<'a>(
        &'a self,
        object: ObjectId,
        sources: Option<&'a [CardId]>,
    ) -> Result<(Vec<AbilityRow<'a>>, Vec<KeywordAbility>), String> {
        abilities::ability_rows(self, object, sources)
    }

    /// CR 113.10a, 613.1f: the activated abilities battlefield statics
    /// grant `object` now that no later removal took, with each grant, in
    /// timestamp order. They fold the same rows as granted mana abilities.
    #[inline]
    pub(crate) fn granted_activated_abilities(
        &self,
        object: ObjectId,
    ) -> Result<Vec<(GrantKey, &ActivatedAbility)>, String> {
        abilities::granted_activated_abilities(self, object)
    }

    /// CR 113.10a, 603.1, 613.1f: the triggered abilities `object` has as
    /// this transaction reads it: its printed ones unless an effect
    /// removed them (CR 113.10, 603.10), then each one a battlefield static
    /// grants it that no later removal took, named by its grant and the
    /// grantor's face (CR 712.15). Every trigger collector reads this list.
    #[inline]
    pub(in crate::engine) fn object_triggered_abilities(
        &self,
        object: ObjectId,
    ) -> Result<Vec<HeldTrigger<'_>>, String> {
        abilities::object_triggered_abilities(self, object)
    }

    /// CR 113.10a, 613.7: every ability statics grant `object` now, of any
    /// kind, with each grant in timestamp order; `sources` narrows the
    /// statics read as for `ability_rows`.
    #[inline]
    pub(in crate::engine) fn granted_abilities<'a>(
        &'a self,
        object: ObjectId,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<(GrantKey, GrantedRef<'a>)>, String> {
        abilities::granted_abilities(self, object, sources)
    }

    /// Whether the static ability `held`, whose effect starts in `first`
    /// (`None` for a rule), still exists (CR 305.7, 613.6, 613.8a).
    #[inline]
    pub(in crate::engine) fn static_exists(
        &self,
        held: &HeldStatic<'_>,
        first: Option<Layer>,
        alive: &[Removal<'_>],
        setters: bool,
    ) -> Result<bool, String> {
        removals::static_exists(self, held, first, alive, setters)
    }
}
