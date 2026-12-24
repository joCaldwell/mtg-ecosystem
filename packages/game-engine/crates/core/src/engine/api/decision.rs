//! The pending decision and the validation of a proposed answer.
mod build;
mod hints;
pub(in crate::engine) use build::candidate_index;
pub(in crate::engine) use hints::most_payments;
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

use crate::engine::*;

impl RulesTxn {
    #[inline]
    pub fn decision_for(&self, viewer: PlayerId) -> Result<Option<Decision<Rules>>, String> {
        decision_for(self, viewer)
    }

    #[inline]
    pub(crate) fn pending_decision(&self) -> Result<Option<Decision<Rules>>, String> {
        pending_decision(self)
    }

    #[inline]
    pub(in crate::engine) fn frame_decision(&self) -> Result<Option<Decision<Rules>>, String> {
        frame_decision(self)
    }

    #[inline]
    pub(in crate::engine) fn commander_decision(
        &self,
        object: ObjectId,
        commander: CardId,
        destination: Zone,
        previous: Vec<(ObjectId, bool)>,
    ) -> Decision<Rules> {
        commander_decision(self, object, commander, destination, previous)
    }

    #[inline]
    pub fn check_response(
        &self,
        player: PlayerId,
        decision_id: u64,
        answer: Answer,
    ) -> Result<ValidatedResponse, String> {
        check_response(self, player, decision_id, answer)
    }
}

