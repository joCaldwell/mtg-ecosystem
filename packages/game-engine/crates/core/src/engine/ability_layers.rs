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
mod borrowed;
use super::history_query::{HistoryContext, HistoryId};
use super::*;
use mtg_contracts::kir::{
    Change, ChangeOp, GrantedAbility, HistoryCast, HistoryPlayer, HistoryQuery, HistoryWindow,
    Lasting, Layer, Open, Scope, SpellAbilityGrant, SpellRuleGift, StaticRule, SubtypeFamily,
};

pub(in crate::engine) use crate::query::GrantedRef;

/// One static ability of one functioning object incarnation, or of one
/// emblem in the command zone (CR 114.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::engine) struct StaticKey {
    pub source: StaticSource,
    pub index: u32,
}

/// What has a static ability: a battlefield incarnation, or the emblem
/// its timestamp names (CR 114.4, 613.7a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(in crate::engine) enum StaticSource {
    Object(ObjectId),
    Emblem(u64),
}
impl StaticSource {
    /// The incarnation, unless the source is an emblem.
    pub(in crate::engine) fn object(self) -> Result<ObjectId, String> {
        match self {
            Self::Object(id) => Ok(id),
            Self::Emblem(_) => Err("emblem static read as an object's".into()),
        }
    }
}
impl StaticKey {
    /// The grant this static's `change`th change makes. An emblem grants
    /// no quoted ability (`kir::emblem_static_supported`).
    pub(in crate::engine) fn grant(self, change: u32) -> Result<GrantKey, String> {
        Ok(GrantKey::Static {
            grantor: self.source.object()?,
            static_ability: self.index,
            change,
        })
    }
}

/// CR 113.10a, 613.1f: a granted ability, named by its granting
/// incarnation, static ability and change, or by the resolved effect, the
/// grant step of its face and change (CR 611.2c), never by a position in
/// the recipient's current list. An effect grant's key is always
/// `EffectKey::Resolved`.
pub(crate) type GrantKey = mtg_view::GrantedAbilityId<ObjectId, EffectKey>;

/// The live resolved effect an effect grant names.
fn grant_effect(txn: &RulesTxn, effect: EffectKey) -> Result<&ResolvedEffect, String> {
    let EffectKey::Resolved { id } = effect else {
        return Err("grant names no resolved effect".into());
    };
    txn.state
        .rules
        .effects
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| "missing granting effect".into())
}

/// CR 113.7a, 113.10a: what granted an ability, as one game shows it: a
/// static's grantor, or a resolved effect and its installer's handles.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::engine) enum GrantedBy {
    Object {
        facts: ObjectBefore,
    },
    Effect {
        effect: EffectKey,
        installers: Vec<publish::StoredObjectHandle>,
    },
}

impl GrantedBy {
    /// What granted `grant` in `game`. A trigger reads the game it matched
    /// in: a look-back trigger's effect can end with its event (CR 603.10a,
    /// 611.2b), and a target trigger's as costs are paid (CR 601.2c, 601.2h).
    pub(in crate::engine) fn read(game: &RulesTxn, grant: GrantKey) -> Result<Self, String> {
        Ok(match grant {
            GrantKey::Static { grantor, .. } => Self::Object {
                facts: game.object_before(grantor)?,
            },
            GrantKey::Effect { effect, .. } => Self::Effect {
                effect,
                installers: grant_effect(game, effect)?.origin.source_handles.clone(),
            },
            // CR 113.7a: an activation of one names the card it is printed on
            // (`copiable_identity::activated_origin`).
            GrantKey::Borrowed { .. } => {
                return Err("borrowed ability recorded by its grant".into());
            }
        })
    }

    /// Whether this is what granted `grant`.
    pub(in crate::engine) fn grants(&self, grant: GrantKey) -> bool {
        match (self, grant) {
            (Self::Object { facts }, GrantKey::Static { grantor, .. }) => facts.object == grantor,
            (Self::Effect { effect, .. }, GrantKey::Effect { effect: named, .. }) => {
                *effect == named
            }
            _ => false,
        }
    }

    /// CR 113.7a, 113.10a: whether this is a valid saved record of what
    /// granted `grant`: a static's grantor as it was on the battlefield, or
    /// an effect with its installer's handle for every seat.
    pub(in crate::engine) fn valid_for(&self, txn: &RulesTxn, grant: GrantKey) -> bool {
        self.grants(grant)
            && match (self, grant) {
                (Self::Object { facts }, _) => {
                    facts.zone == Zone::Battlefield && txn.validate_fact_identity(facts).is_ok()
                }
                (
                    Self::Effect { installers, .. },
                    GrantKey::Effect {
                        effect,
                        step,
                        change,
                    },
                ) => installers.len() == 4 && valid_effect_grant(txn, effect, step, change),
                _ => false,
            }
    }

    /// The record a stack item keeps, with each viewer's handle in the live
    /// game for the grantor or the effect, which may have ended.
    pub(in crate::engine) fn record(
        self,
        txn: &mut RulesTxn,
    ) -> Result<actions::GrantorFacts, String> {
        Ok(match self {
            Self::Object { facts } => actions::GrantorFacts::Object {
                handles: txn.capture_trigger_source_handles(facts.object)?,
                facts,
            },
            Self::Effect { effect, installers } => actions::GrantorFacts::Effect {
                handles: txn.capture_effect_handles(effect)?,
                installers,
            },
        })
    }
}

/// CR 113.7a, 113.10a: what granted the live grant `grant`, as a stack item
/// records it.
pub(in crate::engine) fn capture_grant(
    txn: &mut RulesTxn,
    grant: GrantKey,
) -> Result<actions::GrantorFacts, String> {
    GrantedBy::read(txn, grant)?.record(txn)
}

/// CR 113.7a, 113.10a: whether a saved grant and its record agree: exactly
/// a granted ability records what granted it, a static's grant its
/// grantor's facts and an effect's grant the effect's handles, each for
/// every seat. An effect grant naming a live effect names one of its
/// grant changes (CR 611.2c); a stacked one outlives it.
pub(in crate::engine) fn valid_grant_record(
    txn: &RulesTxn,
    grant: Option<GrantKey>,
    record: Option<&actions::GrantorFacts>,
) -> bool {
    match (grant, record) {
        (None, None) => true,
        (
            Some(GrantKey::Static { grantor, .. }),
            Some(actions::GrantorFacts::Object { facts, handles }),
        ) => facts.object == grantor && handles.len() == 4,
        (
            Some(GrantKey::Effect {
                effect,
                step,
                change,
            }),
            Some(actions::GrantorFacts::Effect {
                handles,
                installers,
            }),
        ) => {
            handles.len() == 4
                && installers.len() == 4
                && valid_effect_grant(txn, effect, step, change)
        }
        _ => false,
    }
}

