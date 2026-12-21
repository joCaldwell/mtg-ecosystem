//! CR 605.1b, 605.4a: once the parent mana ability finishes, the mana
//! triggers its costs or production caused resolve immediately. The same
//! ability triggered by any other occurrence stays pending and uses the
//! stack (CR 605.5a). Freeze the APNAP order (CR 101.4) at production,
//! then use each seat's existing trigger-instance order.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaChildren {
    receipt: ManaActivationReceipt,
    receipts: Vec<ManaActivationReceipt>,
    pub(in crate::engine) resume: FrameLink,
    pub(in crate::engine) ordered: Vec<PendingTrigger>,
    next: usize,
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
        }
    }
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn take_mana_children(
        &mut self,
        parent: Option<&OccurrenceId>,
        receipt: &mut ManaActivationReceipt,
    ) -> Result<Vec<PendingTrigger>, String> {
        take_mana_children(self, parent, receipt)
    }

    #[inline]
    fn mana_child_output(
        &self,
        trigger: &PendingTrigger,
    ) -> Result<Option<(PlayerId, ManaProduction)>, String> {
        mana_child_output(self, trigger)
    }

    #[inline]
    pub(in crate::engine) fn continue_mana_children(
        &mut self,
        mana: ManaChildren,
        chosen: Option<Color>,
    ) -> Result<(), String> {
        continue_mana_children(self, mana, chosen)
    }

    #[inline]
    pub(in crate::engine) fn mana_child_request(
        &self,
        mana: &ManaChildren,
    ) -> Result<Decision<Rules>, String> {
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
    parent: Option<&OccurrenceId>,
    receipt: &mut ManaActivationReceipt,
) -> Result<Vec<PendingTrigger>, String> {
    let mut children = BTreeSet::new();
    for trigger in &txn.state.rules.pending_triggers {
        if (parent.is_some_and(|parent| trigger.caused_by(parent))
            || trigger.caused_by_any(&receipt.cost_events))
            && txn.mana_child_output(trigger)?.is_some()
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
fn mana_child_output(
    txn: &RulesTxn,
    trigger: &PendingTrigger,
) -> Result<Option<(PlayerId, ManaProduction)>, String> {
    let ability = txn.effective_trigger(trigger.source_key, trigger.ability)?;
    let produced = match &trigger.witness {
        TriggerEventWitness::ManaProduced { production, .. } => Some(production),
        _ => None,
    };
    ability
        .immediate_mana_output()
        // CR 106.1b: only a production event names the produced types.
        .filter(|(_, production)| {
            produced.is_some() || !matches!(production, ManaProduction::EventProducedType {})
        })
        .map(|(who, production)| {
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
            // CR 106.1b, 605.4a: only the settled parent defines the
            // options. Sibling credits and mana pools are separate.
            let production = if let (ManaProduction::EventProducedType {}, Some(parent)) =
                (production, produced)
            {
                let colors: Vec<_> = parent
                    .buckets
                    .iter()
                    .filter(|bucket| bucket.amount > Quantity::zero())
                    .map(|bucket| bucket.color)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                match colors.len() {
                    0 => return Err("missing settled mana types".into()),
                    1 => ManaProduction::Fixed { symbols: colors },
                    _ => ManaProduction::Choose {
                        colors,
                        amount: Box::new(mtg_contracts::kir::Amount::fixed(1)),
                        source_chosen: false,
                    },
                }
            } else {
                production.clone()
            };
            Ok((recipient, production))
        })
        .transpose()
}
fn continue_mana_children(
    txn: &mut RulesTxn,
    mut mana: ManaChildren,
    mut chosen: Option<Color>,
) -> Result<(), String> {
    while let Some(trigger) = mana.ordered.get(mana.next) {
        let source = trigger.source.ok_or("missing triggered mana source")?;
        let (recipient, production) = txn
            .mana_child_output(trigger)?
            .ok_or("unproved immediate mana output")?;
        // CR 800.4a: a departed player's ability or recipient no longer
        // participates. Other frozen matches keep their original order.
        if txn.is_live(trigger.controller) && txn.is_live(recipient) {
            if !matches!(production, ManaProduction::Fixed { .. }) && chosen.is_none() {
                txn.rules_mut().frame = Frame::ManaTrigger {
                    mana: Box::new(mana),
                };
                return Ok(());
            }
            let units = child_units(txn, recipient, &production, chosen.take())?;
            // The occurrence that caused the child: the parent's production
            // or one of its cost events.
            let parent = trigger.cause().ok_or("mana child has no causing occurrence")?;
            let cause = BatchCause::TriggeredMana {
                trigger: trigger.id,
                parent: parent.clone(),
                source,
                controller: trigger.controller,
                recipient,
            };
            let settled = txn
                .credit_mana_production(recipient, source, None, false, cause, units, None)?
                .ok_or("immediate mana production was empty")?;
            mana.receipt.retain_production(&settled, Some(trigger.id))?;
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
        super::resolve::abandon_mana_resume(txn, &resume)
    }
}
fn child_units(
    txn: &RulesTxn,
    recipient: PlayerId,
    production: &ManaProduction,
    color: Option<Color>,
) -> Result<Vec<(Color, Quantity)>, String> {
    txn.mana_production_units(recipient, None, production, color, |_| {
        Err("immediate mana output cannot read another production".into())
    })
}
fn mana_child_request(txn: &RulesTxn, mana: &ManaChildren) -> Result<Decision<Rules>, String> {
    let trigger = mana
        .ordered
        .get(mana.next)
        .ok_or("missing mana choice trigger")?;
    let (recipient, production) = txn
        .mana_child_output(trigger)?
        .ok_or("not a mana choice trigger")?;
    if matches!(production, ManaProduction::Fixed { .. }) {
        return Err("mana child does not choose a mana type".into());
    }
    let colors = txn.mana_colors(recipient, &production, trigger.source)?;
    let amount = resolve::common_amount(&colors, |&color| {
        child_units(txn, recipient, &production, Some(color))
    })?;
    Ok(txn.pick(
        recipient,
        Reason::ManaColor {
            source: trigger.source,
            amount,
        },
        colors
            .into_iter()
            .map(|color| Candidate::Color { color })
            .collect(),
        1,
        1,
    ))
}
fn mana_child_step(txn: &mut RulesTxn, mana: ManaChildren) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing mana child input")?;
    let Candidate::Color { color } = *input.one()? else {
        return Err("invalid mana child color".into());
    };
    txn.continue_mana_children(mana, Some(color))
}
fn mana_child_departed(txn: &RulesTxn, mana: &ManaChildren) -> Result<bool, String> {
    let trigger = mana
        .ordered
        .get(mana.next)
        .ok_or("missing mana choice trigger")?;
    let (recipient, _) = txn
        .mana_child_output(trigger)?
        .ok_or("not a mana choice trigger")?;
    Ok(!txn.is_live(recipient) || !txn.is_live(trigger.controller))
}
fn validate_mana_children_choice(txn: &RulesTxn, mana: &ManaChildren) -> Result<(), String> {
    // The parent's own production, if it added mana, is its first credit;
    // the rest are the children's.
    let parent = mana
        .receipt
        .credits
        .first()
        .filter(|credit| credit.child.is_none());
    txn.validate_mana_condition_receipt(
        mana.receipt.player,
        mana.receipt.source.object,
        &mana.receipt,
    )?;
    txn.validate_mana_receipt_conditions(&mana.receipts)?;
    txn.mana_child_request(mana)?;
    if txn.mana_child_departed(mana)?
        || mana
            .receipts
            .iter()
            .any(|receipt| receipt.player != mana.receipt.player)
        // The choice witness and receipt are two views of the same
        // committed parent, including restrictions and final amounts.
        // A child was caused by the activation's costs or by the parent's
        // production; a production witness and the receipt are two views of
        // the same committed parent, including restrictions and final amounts.
        || mana.ordered.iter().any(|trigger| match &trigger.witness {
            TriggerEventWitness::ManaProduced {
                member,
                recipient,
                production,
            } => !parent.is_some_and(|parent| {
                trigger.caused_by(&parent.occurrence)
                    && member.occurrence == parent.occurrence
                    && *recipient == parent.player
                    && production.buckets == parent.buckets
            }),
            _ => {
                !trigger.caused_by_any(&mana.receipt.cost_events)
                    && !parent.is_some_and(|parent| trigger.caused_by(&parent.occurrence))
            }
        })
        || !mana.receipt.credits[usize::from(parent.is_some())..].iter().all(|credit| {
            mana.ordered[..mana.next]
                .iter()
                .any(|trigger| credit.child == Some(trigger.id))
        })
    {
        return Err("snapshot immediate mana continuation invariant".into());
    }
    Ok(())
}
