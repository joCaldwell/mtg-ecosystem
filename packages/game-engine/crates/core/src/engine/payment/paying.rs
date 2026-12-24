//! CR 118.3, 118.12, 605.3a, 608.2g-h, 107.3f: one player asked for a cost
//! that has no announcement of its own, from the offer to the settled batch.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::price::{LockedCost, can_pay, lock, mana_use, sole};
use super::*;
use crate::engine::kir::Task;
use mtg_contracts::kir::{CostN, CostX, Node, Pay, Resolved, StepDecision};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PayStage {
    /// Whether to pay, and how each hybrid symbol is paid (CR 107.4e). A cost
    /// that is one object is offered as the pick of it.
    Offer,
    /// CR 107.3f: the payer chooses the X nothing else defined.
    AnnounceX,
    /// Mana abilities may be activated (CR 605.3a).
    Mana,
    Spend,
}

/// What a payment is for, and all that place needs to go on.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "for", rename_all = "snake_case", deny_unknown_fields)]
pub enum PayFor {
    /// CR 118.12: the step of the resolving `stack` saved at `resume`.
    Step { stack: StackId, resume: FrameLink },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paying {
    #[serde(rename = "purpose")]
    pub(in crate::engine) for_: PayFor,
    pub payer: PlayerId,
    pub(in crate::engine) stage: PayStage,
    cost: LockedCost,
    /// CR 107.4e: one announced half per hybrid symbol, as often as it is paid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hybrid: Vec<HybridPayment>,
    /// CR 107.3: the price's X once it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    x: Option<Quantity>,
    /// CR 702.24a: how many times the cost is paid, fixed as it was offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    times: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::engine) receipts: Vec<ManaActivationReceipt>,
}

/// CR 118.12: the price the step `node` asks for.
fn priced(node: &Node) -> Result<&Pay, String> {
    match node {
        Node::Pay(pay) => Ok(pay),
        _ => Err("a step without a price".into()),
    }
}

impl Paying {
    /// The mana still due, with the hybrid symbols announced so far.
    pub(in crate::engine) fn due(&self) -> ManaCost {
        let mut due = self.cost.mana.clone().unwrap_or_default();
        self.hybrid
            .iter()
            .for_each(|choice| choice.add_to(&mut due));
        due
    }

    pub(in crate::engine) fn cost(&self) -> &LockedCost {
        &self.cost
    }

    pub(in crate::engine) fn producing(&self, player: PlayerId) -> bool {
        self.stage == PayStage::Mana && self.payer == player
    }

    /// The next hybrid symbol to announce.
    fn symbol<'a>(&self, step: &'a Pay) -> Option<&'a ColorHybridSymbol> {
        let symbols = &step.price.sole()?.mana.as_ref()?.hybrid;
        let times = (self.times.as_ref()).map_or(1, |n| n.to_usize().unwrap_or(0));
        let next = self.hybrid.len();
        (next < symbols.len() * times).then(|| &symbols[next % symbols.len()])
    }

    /// The one object that is the whole cost: picking it is the answer.
    fn pick(&self) -> Option<&ChosenObjectCost> {
        match self.cost.terms.as_slice() {
            [term] if self.cost.mana.is_none() => term.chosen_object(),
            _ => None,
        }
    }

    fn resume(&self) -> FrameLink {
        let PayFor::Step { resume, .. } = self.for_;
        resume
    }

    /// The step this pays for.
    pub(in crate::engine) fn task<'a>(&self, txn: &'a RulesTxn) -> Result<&'a Task, String> {
        match txn.saved_frame(self.resume())? {
            Frame::Kernel { task } => Ok(task),
            _ => Err("missing payment step".into()),
        }
    }

    pub(in crate::engine) fn node<'a>(&self, txn: &'a RulesTxn) -> Result<&'a Node, String> {
        Ok(txn.node_at(self.task(txn)?)?.0)
    }

    fn step<'a>(&self, txn: &'a RulesTxn) -> Result<&'a Pay, String> {
        priced(self.node(txn)?)
    }

    /// CR 106.6: what this payment's mana is spent on.
    pub(in crate::engine) fn mana_use(&self, txn: &RulesTxn) -> Result<payments::ManaUse, String> {
        let xs = (sole(self.step(txn)?)?.mana.as_ref()).is_some_and(|mana| mana.xs > 0);
        mana_use(txn, self.payer, &self.due(), xs)
    }

    /// CR 107.3f: the most X the payer may choose, read now; `None` when
    /// nothing limits it.
    fn most(&self, txn: &RulesTxn, step: &Pay) -> Result<Option<Quantity>, String> {
        let cost = sole(step)?;
        let printed = match &cost.x {
            Some(CostX::Chosen { most: Some(most) }) => {
                Some(txn.control_amount(self.task(txn)?, most)?)
            }
            _ => None,
        };
        // CR 118.3: no one has the mana for more symbols than a price holds.
        let held = (step.times == Some(CostN::X))
            .then(|| cost.mana.as_ref().map_or(0, |mana| mana.base.colored.len()))
            .and_then(|symbols| ManaCost::MAX_REPEATED_COLORED.checked_div(symbols))
            .map(|most| Quantity::from_u64(most as u64));
        Ok(printed.into_iter().chain(held).min())
    }
}

