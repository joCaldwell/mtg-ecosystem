//! Target legality, value ranking, defensive untap, stack targeting, and target-count pricing.

use super::{
    contains_untap, defensive_untap_spell, scoring::group_slot, tap_source_creature_untap,
    tapped_destroy_program,
};
use crate::policy::{
    CardKind, JointRule, ManaCost, ObjectHandle, PlayerId, Quantity, Strategy, mana_policy,
};
use mtg_contracts::{
    Definition, KeywordAbility, SpellProgram, SpellResolution, SpellTiming, StaticEffect,
    TargetSpec, announced_x, fixed, kernel, kir, target_object, target_player,
};
use mtg_core::query::{self, Tri};
use mtg_core::{PermittedView, StackHandle, VisibleObject};

// A sole ordinary destruction has no other mandatory benefit to preserve.
fn sole_target_destruction(p: &SpellProgram, slot: u32) -> bool {
    p.targets.len() == 1
        && matches!(p.instructions.as_slice(),
        [i] if i.target_destroy().is_some_and(|(target_slot, ..)| target_slot == slot))
}

fn activated_permanent_tap_program(d: &Definition, p: &SpellProgram) -> bool {
    d.characteristics.kind == CardKind::Artifact
        && p.timing == SpellTiming::Instant
        && p.resolution == SpellResolution::Instructions
        && p.targets.len() == 1
        && p.targets[0].permanent().is_some()
        && matches!(
            p.instructions.as_slice(),
            [i] if matches!(i.verb(), kernel!(Tap { what: target_object!(0) }))
        )
        && d.activated.iter().any(|a| {
            &a.program == p
                && a.cost().terms.taps_source()
                && !a.cost().terms.source_act(mtg_contracts::Act::Sacrifice)
                && a.cost().terms.things().is_none()
                && a.cost().base().is_some()
        })
}

