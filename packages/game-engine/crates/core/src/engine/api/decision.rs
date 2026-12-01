//! The pending decision and the validation of a proposed answer.
mod build;
pub(in crate::engine) use build::candidate_index;
#[cfg(any(test, feature = "testkit"))]
mod intent;
mod project;
mod selected;
#[cfg(not(feature = "testkit"))]
pub(in crate::engine) use selected::PendingInput;
#[cfg(feature = "testkit")]
pub use selected::PendingInput;
mod model;
pub use model::*;
#[cfg(test)]
mod tests;

use crate::engine::*;

impl RulesTxn {
    pub fn decision_for(&self, viewer: PlayerId) -> Result<Option<Decision<Rules>>, String> {
        Ok(self
            .pending_decision()?
            .filter(|decision| decision.player == viewer))
    }

    pub(crate) fn pending_decision(&self) -> Result<Option<Decision<Rules>>, String> {
        if self.state.rules.pending.is_some() || !self.state.rules.pending_concessions.is_empty() {
            return Ok(None);
        }
        if matches!(self.state.rules.frame, Frame::Priority) {
            if let Some(decision) = self.priority_cache.get() {
                return Ok(Some(decision.clone()));
            }
            let decision = self.priority_decision(self.state.rules.priority)?;
            let _ = self.priority_cache.set(decision.clone());
            return Ok(Some(decision));
        }
        self.frame_decision()
    }