impl RulesTxn {
    /// The payment the installed frame asks for.
    #[inline]
    pub(in crate::engine) fn paying(&self) -> Option<&Paying> {
        match &self.state.rules.frame {
            Frame::Paying { payment } => Some(payment),
            _ => None,
        }
    }

    /// CR 107.4e, 605.3a: quote a color choice from the viewer's current
    /// optional hybrid resolution payment. The ordinary payment window
    /// still determines which mana can actually be spent.
    pub fn quote_resolution_hybrid_payment(
        &self,
        viewer: PlayerId,
        choice: HybridPayment,
    ) -> Result<ManaCost, String> {
        let payment = (self.paying())
            .filter(|payment| payment.payer == viewer && payment.stage == PayStage::Offer)
            .ok_or("no hybrid resolution payment offer")?;
        let step = payment.step(self)?;
        (payment.symbol(step))
            .filter(|symbol| symbol.colors.contains(&choice))
            .ok_or("invalid hybrid resolution choice")?;
        let mut due = payment.due();
        choice.add_to(&mut due);
        Ok(due)
    }

    /// CR 107.3f, 118.12: the price at X = 0 of the viewer's resolution
    /// payment while they choose its X; `None` outside that choice.
    pub fn quote_resolution_x(&self, viewer: PlayerId) -> Option<ManaCost> {
        self.paying()
            .filter(|payment| payment.payer == viewer && payment.stage == PayStage::AnnounceX)
            .map(Paying::due)
    }
}

/// CR 118.12, 608.2d, 608.2h: offers the price of the step `task` performs to
/// `payer`, or records that they can't pay it.
pub(in crate::engine) fn begin(
    txn: &mut RulesTxn,
    task: Task,
    payer: PlayerId,
) -> Result<(), String> {
    let step = &priced(txn.node_at(&task)?.0)?.clone();
    let cost = sole(step)?;
    let times = match &step.times {
        Some(CostN::Is(times)) => Some(txn.control_amount(&task, times)?),
        _ => None,
    };
    let x = match &cost.x {
        // CR 107.1b: never below zero.
        Some(CostX::Is(amount)) => match txn.evaluated_amount(&task, amount)? {
            Resolved::Present(x) => Some(x.max(Quantity::zero())),
            Resolved::Absent(_) => return txn.finish_paying(&task, Err(StepDecision::Unable)),
        },
        _ => None,
    };
    let Some(locked) = lock(txn, &task, step, x.as_ref(), times.as_ref())? else {
        return txn.finish_paying(&task, Err(StepDecision::Unable));
    };
    // A cost paid as often as its payer chooses is offered to one who may pay
    // it once.
    let least = match step.times {
        Some(CostN::X) => lock(txn, &task, step, Some(&1.into()), None)?,
        _ => None,
    };
    if !can_pay(txn, payer, cost, least.as_ref().unwrap_or(&locked))? {
        return txn.finish_paying(&task, Err(StepDecision::Unable));
    }
    let asks_amount = step.asks_amount();
    let stack = txn.kernel_root()?.stack_id;
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    });
    let payment = Paying {
        for_: PayFor::Step { stack, resume },
        payer,
        // CR 107.3f: "any amount" asks for the amount alone; none is 0.
        stage: match asks_amount {
            true => PayStage::AnnounceX,
            false => PayStage::Offer,
        },
        cost: locked,
        hybrid: vec![],
        x,
        times,
        receipts: vec![],
    };
    // Nothing to choose: "sacrifice it. If you do".
    if step.must && payment.pick().is_none() && payment.cost.mana.is_none() {
        return settle(txn, &payment, vec![], None);
    }
    install(txn, payment);
    Ok(())
}