/// CR 611.2c: whether a saved effect grant names a resolved effect that has
/// ended, or one of a live effect's grant changes.
fn valid_effect_grant(txn: &RulesTxn, effect: EffectKey, step: u32, change: u32) -> bool {
    matches!(effect, EffectKey::Resolved { .. })
        && grant_effect(txn, effect).map_or(true, |e| match &e.kind {
            ResolvedEffectKind::Continuous { changes, .. } => matches!(
                changes.get(change as usize),
                Some(ResolvedChange::GrantAbility { step: saved }) if *saved == step
            ),
            ResolvedEffectKind::SpellRule {
                gives: SpellGift::Trigger { step: saved },
                ..
            } => *saved == step && change == 0,
            _ => false,
        })
}

/// A grant's place among its face's grants, apart from what granted it.
pub(in crate::engine) fn grant_place(grant: GrantKey) -> (u8, u32, u32) {
    match grant {
        GrantKey::Static {
            static_ability,
            change,
            ..
        }
        | GrantKey::Borrowed {
            static_ability,
            change,
            ..
        } => (0, static_ability, change),
        GrantKey::Effect { step, change, .. } => (1, step, change),
    }
}

/// CR 113.7a, 113.10a: the values of the face a live grant reads: the
/// static grantor's now, the face whose program created the effect, or the
/// face a borrowed ability is printed on (CR 607.2a); and the grant as a record of it names it on that face, which is one
/// component's of a merged grantor (CR 702.140e).
pub(in crate::engine) fn grant_origin(
    txn: &RulesTxn,
    grant: GrantKey,
) -> Result<(copiable_identity::ValuesKey, GrantKey), String> {
    Ok(match grant {
        GrantKey::Static {
            grantor,
            static_ability,
            change,
        } => {
            let (key, static_ability) = txn.static_origin(grantor, static_ability)?;
            (
                key,
                GrantKey::Static {
                    grantor,
                    static_ability,
                    change,
                },
            )
        }
        GrantKey::Effect { effect, .. } => (grant_effect(txn, effect)?.origin.face_key(), grant),
        GrantKey::Borrowed { member, .. } => (copiable_identity::ValuesKey::of_card(member), grant),
    })
}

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

/// CR 113.7: the object that granted the live grant `grant`: a static's
/// grantor, or the source of the effect that grants it while it lasts.
pub(in crate::engine) fn grant_source(txn: &RulesTxn, grant: GrantKey) -> Option<ObjectId> {
    match grant {
        GrantKey::Static { grantor, .. } | GrantKey::Borrowed { grantor, .. } => Some(grantor),
        GrantKey::Effect { effect, .. } => Some(grant_effect(txn, effect).ok()?.origin.source),
    }
}

/// Order a published list of grants that already survived layer 6. The
/// timestamp and APNAP rank come from the rules layer. A seat's handle
/// breaks ties only when presenting the surviving abilities (CR 613.7m).
/// Abilities one change borrows keep the order their cards were exiled in.
pub(super) fn order_grant_offers<T, H: Ord>(
    txn: &RulesTxn,
    offers: &mut [T],
    grant: impl Fn(&T) -> Option<(GrantKey, H)>,
) {
    if offers.len() < 2 {
        return;
    }
    offers.sort_by_cached_key(|offer| {
        let (key, handle) = grant(offer)?;
        Some(match key {
            GrantKey::Static {
                grantor,
                static_ability,
                change,
            }
            | GrantKey::Borrowed {
                grantor,
                static_ability,
                change,
                ..
            } => {
                let time = txn.current(grantor).map_or((0, 0), |source| {
                    (source.keyword_timestamp.unwrap_or(0), source.keyword_rank)
                });
                (time, handle, (0, static_ability, change))
            }
            GrantKey::Effect {
                effect,
                step,
                change,
            } => {
                let time = grant_effect(txn, effect).map_or(0, |e| e.timestamp);
                ((time, 0), handle, (1, step, change))
            }
        })
    });
}

/// CR 602.1, 113.10a: an activated ability of an object, printed or
/// granted, with the grantor named by its incarnation.
pub(crate) type ActivatedKey = mtg_view::ActivatedAbilityIdentity<ObjectId, EffectKey>;

/// A static all-ability removal that exists after layer-6 ordering.
#[derive(Clone, Copy)]
pub(in crate::engine) struct Removal<'a> {
    pub key: StaticKey,
    pub source: &'a Object,
    affects: &'a Scope,
    first: Layer,
    time: u64,
    rank: u8,
}