impl Strategy<'_> {
    /// CR 601.2c, 601.2f: a spell's total can count its targets. When the
    /// chosen targets leave the total the spell would lock at unfunded, try
    /// the other counts each counted slot allows (fewer first, then more),
    /// pricing each with the engine, and keep the first a plan funds.
    pub(in super::super) fn payable_target_count(
        &self,
        v: &PermittedView,
        game: &mtg_core::Game,
        picks: &mut [Vec<u32>],
        counted: &[(usize, usize, usize, Vec<u32>)],
        rules: &[JointRule],
    ) {
        if counted.is_empty() {
            return;
        }
        let quote = |adding: usize| {
            let adding = u32::try_from(adding).ok()?;
            game.quote_announced_targets_cost(v.viewer, adding).ok()
        };
        let total = |picks: &[Vec<u32>]| picks.iter().map(Vec::len).sum::<usize>();
        let funded = |cost: &ManaCost| {
            mana_policy::plan_quotes(
                self.catalog,
                v,
                None,
                &[],
                &[mana_policy::FundingQuote {
                    reserved_energy: None,
                    cost,
                    reserved: &[],
                }],
                true,
            )
            .is_some()
        };
        let chosen = total(picks);
        let Some(cost) = quote(chosen) else { return };
        if funded(&cost) {
            return;
        }
        // A total no count changes was priced as the cast was offered.
        if [0, chosen + 1]
            .into_iter()
            .all(|n| quote(n).as_ref() == Some(&cost))
        {
            return;
        }
        for (ordinal, min, max, rest) in counted {
            let kept = picks[*ordinal].clone();
            // CR 115.3: a further target must not repeat one a joined slot names.
            let rest: Vec<u32> = rest
                .iter()
                .copied()
                .filter(|i| {
                    !rules.iter().any(|rule| {
                        matches!(rule, JointRule::Distinct { slots }
                            if slots.contains(&(*ordinal as u32))
                                && slots.iter().any(|s| *s as usize != *ordinal
                                    && picks.get(*s as usize).is_some_and(|p| p.contains(i))))
                    })
                })
                .collect();
            let most = (*max).min(kept.len() + rest.len());
            let counts = (*min..kept.len())
                .rev()
                .chain(kept.len() + 1..=most)
                .take(64);
            for count in counts {
                picks[*ordinal] = kept.iter().chain(&rest).take(count).copied().collect();
                if quote(total(picks)).is_some_and(|cost| funded(&cost)) {
                    return;
                }
            }
            picks[*ordinal] = kept;
        }
    }

    pub(super) fn targetable(&self, v: &PermittedView, o: &VisibleObject) -> bool {
        !o.has_keyword_ability(KeywordAbility::Shroud)
            && (o.controller == v.viewer || !o.has_keyword_ability(KeywordAbility::Hexproof))
    }

    pub(super) fn value(&self, o: &VisibleObject) -> Quantity {
        let Some(c) = &o.characteristics else {
            return Quantity::zero();
        };
        let mut n = c.printed_mana_value();
        n.add(&c.power.clone().unwrap_or_default().max(Quantity::zero()));
        n.add(&1.into());
        n
    }

    fn harmful_attachment(&self, d: &Definition) -> bool {
        use mtg_contracts::kir::{Change, CombatRule, Rule};
        // A Curse harms the player it enchants, or helps whoever attacks them.
        d.characteristics.has_subtype("Curse") || d.static_abilities.iter().any(|ability| match &ability.effect {
            StaticEffect::Continuous(kir::Lasting { hold: kir::Open { scope: affects, .. }, changes }) if affects.attachment().is_some() => changes.iter().any(|change| {
                matches!(change, Change::PowerToughness { power, toughness }
                    if [power, toughness].into_iter().filter_map(|n| n.as_fixed()).any(Quantity::is_negative))
            }),
            StaticEffect::Rule { rule: Rule::Combat { affects, rules }, .. } => {
                (affects.scope()).is_some_and(|scope| scope.attachment().is_some())
                    && CombatRule::restrictions(rules)
                        .any(|ban| ban == mtg_contracts::CreatureRestriction::CantAttackOrBlock)
            }
            _ => false,
        })
    }

    pub(in super::super) fn target_beneficial(
        &self,
        d: &Definition,
        p: &SpellProgram,
        slot: u32,
    ) -> bool {
        if d.becomes_aura() {
            return !self.harmful_attachment(d);
        }
        p.instructions.iter().any(|i| match i.verb() {
            // CR 122.1a: a -1/-1 or -0/-1 counter shrinks its recipient.
            kernel!(PutCounters { parts }) => parts.iter().any(|part| {
                group_slot(&part.on) == Some(slot)
                    && (part.counter.named()).is_none_or(|kind| {
                        *kind != kir::CounterKind::Stun
                            && kind.adds().is_none_or(|(p, t)| p >= 0 && t >= 0)
                    })
            }),
            kernel!(InstallReplacement {
                replacement: kir::Replacement {
                    event: kir::ReplacedEvent::Destroy { object, .. },
                    ..
                },
                ..
            }) => object.named().iter().any(
                |(what, _)| matches!(what, kir::Ref::Target { slot: target, .. } if *target == slot),
            ),
            verb if let Some((
                what,
                kir::Change::PowerToughness {
                    power: fixed!(power),
                    toughness: fixed!(toughness),
                },
            )) = verb.and_then(kir::Verb::temporary_modification) =>
            {
                group_slot(what) == Some(slot)
                    && !power.is_negative()
                    && !toughness.is_negative()
            }
            kernel!(GainLife {
                player: target_player!(target_slot),
                ..
            })
            | kernel!(Draw {
                player: target_player!(target_slot),
                amount: fixed!(_)
            })
            | kernel!(Draw {
                player: target_player!(target_slot),
                amount: announced_x!()
            }) => *target_slot == slot,
            _ => false,
        })
    }

    // Core decides legality; this ranks only objects of the kinds described
    // under the shared evaluators. An unknown answer is
    // settled by core's own candidate list, never by a guess. A graveyard card
    // whose mana value is held to X fits, as X is chosen to reach it.
    pub(super) fn object_matches(
        &self,
        v: &PermittedView,
        o: &VisibleObject,
        t: &TargetSpec,
        authoritative_candidate: bool,
    ) -> bool {
        if o.characteristics.is_none() {
            return false;
        }
        let facts = query::in_view(v, o);
        t.things.iter().any(|kind| {
            let mut kind = std::borrow::Cow::Borrowed(kind);
            if t.announced_x_mana_value().is_some() {
                (kind.to_mut().is.0).retain(|atom| {
                    !matches!(atom, kir::Atom::ManaValue { value, .. } if value.is_announced_x())
                });
            }
            let fits = match query::matches_target_kind(&facts, v.viewer, &kind) {
                Tri::Yes => true,
                Tri::No => false,
                Tri::Unknown => authoritative_candidate,
            };
            fits && (kind.place != kir::Place::Battlefield || self.targetable(v, o))
        })
    }

    pub(in super::super) fn object_target(
        &self,
        v: &PermittedView,
        d: &Definition,
        p: &SpellProgram,
        t: &TargetSpec,
        candidates: Option<&[ObjectHandle]>,
    ) -> Option<ObjectHandle> {
        if p.instructions.iter().any(|i| {
            matches!(
                i.verb(),
                kernel!(Untap {
                    what: target_object!()
                })
            )
        }) {
            if tap_source_creature_untap(d, p) {
                return v.objects.iter().filter(|o| {
                    o.controller == v.viewer && o.tapped
                        && o.characteristics.as_ref().is_some_and(|c| c.has_type(CardKind::Creature))
                        && candidates.is_none_or(|cs| cs.contains(&o.handle))
                        && self.object_matches(v, o, t, candidates.is_some())
                        // Conservatively exclude every visible catalog untapper,
                        // including self, so autonomous activations cannot cycle.
                        && self.def(o.values_oracle_id()).is_ok_and(|target|
                            !target.activated.iter().any(|a| contains_untap(&a.program)))
                }).max_by_key(|o| (self.value(o), &o.handle)).map(|o| o.handle.clone());
            }
            return self.defensive_untap_target(v, d, p, t, candidates);
        }
        self.desirable_objects(v, d, p, t, candidates)
            .max_by_key(|o| (self.value(o), &o.handle))
            .map(|o| o.handle.clone())
    }

    /// The objects `object_target` ranks for an ordinary target slot.
    pub(super) fn desirable_objects<'v>(
        &'v self,
        v: &'v PermittedView,
        d: &Definition,
        p: &SpellProgram,
        t: &'v TargetSpec,
        candidates: Option<&'v [ObjectHandle]>,
    ) -> impl Iterator<Item = &'v VisibleObject> {
        let own =
            self.target_beneficial(d, p, t.slot) || t.is_own_graveyard() && t.graveyard_creature();
        // A paid source-tap activation should change its target's status.
        // Ordinary tap spells may still gain value from their draw follow-up.
        let needs_untapped = activated_permanent_tap_program(d, p);
        let indestructible_useless = sole_target_destruction(p, t.slot);
        v.objects.iter().filter(move |o| {
            candidates.is_none_or(|cs| cs.contains(&o.handle))
                && (!needs_untapped || !o.tapped)
                && (!indestructible_useless
                    || !o.has_keyword_ability(KeywordAbility::Indestructible))
                && self.object_matches(v, o, t, candidates.is_some())
                && (o.controller == v.viewer) == own
        })
    }

    // Priority in DeclareAttackers follows the actual attack and precedes the
    // blocker decision (CR 508.2, 509.1h, 702.9). Never infer that flight removes
    // existing blocks. Deliberately omit speculative precombat/defensive uses.

    // Deliberately narrow: inspect the next completed public invocation, or
    // unambiguous one-on-one combat with no intervening stack. No hidden facts,
    // speculative future targets, multi-block allocation or outcome search.

    fn defensive_untap_target(
        &self,
        v: &PermittedView,
        d: &Definition,
        p: &SpellProgram,
        t: &TargetSpec,
        candidates: Option<&[ObjectHandle]>,
    ) -> Option<ObjectHandle> {
        if !defensive_untap_spell(d, p) {
            return None;
        }
        let mut entries = v.stack.iter().rev();
        let mut threat = entries.next()?;
        // Target selection exposes our newly proposed spell above the threat.
        // Skip exactly that incomplete ordinary untap spell, never an unrelated
        // entry or a completed spell that may have changed the useful response.
        if !threat.cast_complete
            && threat.controller == v.viewer
            && threat.ability.is_none()
            && threat.triggered.is_none()
            && self
                .entry_program(v, threat, None)
                .is_some_and(|(top, program)| {
                    top.oracle_id == d.oracle_id && defensive_untap_spell(top, program)
                })
        {
            threat = entries.next()?;
        }
        if !threat.cast_complete
            || threat.controller == v.viewer
            || threat.ability.is_some()
            || threat.triggered.is_some()
        {
            return None;
        }
        let (source, incoming) = self.entry_program(v, threat, None)?;
        if !tapped_destroy_program(source, incoming) {
            return None;
        }
        incoming
            .instructions
            .iter()
            .filter_map(|i| {
                let (target_slot, ..) = i.target_destroy()?;
                let target_slot = &target_slot;
                let handle = threat
                    .targets
                    .get(*target_slot as usize)?
                    .current_object()?;
                let spec = incoming.targets.get(*target_slot as usize)?;
                v.objects.iter().find(|o| {
                    &o.handle == handle
                    && o.controller == v.viewer && o.tapped
                    && candidates.is_none_or(|cs| cs.contains(handle))
                    && self.object_matches(v, o, t, candidates.is_some())
                    // The incoming spell must still be a threat for its own
                    // caster. Hexproof can already protect our permanent.
                    && !o.has_keyword_ability(KeywordAbility::Shroud)
                    && (o.controller == threat.controller
                        || !o.has_keyword_ability(KeywordAbility::Hexproof))
                    // The incoming filter is relative to its own controller.
                    && (spec.things.iter()).any(|kind| {
                        query::matches_target_kind(&query::in_view(v, o), threat.controller, kind)
                            .is_yes()
                    })
                })
            })
            .max_by_key(|o| (self.value(o), &o.handle))
            .map(|o| o.handle.clone())
    }

    pub(in super::super) fn player_target(
        &self,
        v: &PermittedView,
        candidates: &[PlayerId],
        own: bool,
    ) -> Option<PlayerId> {
        candidates
            .iter()
            .copied()
            .filter(|p| (*p == v.viewer) == own)
            .min_by_key(|p| {
                (
                    v.players
                        .iter()
                        .find(|r| r.player == *p)
                        .map(|r| r.life.clone())
                        .unwrap_or_default(),
                    *p,
                )
            })
            .or_else(|| candidates.first().copied())
    }

    pub(in super::super) fn stack_target(
        &self,
        v: &PermittedView,
        t: &TargetSpec,
        candidates: Option<&[StackHandle]>,
    ) -> Option<StackHandle> {
        v.stack
            .iter()
            .filter(|s| {
                s.cast_complete
                    && s.handle
                        .as_ref()
                        .is_some_and(|h| candidates.is_none_or(|cs| cs.contains(h)))
            })
            .filter(|s| {
                (t.things.iter()).any(|kind| match &kind.place {
                    kir::Place::Stack { holds } => self.stack_entry_is(v, s, holds, &kind.is),
                    _ => false,
                })
            })
            .max_by_key(|s| {
                (
                    s.mana_value
                        .clone()
                        .or_else(|| {
                            self.entry_program(v, s, None)
                                .map(|(d, _)| d.characteristics.printed_mana_value())
                        })
                        .unwrap_or_default(),
                    s.handle.clone(),
                )
            })
            .and_then(|s| s.handle.clone())
    }

    /// Whether `s` may be what a target describes. What it targets and its
    /// source are left to the offered candidates.
    fn stack_entry_is(
        &self,
        v: &PermittedView,
        s: &mtg_core::VisibleStackEntry,
        holds: &kir::StackPlace,
        is: &kir::Pred,
    ) -> bool {
        let sort = if s.spell.is_some() {
            holds.spells
        } else {
            s.ability.is_some() && holds.activated || s.triggered.is_some() && holds.triggered
        };
        if !sort
            || (holds.chosen).is_some_and(|count| s.targets.len() != count as usize)
            || s.controller == v.viewer && !is.names_you()
        {
            return false;
        }
        let matches = |spell: Option<(&mtg_contracts::Characteristics, &Quantity)>| {
            query::matches_stack_pred(spell, s.controller, v.viewer, is, &|_| {
                Ok::<_, std::convert::Infallible>(None)
            })
            .is_ok_and(|answer| answer != Tri::No)
        };
        if s.spell.is_none() || is.is_empty() {
            return is.is_empty() || matches(None);
        }
        self.entry_program(v, s, None).is_some_and(|(d, _)| {
            // CR 611.2c: the published spell carries changes to its
            // characteristics.
            let characteristics = v
                .objects
                .iter()
                .find(|o| Some(&o.handle) == s.spell.as_ref())
                .and_then(|o| o.characteristics.as_ref())
                .map(|c| std::borrow::Cow::Owned(c.to_characteristics()))
                .unwrap_or_else(|| std::borrow::Cow::Borrowed(&d.characteristics));
            let mana_value = s
                .mana_value
                .clone()
                .unwrap_or_else(|| d.characteristics.printed_mana_value());
            matches(Some((characteristics.as_ref(), &mana_value)))
        })
    }
}