fn install(txn: &mut RulesTxn, payment: Paying) {
    txn.rules_mut().frame = Frame::Paying {
        payment: Box::new(payment),
    };
}

/// Settles `payment` with the objects and mana its payer picked.
fn settle(
    txn: &mut RulesTxn,
    payment: &Paying,
    selected: Vec<Vec<ObjectId>>,
    spending: Option<ManaUnits>,
) -> Result<(), String> {
    let task = payment.task(txn)?.clone();
    let (node, block) = txn.node_at(&task)?;
    let step = priced(node)?.clone();
    let frame = txn.kernel_root()?;
    let cause = txn.instruction_cause(frame, block)?;
    let source = txn.entry(frame.stack_id)?.source;
    let mana = match spending {
        Some(spending) => {
            let (due, use_on) = (payment.due(), payment.mana_use(txn)?);
            txn.validate_spending(payment.payer, &due, &use_on, &spending)?;
            Some(ProposedEvent::PayManaSelected {
                player: payment.payer,
                cost: use_on.due(&due),
                spending,
            })
        }
        None => None,
    };
    // CR 118.5: paying 0 life is no event.
    let terms: Vec<_> = (payment.cost.terms.iter())
        .filter(|term| term.life().is_none_or(Quantity::is_positive))
        .cloned()
        .collect();
    let bound = BoundPayment::new(
        &terms,
        source,
        payment.payer,
        cause,
        mana.into_iter().collect(),
        Quantity::zero(),
        PaymentBinding {
            selected,
            counter: None,
        },
    );
    let [order] = bound
        .orders(txn)
        .try_into()
        .map_err(|orders: Vec<_>| format!("a resolution payment with {} orders", orders.len()))?;
    let batch = bound.settle(txn, &order)?;
    txn.rules_mut().pending = None;
    let number = payment.x.clone().filter(|_| step.has_number());
    let payer = payment.payer;
    let paid = kir::Paid {
        payer,
        batch,
        number,
    };
    txn.finish_paying(&task, Ok(paid))
}

/// CR 402.3: the public part of an answer to an offer.
fn answered(txn: &mut RulesTxn, payment: &Paying, accepted: bool) -> Result<(), String> {
    let task = payment.task(txn)?.clone();
    let node = txn.node_at(&task)?.0.clone();
    let x = (payment.x.as_ref()).filter(|_| accepted && node.payer_chooses_x());
    kir::optional_answered(txn, &task, &node, payment.payer, accepted, x)
}

fn refuse(txn: &mut RulesTxn, payment: &Paying, why: StepDecision) -> Result<(), String> {
    txn.rules_mut().pending = None;
    let task = payment.task(txn)?.clone();
    txn.finish_paying(&task, Err(why))
}

fn candidates(
    txn: &RulesTxn,
    payment: &Paying,
    cost: &ChosenObjectCost,
) -> Result<Vec<ObjectId>, String> {
    let source = txn.entry(txn.kernel_root()?.stack_id)?.source;
    txn.eligible_cost_objects(payment.payer, source, cost, false)
}