/// One layer-6 change to an object's abilities (CR 613.1f).
pub(in crate::engine) enum AbilityRow<'a> {
    Grant(&'a [KeywordAbility]),
    Qualities(&'a [mtg_contracts::kir::Pred]),
    Remove(&'a [KeywordAbility]),
    RemoveAll,
    /// A quoted or borrowed ability and its grant (CR 113.10a, 607.2a).
    GrantAbility(GrantKey, GrantedRef<'a>),
}

pub(in crate::engine) fn first_layer(changes: &[Change]) -> Option<Layer> {
    changes.iter().map(Change::layer).min()
}

/// CR 113.6b, 613.7a: the printed grant needs a timestamp even when
/// its remaining condition is false. Other graveyard rules do not.
pub(super) fn graveyard_grantor(definition: &Definition) -> bool {
    definition.static_abilities.iter().any(|a| {
        a.functioning_zone == FunctioningZone::Graveyard
            && matches!(a.effect, StaticEffect::Continuous(_))
    })
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn static_summary(&self) -> state::StaticSummary {
        static_summary(self)
    }

    #[inline]
    pub(in crate::engine) fn indexed_statics<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
        include_graveyard: bool,
    ) -> impl Iterator<Item = (&'a Object, StaticKey, &'a StaticEffect)> + 'a {
        indexed_statics(self, sources, include_graveyard)
    }

    /// Every battlefield-functioning static of every battlefield source, with
    /// its index, before any existence check.
    #[inline]
    pub(in crate::engine) fn indexed_battlefield_statics<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> impl Iterator<Item = (&'a Object, StaticKey, &'a StaticEffect)> + 'a {
        indexed_statics(self, sources, false)
    }

    #[inline]
    pub(in crate::engine) fn any_static_change(
        &self,
        sources: Option<&[CardId]>,
        pred: impl Fn(&Change) -> bool,
    ) -> bool {
        any_static_change(self, sources, pred)
    }

    /// CR 305.7: whether any static could remove rules-text abilities.
    #[inline]
    pub(in crate::engine) fn land_type_setters(&self, sources: Option<&[CardId]>) -> bool {
        land_type_setters(self, sources)
    }

    /// Whether any static removes every ability of its recipients.
    #[inline]
    pub(in crate::engine) fn ability_removers(&self, sources: Option<&[CardId]>) -> bool {
        ability_removers(self, sources)
    }

    /// CR 613.7m: the active player's objects first, then turn order, as of
    /// the moment the timestamp is assigned (`Object::keyword_rank`).
    #[inline]
    pub(in crate::engine) fn apnap_rank(&self, player: PlayerId) -> u8 {
        apnap_rank(self, player)
    }

    /// Whether the layer-6 removal `r` applies to `target`, read in the
    /// removal's first layer (CR 613.6).
    #[inline]
    pub(in crate::engine) fn removal_applies(
        &self,
        r: &Removal<'_>,
        target: &Object,
    ) -> Result<bool, String> {
        removal_applies(self, r, target)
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
        alive_removals(self, sources)
    }

    /// The alive removals that apply to `object`, with their timestamps.
    #[inline]
    pub(in crate::engine) fn removals_on<'a>(
        &'a self,
        alive: &[Removal<'a>],
        object: ObjectId,
    ) -> Result<Vec<(u64, StaticKey)>, String> {
        removals_on(self, alive, object)
    }

    /// CR 113.10, 305.7, 613.1f: the object no longer has the abilities of
    /// its card (printed keywords, triggered, activated, mana and static
    /// abilities, and characteristic-defining abilities).
    #[inline]
    pub(crate) fn printed_abilities_lost(&self, object: ObjectId) -> Result<bool, String> {
        printed_abilities_lost(self, object)
    }

    #[inline]
    pub(in crate::engine) fn printed_abilities_lost_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<bool, String> {
        printed_abilities_lost_with_sources(self, object, sources)
    }

    /// CR 305.6, 613.1f: intrinsic land mana abilities come from the layer-4
    /// types, so only a layer-6 removal takes them away.
    #[inline]
    pub(in crate::engine) fn intrinsic_mana_lost(&self, object: ObjectId) -> Result<bool, String> {
        intrinsic_mana_lost(self, object)
    }

    /// CR 611.2c, 613.1f: whether a resolved effect removes every ability
    /// of the captured incarnation `object`. Grants with a later timestamp,
    /// its own included, still apply (CR 613.7).
    #[inline]
    pub(in crate::engine) fn resolved_removal(&self, object: ObjectId) -> bool {
        resolved_removal(self, object)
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
        ability_rows(self, object, sources)
    }

    /// CR 113.10a, 613.1f: the activated abilities battlefield statics
    /// grant `object` now that no later removal took, with each grant, in
    /// timestamp order. They fold the same rows as granted mana abilities.
    #[inline]
    pub(crate) fn granted_activated_abilities(
        &self,
        object: ObjectId,
    ) -> Result<Vec<(GrantKey, &ActivatedAbility)>, String> {
        granted_activated_abilities(self, object)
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
        object_triggered_abilities(self, object)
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
        granted_abilities(self, object, sources)
    }

    /// Whether the static `key` of `source`, whose effect starts in `first`
    /// (`None` for a rule), still exists (CR 305.7, 613.6, 613.8a).
    #[inline]
    pub(in crate::engine) fn static_exists(
        &self,
        source: &Object,
        key: StaticKey,
        first: Option<Layer>,
        alive: &[Removal<'_>],
        setters: bool,
    ) -> Result<bool, String> {
        static_exists(self, source, key, first, alive, setters)
    }
}

fn indexed_statics<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
    include_graveyard: bool,
) -> impl Iterator<Item = (&'a Object, StaticKey, &'a StaticEffect)> + 'a {
    let sources = sources.unwrap_or_else(|| txn.static_source_index());
    sources
        .iter()
        .filter_map(move |id| {
            let source = txn.state.rules.objects.get(id)?;
            let (zone, definition) = if source.present_on_battlefield() {
                (
                    FunctioningZone::Battlefield,
                    txn.copiable_definition(source.id).ok()?,
                )
            } else if include_graveyard && matches!(source.zone, Zone::Graveyard { .. }) {
                (
                    FunctioningZone::Graveyard,
                    txn.physical_definition(*id).ok()?,
                )
            } else {
                return None;
            };
            Some((source, zone, definition))
        })
        .flat_map(move |(source, zone, definition)| {
            definition
                .static_abilities
                .iter()
                .enumerate()
                .filter(move |(_, a)| a.functioning_zone == zone)
                .map(move |(index, a)| {
                    (
                        source,
                        StaticKey {
                            source: StaticSource::Object(source.id),
                            index: index as u32,
                        },
                        &a.effect,
                    )
                })
        })
}
fn any_static_change(
    txn: &RulesTxn,
    sources: Option<&[CardId]>,
    pred: impl Fn(&Change) -> bool,
) -> bool {
    let changes = |e: &StaticEffect| matches!(e, StaticEffect::Continuous(Lasting { changes, .. }) if changes.iter().any(&pred));
    // An unreadable emblem may change anything; its reader reports it.
    txn.indexed_statics(sources, true)
        .any(|(_, _, e)| changes(e))
        || txn
            .emblem_statics()
            .map_or(true, |statics| statics.iter().any(|(_, _, e)| changes(e)))
}
fn static_summary(txn: &RulesTxn) -> state::StaticSummary {
    *txn.state
        .rules
        .static_summary_cache()
        .get_or_init(|| compute_static_summary(txn))
}

fn pred_reads_combat(pred: &mtg_contracts::kir::Pred) -> bool {
    use mtg_contracts::kir::Atom;
    pred.0.iter().any(|atom| match atom {
        Atom::Attacking { .. } | Atom::Unblocked | Atom::Blocking => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(pred_reads_combat),
        _ => false,
    })
}

pub(in crate::engine) fn pred_reads_pt(pred: &mtg_contracts::kir::Pred) -> bool {
    use mtg_contracts::kir::Atom;
    pred.0.iter().any(|atom| match atom {
        Atom::Power { .. }
        | Atom::Toughness { .. }
        | Atom::SharesValue { .. }
        | Atom::History { .. } => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(pred_reads_pt),
        _ => false,
    })
}

fn player_expr_reads_board(expr: &mtg_contracts::kir::PlayerExpr) -> bool {
    use mtg_contracts::kir::{ControllerRole, PlayerExpr, Ref};
    match expr {
        PlayerExpr::EachPlayer
        | PlayerExpr::Is {
            who: Ref::AttachedPlayer,
        }
        | PlayerExpr::Is {
            who:
                Ref::Controller {
                    role: ControllerRole::StaticController,
                },
        }
        | PlayerExpr::ControllerOf {
            object: Ref::Source,
        }
        | PlayerExpr::OwnerOf {
            object: Ref::Source,
        } => false,
        PlayerExpr::OpponentsOf { player } => player_expr_reads_board(player),
        PlayerExpr::Union { members } => members.iter().any(player_expr_reads_board),
        _ => true,
    }
}

pub(in crate::engine) fn pred_reads_board(pred: &mtg_contracts::kir::Pred) -> bool {
    use mtg_contracts::kir::{Atom, Ref};
    pred.0.iter().any(|atom| match atom {
        Atom::FaceUp | Atom::FaceDown | Atom::SharesValue { .. } | Atom::History { .. } => true,
        Atom::Power { value, .. }
        | Atom::Toughness { value, .. }
        | Atom::ManaValue { value, .. } => value.as_fixed().is_none(),
        Atom::ControlledBy { player } | Atom::OwnedBy { player } | Atom::CommanderOf { player } => {
            player_expr_reads_board(player)
        }
        Atom::Attacking {
            defender: Some(test),
        } => test.filter_reads_board(),
        Atom::Is { object } | Atom::IsNot { object } => {
            !matches!(object, Ref::Source | Ref::AttachedTo)
        }
        Atom::AttachedTo { host } => !matches!(host, Ref::Source | Ref::AttachedTo),
        Atom::AnyOf { alternatives } => alternatives.iter().any(pred_reads_board),
        _ => false,
    })
}

