//! Strategy over public IR and permitted observations. These are deliberately
//! coarse value estimates; only core decides legality and executes rules.
//!
//! - `activation`: activated ability selection and optional resolution-effect choices.
//! - `casting`: casting, X-choice, mana planning, face-up/face-down, and land-entry heuristics.
//! - `free`: what a resolving choice gives and costs the seat that makes it.
//! - `scoring`: combat and stack damage estimates, board-wipe scoring, sacrifice ranking, and damage targets.
//! - `targets`: target legality, value ranking, defensive untap, stack targeting, and target-count pricing.

mod activation;
mod casting;
mod free;
mod scoring;
mod targets;

use super::*;
use crate::announced::{ability_program, spell_program};
use mtg_contracts::{
    CardFace, Definition, FaceLayout, Instruction as I, KeywordAbility, KeywordList, SpellProgram,
    SpellResolution, SpellTiming, TargetRoute, Things, announced_x, kernel,
    kir::{self, SetExpr},
    target_object, target_player,
};
use mtg_core::{
    ActivatedAbilityIdentity, PermittedView, VisibleObject, VisibleStackEntry,
    VisibleTriggerAbility, query,
};
use scoring::{damage_hits, scored_wipe};

fn announced_x(instruction: &I) -> bool {
    damage_hits(instruction)
        .iter()
        .any(|hit| matches!(hit.amount, announced_x!()))
        || matches!(
            instruction.verb(),
            kernel!(Draw {
                player: kir::PlayerExpr::Is { .. },
                amount: announced_x!()
            }) | kernel!(Mill {
                player: target_player!(),
                amount: announced_x!()
            }) | kernel!(GainLife {
                amount: mtg_contracts::announced_x!(),
                ..
            }) | kernel!(LoseLife {
                amount: mtg_contracts::announced_x!(),
                ..
            })
        )
}

fn reactive_program(p: &SpellProgram) -> bool {
    p.instructions.iter().any(|i| {
        matches!(scored_wipe(i), Some(SetExpr::Matching {
            zone: kir::ZoneExpr::Battlefield,
            filter,
        }) if matches!(filter.0.as_slice(), [
            kir::Atom::Type { kind: CardKind::Creature },
            kir::Atom::Attacking { defender: None },
        ]))
    })
}

/// A program worth holding for a reactive window, or the card's own spell
/// when casting it takes more than mana.
fn reactive_spell(d: &Definition, p: &SpellProgram) -> bool {
    has_required_cost(d) && d.spell.as_ref() == Some(p) || reactive_program(p)
}

/// CR 601.2h: what the card's own spell sacrifices; an activated program's
/// cost is its ability's.
fn spell_sacrifice<'a>(d: &'a Definition, p: &SpellProgram) -> Option<&'a Things> {
    d.printed_sacrifice()
        .filter(|_| d.spell.as_ref() == Some(p))
}

fn has_required_cost(d: &Definition) -> bool {
    d.cast_options
        .iter()
        .any(|option| option.required() || option.choice())
}

fn tapped_destroy_program(d: &Definition, p: &SpellProgram) -> bool {
    matches!(
        d.characteristics.kind,
        CardKind::Instant | CardKind::Sorcery
    ) && d.spell.as_ref() == Some(p)
        && p.resolution == SpellResolution::Instructions
        && !has_required_cost(d)
        && !p.targets.is_empty()
        && p.targets.iter().all(|t| {
            t.permanent()
                .is_some_and(|is| is.0.contains(&kir::Atom::Tapped))
        })
        && !p.instructions.is_empty()
        && p.instructions.iter().all(|i| {
            matches!(i.verb(), kernel!(Destroy { what: target_object!(target_slot), regeneration_forbidden: _ })
                if p.targets.iter().any(|t| t.slot == *target_slot))
        })
}

fn tapped_destroy_spell(d: &Definition, p: &SpellProgram) -> bool {
    d.characteristics.kind == CardKind::Instant
        && p.timing == SpellTiming::Instant
        && tapped_destroy_program(d, p)
}

