//! CR 605.1b, 605.4a: once the parent mana ability finishes, its matching
//! mana triggers resolve immediately. Freeze the APNAP order (CR 101.4)
//! at production, then use each seat's existing trigger-instance order.
use super::*;
use crate::query::mana_made::Units;

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaChildren {
    receipt: ManaActivationReceipt,
    receipts: Vec<ManaActivationReceipt>,
    pub(in crate::engine) resume: FrameLink,
    pub(in crate::engine) ordered: Vec<PendingTrigger>,
    next: usize,
    /// CR 608.2c: the next one has added its mana, and the rest of what it
    /// does runs as a body.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    steps: bool,
}

/// One triggered mana ability as it resolves.
struct Child {
    recipient: PlayerId,
    question: ManaQuestion,
    then: Option<SpellProgram>,
}

impl ManaChildren {
    pub(in crate::engine) fn new(
        receipt: ManaActivationReceipt,
        receipts: Vec<ManaActivationReceipt>,
        resume: FrameLink,
        ordered: Vec<PendingTrigger>,
    ) -> Self {
        Self {
            receipt,
            receipts,
            resume,
            ordered,
            next: 0,
            steps: false,
        }
    }
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn take_mana_children(
        &mut self,
        parent: &OccurrenceId,
        receipt: &mut ManaActivationReceipt,
    ) -> Result<Vec<PendingTrigger>, String> {
        take_mana_children(self, parent, receipt)
    }

    #[inline]
    fn mana_child(&self, trigger: &PendingTrigger) -> Result<Option<Child>, String> {
        mana_child(self, trigger)
    }

    #[inline]
    pub(in crate::engine) fn continue_mana_children(
        &mut self,
        mana: ManaChildren,
        answer: Option<Units>,
    ) -> Result<(), String> {
        continue_mana_children(self, mana, answer)
    }

    #[inline]
    pub(in crate::engine) fn mana_child_request(
        &self,
        mana: &ManaChildren,
    ) -> Result<Option<Decision<Rules>>, String> {
        mana_child_request(self, mana)
    }

    #[inline]
    pub(in crate::engine) fn mana_child_step(&mut self, mana: ManaChildren) -> Result<(), String> {
        mana_child_step(self, mana)
    }

    #[inline]
    pub(super) fn mana_child_departed(&self, mana: &ManaChildren) -> Result<bool, String> {
        mana_child_departed(self, mana)
    }

    #[inline]
    pub(super) fn validate_mana_children_choice(&self, mana: &ManaChildren) -> Result<(), String> {
        validate_mana_children_choice(self, mana)
    }
}