fn decision_for(txn: &RulesTxn, viewer: PlayerId) -> Result<Option<Decision<Rules>>, String> {
    Ok(txn
        .pending_decision()?
        .filter(|decision| decision.player == viewer))
}
fn pending_decision(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    if txn.state.rules.pending.is_some() || !txn.state.rules.pending_concessions.is_empty() {
        return Ok(None);
    }
    if matches!(txn.state.rules.frame, Frame::Priority) {
        if let Some(decision) = txn.priority_cache.get() {
            #[cfg(debug_assertions)]
            debug_assert_eq!(
                **decision,
                txn.priority_decision(txn.state.rules.priority)?,
                "priority_cache differs from fresh priority_decision"
            );
            return Ok(Some((**decision).clone()));
        }
        let decision = txn.priority_decision(txn.state.rules.priority)?;
        let _ = txn.priority_cache.set(Arc::new(decision.clone()));
        return Ok(Some(decision));
    }
    let mut decision = txn.frame_decision()?;
    if let Some(decision) = &mut decision {
        decision.cancel = txn.cancellable()?;
        decision.back = txn.backable()?;
    }
    Ok(decision)
}
fn frame_decision(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    let decision = match &txn.state.rules.frame {
        Frame::Kernel { task } => return txn.kernel_request(task),
        Frame::Setup => return txn.setup_request(),
        Frame::SettleBatch { batch } => return txn.settlement_decision(batch),
        Frame::TriggerOrder { .. } => return txn.trigger_request(),
        Frame::ResolutionChoice { .. } => return txn.actions_request(),
        Frame::Attackers
        | Frame::Blockers { .. }
        | Frame::DamageChoice { .. }
        | Frame::Discard { .. } => return txn.combat_request(),
        Frame::ChosenObjectCost { counter_source, .. } => {
            return txn.chosen_cost_request(*counter_source);
        }
        Frame::Payment {
            cast,
            order: Some(order),
        } => {
            return txn.payment_order_decision(cast, order);
        }
        Frame::LegendRule { .. } => return txn.legend_request(),
        Frame::RevealAsDrawn { .. } => return txn.reveal_as_drawn_request(),
        Frame::UntapStep { .. } => return txn.untap_step_request(),
        Frame::BattlefieldEntry { entry } => return txn.battlefield_entry_request(entry),
        Frame::LinkedReturn { group } => return txn.linked_return_request(group),
        Frame::ReplacementOrder { order } => return txn.replacement_order_request(order),
        Frame::Priority => txn.priority_decision(txn.state.rules.priority)?,
        Frame::TriggerTargets { .. } if !txn.top_has_target_domain()? => return Ok(None),
        Frame::TriggerTargets { .. } if txn.unbound_modes(txn.top()?)? => {
            return txn.mode_decision();
        }
        Frame::TriggerTargets { .. }
        | Frame::Targets { .. }
        | Frame::PlayerTargets { .. }
        | Frame::EntityTargets { .. }
        | Frame::StackTargets { .. } => txn.target_decision()?,
        Frame::Divide { .. } | Frame::TriggerDivide { .. } => txn.division_decision()?,
        Frame::ChooseModes { .. } => return txn.mode_decision(),
        Frame::AdditionalCosts { .. } => {
            let entry = txn.top()?;
            if optional_costs::open_pick(txn, entry)?.is_some() {
                return optional_costs::open_pick_decision(txn, entry);
            }
            let all = txn.optional_cost_declarations(entry)?;
            let declarations = txn.offered_optional_costs(entry)?;
            let candidates: Vec<_> = declarations
                .iter()
                .map(|(key, option)| Candidate::CastOption {
                    option: (0..)
                        .zip(&all)
                        .find_map(|(id, (own, _))| (own == key).then_some(id))
                        .unwrap_or_default(),
                    label: decision_context::option_offer(option)
                        .unwrap_or_else(|| "Cast cost".into()),
                    mana: decision_context::plain_mana(option),
                    instead: option.alternative(),
                    player: key.opponent(),
                    source: key.given().and_then(|given| given.source()),
                })
                .collect();
            let max = candidates.len() as u32;
            // The candidates of which one is chosen, and whether it has to be.
            let mut groups: Vec<(Vec<u32>, u32)> = vec![];
            let mut group = |least, belongs: &dyn Fn(&optional_costs::KeyedOption<'_>) -> bool| {
                let members = (0..).zip(&declarations).filter(|(_, row)| belongs(row));
                let members: Vec<u32> = members.map(|(i, _)| i).collect();
                if !members.is_empty() {
                    groups.push((members, least));
                }
            };
            let required = txn.required_option(entry)?;
            let needed = |key: &cast::OptionRef| required.is_some_and(|required| key.is(required));
            group(1, &|(key, _)| needed(key));
            // CR 118.8: exactly one branch of a required choice.
            group(1, &|(_, option)| option.branch());
            // CR 702.174a: one opponent.
            group(0, &|(key, _)| key.opponent().is_some() && !needed(key));
            // CR 118.9a: one alternative cost.
            if declarations.iter().filter(|(_, c)| c.alternative()).count() > 1 {
                group(0, &|(_, option)| option.alternative());
            }
            let bound = optional_costs::aura_rules(txn, entry, &declarations)?;
            if !groups.is_empty()
                || !bound.is_empty()
                || declarations.iter().any(|(_, c)| c.repeats())
            {
                // CR 702.33c: allow any number of selections of the
                // repeatable cost. Other declarations stay single-use.
                let singles = declarations
                    .iter()
                    .enumerate()
                    .filter_map(|(i, (_, c))| (!c.repeats()).then_some(i as u32))
                    .collect::<Vec<_>>();
                let mut rules = if singles.is_empty() {
                    vec![]
                } else {
                    vec![JointRule::PickedAtMost {
                        candidates: singles,
                        count: 1,
                    }]
                };
                rules.extend(bound);
                let limits = optional_costs::repeat_limits(txn, entry, &declarations)?;
                let allowed: Vec<_> = (0..max)
                    .filter(|i| !groups.iter().any(|(members, _)| members.contains(i)))
                    .collect();
                let once = allowed
                    .iter()
                    .filter(|i| !declarations[**i as usize].1.repeats())
                    .count() as u32;
                let repeatable = declarations.iter().filter(|(_, c)| c.repeats()).count();
                let unlimited = repeatable > limits.len();
                let most = limits
                    .iter()
                    .fold(0u32, |most, (_, limit)| most.saturating_add(*limit));
                rules.extend((limits.into_iter()).map(|(index, count)| {
                    let candidates = vec![index];
                    JointRule::PickedAtMost { candidates, count }
                }));
                let mut slots = Vec::new();
                for (allowed, min) in groups {
                    slots.push(Slot {
                        role: SlotRole::Choice,
                        subject: None,
                        allowed,
                        min,
                        max: 1,
                        repeat: false,
                    });
                }
                if !allowed.is_empty() {
                    slots.push(Slot {
                        role: SlotRole::Choice,
                        subject: None,
                        max: if unlimited {
                            u32::MAX
                        } else {
                            // The required cost has its own slot.
                            most.saturating_add(once)
                        },
                        allowed,
                        min: 0,
                        repeat: repeatable > 0,
                    });
                }
                txn.decision(
                    entry.controller,
                    Reason::AdditionalCosts,
                    candidates,
                    Shape::Pick { slots, rules },
                )
            } else {
                txn.pick(
                    entry.controller,
                    Reason::AdditionalCosts,
                    candidates,
                    0,
                    max,
                )
            }
        }
        Frame::HybridCost { .. } => txn.hybrid_decision()?,
        Frame::AnnounceX { .. } => txn.decision(
            txn.top()?.controller,
            Reason::AnnounceX,
            vec![],
            Shape::Number {
                min: txn.x_target_selection_minimum()?,
                // CR 107.3a, 601.2b-c: the least of the target, life and
                // cost-object bounds.
                max: [
                    txn.x_target_selection_limit()?,
                    txn.life_x_limit(txn.top()?)?,
                    txn.object_x_limit(txn.top()?)?,
                ]
                .into_iter()
                .flatten()
                .min(),
            },
        ),
        Frame::AnnounceCounterRemoval { cast } => txn.counter_removal_decision(cast)?,
        Frame::SpendMana { cast } if let Some(decision) = txn.delve_decision(cast)? => decision,
        Frame::Mana { cast } if txn.free_mana(cast)? => return Ok(None),
        Frame::Mana { cast } | Frame::SpendMana { cast } => {
            // CR 601.2g–h: the outer quote belongs to the unfinished top
            // entry. Resolution payments have a paid top, attack/face-up
            // payments have no unfinished cast, and nested mana names its source.
            let entry = txn.top()?;
            txn.payment_decision(
                entry.controller,
                Some(PaymentAnchor::Stack { stack: entry.id }),
                txn.mana_due(entry, cast)?,
                Some(txn.announcement_life_cost(entry)?),
                None,
                matches!(txn.state.rules.frame, Frame::Mana { .. }),
            )?
        }
        Frame::ManaSourceChoice {
            player,
            source,
            scope: ManaSourceScope::Mixed,
            ..
        } => {
            let candidates = txn
                .ordered_mana_choices(*player, *source)?
                .into_iter()
                .map(|ability| Candidate::ManaAbility { ability })
                .collect();
            txn.pick(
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
            let candidates = txn
                .mana_source_colors(*player, *source, *scope)?
                .into_iter()
                .map(|color| Candidate::Color { color })
                .collect();
            txn.pick(
                *player,
                Reason::ManaColor {
                    source: Some(*source),
                    amount: mana_permanents::tap_mana_amount(
                        txn,
                        *player,
                        *source,
                        Quantity::from(1),
                    )?,
                },
                candidates,
                1,
                1,
            )
        }
        Frame::ResolutionPayment { frame, payment } => {
            txn.resolution_payment_request(frame.stack_id, payment)?
        }
        Frame::SpecialAction { payment } => txn.special_action_request(payment)?,
        Frame::DeclarationPayment { payment } if txn.declaration_options_moot(payment) => {
            return Ok(None);
        }
        Frame::DeclarationPayment { payment } => txn.declaration_payment_request(payment)?,
        Frame::ManaAbility { activation } => return txn.permanent_mana_request(activation),
        Frame::ManaTrigger { mana } => return txn.mana_child_request(mana),
        Frame::CommanderReturn {
            object,
            destination,
            ..
        } => txn.commander_decision(
            *object,
            object.card,
            *destination,
            txn.previous_commander_choices(),
        ),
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
fn commander_decision(
    txn: &RulesTxn,
    object: ObjectId,
    commander: CardId,
    destination: Zone,
    previous: Vec<(ObjectId, bool)>,
) -> Decision<Rules> {
    txn.pick_flags(
        txn.state.rules.cards[&commander].owner,
        Reason::CommanderReturn {
            object: Some(object),
            designation: commander,
            destination,
            previous,
        },
        &[Flag::CommandZone, Flag::Destination],
    )
}
fn check_response(
    txn: &RulesTxn,
    player: PlayerId,
    decision_id: u64,
    answer: Answer,
) -> Result<ValidatedResponse, String> {
    if decision_id != txn.state.rules.revision {
        return Err("stale decision".into());
    }
    let decision = txn
        .decision_for(player)?
        .ok_or("stale or unauthorized decision")?;
    decision.check(&answer)?;
    Ok(ValidatedResponse {
        executor: txn.executor,
        revision: decision_id,
        state_token: txn.state_token,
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
