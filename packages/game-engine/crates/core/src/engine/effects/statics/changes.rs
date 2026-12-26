//! Rule condition gating and per-layer continuous changes.
use mtg_contracts::kir::{Change, Cond, Lasting, Layer, Open, Scope};

use crate::engine::ability_layers::{HeldStatic, Maker};
use crate::engine::{Binder, CardId, ObjectId, RulesTxn, Zone};

use super::{Holder, ReadAt};

/// One change a static ability makes to an object.
#[derive(Clone, Copy)]
pub(in crate::engine) struct StaticChange<'a> {
    /// CR 613.7a, 613.3: the ability's time; zero for a
    /// characteristic-defining one, which applies first.
    pub time: u64,
    pub held: HeldStatic<'a>,
    /// Its place among the ability's changes.
    pub index: u32,
    pub change: &'a Change,
}

impl<'a> StaticChange<'a> {
    /// Every change of `held` in `layer`.
    pub(in crate::engine) fn all(held: HeldStatic<'a>, layer: Layer) -> impl Iterator<Item = Self> {
        let lasting = held.lasting();
        let time = if lasting.is_some_and(Lasting::defines) {
            0
        } else {
            held.time
        };
        let changes = lasting.map_or(&[][..], |lasting| &lasting.changes);
        (0u32..)
            .zip(changes)
            .filter(move |(_, change)| change.layer() == layer)
            .map(move |(index, change)| Self {
                time,
                held,
                index,
                change,
            })
    }

    /// The variable its static binds to the recipient while the change is
    /// read (CR 611.3a, `Scope::member`).
    pub(in crate::engine) fn member(&self) -> Option<u32> {
        self.held.lasting()?.hold.scope.member()
    }

    /// CR 613.7m: its place among changes of one time.
    pub(in crate::engine) fn stamp(&self) -> (u64, Option<u8>) {
        (self.time, Some(self.held.maker.rank()))
    }
}

impl RulesTxn {
    /// CR 604.1, 611.3a: a static rule with no condition, or whose
    /// condition holds on the current game as the rule applies.
    #[inline]
    pub(in crate::engine) fn rule_holds(
        &self,
        maker: Maker<'_>,
        condition: Option<&Cond>,
    ) -> Result<bool, String> {
        rule_holds(self, maker, condition)
    }

    /// CR 604.1: a static with no condition, or whose condition holds at `at`.
    #[inline]
    pub(in crate::engine) fn condition_holds(
        &self,
        maker: Maker<'_>,
        condition: Option<&Cond>,
        at: ReadAt<'_>,
    ) -> Result<bool, String> {
        condition.map_or(Ok(true), |c| self.static_condition(maker, c, at))
    }

    /// CR 613.6: whether a printed effect whose first layer is `first`, and
    /// is not layer 4, reaches `target`.
    #[inline]
    pub(in crate::engine) fn scope_reaches(
        &self,
        scope: &Scope,
        source: Maker<'_>,
        target: &crate::engine::Object,
        first: Layer,
        sources: Option<&[CardId]>,
    ) -> Result<bool, String> {
        scope_reaches(self, scope, source, target, first, sources)
    }

    /// The layer's changes to `target` of every static ability that applies,
    /// in timestamp order (CR 613.7a). Layer 6 is read through
    /// `ability_rows`.
    pub(in crate::engine) fn static_changes<'a>(
        &'a self,
        target: ObjectId,
        layer: Layer,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<StaticChange<'a>>, String> {
        // No given static starts before layer 7 but in layer 6
        // (kir::given).
        let given = (layer > Layer::Ability)
            .then(|| self.given_statics())
            .transpose()?;
        let statics = self
            .own_statics(sources, false)
            .chain(given.into_iter().flatten());
        changes_of(self, statics, target, layer, sources)
    }

    /// Those of [`Self::static_changes`] that `statics` make.
    pub(in crate::engine) fn changes_of<'a>(
        &'a self,
        statics: impl Iterator<Item = HeldStatic<'a>>,
        target: ObjectId,
        layer: Layer,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<StaticChange<'a>>, String> {
        changes_of(self, statics, target, layer, sources)
    }
}