fn take_mana_children(
    txn: &mut RulesTxn,
    parent: &OccurrenceId,
    receipt: &mut ManaActivationReceipt,
) -> Result<Vec<PendingTrigger>, String> {
    let mut children = BTreeSet::new();
    for trigger in &txn.state.rules.pending_triggers {
        if trigger.caused_by(parent)
            && matches!(trigger.witness, TriggerEventWitness::ManaProduced { .. })
            && (txn.effective_trigger(trigger.source_key, trigger.ability)?)
                .immediate_mana_output()
                .is_some()
        {
            children.insert(trigger.id);
        }
    }
    let order = txn.apnap_players();
    let mut output = Vec::with_capacity(children.len());
    txn.rules_mut().pending_triggers.retain(|trigger| {
        if children.contains(&trigger.id) {
            output.push(trigger.clone());
            false
        } else {
            true
        }
    });
    output.sort_by_key(|trigger| {
        (
            order.iter().position(|p| *p == trigger.controller),
            trigger.id,
        )
    });
    // CR 734.1: the immediate children leave the pending queue, so
    // retain their once-per-turn uses with the activation that caused them.
    receipt.child_uses.extend(
        output
            .iter()
            .filter_map(RulesTxn::trigger_use)
            .filter(|key| txn.state.rules.trigger_uses.contains(key)),
    );
    Ok(output)
}
fn mana_child(txn: &RulesTxn, trigger: &PendingTrigger) -> Result<Option<Child>, String> {
    let TriggerEventWitness::ManaProduced {
        production: parent, ..
    } = &trigger.witness
    else {
        return Ok(None);
    };
    let ability = txn.effective_trigger(trigger.source_key, trigger.ability)?;
    let Some((who, production)) = ability.immediate_mana_output() else {
        return Ok(None);
    };
    let recipient = match who {
        who if who.is_you() => trigger.controller,
        mtg_contracts::kir::PlayerExpr::Is {
            who: Ref::EventPlayer { role },
        } => trigger
            .binding
            .role_player(*role)
            .ok_or("unbound triggered mana recipient")?,
        _ => return Err("unaudited triggered mana recipient".into()),
    };
    let last = trigger.source_facts.as_ref();
    // CR 113.7a, 607.2d: the color the source had chosen when this
    // triggered; the source may have left since.
    let kept = last.map(ObjectBefore::kept).unwrap_or_default();
    let production = production.bind_color(|link| kept.value(link).cloned());
    // CR 106.1b, 605.4a: only the settled parent defines the types it
    // reads. Sibling credits and mana pools are separate.
    let produced: Vec<_> = parent.units.by_color().into_keys().collect();
    let reader = ManaReader {
        last,
        produced: &produced,
        ..ManaReader::of(trigger.controller, trigger.source)
    };
    let steps = ability.immediate_steps();
    Ok(Some(Child {
        recipient,
        question: txn.mana_made(reader, &production)?.question()?,
        then: (!steps.is_empty()).then(|| SpellProgram {
            instructions: steps.to_vec(),
            ..SpellProgram::instructions(mtg_contracts::SpellTiming::Instant)
        }),
    }))
}

/// CR 603.4: whether the trigger's own "if" still holds as it resolves.
fn still_true(txn: &RulesTxn, trigger: &PendingTrigger) -> Result<bool, String> {
    let instance = trigger.instance();
    let Some(condition) = txn.trigger_condition(instance.ability, instance.key)? else {
        return Ok(true);
    };
    let check =
        txn.check_trigger_condition(&condition, &instance, condition::TriggerStage::Resolution)?;
    Ok(check.passed)
}

fn continue_mana_children(
    txn: &mut RulesTxn,
    mut mana: ManaChildren,
    mut answer: Option<Units>,
) -> Result<(), String> {
    while let Some(trigger) = mana.ordered.get(mana.next) {
        let trigger = trigger.clone();
        let source = trigger.source.ok_or("missing triggered mana source")?;
        let child = txn
            .mana_child(&trigger)?
            .ok_or("unproved immediate mana output")?;
        let recipient = child.recipient;
        // CR 800.4a: a departed player's ability or recipient no longer
        // participates. Other frozen matches keep their original order.
        if std::mem::take(&mut mana.steps)
            || !txn.is_live(trigger.controller)
            || !txn.is_live(recipient)
            || answer.is_none() && !still_true(txn, &trigger)?
        {
            mana.next += 1;
            continue;
        }
        let units = match (child.question, answer.take()) {
            (ManaQuestion::Nothing { units }, _) => units,
            (_, Some(units)) => units,
            _ => {
                txn.rules_mut().frame = Frame::ManaTrigger {
                    mana: Box::new(mana),
                };
                return Ok(());
            }
        };
        if !units.is_empty() {
            let parent = mana
                .receipt
                .credits
                .first()
                .ok_or("mana child has no parent production")?;
            let cause = BatchCause::TriggeredMana {
                trigger: trigger.id,
                parent: parent.occurrence.clone(),
                source,
                controller: trigger.controller,
                recipient,
            };
            // CR 106.3: the triggered ability's own source, not the parent's.
            let units = super::units_made(
                txn,
                source,
                trigger.source_facts.as_ref(),
                None,
                ManaUntil::Step,
                units,
            )?;
            let settled = txn
                .credit_mana_production(recipient, source, cause, units, None)?
                .ok_or("immediate mana production was empty")?;
            mana.receipt.retain_production(&settled, Some(trigger.id))?;
        }
        if let Some(then) = child.then {
            let body = replacement::body::of_mana_trigger(&trigger, source, then)?;
            replacement::body::queue(txn, [body])?;
            mana.steps = true;
            (mana.receipt.child_steps, mana.receipt.kept) = (true, true);
            txn.rules_mut().frame = Frame::ManaTrigger {
                mana: Box::new(mana),
            };
            return Ok(());
        }
        mana.next += 1;
    }
    mana.receipt
        .retain_pending(&txn.state.rules.pending_triggers);
    let resume = txn.saved_frame(mana.resume)?.clone();
    if super::resolve::mana_resume_available(txn, &resume, mana.receipt.player)? {
        mana.receipts.push(mana.receipt);
        txn.resume_mana(resume, mana.receipts)
    } else {
        super::resolve::abandon_mana_resume(txn, resume)
    }
}