/// `None` when the offer has lapsed: its payer left, or a departure took the
/// last permanent that could pay (CR 800.4a).
pub(in crate::engine) fn request(
    txn: &RulesTxn,
    payment: &Paying,
) -> Result<Option<Decision<Rules>>, String> {
    if !txn.is_live(payment.payer) {
        return Ok(None);
    }
    let step = payment.step(txn)?;
    let decline = Candidate::Flag {
        flag: Flag::Decline,
    };
    Ok(Some(match payment.stage {
        PayStage::Offer => {
            let mut offered = if let Some(cost) = payment.pick() {
                let objects = candidates(txn, payment, cost)?;
                if objects.is_empty() && !cost.action.takes_hand_cards() {
                    return Ok(None);
                }
                (objects.into_iter())
                    .map(|object| Candidate::Object { object })
                    .collect()
            } else if let Some(symbol) = payment.symbol(step) {
                symbol.colors.iter().map(|&half| outcome(half)).collect()
            } else {
                vec![Candidate::Flag { flag: Flag::Accept }]
            };
            if step.must {
                return Ok(Some(txn.pick(
                    payment.payer,
                    Reason::Sacrifice,
                    offered,
                    1,
                    1,
                )));
            }
            match payment.pick() {
                Some(_) => offered.insert(0, decline),
                None => offered.push(decline),
            }
            txn.pick(payment.payer, Reason::OptionalEffect, offered, 1, 1)
        }
        // CR 107.3f: any nonnegative X up to the printed maximum; whether
        // it can be paid is the mana window's question (CR 118.12).
        PayStage::AnnounceX => txn.decision(
            payment.payer,
            Reason::AnnounceX,
            vec![],
            Shape::Number {
                min: Quantity::zero(),
                max: payment.most(txn, step)?,
            },
        ),
        // CR 608.2d, 118.12: the payment belongs to the resolving entry,
        // unnamed once that entry has left the stack (detached).
        PayStage::Mana | PayStage::Spend => {
            let PayFor::Step { stack, .. } = payment.for_;
            txn.payment_decision(
                payment.payer,
                (txn.state.rules.stack.iter())
                    .any(|entry| entry.id == stack)
                    .then_some(PaymentAnchor::Stack { stack }),
                payment.due(),
                None,
                None,
                payment.stage == PayStage::Mana,
            )?
        }
    }))
}

/// CR 107.4e-f: one half of a hybrid symbol, as it is offered.
fn outcome(half: HybridPayment) -> Candidate<Rules> {
    let mut cost = ManaCost::default();
    half.add_to(&mut cost);
    Candidate::CostOutcome {
        cost,
        life: payments::phyrexian_life(&[half]),
    }
}

