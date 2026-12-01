//! Layer 2: control (CR 613.1b).
//!
//! Resolved control changes keep their captured recipients and fixed live
//! player (CR 611.2c). A static "You control enchanted [type]" gives its
//! host to its source's controller in the working layer-2 state, so an
//! effect that changes the source's controller is applied first
//! (CR 613.8a); two such Auras enchanting each other are a loop and apply in
//! timestamp order (CR 613.8b). Its recipient is whatever the Aura is
//! attached to (CR 303.4m); the noun is the enchant restriction, checked by
//! the CR 303.4c/704.5m state-based action. A static that starts in layer 2
//! continues even if its source loses its abilities in layer 6 (CR 613.6).
//! Objects of departed players are absent and no grant goes to one
//! (CR 800.4a). One controller's simultaneous grants that would decide a
//! controller are refused (CR 613.7m).
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::super::ability_layers::first_layer;
use super::super::*;
use mtg_contracts::kir::{AttachmentKind, Layer, Scope};

/// One layer-2 effect.
struct ControlEff<'a> {
    /// (timestamp, static before resolved, APNAP rank, creation).
    order: (u64, u8, u8, usize),
    kind: ControlKind<'a>,
}

enum ControlKind<'a> {
    Resolved {
        targets: &'a [ObjectId],
        player: PlayerId,
    },
    Static {
        source: &'a Object,
        affects: &'a Scope,
    },
}

/// The working controller of every object on the control battlefield.
type Layer2 = BTreeMap<ObjectId, PlayerId>;

/// Each recipient with the player that gets control of it.
type Grant = Vec<(ObjectId, PlayerId)>;

impl RulesTxn {
    /// CR 800.4a: all frozen losing owners' objects are absent from the virtual
    /// battlefield even during the existing sequential physical removal wave.
    pub(in crate::engine) fn control_battlefield(&self, object: ObjectId) -> bool {
        self.current(object).is_ok_and(|o| {
            o.present_on_battlefield() && self.is_live(self.state.rules.cards[&object.card].owner)
        })
    }

    /// Derive the complete post-mutation view before changing any cached value.
    pub(crate) fn derived_controllers(&self) -> Result<BTreeMap<ObjectId, PlayerId>, String> {
        let mut state: Layer2 = self
            .state
            .rules
            .objects
            .values()
            .filter(|o| self.control_battlefield(o.id))
            .map(|o| (o.id, o.default_controller))
            .collect();
        let mut effects = vec![];
        for effect in &self.state.rules.effects {
            if let Some((targets, player)) = effect.kind.control_change()
                && self.is_live(player)
            {
                effects.push(ControlEff {
                    order: (effect.timestamp, 1, 0, effects.len()),
                    kind: ControlKind::Resolved { targets, player },
                });
            }
        }
        for (source, _, effect) in self.indexed_battlefield_statics(None) {
            let StaticEffect::Continuous {
                affects,
                changes,
                condition,
            } = effect
            else {
                continue;
            };
            if first_layer(changes) != Some(Layer::Control) || !self.control_battlefield(source.id)
            {
                continue;
            }
            // KIR admits only an unconditioned Aura's sole control change.
            if changes.len() != 1 || condition.is_some() {
                return Err("unsupported static control change".into());
            }
            let time = source
                .keyword_timestamp
                .ok_or("missing control source timestamp")?;
            effects.push(ControlEff {
                order: (time, 0, source.keyword_rank, effects.len()),
                kind: ControlKind::Static { source, affects },
            });
        }
        effects.sort_by_key(|e| e.order);
        let apply = |_: &ControlEff<'_>, grant: &Grant, state: &mut Layer2| {
            for (object, player) in grant {
                state.insert(*object, *player);
            }
            Ok(())
        };
        let ambiguous = super::apply_in_dependency_order(
            effects,
            &mut state,
            |e, s| self.control_application(e, s),
            Vec::is_empty,
            apply,
            |effects, a, b, grants, s| {
                let (x, y) = (&effects[a], &effects[b]);
                let (
                    ControlKind::Static { source: sx, .. },
                    ControlKind::Static { source: sy, .. },
                ) = (&x.kind, &y.kind)
                else {
                    return Ok(false);
                };
                if (x.order.0, x.order.2) != (y.order.0, y.order.2) || sx.id == sy.id {
                    return Ok(false);
                }
                let run = |first: usize, second: usize| -> Result<Layer2, String> {
                    let mut s = s.clone();
                    apply(&effects[first], &grants[first], &mut s)?;
                    let next = self.control_application(&effects[second], &s)?;
                    apply(&effects[second], &next, &mut s)?;
                    Ok(s)
                };
                Ok(run(a, b)? != run(b, a)?)
            },
        )?;
        if ambiguous {
            return Err("simultaneous control grants require timestamp order (CR 613.7m)".into());
        }
        Ok(state)
    }

    /// What a layer-2 effect does in `state` (CR 613.8a).
    fn control_application(
        &self,
        effect: &ControlEff<'_>,
        state: &Layer2,
    ) -> Result<Grant, String> {
        match &effect.kind {
            // CR 611.2c, 613.7b: fixed recipients and an unconditional
            // assignment.
            ControlKind::Resolved { targets, player } => Ok(targets
                .iter()
                .filter(|t| state.contains_key(t))
                .map(|t| (*t, *player))
                .collect()),
            ControlKind::Static { source, affects } => {
                let Scope::Attachment {
                    kind: AttachmentKind::Enchanted,
                    ..
                } = affects
                else {
                    return Err("unsupported static control scope".into());
                };
                let player = *state
                    .get(&source.id)
                    .ok_or("missing control source controller")?;
                let Some(host) = source
                    .attached_to
                    .and_then(AttachmentHost::object)
                    .filter(|host| state.contains_key(host))
                else {
                    return Ok(vec![]);
                };
                // CR 303.4m: "enchanted [noun]" is whatever the Aura is
                // attached to; the noun is the enchant restriction, which
                // only the CR 303.4c/704.5m state-based action checks.
                Ok(self
                    .is_live(player)
                    .then_some((host, player))
                    .into_iter()
                    .collect())
            }
        }
    }
}
