//! CR 118.3/118.12a, 605.3a, 608.2b/d/g and 701.6.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionPaymentStage {
    Offer,
    /// CR 107.3f: the payer chooses the X nothing else defined.
    AnnounceX,
    Mana,
    Spend,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolutionPayment {
    pub(super) resume: FrameLink,
    pub payer: PlayerId,
    pub(super) cost: ManaCost,
    pub(super) stage: ResolutionPaymentStage,
    pub(super) receipts: Vec<ManaActivationReceipt>,
    /// CR 107.3f: the X the payer chose; `None` until they choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    x: Option<Quantity>,
    /// CR 702.24a: how many times the cost is paid, fixed as it was offered;
    /// `None` for a cost paid once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    times: Option<Quantity>,
}

impl ResolutionPayment {
    /// CR 702.24a: the hybrid symbols still to be chosen, one choice for each
    /// time the cost is paid. Until the last one the price holds those chosen.
    fn hybrid_left<'a>(
        &self,
        requirement: &'a mtg_contracts::kir::ManaRequirement,
    ) -> Option<&'a [HybridPayment]> {
        let times = (self.times.as_ref()).map_or(1, |n| n.to_usize().unwrap_or(0));
        (requirement.hybrid_choices()).filter(|_| self.cost.colored.len() < times)
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn settle_resolution_cost(
        &mut self,
        frame: &Resolving,
        source_block: u32,
        proposed: ProposedEvent,
    ) -> Result<CommittedBatch, String> {
        settle_resolution_cost(self, frame, source_block, proposed)
    }

    #[inline]
    pub(super) fn begin_kernel_payment(
        &mut self,
        task: kir::Task,
        payer: PlayerId,
        cost: ManaCost,
        any: bool,
        times: Option<Quantity>,
    ) -> Result<(), String> {
        begin_kernel_payment(self, task, payer, cost, any, times)
    }

    #[inline]
    pub(super) fn resolution_payment_request(
        &self,
        resolving: StackId,
        payment: &ResolutionPayment,
    ) -> Result<Decision<Rules>, String> {
        resolution_payment_request(self, resolving, payment)
    }

    #[inline]
    pub(super) fn resolution_payment_step(
        &mut self,
        frame: Resolving,
        payment: ResolutionPayment,
    ) -> Result<(), String> {
        resolution_payment_step(self, frame, payment)
    }

    #[inline]
    pub(crate) fn validate_resolution_payment(
        &self,
        frame: &Resolving,
        payment: &ResolutionPayment,
    ) -> Result<(), String> {
        validate_resolution_payment(self, frame, payment)
    }

    /// CR 107.4e, 605.3a: quote a color choice from the viewer's current
    /// optional hybrid resolution payment. The ordinary payment window
    /// still determines which mana can actually be spent.
    #[inline]
    pub fn quote_resolution_hybrid_payment(
        &self,
        viewer: PlayerId,
        choice: HybridPayment,
    ) -> Result<ManaCost, String> {
        quote_resolution_hybrid_payment(self, viewer, choice)
    }

    /// CR 107.3f, 118.12: the price at X = 0 of the viewer's resolution
    /// payment while they choose its X; `None` outside that choice.
    #[inline]
    pub fn quote_resolution_x(&self, viewer: PlayerId) -> Result<Option<ManaCost>, String> {
        quote_resolution_x(self, viewer)
    }

    #[inline]
    fn apply_resolution_hybrid(
        &self,
        resume: FrameLink,
        cost: &mut ManaCost,
        choice: HybridPayment,
    ) -> Result<(), String> {
        apply_resolution_hybrid(self, resume, cost, choice)
    }

    /// CR 118.12, 734.1: a started payment the payer may decline can be
    /// cancelled; a required one cannot.
    #[inline]
    pub(super) fn resolution_payment_cancellable(
        &self,
        payment: &ResolutionPayment,
    ) -> Result<bool, String> {
        resolution_payment_cancellable(self, payment)
    }

    /// CR 734.1: an abandoned resolution payment reverses its mana
    /// activations when `undo` asks; `declined` is the payer's choice not to
    /// pay (CR 118.12), otherwise they could not.
    #[inline]
    pub(super) fn abandon_resolution_payment(
        &mut self,
        payment: &ResolutionPayment,
        undo: bool,
        declined: bool,
    ) -> Result<(), String> {
        abandon_resolution_payment(self, payment, undo, declined)
    }

    // A paid mana ability owns its remaining production/damage even if the
    // payer or counter target leaves. Keep completed activations and abandon
    // unpaid windows. Losing the resolving source alone leaves the offer intact.
    #[inline]
    pub(super) fn revalidate_resolution_payment_departure(&mut self) -> Result<(), String> {
        revalidate_resolution_payment_departure(self)
    }
}