fn defensive_untap_spell(d: &Definition, p: &SpellProgram) -> bool {
    d.characteristics.kind == CardKind::Instant
        && d.spell.as_ref() == Some(p)
        && p.timing == SpellTiming::Instant
        && p.resolution == SpellResolution::Instructions
        && !has_required_cost(d)
        && matches!(
            p.instructions.as_slice(),
            [i] if matches!(i.verb(), kernel!(Untap { what: target_object!(0) }))
        )
        && p.targets.len() == 1
        && p.targets[0].permanent().is_some_and(kir::Pred::is_empty)
}

// Match the complete strict public IR contract, without card/profile identity.
fn tap_source_creature_untap(d: &Definition, p: &SpellProgram) -> bool {
    use mtg_contracts::{Chooser, EvaluationStage, FunctioningZone};
    d.characteristics.kind == CardKind::Creature
        && p.timing == SpellTiming::Instant
        && p.functioning_zone == FunctioningZone::Stack
        && p.resolution == SpellResolution::Instructions
        && matches!(
            p.instructions.as_slice(),
            [i] if matches!(i.verb(), kernel!(Untap { what: target_object!(0) }))
        )
        && matches!(p.targets.as_slice(), [t] if t.slot == 0
            && !t.selection_id.is_empty() && t.chooser == Chooser::Controller
            && t.stage == EvaluationStage::Announcement
            && t.permanent() == Some(&kir::Pred::creatures()))
        && d.activated.iter().any(|a| {
            a.program == *p
                && a.functioning_zone == FunctioningZone::Battlefield
                && a.cost().terms.as_slice() == [mtg_contracts::CostTerm::Tap]
        })
}

// Recognize only a complete ordinary pure creature keyword spell. Additional
// benefits, modal/activated programs and other grants retain their own policy.

// A distinct complete compound contract: the pump must not disappear into the
// pure keyword recognizer. CR 608.2c, 611.2a, 613.4c and 702.12:
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

fn contains_untap(p: &SpellProgram) -> bool {
    p.instructions.iter().any(|i| {
        matches!(
            i.verb(),
            kernel!(Untap {
                what: target_object!()
            })
        )
    })
}

fn in_viewers_hand(view: &PermittedView, object: &VisibleObject) -> bool {
    object.zone == (Zone::Hand { owner: view.viewer })
}

/// CR 712.6c-e: the face of `o`, a card printed as `d`, that is up.
fn face_up<'a>(o: &VisibleObject, d: &'a Definition) -> &'a Definition {
    let up = o.faces.as_ref().and_then(|faces| faces.active_face);
    up.and_then(|face| d.face(face.into())).unwrap_or(d)
}