    pub(in crate::engine) fn frame_decision(&self) -> Result<Option<Decision<Rules>>, String> {
        let decision = match &self.state.rules.frame {
            Frame::Kernel { task } => return self.kernel_request(task),
            Frame::Setup => return self.setup_request(),
            Frame::SettleBatch { batch } => return self.settlement_decision(batch),
            Frame::TriggerOrder { .. } => return self.trigger_request(),
            Frame::ResolutionChoice { .. } => return self.actions_request(),
            Frame::Attackers
            | Frame::Blockers { .. }
            | Frame::DamageChoice { .. }
            | Frame::Discard { .. } => return self.combat_request(),
            Frame::SacrificeCost { .. } => {
                return self.sacrifice_request();
            }
            Frame::ChosenObjectCost { selected, .. } => return self.chosen_cost_request(selected),
            Frame::Payment {
                cast,
                activation: Some(order),
            } => {
                return self.activation_order_decision(cast, order);
            }
            Frame::LegendRule { .. } => return self.legend_request(),
            Frame::BattlefieldEntry { entry } => return self.battlefield_entry_request(entry),
            Frame::LinkedReturn { group } => return self.linked_return_request(group),
            Frame::ReplacementOrder { order } => return self.replacement_order_request(order),
            Frame::Priority => self.priority_decision(self.state.rules.priority)?,
            Frame::TriggerTargets { .. } if !self.top_has_target_domain()? => return Ok(None),
            Frame::TriggerTargets { .. } if self.unbound_modes(self.top()?)? => {
                return self.mode_decision();
            }
            Frame::TriggerTargets { .. }
            | Frame::Targets { .. }
            | Frame::PlayerTargets { .. }
            | Frame::EntityTargets { .. }
            | Frame::StackTargets { .. } => self.target_decision()?,
            Frame::ChooseModes { .. } => return self.mode_decision(),
            Frame::AdditionalCosts { .. } => {
                let entry = self.top()?;
                let declarations = self.optional_cost_declarations(entry)?;
                let candidates: Vec<_> = declarations
                    .iter()
                    .map(|c| Candidate::AdditionalCost {
                        id: c.identity.clone(),
                        mana: c.mana.clone(),
                    })
                    .collect();
                let max = candidates.len() as u32;
                let required = self.required_alternative_cost(entry)?.and_then(|id| {
                    declarations
                        .iter()
                        .position(|cost| cost.identity == id)
                        .map(|i| i as u32)
                });
                if required.is_some() || declarations.iter().any(|c| c.repeatable) {
                    // CR 702.33c: allow any number of selections of the
                    // repeatable cost. Other declarations stay single-use.
                    let singles = declarations
                        .iter()
                        .enumerate()
                        .filter_map(|(i, c)| (!c.repeatable).then_some(i as u32))
                        .collect::<Vec<_>>();
                    let rules = if singles.is_empty() {
                        vec![]
                    } else {
                        vec![JointRule::PickedAtMost {
                            candidates: singles,
                            count: 1,
                        }]
                    };
                    let allowed: Vec<_> = (0..max).filter(|i| Some(*i) != required).collect();
                    let repeat = declarations.iter().any(|c| c.repeatable);
                    let mut slots = Vec::new();
                    if let Some(index) = required {
                        slots.push(Slot {
                            role: SlotRole::Choice,
                            subject: None,
                            allowed: vec![index],
                            min: 1,
                            max: 1,
                            repeat: false,
                        });
                    }
                    if !allowed.is_empty() {
                        slots.push(Slot {
                            role: SlotRole::Choice,
                            subject: None,
                            max: if repeat {
                                u32::MAX
                            } else {
                                allowed.len() as u32
                            },
                            allowed,
                            min: 0,
                            repeat,
                        });
                    }
                    self.decision(
                        entry.controller,
                        Reason::AdditionalCosts,
                        candidates,
                        Shape::Pick { slots, rules },
                    )
                } else {
                    self.pick(
                        entry.controller,
                        Reason::AdditionalCosts,
                        candidates,
                        0,
                        max,
                    )
                }
            }
            Frame::HybridCost { .. } => self.hybrid_decision()?,
            Frame::AnnounceX { .. } => self.decision(
                self.top()?.controller,
                Reason::AnnounceX,
                vec![],
                Shape::Number {
                    min: self.x_target_selection_minimum()?,
                    max: self.x_target_selection_limit()?,
                },
            ),
            Frame::SpendMana { cast } if let Some(decision) = self.delve_decision(cast)? => {
                decision
            }
            Frame::SpendMana { cast }
                if let Some(decision) = self.tap_payment_decision(cast)? =>
            {
                decision
            }
            Frame::Mana { cast } | Frame::SpendMana { cast } => {
                let entry = self.top()?;
                self.payment_decision(
                    entry.controller,
                    self.mana_due(entry, cast)?,
                    None,
                    matches!(self.state.rules.frame, Frame::Mana { .. }),
                    self.announced_mana_use(entry)?,
                )?
            }
            Frame::ManaSourceChoice {
                player,
                source,
                scope: ManaSourceScope::Mixed,
                ..
            } => {
                let candidates = self
                    .mixed_mana_choices(*player, *source)?
                    .into_iter()
                    .map(|ability| Candidate::ManaAbility { ability })
                    .collect();
                self.pick(
                    *player,
                    Reason::ManaAbility { source: *source },
                    candidates,
                    1,
                    1,
                )
            }
            Frame::ManaSourceChoice {
                player,
                source,
                scope,
                ..
            } => {
                let candidates = self
                    .mana_source_colors(*player, *source, *scope)?
                    .into_iter()
                    .map(|color| Candidate::Color { color })
                    .collect();
                self.pick(
                    *player,
                    Reason::ManaColor {
                        source: Some(*source),
                    },
                    candidates,
                    1,
                    1,
                )
            }
            Frame::ResolutionPayment { payment, .. } => self.resolution_payment_request(payment)?,
            Frame::TurnFaceUp { payment } => self.face_up_request(payment)?,
            Frame::AttackPayment { payment } => self.attack_payment_request(payment)?,
            Frame::ManaAbility { activation } => return self.permanent_mana_request(activation),
            Frame::CommanderReturn {
                object,
                destination,
                ..
            } => self.commander_decision(*object, *destination, self.previous_commander_choices()),
            Frame::Damage
            | Frame::CleanupClear
            | Frame::Stabilize { .. }
            | Frame::Draw
            | Frame::TurnDraw { .. }
            | Frame::Transition
            | Frame::EnterStep
            | Frame::Payment { .. }
            | Frame::CounterPlacement { .. }
            | Frame::Resolve { .. }
            | Frame::Fault { .. }
            | Frame::Finished { .. } => return Ok(None),
        };
        Ok(Some(decision))
    }

    pub(in crate::engine) fn commander_decision(
        &self,
        object: ObjectId,
        destination: Zone,
        previous: Vec<(ObjectId, bool)>,
    ) -> Decision<Rules> {
        self.pick_flags(
            self.state.rules.cards[&object.card].owner,
            Reason::CommanderReturn {
                object: Some(object),
                designation: object.card,
                destination,
                previous,
            },
            &[Flag::CommandZone, Flag::Destination],
        )
    }

    pub fn check_response(
        &self,
        player: PlayerId,
        decision_id: u64,
        answer: Answer,
    ) -> Result<ValidatedResponse, String> {
        if decision_id != self.state.rules.revision {
            return Err("stale decision".into());
        }
        let decision = self
            .decision_for(player)?
            .ok_or("stale or unauthorized decision")?;
        decision.shape.check(&answer)?;
        Ok(ValidatedResponse {
            executor: self.executor.clone(),
            revision: decision_id,
            state_token: self.state_token.clone(),
            input: PendingInput {
                input: AcceptedInput {
                    decision_id,
                    player,
                    answer,
                },
                decision,
            },
        })
    }
}
