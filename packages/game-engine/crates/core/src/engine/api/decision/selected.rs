//! An accepted index is interpreted in the decision that issued it. The
//! journal keeps only the answer. The pending rule step also retains its
//! candidate table so a queued player departure cannot silently retarget it.
use super::*;
use crate::engine::*;
use crate::mana_permanents::ManaStage;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingInput {
    pub input: AcceptedInput,
    pub decision: Decision<Rules>,
}
impl std::ops::Deref for PendingInput {
    type Target = AcceptedInput;
    fn deref(&self) -> &Self::Target {
        &self.input
    }
}

impl PendingInput {
    pub(in crate::engine) fn rows(&self) -> Result<Vec<&Candidate<Rules>>, String> {
        match &self.answer {
            Answer::Pick { picks } => picks
                .iter()
                .flatten()
                .map(|i| self.decision.candidate(*i))
                .collect(),
            Answer::Order { order } => order.iter().map(|i| self.decision.candidate(*i)).collect(),
            _ => Err("expected a candidate selection".into()),
        }
    }
    pub(in crate::engine) fn one(&self) -> Result<&Candidate<Rules>, String> {
        let Answer::Pick { picks } = &self.answer else {
            return Err("expected a pick".into());
        };
        let [slot] = picks.as_slice() else {
            return Err("expected one slot".into());
        };
        let [index] = slot.as_slice() else {
            return Err("expected one candidate".into());
        };
        self.decision.candidate(*index)
    }
    pub(in crate::engine) fn flag(&self, yes: Flag) -> Result<bool, String> {
        let Candidate::Flag { flag } = self.one()? else {
            return Err("expected a flag".into());
        };
        Ok(*flag == yes)
    }
    pub(in crate::engine) fn objects(&self) -> Result<Vec<ObjectId>, String> {
        self.rows()?
            .into_iter()
            .map(|c| match c {
                Candidate::Object { object } => Ok(*object),
                _ => Err("expected an object".into()),
            })
            .collect()
    }
    /// The objects picked for each slot.
    pub(in crate::engine) fn objects_by_slot(&self) -> Result<Vec<Vec<ObjectId>>, String> {
        let Answer::Pick { picks } = &self.answer else {
            return Err("expected a pick".into());
        };
        let object = |i: &u32| match self.decision.candidate(*i)? {
            Candidate::Object { object } => Ok(*object),
            _ => Err("expected an object".into()),
        };
        (picks.iter())
            .map(|slot| slot.iter().map(object).collect())
            .collect()
    }
    /// CR 601.2c: the player each picked target was picked for, in pick
    /// order; empty when no target slot names a player.
    pub(in crate::engine) fn pick_players(&self) -> Result<Vec<PlayerId>, String> {
        let (Answer::Pick { picks }, Shape::Pick { slots, .. }) =
            (&self.answer, &self.decision.shape)
        else {
            return Ok(vec![]);
        };
        let mut players = vec![];
        for (slot, picked) in slots.iter().zip(picks) {
            let (SlotRole::Target { .. }, Some(subject)) = (slot.role, slot.subject) else {
                continue;
            };
            let Candidate::Player { player } = self.decision.candidate(subject)? else {
                return Err("target pick subject is not a player".into());
            };
            players.extend(picked.iter().map(|_| *player));
        }
        Ok(players)
    }
    pub(in crate::engine) fn object(&self) -> Result<ObjectId, String> {
        let Candidate::Object { object } = self.one()? else {
            return Err("expected an object".into());
        };
        Ok(*object)
    }
    /// CR 105.4: the colors picked, in the order picked.
    pub(in crate::engine) fn colors(&self) -> Result<Vec<mtg_contracts::Color>, String> {
        self.rows()?
            .into_iter()
            .map(|c| match c {
                Candidate::Color { color } => Ok(*color),
                _ => Err("expected a color".into()),
            })
            .collect()
    }
    pub(in crate::engine) fn players(&self) -> Result<Vec<PlayerId>, String> {
        self.rows()?
            .into_iter()
            .map(|c| match c {
                Candidate::Player { player } => Ok(*player),
                _ => Err("expected a player".into()),
            })
            .collect()
    }
    pub(in crate::engine) fn stack_targets(&self) -> Result<Vec<StackId>, String> {
        self.rows()?
            .into_iter()
            .map(|c| match c {
                Candidate::Stack { stack } => Ok(*stack),
                _ => Err("expected a stack target".into()),
            })
            .collect()
    }
    pub(in crate::engine) fn triggers(&self) -> Result<Vec<TriggerId>, String> {
        self.rows()?
            .into_iter()
            .map(|c| match c {
                Candidate::Trigger { trigger } => Ok(*trigger),
                _ => Err("expected a trigger".into()),
            })
            .collect()
    }
    /// The per-symbol choice announcing the picked outcome of `symbols`.
    pub(in crate::engine) fn hybrid_colors(
        &self,
        symbols: &[ColorHybridSymbol],
    ) -> Result<Vec<HybridPayment>, String> {
        let Candidate::CostOutcome { cost, life } = self.one()? else {
            return Err("expected a cost outcome".into());
        };
        mtg_contracts::hybrid_outcomes(symbols)?
            .into_iter()
            .find(|outcome| outcome.cost == *cost && outcome.life == *life)
            .map(|outcome| outcome.payments)
            .ok_or_else(|| "unknown cost outcome".into())
    }
    pub(in crate::engine) fn additional_costs(&self) -> Result<Vec<String>, String> {
        self.rows()?
            .into_iter()
            .map(|c| match c {
                Candidate::AdditionalCost { id, .. } => Ok(id.clone()),
                _ => Err("expected additional cost".into()),
            })
            .collect()
    }
    pub(in crate::engine) fn action(&self) -> Result<Action<Rules>, String> {
        let Candidate::Action { action } = self.one()? else {
            return Err("expected priority action".into());
        };
        Ok(action.clone())
    }
    pub(in crate::engine) fn mana_source(&self, index: u32) -> Result<ObjectId, String> {
        let Candidate::Action {
            action: Action::ActivateMana { object },
        } = self.decision.candidate(index)?
        else {
            return Err("expected a mana source".into());
        };
        Ok(*object)
    }
    pub(in crate::engine) fn declarations(
        &self,
    ) -> Result<Vec<(ObjectId, &Candidate<Rules>)>, String> {
        let (Shape::Declare(problem), Answer::Pick { picks }) =
            (&self.decision.shape, &self.answer)
        else {
            return Err("expected combat declarations".into());
        };
        let mut result = vec![];
        for (row, picked) in problem.rows.iter().zip(picks) {
            let Candidate::Object { object } = self.decision.candidate(row.subject)? else {
                return Err("expected combat creature".into());
            };
            for &index in picked {
                result.push((*object, self.decision.candidate(index)?));
            }
        }
        Ok(result)
    }
    pub(in crate::engine) fn allocations(
        &self,
    ) -> Result<Vec<(&Candidate<Rules>, Quantity)>, String> {
        let (Shape::Distribute { buckets, .. }, Answer::Distribute { amounts }) =
            (&self.decision.shape, &self.answer)
        else {
            return Err("expected damage allocation".into());
        };
        buckets
            .iter()
            .zip(amounts)
            .map(|(b, n)| Ok((self.decision.candidate(b.candidate)?, n.clone())))
            .collect()
    }
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn validate_pending(&self, pending: &PendingInput) -> Result<(), String> {
        validate_pending(self, pending)
    }
}