pub(in crate::engine) fn step(txn: &mut RulesTxn, mut payment: Paying) -> Result<(), String> {
    let step = &payment.step(txn)?.clone();
    let Some(input) = txn.rules_mut().pending.take() else {
        return refuse(txn, &payment, StepDecision::Unable);
    };
    match (&input.answer, payment.stage) {
        (Answer::Pick { .. }, PayStage::Offer) => {
            match input.one()? {
                Candidate::Flag {
                    flag: Flag::Decline,
                } if !step.must => {
                    answered(txn, &payment, false)?;
                    // CR 118.3: declining a private offer with no eligible
                    // card is being unable to pay.
                    let able = match payment.pick() {
                        Some(cost) => !candidates(txn, &payment, cost)?.is_empty(),
                        None => true,
                    };
                    let why = match able {
                        true => StepDecision::Declined,
                        false => StepDecision::Unable,
                    };
                    return refuse(txn, &payment, why);
                }
                Candidate::Flag { flag: Flag::Accept }
                    if payment.pick().is_none() && payment.symbol(step).is_none() => {}
                Candidate::Object { object } if let Some(cost) = payment.pick() => {
                    if !candidates(txn, &payment, cost)?.contains(object) {
                        return Err("ineligible object payment".into());
                    }
                    answered(txn, &payment, true)?;
                    return settle(txn, &payment, vec![vec![*object]], None);
                }
                chosen @ Candidate::CostOutcome { .. }
                    if let Some(half) = (payment.symbol(step)).and_then(|symbol| {
                        symbol.colors.iter().find(|h| outcome(**h) == *chosen)
                    }) =>
                {
                    payment.hybrid.push(*half);
                }
                _ => return Err("invalid payment choice".into()),
            }
            payment.stage = if payment.symbol(step).is_some() {
                PayStage::Offer
            } else if step.chooses_x() {
                PayStage::AnnounceX
            } else if payment.cost.mana.is_some() {
                PayStage::Mana
            } else {
                answered(txn, &payment, true)?;
                return settle(txn, &payment, vec![], None);
            };
        }
        (Answer::Number { value }, PayStage::AnnounceX) => {
            if value.is_zero() && step.asks_amount() {
                answered(txn, &payment, false)?;
                return refuse(txn, &payment, StepDecision::Declined);
            }
            let task = payment.task(txn)?;
            payment.cost = lock(txn, task, step, Some(value), payment.times.as_ref())?
                .ok_or("an X no price holds")?;
            payment.x = Some(value.clone());
            payment.stage = PayStage::Mana;
        }
        (
            Answer::Pay {
                pay: PayAnswer::Activate { source, .. },
            },
            PayStage::Mana,
        ) => {
            let object = input.mana_source(*source)?;
            let payment = Box::new(payment);
            return txn.begin_payment_mana(&input, object, Frame::Paying { payment });
        }
        (
            Answer::Pay {
                pay:
                    PayAnswer::Finish {
                        undo_on_failure: undo,
                    },
            },
            PayStage::Mana,
        ) => {
            if !txn.can_pay_for(payment.payer, &payment.due(), payment.mana_use(txn)?)? {
                return abandon(txn, &payment, *undo, false);
            }
            payment.stage = PayStage::Spend;
        }
        (Answer::Pay { pay }, PayStage::Spend) => {
            let spending = txn.selected_mana(payment.payer, &payment.mana_use(txn)?, pay)?;
            answered(txn, &payment, true)?;
            return settle(txn, &payment, vec![], Some(spending));
        }
        _ => return Err("payment input invariant".into()),
    }
    install(txn, payment);
    Ok(())
}

/// CR 118.12, 734.1: a started payment the payer may decline can be
/// cancelled; a required one cannot.
pub(in crate::engine) fn cancellable(txn: &RulesTxn, payment: &Paying) -> Result<bool, String> {
    Ok(payment.stage != PayStage::Offer && !payment.step(txn)?.must)
}

/// CR 734.1: an abandoned payment reverses its mana activations when `undo`
/// asks; `declined` is the payer's choice not to pay (CR 118.12), otherwise
/// they could not.
pub(in crate::engine) fn abandon(
    txn: &mut RulesTxn,
    payment: &Paying,
    undo: bool,
    declined: bool,
) -> Result<(), String> {
    if undo && txn.is_live(payment.payer) {
        txn.undo_mana_receipts(payment.payer, &payment.receipts)?;
    }
    if declined {
        answered(txn, payment, false)?;
        return refuse(txn, payment, StepDecision::Declined);
    }
    refuse(txn, payment, StepDecision::Unable)
}

/// A paid mana ability owns its remaining production/damage even if the
/// payer or counter target leaves. Keep completed activations and abandon
/// unpaid windows. Losing the resolving source alone leaves the offer intact.
pub(in crate::engine) fn revalidate_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::Paying { payment } =
        frame::retained_effect_frame(&txn.state.rules.frames, &txn.state.rules.frame)
    else {
        return Ok(());
    };
    let payer = txn.control_players(payment.task(txn)?, &payment.step(txn)?.who)?;
    if payer == [payment.payer] && txn.is_live(payment.payer) {
        return Ok(());
    }
    match &txn.state.rules.frame {
        Frame::ManaAbility { activation }
            if activation.paid_source().is_some() && txn.is_live(activation.player) =>
        {
            return Ok(());
        }
        Frame::ManaAbility { .. } | Frame::ManaSourceChoice { .. } | Frame::Paying { .. } => {}
        _ => return Ok(()),
    }
    let payment = payment.clone();
    refuse(txn, &payment, StepDecision::Unable)
}