pub(in crate::engine) fn is_self_pt_only_continuous(affects: &Scope, changes: &[Change]) -> bool {
    matches!(affects, Scope::Source)
        && !changes.is_empty()
        && changes.iter().all(|change| {
            matches!(
                change,
                Change::PowerToughness { .. }
                    | Change::SetPowerToughness { .. }
                    | Change::SwitchPowerToughness
            )
        })
}

/// Records what a rule that shows on its creatures' published rows reads.
fn mark_core_rule(s: &mut state::StaticSummary, affects: &Scope, conditional: bool) {
    s.board_dependent_core_statics |= conditional;
    if let Some(filter) = affects.filter() {
        s.combat_dependent_core_statics |= pred_reads_combat(&filter);
        s.reads_pt |= pred_reads_pt(&filter);
        s.board_dependent_core_statics |= pred_reads_board(&filter);
    }
}

fn compute_static_summary(txn: &RulesTxn) -> state::StaticSummary {
    let mut s = state::StaticSummary::default();
    let mut unresolved = false;
    let mut record_effect = |effect: &StaticEffect| match effect {
        StaticEffect::Continuous(Lasting {
            hold: Open {
                scope: affects,
                condition,
            },
            changes,
        }) => {
            if affects.zone().is_some_and(|zone| !zone.is_battlefield()) {
                s.zoned_continuous = true;
            }
            let self_pt_only = is_self_pt_only_continuous(affects, changes);
            if condition.is_some() && !self_pt_only {
                s.board_dependent_core_statics = true;
            }
            if let Some(filter) = affects.filter() {
                if pred_reads_combat(&filter) {
                    s.combat_dependent_core_statics = true;
                }
                if pred_reads_pt(&filter) {
                    s.reads_pt = true;
                }
                if pred_reads_board(&filter) {
                    s.board_dependent_core_statics = true;
                }
            }
            for change in changes {
                match change.layer() {
                    Layer::Control => {
                        s.layer_control = true;
                        s.board_dependent_core_statics = true;
                    }
                    Layer::Type => s.layer_type = true,
                    Layer::Color => s.layer_color = true,
                    Layer::Ability => s.layer_ability = true,
                    Layer::PowerToughnessSet => s.layer_pt_set = true,
                    Layer::PowerToughnessModify => s.layer_pt_mod = true,
                    Layer::Copy | Layer::Text => s.board_dependent_core_statics = true,
                }
                match change {
                    Change::Subtypes {
                        op: ChangeOp::Set,
                        family: SubtypeFamily::Land,
                        ..
                    } => s.land_type_setters = true,
                    Change::RemoveAllAbilities => s.ability_removers = true,
                    Change::GrantAbility { ability } => {
                        s.grant_ability = true;
                        s.board_dependent_core_statics |=
                            matches!(ability, GrantedAbility::Keywords(_));
                    }
                    // CR 607.2a: read from the cards linked to the source.
                    Change::AbilitiesOf { .. } => {
                        s.grant_ability = true;
                        s.board_dependent_core_statics = true;
                    }
                    Change::PowerToughness { power, toughness }
                        if !self_pt_only
                            && (power.as_fixed().is_none() || toughness.as_fixed().is_none()) =>
                    {
                        s.board_dependent_core_statics = true;
                    }
                    Change::SetPowerToughness { power, toughness }
                        if !self_pt_only
                            && (power.as_ref().is_some_and(|a| a.as_fixed().is_none())
                                || toughness.as_ref().is_some_and(|a| a.as_fixed().is_none())) =>
                    {
                        s.board_dependent_core_statics = true;
                    }
                    _ => {}
                }
            }
        }
        StaticEffect::DefinePowerToughness { .. } => {}
        StaticEffect::Rule { rule, condition } => match rule {
            StaticRule::Combat { affects, rules } => {
                s.combat_rules = true;
                // A published row shows outright bans alone.
                if rules.iter().any(|rule| rule.banned().is_some()) {
                    mark_core_rule(&mut s, affects, condition.is_some());
                }
            }
            StaticRule::Designate { affects, .. } => {
                s.designates = true;
                mark_core_rule(&mut s, affects, condition.is_some());
            }
            StaticRule::ActivationProhibition(ban) => {
                s.activation_prohibitions = true;
                mark_core_rule(&mut s, &ban.affects, condition.is_some());
            }
            StaticRule::PlayerRestriction(_) => {
                s.player_restrictions = true;
                if condition.is_some() {
                    s.board_dependent_core_statics = true;
                }
            }
            StaticRule::PlayerKeywords { .. } => s.player_keywords = true,
            StaticRule::SpellAbility(_) => s.spell_ability = true,
            StaticRule::AdditionalLandPlays { .. } => s.additional_land_plays = true,
            StaticRule::Skip { .. } => s.skips = true,
            StaticRule::CantTurnOver { .. } => s.holds_faces = true,
            StaticRule::ActivationCost { .. } => s.activation_costs = true,
            StaticRule::PlayPermission { .. } => s.play_permissions = true,
            StaticRule::Replacement { replacement } => {
                s.replaced_events |= 1 << replacement.event.kind() as u16;
            }
            _ => {}
        },
        _ => {}
    };

    for id in txn.static_source_index() {
        let Some(source) = txn.state.rules.objects.get(id) else {
            continue;
        };
        let (zone, definition) = if source.present_on_battlefield() {
            match txn.copiable_definition(source.id) {
                Ok(def) => (FunctioningZone::Battlefield, def),
                Err(_) => {
                    unresolved = true;
                    continue;
                }
            }
        } else if matches!(source.zone, Zone::Graveyard { .. }) {
            match txn.physical_definition(*id) {
                Ok(def) => (FunctioningZone::Graveyard, def),
                Err(_) => {
                    unresolved = true;
                    continue;
                }
            }
        } else {
            continue;
        };
        for ability in &definition.static_abilities {
            if ability.functioning_zone == zone
                || matches!(ability.effect, StaticEffect::DefinePowerToughness { .. })
            {
                record_effect(&ability.effect);
            }
        }
    }
    if !txn.state.rules.emblems.is_empty() {
        match txn.emblem_statics() {
            Ok(emblems) => {
                for (_, _, effect) in emblems {
                    if !matches!(
                        effect,
                        StaticEffect::Rule { .. }
                            | StaticEffect::Continuous(Lasting {
                                hold: Open {
                                    scope: Scope::Matching {
                                        zone: mtg_contracts::kir::ZoneExpr::Battlefield,
                                        ..
                                    },
                                    condition: None
                                },
                                ..
                            })
                    ) {
                        unresolved = true;
                    }
                    record_effect(effect);
                }
            }
            Err(_) => {
                unresolved = true;
            }
        }
    }
    s.unresolved = unresolved;
    s
}