fn mana_child_request(
    txn: &RulesTxn,
    mana: &ManaChildren,
) -> Result<Option<Decision<Rules>>, String> {
    if mana.steps {
        return Ok(None);
    }
    let trigger = mana
        .ordered
        .get(mana.next)
        .ok_or("missing mana choice trigger")?;
    let child = txn
        .mana_child(trigger)?
        .ok_or("not a mana choice trigger")?;
    let amount = child.question.amount();
    txn.mana_question(child.recipient, trigger.source, amount, &child.question)
        .map(Some)
        .ok_or_else(|| "mana child does not choose a mana type".into())
}

fn mana_child_step(txn: &mut RulesTxn, mana: ManaChildren) -> Result<(), String> {
    if mana.steps {
        // Its steps can have moved a permanent the payment had picked to tap.
        payments::revise_taps_after_departure(txn)?;
        return txn.continue_mana_children(mana, None);
    }
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing mana child input")?;
    let trigger = mana
        .ordered
        .get(mana.next)
        .ok_or("missing mana choice trigger")?;
    let child = txn
        .mana_child(trigger)?
        .ok_or("not a mana choice trigger")?;
    let units = answered(&child.question, &input)?;
    txn.continue_mana_children(mana, Some(units))
}

fn mana_child_departed(txn: &RulesTxn, mana: &ManaChildren) -> Result<bool, String> {
    let trigger = mana
        .ordered
        .get(mana.next)
        .ok_or("missing mana choice trigger")?;
    let recipient = txn
        .mana_child(trigger)?
        .ok_or("not a mana choice trigger")?
        .recipient;
    // CR 800.4a: a body whose controller has left is dropped, and this goes on.
    Ok(!mana.steps && (!txn.is_live(recipient) || !txn.is_live(trigger.controller)))
}
fn validate_mana_children_choice(txn: &RulesTxn, mana: &ManaChildren) -> Result<(), String> {
    let parent = mana
        .receipt
        .credits
        .first()
        .ok_or("missing ancestor production")?;
    txn.validate_mana_condition_receipt(
        mana.receipt.player,
        mana.receipt.source.object,
        &mana.receipt,
    )?;
    txn.validate_mana_receipt_conditions(&mana.receipts)?;
    txn.mana_child_request(mana)?;
    if mana.steps && !mana.receipt.child_steps
        || mana.receipt.child_steps && !mana.receipt.kept
        || txn.mana_child_departed(mana)?
        || mana
            .receipts
            .iter()
            .any(|receipt| receipt.player != mana.receipt.player)
        // The choice witness and receipt are two views of the same
        // committed parent, including restrictions and final amounts.
        || mana.ordered.iter().any(|trigger| {
            !trigger.caused_by(&parent.occurrence)
                || !matches!(
                    &trigger.witness,
                    TriggerEventWitness::ManaProduced {
                        member,
                        recipient,
                        production,
                    } if member.occurrence == parent.occurrence
                        && *recipient == parent.player
                        && production.units == parent.units
                )
        })
        || !mana.receipt.credits[1..].iter().all(|credit| {
            mana.ordered[..mana.next + usize::from(mana.steps)]
                .iter()
                .any(|trigger| credit.child == Some(trigger.id))
        })
    {
        return Err("snapshot immediate mana continuation invariant".into());
    }
    Ok(())
}