impl Strategy<'_> {
    pub(super) fn reserve_reactive_tap(&self, o: &VisibleObject) -> bool {
        self.def(o.values_oracle_id()).is_ok_and(|d| {
            d.activated.iter().any(|a| {
                a.cost().terms.taps_source()
                    && a.cost().terms.things().is_none()
                    && !a.cost().tap_life_sacrifice()
                    && a.program.timing == SpellTiming::Instant
                    && reactive_program(&a.program)
            })
        })
    }

    fn entry_program<'a>(
        &'a self,
        v: &'a PermittedView,
        s: &VisibleStackEntry,
        announced_grantor: Option<&str>,
    ) -> Option<(&'a Definition, &'a SpellProgram)> {
        let visible = |handle: &ObjectHandle| v.objects.iter().find(|o| &o.handle == handle);
        let face = |o: &VisibleObject| {
            let d = self.def(o.values_oracle_id()).ok()?;
            match &o.faces {
                Some(faces) => d.face(faces.active_face?.into()),
                None => Some(d),
            }
        };
        // The face an ability of card `id` is printed on: the one its source
        // has up, else the front.
        let source_face = |id: &str, source: Option<&ObjectHandle>| {
            let d = self.def(id).ok()?;
            let source = source.and_then(visible);
            let source = source.filter(|o| o.values_oracle_id() == id);
            Some(source.map_or(d, |o| face_up(o, d)))
        };
        let (d, p) = if let Some(t) = &s.triggered {
            match &t.ability {
                VisibleTriggerAbility::Intrinsic { index } => {
                    let source = t.source.as_ref().and_then(|s| s.current.as_ref());
                    let d = source_face(t.oracle_id.as_deref()?, source)?;
                    let a = d.triggered.get(*index as usize)?;
                    (d, ability_program(s, &a.program, a.modal.as_ref())?)
                }
                VisibleTriggerAbility::Granted { grant, installer } => {
                    // CR 113.7: the recipient is the ability's source, even
                    // when we need the grantor to recover its program.
                    let recipient = t.source.as_ref().and_then(|s| visible(s.current.as_ref()?));
                    let source = recipient
                        .and_then(face)
                        .or_else(|| self.def(t.oracle_id.as_deref()?).ok());
                    // CR 611.2c: the published grant carries the exact program
                    // even if a resolving spell has since left the stack.
                    let live =
                        recipient.and_then(|o| o.granted_abilities.iter().find(|a| a.id == *grant));
                    if let Some(mtg_core::query::GrantedRef::Triggered(a)) =
                        live.and_then(|g| super::mana_policy::granted_ability(self.catalog, g))
                        && let Some(d) = source
                    {
                        let program = ability_program(s, &a.program, a.modal.as_ref())?;
                        return Some((d, program));
                    }
                    // CR 113.7a: the grant can outlive either object. A departed
                    // grantor's Oracle ID alone does not identify a face. Use
                    // the indexed grant only if its program is unambiguous.
                    let lookup = |d: &'a Definition| {
                        mtg_core::granted_triggered(d, grant.clone())
                            .ok()
                            .and_then(|a| ability_program(s, &a.program, a.modal.as_ref()))
                            .map(|program| (d, program))
                    };
                    let (grantor, program) = match grant
                        .grantor()
                        .or(installer.as_ref())
                        .and_then(visible)
                        .and_then(face)
                    {
                        Some(d) => lookup(d)?,
                        None => {
                            let root = self.def(announced_grantor?).ok()?;
                            let mut matches = std::iter::once(root)
                                .chain(root.back_face.as_deref())
                                .filter_map(lookup);
                            let first = matches.next()?;
                            if matches.any(|(_, program)| program != first.1) {
                                return None;
                            }
                            first
                        }
                    };
                    // A token recipient need not have a catalog identity.
                    (source.unwrap_or(grantor), program)
                }
                // An emblem's public label does not identify a card program.
                VisibleTriggerAbility::Gained { .. }
                | VisibleTriggerAbility::Room { .. }
                | VisibleTriggerAbility::Emblem { .. }
                | VisibleTriggerAbility::Followup { .. }
                | VisibleTriggerAbility::Rule { .. } => return None,
            }
        } else if let Some(a) = &s.ability {
            let d = source_face(&a.oracle_id, a.source.current.as_ref())?;
            let ActivatedAbilityIdentity::Printed { index } = a.ability else {
                return None;
            };
            let a = d.activated.get(index as usize)?;
            (d, ability_program(s, &a.program, a.modal.as_ref())?)
        } else {
            let d = face(visible(s.spell.as_ref()?)?)?;
            (d, spell_program(s, d)?)
        };
        Some((d, p))
    }

    /// CR 603.3d: only the top entry owns this target decision's source.
    pub(super) fn target_program<'a>(
        &'a self,
        observation: &'a Observation,
    ) -> Option<(&'a Definition, &'a SpellProgram)> {
        let v = &observation.view;
        let grantor = observation
            .decision_context
            .as_ref()
            .and_then(|context| context.source.as_ref())
            .filter(|source| source.kind == mtg_core::DecisionSourceKind::Triggered)
            .map(|source| source.oracle_id.as_str());
        self.entry_program(v, v.stack.last()?, grantor)
    }

    pub(super) fn top_program<'a>(
        &'a self,
        v: &'a PermittedView,
    ) -> Option<(&'a Definition, &'a SpellProgram)> {
        self.entry_program(v, v.stack.last()?, None)
    }

    fn program_ready(&self, v: &PermittedView, d: &Definition, p: &SpellProgram) -> bool {
        self.program_ready_with_x(v, d, p, None)
    }

    /// `x` is an activation's planned X; a spell's X is chosen from its own
    /// cast quote.
    fn program_ready_with_x(
        &self,
        v: &PermittedView,
        d: &Definition,
        p: &SpellProgram,
        x: Option<&Quantity>,
    ) -> bool {
        if p.instructions.iter().any(|i| {
            matches!(
                i.verb(),
                kernel!(Untap {
                    what: target_object!()
                })
            )
        }) && !defensive_untap_spell(d, p)
            && !tap_source_creature_untap(d, p)
        {
            return false;
        }
        // CR 107.3a: an X of sacrifices may be 0.
        if let Some(cost) = spell_sacrifice(d, p)
            && !cost.announces_x()
            && !self
                .sacrifice_objects(v, cost, None)
                .iter()
                .any(|o| self.sacrifice_worthwhile(v, p, o))
        {
            return false;
        }
        let score_x = if let Some(x) = x {
            x.clone()
        } else if p.instructions.iter().any(announced_x) {
            let Some(x) = self.choose_x(v, d, p, None, None, None) else {
                return false;
            };
            x
        } else {
            Quantity::zero()
        };
        if self
            .wipe_score(v, p, &score_x)
            .is_some_and(|score| score <= Quantity::zero())
        {
            return false;
        }
        p.targets.iter().all(|t| match t.route() {
            Some(TargetRoute::Stack) => self.stack_target(v, t, None).is_some(),
            Some(TargetRoute::StackOrBattlefield) => {
                self.stack_target(v, t, None).is_some()
                    || self.object_target(v, d, p, t, None).is_some()
            }
            Some(TargetRoute::Player | TargetRoute::Entity) => {
                v.live_turn_order.iter().any(|p| *p != v.viewer)
            }
            // CR 602.2b: object_matches defers the graveyard mana value
            // comparison. Apply it for each X the activation can fund.
            _ if let (Some(x), Some(cmp)) = (x, t.announced_x_mana_value()) => {
                let bound = kir::Atom::ManaValue {
                    cmp,
                    value: kir::Amount::fixed(x.clone()),
                };
                self.desirable_objects(v, d, p, t, None).any(|o| {
                    query::matches_atom(&query::in_view(v, o), v.viewer.into(), &bound).is_yes()
                })
            }
            _ => self.object_target(v, d, p, t, None).is_some(),
        })
    }

    pub(super) fn definition_ready(&self, v: &PermittedView, d: &Definition) -> bool {
        // The worth of a whole hand or board given up isn't weighed here.
        !d.required_objects().any(kir::Things::takes_all)
            && d.spell.as_ref().is_none_or(|p| self.program_ready(v, d, p))
    }

    fn reactive_ready(&self, v: &PermittedView, d: &Definition, p: &SpellProgram) -> bool {
        // Only the ordinary spell is recognized here. An activated program
        // does not acquire this policy.
        self.program_ready(v, d, p)
            && (reactive_spell(d, p) || tapped_destroy_spell(d, p) || defensive_untap_spell(d, p))
    }

    /// Crew only from engine-offered actions. Wait until the attacking
    /// turn's beginning of combat to avoid tapping creatures prematurely.
    fn beginning_combat_crew(&self, v: &PermittedView) -> Option<Action<Viewer>> {
        if v.active != Some(v.viewer)
            || v.turn.step != TurnStep::BeginningCombat
            || !v.stack.is_empty()
        {
            return None;
        }
        let offered = self.memory.offered_activations.as_ref()?;
        offered
            .iter()
            .find(|action| {
                let Action::ActivateAbility {
                    object,
                    ability: ActivatedAbilityIdentity::Printed { index: ability },
                } = action
                else {
                    return false;
                };
                let mut own = v.objects.iter().filter(|o| o.merged.is_empty());
                let Some(vehicle) = own.find(|o| o.handle == *object) else {
                    return false;
                };
                if (!vehicle.attack_ready && !vehicle.has_keyword_ability(KeywordAbility::Haste))
                    || vehicle.tapped
                    || vehicle.phased_out
                    || vehicle
                        .characteristics
                        .as_ref()
                        .is_none_or(|c| c.has_type(CardKind::Creature))
                {
                    return false;
                }
                let active_face: CardFace = vehicle
                    .faces
                    .as_ref()
                    .and_then(|faces| faces.active_face)
                    .unwrap_or_default()
                    .into();
                self.def(vehicle.values_oracle_id())
                    .ok()
                    .and_then(|d| d.face(active_face))
                    .is_some_and(|d| {
                        d.activated
                            .get(*ability as usize)
                            .and_then(|a| a.cost().terms.things())
                            .is_some_and(|cost| cost.together.is_some())
                    })
            })
            .cloned()
    }

    /// Instant-speed reactive or sacrifice activations outside our empty main phase.
    fn reactive_activation(&mut self, v: &PermittedView) -> Option<Action<Viewer>> {
        for o in v
            .objects
            .iter()
            .filter(|o| o.zone == Zone::Battlefield && o.controller == v.viewer)
        {
            // Tokens in the current public contract have no catalog abilities.
            let Ok(d) = self.def(o.values_oracle_id()) else {
                continue;
            };
            for (ability, a) in d.activated.iter().enumerate() {
                if a.program.timing == SpellTiming::Instant
                    && (self.reactive_ready(v, d, &a.program)
                        || a.cost().terms.source_act(mtg_contracts::Act::Sacrifice)
                        || a.cost()
                            .terms
                            .things()
                            .is_some_and(|cost| cost.act == mtg_contracts::Act::Sacrifice))
                    && let Some(r) = self.activation(v, o, d, ability)
                {
                    return Some(r);
                }
            }
        }
        None
    }

    /// CR 614.12: play a land that enters untapped under this policy
    /// before one that enters tapped, keeping hand order otherwise.
    fn main_phase_land(&self, observation: &Observation) -> Option<Action<Viewer>> {
        let v = &observation.view;
        // CR 101.2: a rule can forbid a land play that the count allows.
        let offered = |object: &ObjectHandle| {
            let candidates = observation.decision.iter().flat_map(|d| &d.candidates);
            candidates.into_iter().any(|candidate| {
                matches!(candidate, Candidate::Action { action: Action::PlayLand { object: land, .. } } if land == object)
            })
        };
        let land_allowance = v
            .effects
            .iter()
            .fold(Quantity::from(1), |mut allowance, effect| {
                if let (Some(count), mtg_core::VisibleDuration::EndOfTurn { turn }) =
                    (&effect.additional_land_plays, &effect.duration)
                    && effect.origin.controller == v.viewer
                    && *turn == v.turn.number
                {
                    allowance.add(count);
                }
                allowance
            });
        if Quantity::from(i64::from(v.turn.lands_played)) < land_allowance
            && let Some(o) = v
                .objects
                .iter()
                .filter(|o| {
                    in_viewers_hand(v, o)
                        && offered(&o.handle)
                        && self
                            .def(o.values_oracle_id())
                            .is_ok_and(|d| d.characteristics.kind == CardKind::Land)
                })
                .min_by_key(|o| self.land_enters_tapped(v, o))
        {
            return Some(Action::PlayLand {
                under: None,
                object: o.handle.clone(),
            });
        }
        None
    }

    /// Develop mana and death/sacrifice engines before repeatedly sinking
    /// mana into commander tax. This uses IR features, never deck membership.
    fn main_phase_spell(
        &mut self,
        observation: &Observation,
        game: Option<&mtg_core::Game>,
    ) -> Result<Option<Action<Viewer>>, String> {
        let v = &observation.view;
        let engine_card = |d: &Definition| {
            !d.mana_abilities.is_empty()
                || d.triggered.iter().any(|t| {
                    // A creature dying, other than the host of an Aura
                    // or Equipment.
                    (t.condition.event().and_then(kir::EventPattern::happening)).is_some_and(
                        |one| {
                            one.act == kir::EventAct::Dies
                                && one.together.is_none()
                                && !one.thing().is_ref(kir::Ref::AttachedTo)
                        },
                    )
                })
        };
        for stage in 0..5 {
            for o in &v.objects {
                let command = o.zone == (Zone::Command { owner: v.viewer });
                let graveyard = o.zone == (Zone::Graveyard { owner: v.viewer });
                if !command && !graveyard && !in_viewers_hand(v, o) {
                    continue;
                }
                let d = self.def(o.values_oracle_id())?;
                let transformed_cast = graveyard && d.transformed_cast().is_some();
                let Some(p) = &d.spell else { continue };
                let taxed = command
                    && v.commanders.iter().any(|c| {
                        c.oracle_id == o.oracle_id
                            && c.history
                                .command_casts
                                .get(&v.viewer)
                                .is_some_and(|n| *n > Quantity::zero())
                    });
                let rank = if graveyard {
                    4
                } else if !command && engine_card(d) {
                    0
                } else if command && !taxed {
                    1
                } else if !command && p.resolution == SpellResolution::Permanent {
                    2
                } else if command {
                    3
                } else {
                    4
                };
                if rank != stage {
                    continue;
                }
                if d.layout == FaceLayout::Split || transformed_cast {
                    // CR 702.146a, 709.3a: price the chosen face only if the
                    // engine offers this exact cast; both halves fused first
                    // (CR 702.102a).
                    let fused = d.fused.is_some().then_some(CardFace::Fused);
                    for face in fused.into_iter().chain(d.faces()) {
                        let action = Action::cast(o.handle.clone(), face);
                        if Self::offered(observation, &action)
                            && let Some(half) = d.face(face)
                            && let Some(action) = self.cast_face(v, o, half, face, game)
                        {
                            return Ok(Some(action));
                        }
                    }
                } else if let Some(action) = self.cast(v, o, d, game) {
                    return Ok(Some(action));
                }
                if graveyard
                    && let Some(game) = game
                    && let Some(action) = self.granted_cast(observation, o, game)
                {
                    return Ok(Some(action));
                }
            }
        }
        Ok(None)
    }

    pub(super) fn priority_with_game(
        &mut self,
        observation: &Observation,
        game: Option<&mtg_core::Game>,
    ) -> Result<Action<Viewer>, String> {
        let v = &observation.view;
        if self.policy == Policy::DrawOnly {
            return Ok(Action::Pass);
        }
        self.memory.payment.next_priority(v);
        self.memory.offered_activations = observation.decision.as_ref().map(|d| {
            d.candidates
                .iter()
                .filter_map(|c| match c {
                    Candidate::Action {
                        action: action @ Action::ActivateAbility { .. },
                    } => Some(action.clone()),
                    _ => None,
                })
                .collect()
        });
        self.memory.mana_plan.clear();
        self.memory.mana_ability = None;
        self.memory.mana_color = None;
        self.memory.mana_bundle = None;
        self.memory.hybrid_choices.clear();
        self.memory.selected_cast_cost = None;
        self.memory.planned_x = None;
        if let Some(action) = self.beginning_combat_crew(v) {
            return Ok(action);
        }
        if let Some(r) = self.reactive_spells_with_game(v, game)? {
            return Ok(r);
        }
        // CR 702.8: develop flash permanents in an opponent's end step.
        // Core retains all timing, target and payment authority.
        if v.active != Some(v.viewer) && v.turn.step == TurnStep::End && v.stack.is_empty() {
            for o in v.objects.iter().filter(|o| in_viewers_hand(v, o)) {
                let d = self.def(o.values_oracle_id())?;
                if d.keywords.has(KeywordAbility::Flash)
                    && let Some(r) = self.cast(v, o, d, game)
                {
                    return Ok(r);
                }
            }
        }
        if v.active != Some(v.viewer)
            || !v.stack.is_empty()
            || !matches!(
                v.turn.step,
                TurnStep::PrecombatMain | TurnStep::PostcombatMain
            )
        {
            return Ok(self.reactive_activation(v).unwrap_or(Action::Pass));
        }
        if let Some(action) = self.main_phase_land(observation) {
            return Ok(action);
        }
        if let Some(r) = self.turn_face_up(observation) {
            return Ok(r);
        }
        if let Some(action) = self.main_phase_spell(observation, game)? {
            return Ok(action);
        }
        if let Some(r) = self.cast_face_down(observation, game) {
            return Ok(r);
        }
        for o in v.objects.iter().filter(|o| {
            (o.zone == Zone::Battlefield && o.controller == v.viewer)
                || o.zone == (Zone::Hand { owner: v.viewer })
        }) {
            let Ok(d) = self.def(o.values_oracle_id()) else {
                continue;
            };
            let d = face_up(o, d);
            for ability in 0..d.activated.len() {
                if let Some(r) = self.activation(v, o, d, ability) {
                    return Ok(r);
                }
            }
        }
        Ok(Action::Pass)
    }

    pub(super) fn library_count(&self, v: &PermittedView) -> usize {
        v.players
            .iter()
            .find(|p| p.player == v.viewer)
            .map_or(0, |p| p.library_count as usize)
    }
}