fn land_type_setters(txn: &RulesTxn, sources: Option<&[CardId]>) -> bool {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    // CR 611.2c: a resolved effect sets land types as a static does.
    let resolved = |effect: &ResolvedEffect| match &effect.kind {
        ResolvedEffectKind::Continuous { changes, .. } => (changes.iter())
            .filter_map(ResolvedChange::type_change)
            .any(sets_land_type),
        _ => false,
    };
    if txn.state.rules.effects.iter().any(resolved) {
        return true;
    }
    if !summary.unresolved {
        return summary.land_type_setters;
    }
    txn.any_static_change(sources, sets_land_type)
}

/// CR 305.7: a change that sets a basic land type.
fn sets_land_type(change: &Change) -> bool {
    matches!(
        change,
        Change::Subtypes {
            op: ChangeOp::Set,
            family: SubtypeFamily::Land,
            ..
        }
    )
}
fn ability_removers(txn: &RulesTxn, sources: Option<&[CardId]>) -> bool {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    if !summary.unresolved {
        return summary.ability_removers;
    }
    txn.any_static_change(sources, |c| matches!(c, Change::RemoveAllAbilities))
}
fn apnap_rank(txn: &RulesTxn, player: PlayerId) -> u8 {
    let seats = u8::try_from(txn.state.rules.players.len().max(1)).unwrap_or(u8::MAX);
    let active = txn.state.rules.active.map_or(0, |p| p.0) % seats;
    (player.0 % seats + seats - active) % seats
}
fn removal_applies(txn: &RulesTxn, r: &Removal<'_>, target: &Object) -> Result<bool, String> {
    if !target.present_on_battlefield() {
        return Ok(false);
    }
    Ok(match r.first {
        // KIR admits a control change only as a static's sole change.
        Layer::Control => return Err("layer-2 ability removal".into()),
        Layer::Type => txn.type_layer(target.id)?.applied.contains(&r.key),
        Layer::Color => {
            let facts = txn.structural_characteristics(target.id)?;
            txn.static_matches(r.affects, r.source, target, &facts, target.controller)?
        }
        _ => {
            let facts = txn.color_layer(target.id)?;
            txn.static_matches(r.affects, r.source, target, &facts, target.controller)?
        }
    })
}
fn alive_removals<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<Removal<'a>>, String> {
    if !txn.ability_removers(sources) {
        return Ok(vec![]);
    }
    let setters = txn.land_type_setters(sources);
    let mut alive = vec![];
    let mut pending = vec![];
    for (source, key, effect) in txn.indexed_battlefield_statics(sources) {
        let StaticEffect::Continuous(Lasting {
            hold: Open { scope: affects, .. },
            changes,
        }) = effect
        else {
            continue;
        };
        if !changes
            .iter()
            .any(|c| matches!(c, Change::RemoveAllAbilities))
        {
            continue;
        }
        let first = first_layer(changes).ok_or("empty continuous static")?;
        let removal = Removal {
            key,
            source,
            affects,
            first,
            time: source.keyword_timestamp.unwrap_or(0),
            rank: source.keyword_rank,
        };
        if first == Layer::Type {
            // Its existence and recipients are fixed in layer 4.
            alive.push(removal);
        } else if !setters || txn.keeps_rules_text(source.id)? {
            if first < Layer::Ability {
                alive.push(removal);
            } else if !txn.resolved_removal(source.id) {
                // CR 613.6, 613.8a: a resolved removal on its source
                // applies first and ends a removal that starts in layer 6.
                pending.push(removal);
            }
        }
    }
    pending.sort_by_key(|r| (r.time, r.rank));
    loop {
        let mut kept = vec![];
        for p in pending {
            let mut killed = false;
            for a in &alive {
                if a.key != p.key && txn.removal_applies(a, p.source)? {
                    killed = true;
                    break;
                }
            }
            if !killed {
                kept.push(p);
            }
        }
        pending = kept;
        if pending.is_empty() {
            return Ok(alive);
        }
        let mut pick = None;
        'candidates: for i in 0..pending.len() {
            for (j, q) in pending.iter().enumerate() {
                if j != i && txn.removal_applies(q, pending[i].source)? {
                    continue 'candidates;
                }
            }
            pick = Some(i);
            break;
        }
        // CR 613.8b: a loop applies in timestamp order (APNAP, then
        // object-table order, for ties).
        alive.push(pending.remove(pick.unwrap_or(0)));
    }
}
fn removals_on<'a>(
    txn: &'a RulesTxn,
    alive: &[Removal<'a>],
    object: ObjectId,
) -> Result<Vec<(u64, StaticKey)>, String> {
    let Ok(target) = txn.current(object) else {
        return Ok(vec![]);
    };
    let mut out = vec![];
    for r in alive {
        if txn.removal_applies(r, target)? {
            out.push((r.time, r.key));
        }
    }
    Ok(out)
}
fn printed_abilities_lost(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    txn.printed_abilities_lost_with_sources(object, None)
}
fn printed_abilities_lost_with_sources(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<bool, String> {
    if !txn
        .current(object)
        .is_ok_and(|o| o.present_on_battlefield())
    {
        return Ok(false);
    }
    // CR 305.7: rules text is gone only while an effect sets a land type.
    if txn.resolved_removal(object)
        || (txn.land_type_setters(sources) && txn.type_layer(object)?.rules_text_removed)
    {
        return Ok(true);
    }
    let alive = txn.alive_removals(sources)?;
    Ok(!txn.removals_on(&alive, object)?.is_empty())
}
fn intrinsic_mana_lost(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    if txn.resolved_removal(object) {
        return Ok(true);
    }
    let alive = txn.alive_removals(None)?;
    Ok(!txn.removals_on(&alive, object)?.is_empty())
}
fn resolved_removal(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.resolved_changes(object)
        .any(|(_, change)| matches!(change, ResolvedChange::RemoveAllAbilities))
}
fn granted_activated_abilities(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Vec<(GrantKey, &ActivatedAbility)>, String> {
    Ok(txn
        .granted_abilities(object, None)?
        .into_iter()
        .filter_map(|(grant, ability)| match ability {
            GrantedRef::Activated(ability) => Some((grant, ability)),
            _ => None,
        })
        .collect())
}
fn object_triggered_abilities(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Vec<HeldTrigger<'_>>, String> {
    let mut abilities = vec![];
    let definition = txn.copiable_definition(object)?;
    if !definition.triggered.is_empty() && !txn.printed_abilities_lost(object)? {
        // CR 614.12c, 607.2m: an ability an anchor word marks exists only
        // while that word is this object's entry choice; with no live
        // object there is no choice, so it does not exist.
        let anchor = definition
            .static_abilities
            .iter()
            .find_map(|static_ability| match &static_ability.effect {
                StaticEffect::ChooseOnEntry {
                    choice: choice @ mtg_contracts::kir::EntryChoiceSpec::Anchor { .. },
                } => Some(choice),
                _ => None,
            });
        let chosen =
            anchor.and_then(
                |_| match txn.current(object).ok()?.entry_selection.as_ref()? {
                    EntrySelection::Anchor { word } => Some(word.as_str()),
                    _ => None,
                },
            );
        let values = txn.copiable_values(copiable_identity::CopiableView::Live(object))?;
        for (index, definition) in definition.triggered.iter().enumerate() {
            let index = u32::try_from(index).map_err(|_| "trigger ability index limit")?;
            if let Some(word) = anchor.and_then(|choice| choice.linked_word(index))
                && chosen != Some(word)
            {
                continue;
            }
            let (ability, key) = match FaceDown::ability_origin(txn, txn.current(object)?, index)? {
                Some((origin, index)) => {
                    (EffectiveTriggerAbility::FaceDown { origin, index }, None)
                }
                None => {
                    let (key, index) =
                        values.origin(copiable_identity::AbilityList::Triggered, index)?;
                    (EffectiveTriggerAbility::Intrinsic { index }, Some(key))
                }
            };
            abilities.push(HeldTrigger {
                ability,
                key,
                definition,
            });
        }
    }
    // CR 707.9a, 613.1a: copied abilities exist independently of layer-6 grants.
    if let Ok(holder) = txn.current(object) {
        for &origin in txn.gained_abilities(holder) {
            match origin.resolve(txn)? {
                copiable_identity::Gained::Activated(_) => {}
                copiable_identity::Gained::Triggered(definition) => {
                    if !txn.printed_abilities_lost(object)? {
                        abilities.push(HeldTrigger {
                            ability: EffectiveTriggerAbility::Gained { gained: origin },
                            key: Some(origin.key),
                            definition,
                        });
                    }
                }
            }
        }
    }
    let mut granted = vec![];
    let summary = txn.static_summary();
    if summary.unresolved || summary.grant_ability || !txn.state.rules.effects.is_empty() {
        for (grant, ability) in txn.granted_abilities(object, None)? {
            if let GrantedRef::Triggered(ability) = ability {
                granted.push((grant_origin(txn, grant)?, ability));
            }
        }
    }
    if txn.current(object).is_ok_and(|o| o.zone == Zone::Stack) {
        for (grant, ability) in spell_granted_triggers(txn, object)? {
            granted.push((grant_origin(txn, grant)?, ability));
        }
        for grant in effect_granted_triggers(txn, object)? {
            let (key, grant) = grant_origin(txn, grant)?;
            let ability = granted_triggered(txn.face_definition(key)?, grant)?;
            granted.push(((key, grant), ability));
        }
    }
    if !granted.is_empty() {
        let holder = txn
            .copiable_values(copiable_identity::CopiableView::Live(object))?
            .key()
            .ok();
        abilities.extend(
            granted
                .into_iter()
                .map(|((key, grant), definition)| HeldTrigger {
                    ability: EffectiveTriggerAbility::Granted { grant, key },
                    key: holder,
                    definition,
                }),
        );
    }
    Ok(abilities)
}

/// The spell entry that put `object` on the stack by casting it, and its
/// cast record. A copy was never cast (CR 707.10), so it has none.
fn cast_spell_entry(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Option<(&StackInstance, &history_query::HistoryCastFacts)>, String> {
    if txn.current(object)?.zone != Zone::Stack {
        return Ok(None);
    }
    let Some(entry) = txn
        .state
        .rules
        .stack
        .iter()
        .find(|entry| entry.kind.is_spell() && entry.source == Some(object))
    else {
        return Ok(None);
    };
    Ok(txn
        .state
        .rules
        .history
        .cast(entry.id)
        .map(|cast| (entry, cast)))
}

/// CR 113.10, 611.2a, 601.2i: the cast triggers live resolved effects give
/// a spell on the stack: each standing rule whose caster cast it from its
/// zone, and each `next` rule this spell spent (CR 611.2f). CR 702.85a: the
/// ability triggers only on its own spell's cast, so a spell cast before
/// the effect began never fires it.
fn effect_granted_triggers(txn: &RulesTxn, object: ObjectId) -> Result<Vec<GrantKey>, String> {
    let Some((entry, cast)) = cast_spell_entry(txn, object)? else {
        return Ok(vec![]);
    };
    let caster = entry.controller;
    Ok(txn
        .state
        .rules
        .effects
        .iter()
        .filter_map(|e| match &e.kind {
            ResolvedEffectKind::SpellRule {
                caster: granted,
                spells,
                from,
                next,
                gives,
                spent_by,
            } => {
                let SpellGift::Trigger { step } = *gives else {
                    return None;
                };
                let applies = if *next {
                    *spent_by == Some(entry.id)
                } else {
                    *granted == caster
                        && spells.is_empty()
                        && from.is_none_or(|zone| {
                            history_query::zone_matches(zone, Some(cast.from), caster)
                        })
                };
                applies.then_some(GrantKey::Effect {
                    effect: EffectKey::Resolved { id: e.id },
                    step,
                    change: 0,
                })
            }
            _ => None,
        })
        .collect())
}

/// CR 113.10, 601.2i, 611.3a: the cast triggers battlefield statics give
/// a spell on the stack, read against the cast that put it there: its
/// caster, the zone it was cast from, and its characteristics and mana
/// value (with X, CR 202.3e) as it became cast. A copy was never cast
/// (CR 707.10), so it records no cast and has none.
fn spell_granted_triggers(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Vec<(GrantKey, &mtg_contracts::TriggeredAbility)>, String> {
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.spell_ability {
        return Ok(vec![]);
    }
    let Some((entry, cast)) = cast_spell_entry(txn, object)? else {
        return Ok(vec![]);
    };
    let caster = entry.controller;
    let facts = txn.object_before(object)?;
    let mut grants = vec![];
    for (source, key, effect) in txn.battlefield_statics_keyed(None)? {
        let Some(StaticRule::SpellAbility(grant)) =
            txn.unpack_static_rule(source, effect, |r| matches!(r, StaticRule::SpellAbility(_)))?
        else {
            continue;
        };
        if let SpellRuleGift::Trigger { ability } = &grant.gives
            && txn.static_player(&grant.caster, source.controller, caster)
            && grant
                .from
                .is_none_or(|zone| history_query::zone_matches(zone, Some(cast.from), caster))
            && triggers::cast_facts_hold(
                txn,
                &grant.spells,
                entry.id,
                &facts,
                source.controller.into(),
                txn.is_live(caster),
                &|_| None,
            )
            && nth_cast(txn, grant, entry.id, caster, source.controller)?
        {
            grants.push((key.grant(0)?, ability));
        }
    }
    Ok(grants)
}
/// CR 611.3a: whether the spell is the caster's `nth` cast this turn from
/// the grant's zone, counting every cast of the turn up to and including
/// it, whether or not the grantor was there.
fn nth_cast(
    txn: &RulesTxn,
    grant: &SpellAbilityGrant,
    cast: StackId,
    caster: PlayerId,
    controller: PlayerId,
) -> Result<bool, String> {
    let Some(nth) = grant.nth else {
        return Ok(true);
    };
    let query = HistoryQuery::casts(
        HistoryWindow::EventPrefix,
        HistoryPlayer::EventPlayer,
        HistoryCast {
            from: grant.from,
            ..HistoryCast::default()
        },
    );
    let event = HistoryId::Cast(cast);
    let context = HistoryContext {
        event_player: Some(caster),
        event: Some(&event),
        ..HistoryContext::for_controller(controller)
    };
    Ok(txn.read_history(&query, context)? == i64::from(nth).into())
}

fn granted_abilities<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<(GrantKey, GrantedRef<'a>)>, String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    if txn
        .current(object)
        .is_ok_and(|o| o.exiled_face_down.is_some())
    {
        return Ok(vec![]);
    }
    let summary = txn.static_summary();
    if !summary.unresolved
        && !summary.grant_ability
        && !txn.state.rules.effects.iter().any(|e| {
            matches!(&e.kind, ResolvedEffectKind::Continuous { changes, .. }
                if changes.iter().any(|c| matches!(c, ResolvedChange::GrantAbility { .. })))
        })
    {
        return Ok(vec![]);
    }
    // CR 613.7: a later removal of every ability, static or resolved,
    // takes an earlier grant (the order is `ability_rows`'s).
    let mut granted = vec![];
    for row in txn.ability_rows(object, sources)?.0 {
        match row {
            AbilityRow::GrantAbility(grant, ability) => granted.push((grant, ability)),
            AbilityRow::RemoveAll => granted.clear(),
            _ => {}
        }
    }
    Ok(granted)
}

/// CR 113.7a, 113.10a: the activated ability `grant` names in the face
/// `definition` (`crate::query::granted_ability`).
pub(in crate::engine) fn granted_activated(
    definition: &Definition,
    grant: GrantKey,
) -> Result<&ActivatedAbility, String> {
    match crate::query::granted_ability(definition, &grant)? {
        GrantedRef::Activated(ability) => Ok(ability),
        _ => Err("grant names no activated ability".into()),
    }
}

/// CR 113.10a: the programs of the ability `grant` names, of any kind
/// that has one.
pub(in crate::engine) fn granted_programs(
    definition: &Definition,
    grant: GrantKey,
) -> Result<Vec<&SpellProgram>, String> {
    if let Ok(ability) = granted_activated(definition, grant) {
        return Ok(ability.programs().collect());
    }
    Ok(granted_triggered(definition, grant)?.programs().collect())
}

/// CR 113.10, 611.2a: the cast trigger the spell rule of the install
/// step `step` of the face `definition` gives (`Definition::grant_steps`).
pub(in crate::engine) fn spell_rule_trigger(
    definition: &Definition,
    step: u32,
) -> Result<&mtg_contracts::TriggeredAbility, String> {
    match definition.grant_steps().get(step as usize) {
        Some((
            _,
            mtg_contracts::kir::Verb::InstallRule {
                rule:
                    mtg_contracts::kir::InstallableRule::SpellRule(mtg_contracts::kir::SpellRule {
                        gives: SpellRuleGift::Trigger { ability },
                        ..
                    }),
                ..
            },
        )) => Ok(ability),
        _ => Err("missing spell rule install step".into()),
    }
}

/// CR 113.7a, 113.10a: the triggered ability `grant` names in the face
/// `definition`, as `granted_activated` reads an activation.
pub fn granted_triggered<O, E>(
    definition: &Definition,
    grant: GrantedAbilityId<O, E>,
) -> Result<&mtg_contracts::TriggeredAbility, String> {
    let GrantedAbilityId::Static {
        static_ability,
        change,
        ..
    } = grant
    else {
        if let GrantedAbilityId::Effect {
            step, change: 0, ..
        } = grant
            && let Ok(ability) = spell_rule_trigger(definition, step)
        {
            return Ok(ability);
        }
        return match crate::query::granted_ability(definition, &grant)? {
            GrantedRef::Triggered(ability) => Ok(ability),
            _ => Err("grant names no triggered ability".into()),
        };
    };
    let static_ability = definition
        .static_abilities
        .get(static_ability as usize)
        .ok_or("missing granting static")?;
    static_granted_triggered(static_ability, change)
        .ok_or_else(|| "grant names no triggered ability".into())
}

/// The ability a static grant names: a quoted triggered grant at its
/// change, or a spell's cast trigger (`StaticRule::SpellAbility`), whose
/// only grant is change 0.
fn static_granted_triggered(
    static_ability: &mtg_contracts::StaticAbility,
    change: u32,
) -> Option<&mtg_contracts::TriggeredAbility> {
    match &static_ability.effect {
        mtg_contracts::kir::StaticEffect::Continuous(mtg_contracts::kir::Lasting {
            changes,
            ..
        }) => match changes.get(change as usize) {
            Some(Change::GrantAbility {
                ability: GrantedAbility::Triggered(ability),
            }) => Some(ability),
            _ => None,
        },
        mtg_contracts::kir::StaticEffect::Rule {
            rule: StaticRule::SpellAbility(grant),
            ..
        } if change == 0 => match &grant.gives {
            SpellRuleGift::Trigger { ability } => Some(ability),
            _ => None,
        },
        _ => None,
    }
}

fn ability_rows<'a>(
    txn: &'a RulesTxn,
    object: ObjectId,
    sources: Option<&'a [CardId]>,
) -> Result<(Vec<AbilityRow<'a>>, Vec<KeywordAbility>), String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    // (timestamp, static before resolved, APNAP rank, static source, its
    // removals before its grants); resolved effects in creation order.
    type Place = (u64, u8, u8, Option<StaticSource>, bool);
    let mut rows: Vec<(Place, AbilityRow<'a>)> = vec![];
    let mut forbidden: Vec<KeywordAbility> = vec![];
    let summary = txn.static_summary();
    if summary.unresolved || summary.layer_ability {
        for (timestamp, key, change_index, change) in
            txn.static_changes_keyed(object, Layer::Ability, sources)?
        {
            // CR 613.7m: simultaneous sources go in APNAP order, one
            // controller's in object-table order as in every other layer.
            let rank = txn.source_rank(key.source);
            let removing = (timestamp, 0, rank, Some(key.source), false);
            let granting = (timestamp, 0, rank, Some(key.source), true);
            match change {
                Change::AddKeywords { keywords } => {
                    rows.push((granting, AbilityRow::Grant(keywords)))
                }
                // CR 702.16a: a static names its colours (`kir::statics`).
                Change::QualityProtection { qualities } => {
                    rows.push((granting, AbilityRow::Qualities(qualities)))
                }
                Change::ColorProtection { colors } => {
                    let outside;
                    let colors = if matches!(
                        colors,
                        mtg_contracts::kir::ColorsValue::OutsideCommanderIdentity {}
                    ) {
                        // CR 109.4c, 109.5: "your" follows the static source.
                        let controller = match key.source {
                            StaticSource::Object(id) => txn.current(id)?.controller,
                            StaticSource::Emblem(timestamp) => txn.emblem(timestamp)?.owner,
                        };
                        let Some(identity) = crate::query::commander_colors(
                            txn.state.rules.commanders.records.values(),
                            controller,
                        ) else {
                            continue;
                        };
                        outside = [Color::W, Color::U, Color::B, Color::R, Color::G]
                            .into_iter()
                            .filter(|c| !identity.contains(c))
                            .collect::<Vec<_>>();
                        outside.as_slice()
                    } else {
                        colors.listed().ok_or("static chosen colour protection")?
                    };
                    for color in colors {
                        let keyword =
                            mtg_contracts::fixed_color_protection::keyword_for_color(*color)
                                .ok_or("protection colour")?;
                        let grant = AbilityRow::Grant(std::slice::from_ref(keyword));
                        rows.push((granting, grant));
                    }
                }
                Change::GrantAbility { ability } => rows.push((
                    granting,
                    AbilityRow::GrantAbility(key.grant(change_index)?, ability.into()),
                )),
                Change::AbilitiesOf { of } => {
                    let borrowed = borrowed::abilities_of(txn, key, change_index, of)?;
                    rows.extend(borrowed.into_iter().map(|(grant, ability)| {
                        let row = AbilityRow::GrantAbility(grant, ability);
                        (granting, row)
                    }));
                }
                Change::RemoveKeywords { keywords } => {
                    rows.push((removing, AbilityRow::Remove(keywords)))
                }
                Change::RemoveAllAbilities => rows.push((removing, AbilityRow::RemoveAll)),
                Change::ForbidKeywords { keywords } => forbidden.extend(keywords.iter().copied()),
                _ => {}
            }
        }
    }
    let current = txn.current(object).ok();
    // CR 122.1b, 613.1f, 613.7c: a keyword counter grants its keyword in
    // layer 6 at the timestamp its kind last received.
    for stack in current.iter().flat_map(|o| &o.counters) {
        if let mtg_contracts::kir::CounterKind::Keyword { keyword } = &stack.kind {
            rows.push((
                (stack.timestamp, 1, 0, None, false),
                AbilityRow::Grant(std::slice::from_ref(keyword)),
            ));
        }
    }
    // CR 611.2c, 702.109a: haste a spell grants on completion applies for
    // as long as it remains that object, from the moment it entered.
    if let Some(o) = current
        && o.id == object
        && o.zone == Zone::Battlefield
        && o.entry_haste
    {
        const HASTE: &[KeywordAbility] = &[KeywordAbility::Haste];
        let timestamp = o
            .battlefield_entry_timestamp
            .ok_or("missing haste grant timestamp")?;
        rows.push(((timestamp, 1, 0, None, false), AbilityRow::Grant(HASTE)));
    }
    // CR 611.2c/613.1f/400.7: resolved effects affect only the captured
    // incarnation; source departure does not end an already resolved
    // EOT grant. In change order, so "loses all abilities and gains
    // flying" keeps its own grant (CR 613.7).
    for (effect, index, change) in txn.resolved_effect_changes(object) {
        let order = (effect.timestamp, 1, 0, None, false);
        match change {
            ResolvedChange::QualityProtection { qualities } => {
                rows.push((order, AbilityRow::Qualities(qualities)))
            }
            ResolvedChange::AddKeywords { keywords } => {
                rows.push((order, AbilityRow::Grant(keywords)))
            }
            ResolvedChange::RemoveKeywords { keywords } => {
                rows.push((order, AbilityRow::Remove(keywords)))
            }
            // CR 113.11: a prohibition applies even to later grants and counters.
            ResolvedChange::ForbidKeywords { keywords } => {
                forbidden.extend(keywords.iter().copied())
            }
            ResolvedChange::RemoveAllAbilities => rows.push((order, AbilityRow::RemoveAll)),
            // CR 611.2c: the effect's grant, read from its face.
            ResolvedChange::GrantAbility { step } => {
                let grant = GrantKey::Effect {
                    effect: EffectKey::Resolved { id: effect.id },
                    step: *step,
                    change: index,
                };
                let face = txn.face_definition(effect.origin.face_key())?;
                rows.push((
                    order,
                    AbilityRow::GrantAbility(grant, crate::query::granted_ability(face, &grant)?),
                ));
            }
            _ => {}
        }
    }
    rows.sort_by_key(|(order, _)| *order);
    // CR 613.7a, 613.8a: a granted static ability of the holder's own exists
    // only if no removal takes the grant, so it applies after each of them,
    // at the later of the holder's timestamp and the grant's.
    let mut held = vec![];
    for (place, row) in &rows {
        match row {
            AbilityRow::GrantAbility(_, GrantedRef::Keywords(ability)) => {
                held.push((*place, *ability))
            }
            AbilityRow::RemoveAll => held.clear(),
            _ => {}
        }
    }
    if !held.is_empty()
        && let Some(o) = current.filter(|o| o.present_on_battlefield())
    {
        let source = StaticSource::Object(object);
        let timestamp = o.keyword_timestamp.ok_or("missing holder timestamp")?;
        let own = (timestamp, 0, txn.source_rank(source), Some(source), true);
        for (place, ability) in held {
            if txn.condition_holds(o, Some(&ability.condition))? {
                rows.push((place.max(own), AbilityRow::Grant(&ability.keywords)));
            }
        }
        rows.sort_by_key(|(order, _)| *order);
    }
    Ok((rows.into_iter().map(|(_, row)| row).collect(), forbidden))
}
fn static_exists(
    txn: &RulesTxn,
    source: &Object,
    key: StaticKey,
    first: Option<Layer>,
    alive: &[Removal<'_>],
    setters: bool,
) -> Result<bool, String> {
    match first {
        // Decided with its recipients in layer 4.
        Some(Layer::Type) => return Ok(true),
        // CR 613.6: it starts in layer 2, before any layer-4 rules-text
        // loss or layer-6 removal of its source.
        Some(Layer::Control) => return Ok(true),
        _ => {}
    }
    if setters && !txn.keeps_rules_text(source.id)? {
        return Ok(false);
    }
    // CR 613.6: a removal ends a static whose effect starts in layer 6
    // or later; one that started earlier continues.
    if first.is_none_or(|layer| layer >= Layer::Ability) && txn.resolved_removal(source.id) {
        return Ok(false);
    }
    match first {
        Some(layer) if layer < Layer::Ability => Ok(true),
        Some(Layer::Ability) => {
            if alive.iter().any(|r| r.key == key) {
                return Ok(true);
            }
            for r in alive {
                if r.key != key && txn.removal_applies(r, source)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => {
            for r in alive {
                if txn.removal_applies(r, source)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
    }
}