pub(crate) fn validate(txn: &RulesTxn, payment: &Paying) -> Result<(), String> {
    let root = txn.kernel_root()?;
    txn.validate_resolving(root)?;
    let PayFor::Step { stack, .. } = payment.for_;
    let task = payment.task(txn)?;
    let step = payment.step(txn)?;
    let cost = sole(step)?;
    let everyone = (0..4).all(|seat| txn.is_live(PlayerId(seat)));
    let early = matches!(payment.stage, PayStage::Offer | PayStage::AnnounceX);
    // CR 608.2h: once the mana window opens, a mana ability can change the
    // board an amount was read from; so can a departure at any time. Only
    // printed numbers are compared then.
    let exact = early && everyone;
    let mut expected = lock(txn, task, step, payment.x.as_ref(), payment.times.as_ref())?
        .ok_or("a payment no price holds")?;
    if !exact
        && let (Some(price), Some(expected), Some(mana)) =
            (&cost.mana, &mut expected.mana, &payment.cost.mana)
        && price.plus.is_some()
    {
        expected.generic = mana.generic.clone();
    }
    if !exact {
        for (expected, term) in expected.terms.iter_mut().zip(&payment.cost.terms) {
            if let (CostTerm::PayLife { amount }, CostTerm::PayLife { amount: saved }) =
                (expected, term)
            {
                *amount = saved.clone();
            }
        }
    }
    let x_fits = match &cost.x {
        None => payment.x.is_none(),
        // CR 107.3f: the chosen X, which no board change moves and whose
        // maximum cannot fall while its payer pays.
        Some(CostX::Chosen { .. }) => match (&payment.x, early) {
            (x, true) => x.is_none(),
            (Some(x), false) => payment.most(txn, step)?.is_none_or(|most| *x <= most),
            (None, false) => false,
        },
        Some(CostX::Is(amount)) => {
            payment.x.is_some()
                && (!exact
                    || match txn.evaluated_amount(task, amount)? {
                        Resolved::Present(x) => Some(x.max(Quantity::zero())) == payment.x,
                        Resolved::Absent(_) => false,
                    })
        }
    };
    let times_fit = match &step.times {
        Some(CostN::Is(times)) => {
            payment.times.is_some()
                && (!exact || Some(txn.control_amount(task, times)?) == payment.times)
        }
        _ => payment.times.is_none(),
    };
    let symbols = cost.mana.as_ref().map_or(&[][..], |mana| &mana.hybrid);
    let hybrid_fits = (payment.hybrid.iter().enumerate())
        .all(|(i, half)| !symbols.is_empty() && symbols[i % symbols.len()].colors.contains(half))
        && (payment.stage == PayStage::Offer || payment.symbol(step).is_none())
        && payment.hybrid.len()
            <= symbols.len()
                * payment
                    .times
                    .as_ref()
                    .map_or(1, |n| n.to_usize().unwrap_or(0));
    if stack != root.stack_id
        || expected != payment.cost
        || !(x_fits && times_fit && hybrid_fits)
        || early && !payment.receipts.is_empty()
        || !early && payment.cost.mana.is_none()
        || payment.stage == PayStage::AnnounceX && !step.chooses_x()
        || txn.control_players(task, &step.who)? != [payment.payer]
        || payment.receipts.iter().any(|r| r.player != payment.payer)
    {
        return Err("payment binding invariant".into());
    }
    txn.validate_mana_receipt_conditions(&payment.receipts)?;
    if txn.paying().is_some()
        && txn.is_live(payment.payer)
        && payment.stage == PayStage::Spend
        && !txn.can_pay_for(payment.payer, &payment.due(), payment.mana_use(txn)?)?
    {
        return Err("unavailable payment".into());
    }
    Ok(())
}