fn validate_pending(txn: &RulesTxn, pending: &PendingInput) -> Result<(), String> {
    if let Frame::Stabilize { resume, .. } = &txn.state.rules.frame {
        let mut validation = txn.fork();
        validation.rules_mut().frame = txn.saved_frame(*resume)?.clone();
        return validation.validate_pending(pending);
    }
    let mut current = txn
        .frame_decision()?
        .ok_or("no decision for pending answer")?;
    current.cancel = txn.cancellable()?;
    current.back = txn.backable()?;
    if current.player != pending.player || pending.player != pending.decision.player {
        return Err("pending decision chooser changed".into());
    }
    pending.decision.check(&pending.answer)?;
    let original = &pending.decision;
    let unchanged = current.shape == original.shape && current.candidates == original.candidates;
    // CR 508.1d: the shape includes the exact requirements and prices.
    // A restored answer must have used that same complete offer.
    if matches!(txn.state.rules.frame, Frame::Attackers) && !unchanged {
        return Err("attack offer changed".into());
    }
    if matches!(current.candidates.first(), Some(Candidate::CostTerm { .. }))
        && (!unchanged || original.id != pending.decision_id)
    {
        return Err("activation cost order offer changed".into());
    }
    // CR 601.2b, 602.2b: keep the payable range offered by this announcement.
    // Rebuilding the offer checks the invocation and its source incarnation.
    let counter_announcement = match &txn.state.rules.frame {
        Frame::AnnounceCounterRemoval { .. } => true,
        Frame::ManaAbility { activation } => activation.stage == ManaStage::CounterCount,
        _ => false,
    };
    if counter_announcement && (!unchanged || original.id != pending.decision_id) {
        return Err("counter removal offer changed".into());
    }
    // CR 608.2d, 800.4a: require the full public offer for a resolution
    // object choice. A departure that changes the offer discards the
    // accepted input and gives the chooser a fresh decision.
    let object_choice =
        matches!(&txn.state.rules.frame, Frame::Kernel { task } if task.has_public_object_choice());
    if object_choice && (!unchanged || original.id != pending.decision_id) {
        return Err("resolution object choice offer changed".into());
    }
    // CR 608.2d, 800.4a: a type's slot can go while every pick stays offered.
    let each_choice =
        matches!(&txn.state.rules.frame, Frame::Kernel { task } if task.has_each_choice());
    if each_choice && (!unchanged || current.reason != original.reason) {
        return Err("choice for each player offer changed".into());
    }
    if !unchanged
        && matches!(
            &txn.state.rules.frame,
            Frame::ResolutionChoice {
                choice: ResolutionChoice::CopyTargets { .. } | ResolutionChoice::Retarget { .. },
                ..
            }
        )
    {
        return Err("spell target offer changed".into());
    }
    // CR 701.22a, 701.23a, 701.25a: the saved library table must agree
    // with the current offer, including its unselected rows.
    if !unchanged
        && matches!(&txn.state.rules.frame, Frame::Kernel { task } if task.has_library_choice())
    {
        return Err("library choice offer changed".into());
    }
    // CR 616.1, 903.9b: each move answer names an alternative of this
    // exact proposal. In particular, swapping the flags reverses consent.
    if matches!(
        &txn.state.rules.frame,
        Frame::ReplacementOrder { order } if order.request.as_ref().is_some_and(|request|
            matches!(request.choice, crate::engine::replacement::ReplacementChoice::Move { .. }))
    ) && (!unchanged || original.id != pending.decision_id)
    {
        return Err("move replacement offer changed".into());
    }
    if unchanged {
        return Ok(());
    }
    let index = |i| {
        current
            .index(original.candidate(i)?)
            .ok_or_else(|| String::from("selected candidate no longer offered"))
    };
    let answer = match (&original.shape, &current.shape, &pending.answer) {
        (
            Shape::Pick { slots: old, .. },
            Shape::Pick { slots: new, .. },
            Answer::Pick { picks },
        ) => {
            // CR 601.2c: candidate indices can change after a departure,
            // but printed target occurrences keep their order. Per-player
            // slots instead follow their surviving subjects below.
            if new
                .iter()
                .any(|s| matches!(s.role, SlotRole::Target { .. }) && s.subject.is_none())
                && !old.iter().map(|s| &s.role).eq(new.iter().map(|s| &s.role))
            {
                return Err("target occurrence order changed".into());
            }
            let mut remapped = vec![vec![]; new.len()];
            for (slot, pick) in old.iter().zip(picks) {
                if pick.is_empty() {
                    continue;
                }
                let subject = slot.subject.map(index).transpose()?;
                let target = new
                    .iter()
                    .position(|s| s.role == slot.role && s.subject == subject)
                    .ok_or("selected slot no longer available")?;
                remapped[target] = pick.iter().copied().map(index).collect::<Result<_, _>>()?;
            }
            Answer::Pick { picks: remapped }
        }
        (Shape::Declare(old), Shape::Declare(new), Answer::Pick { picks }) => {
            let mut remapped = vec![vec![]; new.rows.len()];
            for (row, pick) in old.rows.iter().zip(picks) {
                if pick.is_empty() {
                    continue;
                }
                let subject = index(row.subject)?;
                let target = (new.rows.iter().position(|r| r.subject == subject))
                    .ok_or("declared creature no longer available")?;
                remapped[target] = pick.iter().copied().map(index).collect::<Result<_, _>>()?;
            }
            Answer::Pick { picks: remapped }
        }
        (Shape::Order { .. }, Shape::Order { .. }, Answer::Order { order }) => Answer::Order {
            order: order.iter().copied().map(index).collect::<Result<_, _>>()?,
        },
        (
            Shape::Pay { .. },
            Shape::Pay { .. },
            Answer::Pay {
                pay: PayAnswer::Tap { picks },
            },
        ) => {
            let mut picks = picks.clone();
            for pick in &mut picks {
                pick.candidate = index(pick.candidate)?;
            }
            Answer::Pay {
                pay: PayAnswer::Tap { picks },
            }
        }
        (
            Shape::Pay { .. },
            Shape::Pay { .. },
            Answer::Pay {
                pay:
                    PayAnswer::Activate {
                        source,
                        option,
                        output,
                    },
            },
        ) => Answer::Pay {
            pay: PayAnswer::Activate {
                source: index(*source)?,
                option: *option,
                output: *output,
            },
        },
        (
            Shape::Distribute { buckets: old, .. },
            Shape::Distribute { buckets: new, .. },
            Answer::Distribute { amounts },
        ) => {
            let mut remapped = vec![Quantity::zero(); new.len()];
            for (b, n) in old.iter().zip(amounts) {
                let i = index(b.candidate)?;
                let target = new
                    .iter()
                    .position(|bucket| bucket.candidate == i)
                    .ok_or("damage recipient changed")?;
                remapped[target] = n.clone();
            }
            Answer::Distribute { amounts: remapped }
        }
        (Shape::CombatDistribute { .. }, _, _) | (_, Shape::CombatDistribute { .. }, _) => {
            return Err("combat allocation offer changed".into());
        }
        _ => pending.answer.clone(),
    };
    current.check(&answer)
}