fn settle_resolution_cost(
    txn: &mut RulesTxn,
    frame: &Resolving,
    source_block: u32,
    proposed: ProposedEvent,
) -> Result<CommittedBatch, String> {
    // CR 608.2h: the instruction supplies one already-bound term.
    txn.commit_batch(
        txn.instruction_cause(frame, source_block)?,
        EventGroup::Occurrence { proposed },
    )
}
fn begin_kernel_payment(
    txn: &mut RulesTxn,
    task: kir::Task,
    payer: PlayerId,
    cost: ManaCost,
    any: bool,
    times: Option<Quantity>,
) -> Result<(), String> {
    if cost.generic.is_negative() {
        return Err("negative kernel mana payment".into());
    }
    let frame = txn.kernel_root()?.suspended();
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    });
    txn.rules_mut().frame = Frame::ResolutionPayment {
        frame,
        payment: ResolutionPayment {
            resume,
            payer,
            cost,
            // CR 107.3f: "any amount" asks for the amount alone; none is 0.
            stage: match any {
                true => ResolutionPaymentStage::AnnounceX,
                false => ResolutionPaymentStage::Offer,
            },
            receipts: vec![],
            x: None,
            times,
        },
    };
    Ok(())
}
fn resolution_payment_request(
    txn: &RulesTxn,
    resolving: StackId,
    payment: &ResolutionPayment,
) -> Result<Decision<Rules>, String> {
    match payment.stage {
        ResolutionPaymentStage::Offer => {
            let (_, _, requirement) = txn.kernel_mana_requirement(payment.resume)?;
            let mut candidates = match payment.hybrid_left(&requirement) {
                None => vec![Candidate::Flag { flag: Flag::Accept }],
                Some(choices) => choices
                    .iter()
                    .map(|payment| {
                        let mut cost = ManaCost::default();
                        payment.add_to(&mut cost);
                        Candidate::CostOutcome {
                            cost,
                            life: Quantity::zero(),
                        }
                    })
                    .collect(),
            };
            candidates.push(Candidate::Flag {
                flag: Flag::Decline,
            });
            Ok(txn.pick(payment.payer, Reason::OptionalEffect, candidates, 1, 1))
        }
        // CR 107.3f: any nonnegative X up to the printed maximum; whether
        // it can be paid is the mana window's question (CR 118.12).
        ResolutionPaymentStage::AnnounceX => Ok(txn.decision(
            payment.payer,
            Reason::AnnounceX,
            vec![],
            Shape::Number {
                min: Quantity::zero(),
                max: txn.payment_x_maximum(payment.resume)?,
            },
        )),
        // CR 608.2d, 118.12: the payment belongs to the resolving entry,
        // unnamed once that entry has left the stack (detached).
        ResolutionPaymentStage::Mana | ResolutionPaymentStage::Spend => txn.payment_decision(
            payment.payer,
            (txn.state.rules.stack.iter())
                .any(|entry| entry.id == resolving)
                .then_some(PaymentAnchor::Stack { stack: resolving }),
            payment.cost.clone(),
            None,
            None,
            payment.stage == ResolutionPaymentStage::Mana,
        ),
    }
}
fn resolution_payment_step(
    txn: &mut RulesTxn,
    frame: Resolving,
    mut payment: ResolutionPayment,
) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing resolution payment input")?;
    match (&input.answer, payment.stage) {
        (Answer::Pick { .. }, ResolutionPaymentStage::Offer) => {
            match input.one()? {
                Candidate::Flag {
                    flag: Flag::Decline,
                } => {
                    return txn.finish_kernel_payment(payment.resume, None, true);
                }
                Candidate::Flag { flag: Flag::Accept }
                    if payment
                        .hybrid_left(&txn.kernel_mana_requirement(payment.resume)?.2)
                        .is_none() => {}
                Candidate::CostOutcome { cost, .. } => {
                    let [color] = cost.colored.as_slice() else {
                        return Err("invalid resolution payment choice".into());
                    };
                    let choice = HybridPayment::Mana(*color);
                    txn.apply_resolution_hybrid(payment.resume, &mut payment.cost, choice)?;
                }
                _ => return Err("invalid resolution payment choice".into()),
            }
            let requirement = txn.kernel_mana_requirement(payment.resume)?.2;
            payment.stage = if payment.hybrid_left(&requirement).is_some() {
                ResolutionPaymentStage::Offer
            } else if payer_chooses_x(txn, payment.resume)? {
                ResolutionPaymentStage::AnnounceX
            } else {
                ResolutionPaymentStage::Mana
            };
        }
        (Answer::Number { value }, ResolutionPaymentStage::AnnounceX) => {
            let Frame::Kernel { task } = txn.saved_frame(payment.resume)? else {
                return Err("missing kernel payment parent".into());
            };
            if value.is_zero() && txn.node_at(task)?.0.asks_amount() {
                return txn.finish_kernel_payment(payment.resume, None, true);
            }
            let (_, _, requirement) = txn.kernel_mana_requirement(payment.resume)?;
            payment.cost = txn.bind_resolution_mana(task, &requirement, Some(value))?;
            payment.x = Some(value.clone());
            payment.stage = ResolutionPaymentStage::Mana;
        }
        (
            Answer::Pay {
                pay: PayAnswer::Activate { source, .. },
            },
            ResolutionPaymentStage::Mana,
        ) => {
            let object = input.mana_source(*source)?;
            return txn.begin_payment_mana(
                &input,
                object,
                Frame::ResolutionPayment { frame, payment },
            );
        }
        (
            Answer::Pay {
                pay:
                    PayAnswer::Finish {
                        undo_on_failure: undo_mana,
                    },
            },
            ResolutionPaymentStage::Mana,
        ) => {
            if !txn.can_pay_for(payment.payer, &payment.cost, resolution_use(txn, &payment)?)? {
                return txn.abandon_resolution_payment(&payment, *undo_mana, false);
            }
            payment.stage = ResolutionPaymentStage::Spend;
        }
        (Answer::Pay { pay }, ResolutionPaymentStage::Spend) => {
            let use_on = resolution_use(txn, &payment)?;
            let spending = txn.selected_mana(payment.payer, &use_on, pay)?;
            txn.validate_spending(payment.payer, &payment.cost, &use_on, &spending)?;
            let (_, source_block, _) = txn.kernel_mana_requirement(payment.resume)?;
            let batch = txn.settle_resolution_cost(
                &frame,
                source_block,
                ProposedEvent::PayManaSelected {
                    player: payment.payer,
                    cost: use_on.due(&payment.cost),
                    spending,
                },
            )?;
            return txn.finish_kernel_payment(payment.resume, Some((&batch, payment.x)), true);
        }
        _ => return Err("resolution payment input invariant".into()),
    }
    txn.rules_mut().frame = Frame::ResolutionPayment { frame, payment };
    Ok(())
}
fn validate_resolution_payment(
    txn: &RulesTxn,
    frame: &Resolving,
    payment: &ResolutionPayment,
) -> Result<(), String> {
    txn.validate_resolving(frame)?;
    let (payer, _, requirement) = txn.kernel_mana_requirement(payment.resume)?;
    let Frame::Kernel { task } = txn.saved_frame(payment.resume)? else {
        return Err("missing kernel payment parent".into());
    };
    let binds_x = payer_chooses_x(txn, payment.resume)?;
    let cost_matches = if matches!(
        payment.stage,
        ResolutionPaymentStage::Offer | ResolutionPaymentStage::AnnounceX
    ) {
        // CR 107.3f: before the choice the price reads X as 0.
        payment.receipts.is_empty()
            && payment.x.is_none()
            && (binds_x || payment.stage == ResolutionPaymentStage::Offer)
            && payment.times == txn.resolution_times(task)?
            && match requirement.hybrid_choices() {
                Some(choices) => {
                    let chosen = &payment.cost.colored;
                    payment.cost.generic == Quantity::zero()
                        && (chosen.is_empty() || payment.hybrid_left(&requirement).is_some())
                        && (chosen.iter()).all(|c| choices.contains(&HybridPayment::Mana(*c)))
                }
                None => txn.bind_resolution_mana(task, &requirement, None)? == payment.cost,
            }
    } else if binds_x {
        // CR 107.3f: after it, the chosen X, which no board change moves
        // and whose maximum cannot fall while its payer pays.
        match &payment.x {
            Some(x) => {
                txn.payment_x_maximum(payment.resume)?
                    .is_none_or(|maximum| *x <= maximum)
                    && txn.bind_resolution_mana(task, &requirement, Some(x))? == payment.cost
            }
            None => false,
        }
    } else if payment.x.is_some() {
        false
    } else if let Some(choices) = requirement.hybrid_choices() {
        payment.cost.generic == Quantity::zero()
            && payment.hybrid_left(&requirement).is_none()
            && payment.cost.parts.is_empty()
            && payment.cost.colored.len()
                == (payment.times.as_ref()).map_or(1, |n| n.to_usize().unwrap_or(0))
            && (payment.cost.colored.iter())
                .all(|color| choices.contains(&HybridPayment::Mana(*color)))
    } else {
        // CR 608.2h: once the mana window opens, a mana ability can
        // change the board the amount was read from. Verify the static
        // symbols and carry on with the locked generic amount.
        let fixed = requirement.generic.as_fixed();
        let once = requirement.of(fixed.cloned().unwrap_or_default());
        let price = match &payment.times {
            Some(times) => once.times(times)?,
            None => once,
        };
        payment.cost.colored == price.colored
            && payment.cost.parts == price.parts
            && fixed.is_none_or(|_| price.generic == payment.cost.generic)
    };
    if *frame != txn.kernel_root()?.suspended()
        || payment.cost.generic.is_negative()
        || !cost_matches
        || payment.payer.0 >= 4
        || payer != payment.payer
        || payment.receipts.iter().any(|r| r.player != payment.payer)
    {
        return Err("resolution payment binding invariant".into());
    }
    txn.validate_mana_receipt_conditions(&payment.receipts)?;
    if matches!(txn.state.rules.frame, Frame::ResolutionPayment { .. })
        && (!txn.is_live(payment.payer)
            || (payment.stage == ResolutionPaymentStage::Spend
                && !txn.can_pay_for(
                    payment.payer,
                    &payment.cost,
                    resolution_use(txn, payment)?,
                )?))
    {
        return Err("unavailable resolution payment".into());
    }
    Ok(())
}
fn resolution_payment_cancellable(
    txn: &RulesTxn,
    payment: &ResolutionPayment,
) -> Result<bool, String> {
    let Frame::Kernel { task } = txn.saved_frame(payment.resume)? else {
        return Err("missing kernel payment parent".into());
    };
    Ok(payment.stage != ResolutionPaymentStage::Offer
        && !matches!(
            txn.node_at(task)?.0,
            mtg_contracts::kir::Node::IfPays { required: true, .. }
        ))
}
fn abandon_resolution_payment(
    txn: &mut RulesTxn,
    payment: &ResolutionPayment,
    undo: bool,
    declined: bool,
) -> Result<(), String> {
    if undo && txn.is_live(payment.payer) {
        txn.undo_mana_receipts(payment.payer, &payment.receipts)?;
    }
    txn.finish_kernel_payment(payment.resume, None, declined)
}
/// Whether the payer of a resolution payment chooses its X (CR 107.3f).
fn payer_chooses_x(txn: &RulesTxn, resume: FrameLink) -> Result<bool, String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)? else {
        return Err("missing kernel payment parent".into());
    };
    Ok(txn.node_at(task)?.0.payer_chooses_x())
}
fn quote_resolution_hybrid_payment(
    txn: &RulesTxn,
    viewer: PlayerId,
    choice: HybridPayment,
) -> Result<ManaCost, String> {
    let Frame::ResolutionPayment { payment, .. } = &txn.state.rules.frame else {
        return Err("no hybrid resolution payment offer".into());
    };
    if payment.payer != viewer || payment.stage != ResolutionPaymentStage::Offer {
        return Err("no hybrid resolution payment offer".into());
    }
    let mut cost = payment.cost.clone();
    txn.apply_resolution_hybrid(payment.resume, &mut cost, choice)?;
    Ok(cost)
}
fn quote_resolution_x(txn: &RulesTxn, viewer: PlayerId) -> Result<Option<ManaCost>, String> {
    Ok(match &txn.state.rules.frame {
        Frame::ResolutionPayment { payment, .. }
            if payment.payer == viewer && payment.stage == ResolutionPaymentStage::AnnounceX =>
        {
            Some(payment.cost.clone())
        }
        _ => None,
    })
}
fn apply_resolution_hybrid(
    txn: &RulesTxn,
    resume: FrameLink,
    cost: &mut ManaCost,
    choice: HybridPayment,
) -> Result<(), String> {
    let (_, _, requirement) = txn.kernel_mana_requirement(resume)?;
    let choices = requirement
        .hybrid_choices()
        .ok_or("no hybrid resolution payment offer")?;
    if !choices.contains(&choice) {
        return Err("invalid hybrid resolution choice".into());
    }
    choice.add_to(cost);
    Ok(())
}
fn revalidate_resolution_payment_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::ResolutionPayment { payment, .. } =
        frame::retained_effect_frame(&txn.state.rules.frames, &txn.state.rules.frame)
    else {
        return Ok(());
    };
    if txn.kernel_mana_requirement(payment.resume)?.0 == payment.payer && txn.is_live(payment.payer)
    {
        return Ok(());
    }
    match &txn.state.rules.frame {
        Frame::ManaAbility { activation }
            if activation.paid_source().is_some() && txn.is_live(activation.player) =>
        {
            return Ok(());
        }
        Frame::ManaAbility { .. }
        | Frame::ManaSourceChoice { .. }
        | Frame::ResolutionPayment { .. } => {}
        _ => return Ok(()),
    }
    let resume = payment.resume;
    txn.rules_mut().pending = None;
    txn.finish_kernel_payment(resume, None, false)
}

/// CR 106.6, 107.3: the payment spends as a resolution cost, one with an {X}
/// when its printed cost has one.
pub(super) fn resolution_use(
    txn: &RulesTxn,
    payment: &ResolutionPayment,
) -> Result<payments::ManaUse, String> {
    let (_, _, requirement) = txn.kernel_mana_requirement(payment.resume)?;
    let marks = payments::CostMarks::of(&payment.cost).with_x(requirement.contains_x);
    payments::ManaUse::other(txn, payment.payer, marks)
}