fn rule_holds(txn: &RulesTxn, maker: Maker<'_>, condition: Option<&Cond>) -> Result<bool, String> {
    let Some(condition) = condition else {
        return Ok(true);
    };
    let there = |zone: Zone| matches!(zone, Zone::Battlefield | Zone::Graveyard { .. });
    let source = maker.object().filter(|object| there(object.zone));
    txn.evaluate_condition(
        &Binder::sourced(maker.you(), source.map(|o| o.id)),
        condition,
    )
}

fn scope_reaches(
    txn: &RulesTxn,
    scope: &Scope,
    source: Maker<'_>,
    target: &crate::engine::Object,
    first: Layer,
    sources: Option<&[CardId]>,
) -> Result<bool, String> {
    let Scope::Matching { filter, .. } = scope else {
        return Ok(source.is(target.id));
    };
    let at = ReadAt::Below(first);
    Ok(!super::enters_apart(txn, source, target)
        && txn.described_at(filter, Holder::of(txn, source), target, at, sources)?)
}

fn changes_of<'a>(
    txn: &'a RulesTxn,
    statics: impl Iterator<Item = HeldStatic<'a>>,
    target: ObjectId,
    layer: Layer,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<StaticChange<'a>>, String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    if !summary.unresolved {
        let has_layer = match layer {
            Layer::Control => summary.layer_control,
            Layer::Type => summary.layer_type,
            Layer::Color => summary.layer_color,
            Layer::Ability => summary.layer_ability,
            Layer::PowerToughnessSet => summary.layer_pt_set,
            Layer::PowerToughnessModify => summary.layer_pt_mod,
            Layer::Copy | Layer::Text => true,
        };
        if !has_layer {
            return Ok(Vec::new());
        }
    }
    let Ok(target) = txn.current(target) else {
        return Ok(Vec::new());
    };
    // CR 611.3a: off the battlefield only a static whose scope names the
    // object's zone reaches it (`Scope::zone`), or one of its own that
    // functions in its graveyard (CR 702.178b), which has a timestamp there.
    if !target.present_on_battlefield()
        && target.keyword_timestamp.is_none()
        && !txn.global_types()?.zoned
    {
        return Ok(Vec::new());
    }
    let setters = txn.land_type_setters(sources);
    let alive = if layer >= Layer::Ability {
        txn.alive_removals(sources)?
    } else {
        vec![]
    };
    let mut type_layer = None;
    let mut matching = Vec::new();
    for held in statics {
        let Some(lasting) = held.lasting() else {
            continue;
        };
        let Lasting {
            hold: Open {
                scope: affects,
                condition,
            },
            changes,
        } = lasting;
        if !changes.iter().any(|c| c.layer() == layer)
            || !affects
                .zone()
                .is_none_or(|zone| crate::engine::layers::types::zone_reaches(zone, target))
            || affects.zone().is_none()
                && !target.present_on_battlefield()
                && !held.maker.is(target.id)
        {
            continue;
        }
        // CR 613.6: the first layer fixes membership across the effect.
        let first = changes
            .iter()
            .map(Change::layer)
            .min()
            .expect("checked static changes");
        let member = match first {
            // Layer 2 is derived by `derived_controllers`; KIR admits a
            // control change only as a static's sole change.
            Layer::Control => return Err("layer-2 static change read by layer".into()),
            // CR 613.8: layer 4 orders its effects by dependency.
            Layer::Type => {
                if type_layer.is_none() {
                    type_layer = Some(txn.type_layer(target.id)?);
                }
                type_layer
                    .as_ref()
                    .is_some_and(|t| t.applied.contains(&held.key))
            }
            _ => {
                let at = ReadAt::Below(first);
                txn.scope_reaches(affects, held.maker, target, first, sources)?
                    && txn.condition_holds(held.maker, condition.as_ref(), at)?
                    && txn.static_exists(&held, Some(first), &alive, setters)?
            }
        };
        if member {
            matching.extend(StaticChange::all(held, layer));
        }
    }
    matching.sort_by_key(StaticChange::stamp);
    Ok(matching)
}
