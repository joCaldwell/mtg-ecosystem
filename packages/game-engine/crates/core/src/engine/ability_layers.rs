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
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Change, Layer, Scope, SubtypeFamily, SubtypeOp};

/// One battlefield static ability of one incarnation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::engine) struct StaticKey {
    pub source: ObjectId,
    pub index: u32,
}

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

pub(in crate::engine) fn first_layer(changes: &[Change]) -> Option<Layer> {
    changes.iter().map(Change::layer).min()
}

impl RulesTxn {
    /// Every battlefield-functioning static of every battlefield source, with
    /// its index, before any existence check.
    pub(in crate::engine) fn indexed_battlefield_statics<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> impl Iterator<Item = (&'a Object, StaticKey, &'a StaticEffect)> + 'a {
        self.battlefield_static_sources(sources)
            .flat_map(move |source| {
                self.copiable_definition(source.id)
                    .into_iter()
                    .flat_map(|d| d.static_abilities.iter().enumerate())
                    .filter(|(_, a)| a.functioning_zone == FunctioningZone::Battlefield)
                    .map(move |(index, a)| {
                        (
                            source,
                            StaticKey {
                                source: source.id,
                                index: index as u32,
                            },
                            &a.effect,
                        )
                    })
            })
    }

    pub(in crate::engine) fn any_static_change(
        &self,
        sources: Option<&[CardId]>,
        pred: impl Fn(&Change) -> bool,
    ) -> bool {
        self.indexed_battlefield_statics(sources).any(|(_, _, e)| {
            matches!(e, StaticEffect::Continuous { changes, .. } if changes.iter().any(&pred))
        })
    }

    /// CR 305.7: whether any static could remove rules-text abilities.
    pub(in crate::engine) fn land_type_setters(&self, sources: Option<&[CardId]>) -> bool {
        self.any_static_change(sources, |c| {
            matches!(
                c,
                Change::Subtypes {
                    op: SubtypeOp::Set,
                    family: SubtypeFamily::Land,
                    ..
                }
            )
        })
    }

    /// Whether any static removes every ability of its recipients.
    pub(in crate::engine) fn ability_removers(&self, sources: Option<&[CardId]>) -> bool {
        self.any_static_change(sources, |c| matches!(c, Change::RemoveAllAbilities { .. }))
    }

    /// CR 613.7m: the active player's objects first, then turn order, as of
    /// the moment the timestamp is assigned (`Object::keyword_rank`).
    pub(in crate::engine) fn apnap_rank(&self, player: PlayerId) -> u8 {
        let seats = u8::try_from(self.state.rules.players.len().max(1)).unwrap_or(u8::MAX);
        let active = self.state.rules.active.map_or(0, |p| p.0) % seats;
        (player.0 % seats + seats - active) % seats
    }

    /// Whether the layer-6 removal `r` applies to `target`, read in the
    /// removal's first layer (CR 613.6).
    pub(in crate::engine) fn removal_applies(
        &self,
        r: &Removal<'_>,
        target: &Object,
    ) -> Result<bool, String> {
        if !target.present_on_battlefield() {
            return Ok(false);
        }
        Ok(match r.first {
            // KIR admits a control change only as a static's sole change.
            Layer::Control => return Err("layer-2 ability removal".into()),
            Layer::Type => self.type_layer(target.id)?.applied.contains(&r.key),
            Layer::Color => {
                let facts = self.structural_characteristics(target.id)?;
                self.static_matches(r.affects, r.source, target, &facts, target.controller)
            }
            _ => {
                let facts = self.color_layer(target.id)?;
                self.static_matches(r.affects, r.source, target, &facts, target.controller)
            }
        })
    }

    /// The all-ability removals that exist once layer-6 dependency is
    /// ordered (CR 613.8). A removal that started in an earlier layer
    /// continues (CR 613.6); a layer-6 one that another existing removal
    /// strips from its source never applies; a loop goes by timestamp.
    pub(in crate::engine) fn alive_removals<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<Removal<'a>>, String> {
        Ok(self.alive_removals_ordered(sources)?.0)
    }

    /// [`Self::alive_removals`], and whether a loop's timestamp order fell
    /// to one controller's simultaneous removals (CR 613.7m).
    pub(in crate::engine) fn alive_removals_ordered<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> Result<(Vec<Removal<'a>>, bool), String> {
        let mut ambiguous = false;
        if !self.ability_removers(sources) {
            return Ok((vec![], false));
        }
        let setters = self.land_type_setters(sources);
        let mut alive = vec![];
        let mut pending = vec![];
        for (source, key, effect) in self.indexed_battlefield_statics(sources) {
            let StaticEffect::Continuous {
                affects, changes, ..
            } = effect
            else {
                continue;
            };
            if !changes
                .iter()
                .any(|c| matches!(c, Change::RemoveAllAbilities { .. }))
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
            } else if !setters || self.keeps_rules_text(source.id)? {
                if first < Layer::Ability {
                    alive.push(removal);
                } else if !self.resolved_removal(source.id) {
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
                    if a.key != p.key && self.removal_applies(a, p.source)? {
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
                return Ok((alive, ambiguous));
            }
            let mut pick = None;
            'candidates: for i in 0..pending.len() {
                for (j, q) in pending.iter().enumerate() {
                    if j != i && self.removal_applies(q, pending[i].source)? {
                        continue 'candidates;
                    }
                }
                pick = Some(i);
                break;
            }
            // CR 613.8b: a loop applies in timestamp order (APNAP for ties).
            let pick = pick.unwrap_or_else(|| {
                ambiguous |= pending.len() > 1
                    && (pending[0].time, pending[0].rank) == (pending[1].time, pending[1].rank)
                    && pending[0].source.id != pending[1].source.id;
                0
            });
            alive.push(pending.remove(pick));
        }
    }

    /// The alive removals that apply to `object`, with their timestamps.
    pub(in crate::engine) fn removals_on<'a>(
        &'a self,
        alive: &[Removal<'a>],
        object: ObjectId,
    ) -> Result<Vec<(u64, StaticKey)>, String> {
        let Ok(target) = self.current(object) else {
            return Ok(vec![]);
        };
        let mut out = vec![];
        for r in alive {
            if self.removal_applies(r, target)? {
                out.push((r.time, r.key));
            }
        }
        Ok(out)
    }

    /// CR 113.10, 305.7, 613.1f: the object no longer has the abilities of
    /// its card (printed keywords, triggered, activated, mana and static
    /// abilities, and characteristic-defining abilities).
    pub(crate) fn printed_abilities_lost(&self, object: ObjectId) -> Result<bool, String> {
        self.printed_abilities_lost_with_sources(object, None)
    }

    pub(in crate::engine) fn printed_abilities_lost_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<bool, String> {
        if !self
            .current(object)
            .is_ok_and(|o| o.present_on_battlefield())
        {
            return Ok(false);
        }
        if self.resolved_removal(object)
            || (self.land_type_setters(sources) && self.type_layer(object)?.rules_text_removed)
        {
            return Ok(true);
        }
        let alive = self.alive_removals(sources)?;
        Ok(!self.removals_on(&alive, object)?.is_empty())
    }

    /// CR 305.6, 613.1f: intrinsic land mana abilities come from the layer-4
    /// types, so only a layer-6 removal takes them away.
    pub(in crate::engine) fn intrinsic_mana_lost(&self, object: ObjectId) -> Result<bool, String> {
        if self.resolved_removal(object) {
            return Ok(true);
        }
        let alive = self.alive_removals(None)?;
        Ok(!self.removals_on(&alive, object)?.is_empty())
    }

    /// CR 611.2c, 613.1f: whether a resolved effect removes every ability
    /// of the captured incarnation `object`. Grants with a later timestamp,
    /// its own included, still apply (CR 613.7).
    pub(in crate::engine) fn resolved_removal(&self, object: ObjectId) -> bool {
        self.resolved_changes(object)
            .any(|(_, change)| matches!(change, ResolvedChange::RemoveAllAbilities { .. }))
    }

    /// Whether the static `key` of `source`, whose effect starts in `first`
    /// (`None` for a rule), still exists (CR 305.7, 613.6, 613.8a).
    pub(in crate::engine) fn static_exists(
        &self,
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
        if setters && !self.keeps_rules_text(source.id)? {
            return Ok(false);
        }
        // CR 613.6: a removal ends a static whose effect starts in layer 6
        // or later; one that started earlier continues.
        if first.is_none_or(|layer| layer >= Layer::Ability) && self.resolved_removal(source.id) {
            return Ok(false);
        }
        match first {
            Some(layer) if layer < Layer::Ability => Ok(true),
            Some(Layer::Ability) => {
                if alive.iter().any(|r| r.key == key) {
                    return Ok(true);
                }
                for r in alive {
                    if r.key != key && self.removal_applies(r, source)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            _ => {
                for r in alive {
                    if self.removal_applies(r, source)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
        }
    }
}
