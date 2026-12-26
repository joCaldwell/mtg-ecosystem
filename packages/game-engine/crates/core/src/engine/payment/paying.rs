//! CR 118.3, 118.12, 605.3a, 608.2g-h, 107.3f: one player asked for a cost
//! that has no announcement of its own, from the offer to the settled batch.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::price::{can_pay, lock, number};
use super::purpose::go_on;
use super::*;
use crate::engine::kir::Task;
use chosen_cost::counters::{self, Taken, Taking};
use mtg_contracts::kir::{Cost, CostN, CostX, Node, Pay, Resolved, StepDecision};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PayStage {
    /// CR 508.1g: the optional costs of the chosen attackers.
    Options,
    /// CR 118.12b: which of several costs, if any.
    Which,
    /// Whether to pay, and how each hybrid symbol is paid (CR 107.4e). A cost
    /// that is one object is offered as the pick of it.
    Offer,
    /// CR 118.13, 601.2f: how each hybrid symbol of a cost its payer already
    /// chose to pay is paid.
    Hybrid,
    /// CR 107.3f: the payer chooses the X nothing else defined.
    AnnounceX,
    /// Mana abilities may be activated (CR 605.3a).
    Mana,
    Spend,
    /// CR 601.2h, 608.2g: the things the next term takes.
    Things,
    /// CR 601.2h: which counters come off the chosen permanents.
    Counters,
    /// CR 701.9b: the cards the next term takes, drawn at random.
    Draw,
    /// CR 601.2h: the order in which the terms are paid.
    Order,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paying {
    #[serde(rename = "purpose")]
    pub(in crate::engine) for_: PayFor,
    pub payer: PlayerId,
    pub(in crate::engine) stage: PayStage,
    /// CR 118.12b: the one of several costs its payer chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    which: Option<u8>,
    /// Nothing while one of several is still to be chosen.
    cost: LockedCost,
    /// CR 107.4e: one announced half per hybrid symbol, as often as it is paid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hybrid: Vec<HybridPayment>,
    /// CR 107.3: the price's X once it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) x: Option<Quantity>,
    /// CR 702.24a: how many times the cost is paid, fixed as it was offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    times: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::engine) receipts: Vec<ManaActivationReceipt>,
    /// The mana to spend, once it is selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spending: Option<ManaUnits>,
    /// What each term that names things takes, as picked so far.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    picked: Vec<Vec<ObjectId>>,
    /// The counters its term takes off chosen permanents, as far as chosen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    taken: Vec<Taken>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    draw: Option<SeatSampleProgress>,
    /// CR 101.4: who is asked after this payer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    left: Vec<PlayerId>,
    /// CR 101.4, 608.2f: those asked before who will pay, each with all they
    /// chose. Everyone who does pays at once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    agreed: Vec<Agreed>,
}

/// One who will pay once everyone was asked, and the order of the terms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Agreed {
    payment: Paying,
    order: Vec<u8>,
}

impl Agreed {
    /// CR 118.3, 800.4a: one who left since, or whose choice did, pays
    /// nothing.
    fn stands(&self, txn: &RulesTxn) -> bool {
        txn.is_live(self.payment.payer)
            && bound(txn, &self.payment).is_ok_and(|payment| payment.stands(txn))
    }
}

/// CR 118.12: the price the step `node` asks for.
fn priced(node: &Node) -> Result<&Pay, String> {
    match node {
        Node::Pay(pay) => Ok(pay),
        _ => Err("a step without a price".into()),
    }
}

impl Paying {
    fn new(for_: PayFor, payer: PlayerId, left: Vec<PlayerId>, agreed: Vec<Agreed>) -> Self {
        Self {
            for_,
            payer,
            stage: PayStage::Offer,
            which: None,
            cost: LockedCost::default(),
            hybrid: vec![],
            x: None,
            times: None,
            receipts: vec![],
            spending: None,
            picked: vec![],
            taken: vec![],
            draw: None,
            left,
            agreed,
        }
    }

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

    /// CR 101.4: the permanents those asked before pay with, which everyone
    /// asked after them knows. A card in a hand stays hidden (CR 402.3).
    pub(in crate::engine) fn public_picks(&self, txn: &RulesTxn) -> Vec<(PlayerId, ObjectId)> {
        let of = |payer: &Agreed| {
            let picked = payer.payment.picked.concat().into_iter();
            let player = payer.payment.payer;
            picked.map(move |object| (player, object))
        };
        (self.agreed.iter().flat_map(of))
            .filter(|(_, object)| txn.is_battlefield_object(*object))
            .collect()
    }

    pub(in crate::engine) fn producing(&self, player: PlayerId) -> bool {
        self.stage == PayStage::Mana && self.payer == player
    }

    /// CR 119.4: the life its Phyrexian symbols pay.
    pub(in crate::engine) fn life(&self) -> Quantity {
        payments::phyrexian_life(&self.hybrid)
    }

    /// CR 119.4, 601.2h: whether life and mana are both there.
    pub(in crate::engine) fn funded(&self, txn: &RulesTxn) -> Result<bool, String> {
        Ok(self.stands(txn)
            && txn.can_pay_for(self.payer, &self.due(), self.mana_use(txn)?)?
            && txn.can_pay_life(self.payer, &self.life())?)
    }

    /// What the resolving step asks for; nothing else asks for a payment.
    fn step<'a>(&self, txn: &'a RulesTxn) -> Result<Option<&'a Pay>, String> {
        match self.for_ {
            PayFor::Step { .. } => priced(self.node(txn)?).map(Some),
            _ => Ok(None),
        }
    }

    /// CR 118.3c, 608.2c: its payer can't decline a required price once the
    /// mana for it is in their pool; they may always leave mana unmade.
    fn must(&self, txn: &RulesTxn) -> Result<bool, String> {
        if !self.step(txn)?.is_some_and(|step| step.must) {
            return Ok(false);
        }
        Ok(self.cost.mana.is_none() || self.spending.is_some() || self.funded(txn)?)
    }

    fn asks_amount(&self, txn: &RulesTxn) -> Result<bool, String> {
        Ok(self.step(txn)?.is_some_and(Pay::asks_amount))
    }

    /// CR 107.3f: its amount is how often the price is paid, not its X.
    fn asks_times(&self, txn: &RulesTxn) -> Result<bool, String> {
        Ok(self
            .step(txn)?
            .is_some_and(|step| step.times == Some(CostN::X)))
    }

    /// The one cost this pays.
    pub(super) fn price<'a>(&'a self, txn: &'a RulesTxn) -> Result<&'a Cost, String> {
        if let Some(price) = self.for_.price() {
            return Ok(price);
        }
        let step = priced(self.node(txn)?)?;
        let chosen = match step.price.0.len() {
            1 => Some(0),
            _ => self.which.map(usize::from),
        };
        let cost = chosen.and_then(|index| step.price.0.get(index));
        Ok(cost.ok_or("a payment without its cost")?)
    }

    fn symbols<'a>(&'a self, txn: &'a RulesTxn) -> &'a [ColorHybridSymbol] {
        let mana = self.price(txn).ok().and_then(|cost| cost.mana.as_ref());
        mana.map_or(&[], |mana| &mana.hybrid)
    }

    /// How many hybrid symbols are announced in all.
    fn announced(&self, txn: &RulesTxn) -> usize {
        let times = (self.times.as_ref()).map_or(1, |n| n.to_usize().unwrap_or(0));
        self.symbols(txn).len() * times
    }

    /// The next hybrid symbol to announce.
    fn symbol<'a>(&'a self, txn: &'a RulesTxn) -> Option<&'a ColorHybridSymbol> {
        let (symbols, next) = (self.symbols(txn), self.hybrid.len());
        (next < self.announced(txn)).then(|| &symbols[next % symbols.len()])
    }

    /// CR 107.3f: its payer still has to choose its X.
    fn wants_x(&self, txn: &RulesTxn) -> Result<bool, String> {
        let chosen = matches!(self.price(txn)?.x, Some(CostX::Chosen { .. }));
        Ok(chosen && self.x.is_none())
    }

    /// The step that counts its numbers, if one does.
    fn counted<'a>(&self, txn: &'a RulesTxn) -> Option<&'a Task> {
        self.task(txn).ok()
    }

    /// What its price comes to with `x`.
    fn locked(&self, txn: &RulesTxn, x: Option<&Quantity>) -> Result<Option<LockedCost>, String> {
        let times = match self.asks_times(txn)? {
            true => Some(x.cloned().unwrap_or_default()),
            false => self.times.clone(),
        };
        lock(txn, self.counted(txn), self.price(txn)?, x, times.as_ref())
    }

    /// The one object that is the whole cost: picking it is the answer.
    fn pick(&self) -> Option<&Things> {
        match self.cost.terms.as_slice() {
            [term] if self.cost.mana.is_none() => {
                (term.things()).filter(|cost| cost.count() == Some(1) && !cost.random)
            }
            _ => None,
        }
    }

    /// The term that names the next things to pick.
    pub(in crate::engine) fn asked(&self) -> Option<&Things> {
        self.cost
            .terms
            .iter()
            .filter_map(CostTerm::things)
            .filter(|cost| !cost.takes_all())
            .nth(self.picked.len())
    }

    /// The term that takes counters off chosen permanents, while its payer
    /// still has to choose some.
    fn asked_counters(&self) -> Option<&LockedTerm> {
        let open = self.taken.is_empty() || self.taken.iter().any(|row| row.kind.is_none());
        (self.cost.terms.iter()).find(|term| open && term.takes_counters())
    }

    /// CR 118.10, 601.2h: what may be picked for [`Self::asked`], leaving the
    /// later terms payable.
    fn choices(&self, txn: &RulesTxn) -> Result<Vec<ObjectId>, String> {
        Ok(self.open_choices(txn)?.objects)
    }

    /// Include the pools reserved for later terms of this payment.
    fn open_choices(&self, txn: &RulesTxn) -> Result<chosen_cost::Choices, String> {
        let source = self.source(txn)?;
        let terms: Vec<_> = (self.cost.terms.iter())
            .filter(|term| term.things().is_some())
            .map(|term| (term.clone(), None))
            .collect();
        chosen_cost::open_choices(txn, (self.payer, source), false, &terms, &self.picked)
    }

    pub(in crate::engine) fn random_stream(&self) -> Option<u64> {
        self.draw.as_ref().map(|draw| draw.stream)
    }

    pub(in crate::engine) fn node<'a>(&self, txn: &'a RulesTxn) -> Result<&'a Node, String> {
        Ok(txn.node_at(self.task(txn)?)?.0)
    }

    /// CR 107.3f: the most X the payer may choose, read now; `None` when
    /// nothing limits it.
    fn most(&self, txn: &RulesTxn) -> Result<Option<Quantity>, String> {
        let cost = self.price(txn)?;
        let printed = match &cost.x {
            Some(CostX::Chosen {
                most: Some(most), ..
            }) => Some(number(txn, self.counted(txn), most)?),
            _ => None,
        };
        // CR 118.3: no one has the mana for more symbols than a price holds.
        let held = (self.asks_times(txn)?)
            .then(|| cost.mana.as_ref().map_or(0, |mana| mana.base.colored.len()))
            .and_then(|symbols| ManaCost::MAX_REPEATED_COLORED.checked_div(symbols))
            .map(|most| Quantity::from_u64(most as u64));
        // CR 118.3, 119.4: nor pays more life or counters than they have.
        let has = match cost.terms.as_slice() {
            [CostTerm::Life(CostN::X)] => {
                let player = txn.state.rules.players.get(usize::from(self.payer.0));
                Some((player.ok_or("missing life payer")?.life.clone()).max(Quantity::zero()))
            }
            [CostTerm::Player { kind, n: CostN::X }] => {
                Some(txn.player_counter_total(self.payer, Some(*kind)))
            }
            _ => None,
        };
        Ok(printed.into_iter().chain(held).chain(has).min())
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
        (payment.symbol(self))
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

/// CR 101.4, 118.12, 608.2d, 608.2h: offers the price of the step `task`
/// performs to each of `payers` in turn, or records that none can pay it.
pub(in crate::engine) fn begin(
    txn: &mut RulesTxn,
    task: Task,
    payers: Vec<PlayerId>,
) -> Result<(), String> {
    let stack = txn.kernel_root()?.stack_id;
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    });
    let for_ = PayFor::Step { stack, resume };
    next_payer(txn, for_, payers, vec![], StepDecision::Unable)
}

/// CR 116.2, 508.1h, 509.1d: `payer` starts to pay for what they chose to do.
pub(in crate::engine) fn begin_own(
    txn: &mut RulesTxn,
    for_: PayFor,
    payer: PlayerId,
) -> Result<(), String> {
    let mut payment = Paying::new(for_, payer, vec![], vec![]);
    priced_now(txn, &mut payment)?
        .then_some(())
        .ok_or("a price nobody can pay")?;
    if (payment.declaration()).is_some_and(|declaration| declaration.offers_options()) {
        payment.stage = PayStage::Options;
        install(txn, payment);
        return Ok(());
    }
    advance(txn, payment)
}

/// Asks the first of `left` who can pay. With no one left all who `agreed`
/// pay, and the step is over: accepted when someone paid, and else what the
/// last one did, `why`.
fn next_payer(
    txn: &mut RulesTxn,
    for_: PayFor,
    mut left: Vec<PlayerId>,
    mut agreed: Vec<Agreed>,
    mut why: StepDecision,
) -> Result<(), String> {
    let resume = for_.resume().ok_or("a payment no effect asks for")?;
    let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
        return Err("missing payment step".into());
    };
    agreed.retain(|payer| payer.stands(txn));
    while !left.is_empty() {
        let payer = left.remove(0);
        if !txn.is_live(payer) {
            continue;
        }
        let payment = Paying::new(for_.clone(), payer, left.clone(), agreed.clone());
        if let Some(payment) = offered(txn, payment)? {
            // Nothing to choose: "sacrifice it. If you do".
            if payment.must(txn)? {
                return advance(txn, payment);
            }
            install(txn, payment);
            return Ok(());
        }
        why = StepDecision::Unable;
    }
    if agreed.is_empty() {
        let why = match why {
            StepDecision::Accepted => StepDecision::Unable,
            why => why,
        };
        return txn.finish_paying(&task, why);
    }
    pay_all(txn, &task, &agreed)?;
    txn.finish_paying(&task, StepDecision::Accepted)
}

/// CR 101.4, 608.2f: everyone who chose to pay does, at once, and the step's
/// entry says who and with what.
fn pay_all(txn: &mut RulesTxn, task: &Task, agreed: &[Agreed]) -> Result<(), String> {
    let mut payments = vec![];
    for Agreed { payment, order } in agreed {
        payments.push((bound(txn, payment)?.bound_in(txn, order)?, order.as_slice()));
    }
    let batch = match payments.as_slice() {
        [(bound, order)] => bound.settle(txn, order)?,
        payments => BoundPayment::settle_together(txn, payments)?,
    };
    let node = txn.node_at(task)?.0;
    let number = priced(node)?.has_number();
    let last = agreed.last().ok_or("nobody pays")?;
    let paid = kir::Paid {
        payers: agreed.iter().map(|payer| payer.payment.payer).collect(),
        each: priced(node)?.each_decides(),
        batch,
        number: last.payment.x.clone().filter(|_| number),
    };
    txn.record_paid(task, paid)
}

/// CR 118.3: `payment` as its payer is asked, `None` when they can't pay.
fn offered(txn: &RulesTxn, mut payment: Paying) -> Result<Option<Paying>, String> {
    let step = payment.step(txn)?.ok_or("a payment no effect asks for")?;
    if step.price.0.len() > 1 {
        let costs = payable(txn, &payment)?;
        match costs.as_slice() {
            [] => return Ok(None),
            [(index, _)] => payment.which = Some(*index),
            _ => {
                payment.stage = PayStage::Which;
                return Ok(Some(payment));
            }
        }
    }
    payment.times = match &step.times {
        Some(CostN::Is(times)) => Some(txn.amount(payment.task(txn)?, times)?),
        _ => None,
    };
    if !priced_now(txn, &mut payment)? {
        return Ok(None);
    }
    // A cost paid as often as its payer chooses is offered to one who may pay
    // it once.
    let least = match step.asks_amount() {
        true => payment.locked(txn, Some(&1.into()))?,
        false => None,
    };
    let (source, cost) = (payment.source(txn)?, payment.price(txn)?);
    let locked = least.as_ref().unwrap_or(&payment.cost);
    if !can_pay(txn, payment.payer, source, cost, locked)? {
        return Ok(None);
    }
    // CR 107.3f: "any amount" asks for the amount alone; none is 0.
    if step.asks_amount() {
        payment.stage = PayStage::AnnounceX;
    }
    Ok(Some(payment))
}

/// CR 601.2f, 608.2h: locks what its price comes to, with the X its text
/// gives; false when nobody can pay that.
fn priced_now(txn: &RulesTxn, payment: &mut Paying) -> Result<bool, String> {
    let x = match (&payment.price(txn)?.x, payment.counted(txn)) {
        // CR 107.1b: never below zero.
        (Some(CostX::Is(amount)), Some(task)) => match txn.number(task, amount)? {
            Resolved::Present(x) => Some(x.max(Quantity::zero())),
            Resolved::Absent(_) => return Ok(false),
        },
        (Some(CostX::Is(amount)), None) => Some(number(txn, None, amount)?),
        _ => None,
    };
    let Some(cost) = payment.locked(txn, x.as_ref())? else {
        return Ok(false);
    };
    (payment.x, payment.cost) = (x, cost);
    Ok(true)
}

/// CR 118.12b: which of several costs its payer can pay, and what each comes
/// to.
fn payable(txn: &RulesTxn, payment: &Paying) -> Result<Vec<(u8, LockedCost)>, String> {
    let (step, source) = (payment.step(txn)?, payment.source(txn)?);
    let mut costs = vec![];
    for (index, cost) in (0..).zip(step.iter().flat_map(|step| &step.price.0)) {
        if let Some(locked) = lock(txn, payment.counted(txn), cost, None, None)?
            && can_pay(txn, payment.payer, source, cost, &locked)?
        {
            costs.push((index, locked));
        }
    }
    Ok(costs)
}

/// The next question of a payment its payer has agreed to, or the payment.
fn advance(txn: &mut RulesTxn, mut payment: Paying) -> Result<(), String> {
    payment.stage = if payment.symbol(txn).is_some() {
        match payment.for_ {
            PayFor::Step { .. } => PayStage::Offer,
            _ => PayStage::Hybrid,
        }
    } else if payment.wants_x(txn)? {
        PayStage::AnnounceX
    } else if payment.cost.mana.is_some() && payment.spending.is_none() {
        PayStage::Mana
    } else if let Some(cost) = payment.asked() {
        // CR 118.3: a mana ability may have used what this needs.
        if payment.choices(txn)?.len() < cost.least_count() {
            return abandon(txn, &payment, true, false);
        }
        match cost.random {
            true => PayStage::Draw,
            false => PayStage::Things,
        }
    } else if let Some(term) = payment.asked_counters() {
        let payer = (payment.payer, payment.source(txn)?);
        match counters::next(txn, payer, term, payment.taken.clone())? {
            Taking::Unpayable => return abandon(txn, &payment, true, false),
            Taking::Ask(taken) => payment.taken = taken,
            Taking::Settled(taken) => {
                payment.taken = taken;
                return advance(txn, payment);
            }
        }
        PayStage::Counters
    } else {
        // What it pays for is read from the frame as the batch is settled.
        payment.stage = PayStage::Order;
        if payment.declaration().is_some() {
            install(txn, payment.clone());
        }
        let orders = bound(txn, &payment)?.orders(txn);
        match orders.as_slice() {
            [] => return abandon(txn, &payment, true, false),
            [order] => return settle(txn, &payment, order),
            _ => PayStage::Order,
        }
    };
    install(txn, payment);
    Ok(())
}

fn install(txn: &mut RulesTxn, payment: Paying) {
    txn.rules_mut().frame = Frame::Paying {
        payment: Box::new(payment),
    };
}

/// `payment` with everything its payer chose.
fn bound(txn: &RulesTxn, payment: &Paying) -> Result<BoundPayment, String> {
    let (cause, then) = payment.completes(txn)?;
    let source = payment.source(txn)?;
    let mana = match &payment.spending {
        Some(spending) => {
            let (due, use_on) = (payment.due(), payment.mana_use(txn)?);
            txn.validate_spending(payment.payer, &due, &use_on, spending)?;
            Some(ProposedEvent::PayManaSelected {
                player: payment.payer,
                cost: use_on.due(&due),
                spending: spending.clone(),
            })
        }
        None => None,
    };
    // CR 118.5: paying 0 life or energy is no event.
    let terms: Vec<_> = (payment.cost.terms.iter())
        .filter(|term| {
            !matches!(term, CostTerm::Life(CostN::Is(n)) | CostTerm::Player { n: CostN::Is(n), .. }
                if n.is_zero())
        })
        .cloned()
        .collect();
    Ok(BoundPayment::new(
        &terms,
        source,
        payment.payer,
        cause,
        mana.into_iter().collect(),
        payment.life(),
        PaymentBinding {
            selected: match payment.taken.is_empty() {
                true => payment.picked.clone(),
                false => vec![counters::objects(&payment.taken)],
            },
            taken: payment.taken.clone(),
        },
    )
    .then(then))
}

/// The payer chose all of it: they pay once whoever is left was asked.
fn settle(txn: &mut RulesTxn, payment: &Paying, order: &[u8]) -> Result<(), String> {
    answered(txn, payment, true)?;
    let Some(step) = payment.step(txn)? else {
        bound(txn, payment)?.settle(txn, order)?;
        txn.rules_mut().pending = None;
        return go_on(txn, payment, true);
    };
    // CR 118.12a: "unless any player pays" is over once one does.
    let left = if step.first {
        vec![]
    } else {
        payment.left.clone()
    };
    let mut agreed = payment.agreed.clone();
    agreed.push(Agreed {
        payment: Paying {
            stage: PayStage::Order,
            left: vec![],
            agreed: vec![],
            ..payment.clone()
        },
        order: order.to_vec(),
    });
    next_payer(
        txn,
        payment.for_.clone(),
        left,
        agreed,
        StepDecision::Accepted,
    )?;
    txn.rules_mut().pending = None;
    Ok(())
}

/// CR 402.3: the public part of an answer to an offer.
fn answered(txn: &mut RulesTxn, payment: &Paying, accepted: bool) -> Result<(), String> {
    if payment.step(txn)?.is_none() {
        return Ok(());
    }
    let task = payment.task(txn)?.clone();
    let node = txn.node_at(&task)?.0.clone();
    let x = (payment.x.as_ref()).filter(|_| accepted && node.payer_chooses_x());
    kir::optional_answered(txn, &task, &node, payment.payer, accepted, x)
}

/// The payer doesn't pay: whoever is left is asked, or what they wanted to
/// do is taken back (CR 734.1).
fn refuse(txn: &mut RulesTxn, payment: &Paying, why: StepDecision) -> Result<(), String> {
    txn.rules_mut().pending = None;
    if payment.step(txn)?.is_none() {
        return go_on(txn, payment, false);
    }
    let (left, agreed) = (payment.left.clone(), payment.agreed.clone());
    next_payer(txn, payment.for_.clone(), left, agreed, why)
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
    let must = payment.must(txn)?;
    let decline = Candidate::Flag {
        flag: Flag::Decline,
    };
    Ok(Some(match payment.stage {
        PayStage::Options => {
            let declaration = payment.declaration().ok_or("no optional costs")?;
            return Ok(declaration.options(txn, payment.payer));
        }
        PayStage::Draw => return Ok(None),
        PayStage::Hybrid => txn.hybrid_pick(payment.payer, payment.symbols(txn))?,
        PayStage::Which => {
            let costs = payable(txn, payment)?;
            if costs.is_empty() {
                return Ok(None);
            }
            let mut offered = (costs.iter())
                .map(|(index, cost)| Candidate::CastOption {
                    option: u32::from(*index),
                    label: decision_context::cost_words(cost),
                    mana: None,
                    instead: false,
                    player: None,
                    source: None,
                })
                .collect::<Vec<_>>();
            if !must {
                offered.push(decline);
            }
            txn.pick(payment.payer, Reason::OptionalEffect, offered, 1, 1)
        }
        PayStage::Offer => {
            let mut offered = if payment.pick().is_some() {
                let objects = payment.choices(txn)?;
                if objects.is_empty() && !payment.pick().is_some_and(|c| c.takes_hand_cards()) {
                    return Ok(None);
                }
                (objects.into_iter())
                    .map(|object| Candidate::Object { object })
                    .collect()
            } else if let Some(symbol) = payment.symbol(txn) {
                symbol.colors.iter().map(|&half| outcome(half)).collect()
            } else {
                vec![Candidate::Flag { flag: Flag::Accept }]
            };
            match payment.pick() {
                Some(_) => offered.insert(0, decline),
                None => offered.push(decline),
            }
            txn.pick(payment.payer, Reason::OptionalEffect, offered, 1, 1)
        }
        PayStage::Things if let Some(total) = payment.asked().and_then(Things::total) => {
            let cost = payment.asked().ok_or("no things to pick")?;
            let asked = (payment.payer, chosen_cost::pick_reason(cost));
            let eligible = payment.open_choices(txn)?;
            return chosen_cost::total_pick(txn, asked, eligible, total, None);
        }
        PayStage::Things => {
            let cost = payment.asked().ok_or("no things to pick")?;
            let count = cost.least_count();
            let objects = payment.choices(txn)?;
            if objects.len() < count {
                return Ok(None);
            }
            let reason = match (must, cost.act) {
                (true, Act::Sacrifice) => Reason::Sacrifice,
                _ => chosen_cost::pick_reason(cost),
            };
            txn.pick_objects(payment.payer, reason, objects, count)
        }
        PayStage::Counters => {
            let term = payment.asked_counters().ok_or("no counters to remove")?;
            let payer = (payment.payer, payment.source(txn)?);
            return counters::request(txn, payer, term, &payment.taken);
        }
        PayStage::Order => {
            let bound = bound(txn, payment)?;
            let orders = bound.orders(txn);
            if orders.is_empty() {
                return Ok(None);
            }
            bound.decision(txn, orders)
        }
        // CR 107.3f: any nonnegative X up to the printed maximum; whether
        // it can be paid is the mana window's question (CR 118.12).
        PayStage::AnnounceX => txn.decision(
            payment.payer,
            Reason::AnnounceX,
            vec![],
            Shape::Number {
                min: Quantity::zero(),
                max: payment.most(txn)?,
            },
        ),
        PayStage::Mana | PayStage::Spend => txn.payment_decision(
            payment.payer,
            payment.anchor(txn),
            payment.due(),
            payment.for_.price().map(|_| payment.life()),
            None,
            payment.stage == PayStage::Mana,
        )?,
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
    let input = txn.rules_mut().pending.take();
    if payment.stage == PayStage::Options
        && let PayFor::Declaration(declaration) = &mut payment.for_
    {
        // CR 508.1g-h: the optional costs are locked before the total cost.
        let moot = declaration.options(txn, payment.payer).is_none();
        let picked = match &input {
            Some(input) if !moot => input.objects()?,
            _ => vec![],
        };
        declaration.choose(&picked);
        return advance(txn, payment);
    }
    if payment.stage == PayStage::Draw && txn.is_live(payment.payer) {
        // CR 701.9b: one word a step. The cards are saved before they are
        // discarded, so a replacement choice repeats the same payment.
        if payment.asked().is_none() {
            return advance(txn, payment);
        }
        let count = Quantity::from(payment.asked().ok_or("nothing to draw")?.least_count() as i64);
        let pool = payment.choices(txn)?;
        if let Some(drawn) =
            txn.advance_seat_sample(payment.payer, pool, &count, &mut payment.draw)?
        {
            payment.picked.push(drawn);
        }
        install(txn, payment);
        return Ok(());
    }
    let Some(input) = input else {
        return refuse(txn, &payment, StepDecision::Unable);
    };
    if input.player != payment.payer {
        return Err("payment input from another player".into());
    }
    let must = payment.must(txn)?;
    match (&input.answer, payment.stage) {
        (Answer::Pick { .. }, PayStage::Which) => match input.one()? {
            Candidate::Flag {
                flag: Flag::Decline,
            } if !must => {
                answered(txn, &payment, false)?;
                return refuse(txn, &payment, StepDecision::Declined);
            }
            Candidate::CastOption { option, .. } => {
                let (index, cost) = (payable(txn, &payment)?.into_iter())
                    .find(|(index, _)| u32::from(*index) == *option)
                    .ok_or("a cost that was not offered")?;
                payment.which = Some(index);
                payment.cost = cost;
            }
            _ => return Err("invalid payment choice".into()),
        },
        (Answer::Pick { .. }, PayStage::Offer) => match input.one()? {
            Candidate::Flag {
                flag: Flag::Decline,
            } if !must => {
                answered(txn, &payment, false)?;
                // CR 118.3: declining a private offer with no eligible
                // card is being unable to pay.
                let able = payment.pick().is_none() || !payment.choices(txn)?.is_empty();
                let why = match able {
                    true => StepDecision::Declined,
                    false => StepDecision::Unable,
                };
                return refuse(txn, &payment, why);
            }
            Candidate::Flag { flag: Flag::Accept }
                if payment.pick().is_none() && payment.symbol(txn).is_none() => {}
            Candidate::Object { object } if payment.pick().is_some() => {
                if !payment.choices(txn)?.contains(object) {
                    return Err("ineligible object payment".into());
                }
                payment.picked.push(vec![*object]);
            }
            chosen @ Candidate::CostOutcome { .. }
                if let Some(half) = (payment.symbol(txn))
                    .and_then(|symbol| symbol.colors.iter().find(|h| outcome(**h) == *chosen)) =>
            {
                payment.hybrid.push(*half);
            }
            _ => return Err("invalid payment choice".into()),
        },
        (Answer::Pick { .. }, PayStage::Things) => {
            let mut picked = input.objects()?;
            picked.sort_unstable();
            let cost = payment.asked().ok_or("no things to pick")?;
            let choices = payment.choices(txn)?;
            let enough = match cost.total() {
                Some(total) => chosen_cost::reaches(txn, &picked, total, None)?,
                None => picked.len() == cost.locked_count()? as usize,
            };
            if !enough || !picked.iter().all(|id| choices.contains(id)) {
                return Err("ineligible object payment".into());
            }
            payment.picked.push(picked);
        }
        (_, PayStage::Counters) => {
            let term = payment.asked_counters().ok_or("no counters to remove")?;
            payment.taken = counters::answer(&input, term, payment.taken.clone())?;
        }
        (Answer::Pick { .. }, PayStage::Order) => {
            let Candidate::CostTerm { order } = input.one()? else {
                return Err("expected cost order".into());
            };
            let orders = bound(txn, &payment)?.orders(txn);
            validate_order_representative(&orders, Some(order))?;
            return settle(txn, &payment, order);
        }
        (Answer::Number { value }, PayStage::AnnounceX) => {
            if value.is_zero() && payment.asks_amount(txn)? {
                answered(txn, &payment, false)?;
                return refuse(txn, &payment, StepDecision::Declined);
            }
            payment.cost = (payment.locked(txn, Some(value))?).ok_or("an X no price holds")?;
            payment.x = Some(value.clone());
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
            if !payment.funded(txn)? {
                return abandon(txn, &payment, *undo, false);
            }
            payment.stage = PayStage::Spend;
            install(txn, payment);
            return Ok(());
        }
        (_, PayStage::Hybrid) => {
            let symbols = payment.symbols(txn);
            let halves = input.hybrid_colors(symbols)?;
            stack_costs::validate_hybrid_choice(symbols, &halves)?;
            payment.hybrid = halves;
            // CR 508.1i, 509.1e: mana abilities come before the payment.
            let asks_mana = payment.due() != zero_mana_cost();
            if !chosen_cost::life_in_reach(txn, payment.payer, &payment.life(), asks_mana)? {
                return abandon(txn, &payment, true, false);
            }
        }
        // A departure since can have taken what this needs (CR 800.4a).
        (Answer::Pay { .. }, PayStage::Spend) if !payment.funded(txn)? => {
            return abandon(txn, &payment, true, false);
        }
        (Answer::Pay { pay }, PayStage::Spend) => {
            let spending = txn.selected_mana(payment.payer, &payment.mana_use(txn)?, pay)?;
            payment.spending = Some(spending);
        }
        _ => return Err("payment input invariant".into()),
    }
    advance(txn, payment)
}

/// CR 118.12, 734.1: a started payment the payer may decline can be
/// cancelled; a required one cannot. What a player does by themselves goes
/// back to where it began.
pub(in crate::engine) fn cancellable(txn: &RulesTxn, payment: &Paying) -> Result<bool, String> {
    let begun = !matches!(
        payment.stage,
        PayStage::Which | PayStage::Offer | PayStage::Draw
    );
    // A mana ability under way can always be taken back ([`cancel`]).
    Ok(begun && (txn.paying().is_none() || !payment.must(txn)?))
}

/// CR 734.1: takes back the mana abilities under way, whose receipts are
/// `nested`, and the payment with them unless it is already due.
pub(in crate::engine) fn cancel(
    txn: &mut RulesTxn,
    mut payment: Paying,
    mut nested: Vec<ManaActivationReceipt>,
) -> Result<(), String> {
    if payment.step(txn)?.is_some_and(|step| step.must) && !nested.is_empty() {
        nested = txn.undo_mana_receipts(payment.payer, &nested)?;
    }
    // One that stays still owes the mana earlier ones made for it.
    payment.receipts.append(&mut nested);
    if payment.must(txn)? {
        install(txn, payment);
        return Ok(());
    }
    abandon(txn, &payment, true, true)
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
    let mut kept = vec![];
    if undo && txn.is_live(payment.payer) {
        kept = txn.undo_mana_receipts(payment.payer, &payment.receipts)?;
    }
    // CR 118.3c: the pool it goes back to may already hold what is due.
    if undo && payment.cost.mana.is_some() && txn.is_live(payment.payer) {
        let mut again = payment.clone();
        (again.receipts, again.spending) = (kept, None);
        if again.must(txn)? {
            return advance(txn, again);
        }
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
    if let Frame::Paying { payment } = &txn.state.rules.frame
        && payment.for_.price().is_some()
    {
        let undo = payment.action().is_some();
        // CR 508.1i: an exerted creature that left is looked at when paying.
        let stands = match payment.declaration() {
            Some(_) => txn.state.rules.active.is_some(),
            None => payment.stands(txn),
        };
        if txn.is_live(payment.payer) && stands {
            return Ok(());
        }
        let payment = payment.clone();
        return abandon(txn, &payment, undo, false);
    }
    let Frame::Paying { payment } =
        frame::retained_effect_frame(&txn.state.rules.frames, &txn.state.rules.frame)
    else {
        return Ok(());
    };
    let Some(step) = payment.step(txn)? else {
        return Ok(());
    };
    let payer = txn.control_players(payment.task(txn)?, &step.who)?;
    if payer.contains(&payment.payer) && txn.is_live(payment.payer) {
        let stand: Vec<_> = (payment.agreed.iter())
            .map(|payer| payer.stands(txn))
            .collect();
        if stand.contains(&false) {
            let rules = txn.rules_mut();
            let slot = frame::retained_effect_slot(&rules.frames, &rules.frame);
            let frame = match slot {
                Some(at) => &mut rules.frames[at],
                None => &mut rules.frame,
            };
            if let Frame::Paying { payment } = frame {
                let mut stand = stand.into_iter();
                (payment.agreed).retain(|_| stand.next().unwrap_or_default());
            }
        }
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

/// Whether the resolving step still asks this payer.
fn asks(txn: &RulesTxn, payment: &Paying) -> Result<bool, String> {
    let PayFor::Step { stack, .. } = payment.for_ else {
        return Ok(payment.left.is_empty() && payment.agreed.is_empty());
    };
    let root = txn.kernel_root()?;
    txn.validate_resolving(root)?;
    let step = payment.step(txn)?.ok_or("missing payment step")?;
    let who = txn.control_players(payment.task(txn)?, &step.who)?;
    Ok(stack == root.stack_id
        && who.contains(&payment.payer)
        && (step.price.0.len() > 1)
            == (payment.which.is_some() || payment.stage == PayStage::Which))
}

pub(crate) fn validate(txn: &RulesTxn, payment: &Paying) -> Result<(), String> {
    const INVARIANT: &str = "payment binding invariant";
    if !asks(txn, payment)? {
        return Err(INVARIANT.into());
    }
    // CR 101.4: each asked before, once, in turn order.
    let mut seats = txn.apnap_seats();
    for Agreed {
        payment: earlier,
        order,
    } in &payment.agreed
    {
        let payer = earlier.payer;
        if !seats.any(|seat| seat == payer)
            || earlier.stage != PayStage::Order
            || !earlier.agreed.is_empty()
            || !earlier.left.is_empty()
            || !bound(txn, earlier)?.orders(txn).contains(order)
        {
            return Err(INVARIANT.into());
        }
        validate(txn, earlier)?;
    }
    if !payment.agreed.is_empty() && !seats.any(|seat| seat == payment.payer) {
        return Err(INVARIANT.into());
    }
    if payment.stage == PayStage::Which {
        let asked = Paying {
            stage: PayStage::Which,
            ..Paying::new(
                payment.for_.clone(),
                payment.payer,
                payment.left.clone(),
                payment.agreed.clone(),
            )
        };
        return (*payment == asked)
            .then_some(())
            .ok_or_else(|| INVARIANT.into());
    }
    let (cost, step) = (payment.price(txn)?, payment.step(txn)?);
    let everyone = txn.seating().all().all(|seat| txn.is_live(seat));
    let early = matches!(
        payment.stage,
        PayStage::Options | PayStage::Offer | PayStage::Hybrid | PayStage::AnnounceX
    );
    // CR 608.2h: once the mana window opens, a mana ability can change the
    // board an amount was read from; so can a departure at any time. Only
    // printed numbers are compared then.
    let exact = early && everyone;
    let mut expected = payment
        .locked(txn, payment.x.as_ref())?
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
            if let (CostTerm::Life(life), CostTerm::Life(saved)) = (expected, term) {
                *life = saved.clone();
            }
        }
    }
    let picking = matches!(
        payment.stage,
        PayStage::Things | PayStage::Counters | PayStage::Draw | PayStage::Order
    );
    let next = payment.asked().map(|cost| match cost.random {
        true => PayStage::Draw,
        false => PayStage::Things,
    });
    let next = next.or((payment.asked_counters()).map(|_| PayStage::Counters));
    // Drawn, and not discarded yet.
    let drawn = payment.stage == PayStage::Draw
        && next.is_none()
        && (payment.cost.terms.things()).is_some_and(|cost| cost.random);
    let x_fits = match (&cost.x, &payment.x) {
        (None, x) => x.is_none(),
        // CR 107.3f: the chosen X, which no board change moves and whose
        // maximum cannot fall while its payer pays.
        (Some(CostX::Chosen { .. }), Some(x)) => {
            !early && payment.most(txn)?.is_none_or(|most| *x <= most)
        }
        (Some(CostX::Chosen { .. }), None) => early,
        (Some(CostX::Is(_)), None) => false,
        (Some(CostX::Is(amount)), Some(x)) => match payment.counted(txn) {
            Some(task) if exact => match txn.number(task, amount)? {
                Resolved::Present(now) => now.max(Quantity::zero()) == *x,
                Resolved::Absent(_) => false,
            },
            _ => true,
        },
    };
    let times_fit = match step.and_then(|step| step.times.as_ref()) {
        Some(CostN::Is(times)) => {
            payment.times.is_some()
                && (!exact || Some(txn.amount(payment.task(txn)?, times)?) == payment.times)
        }
        _ => payment.times.is_none(),
    };
    let symbols = payment.symbols(txn);
    let hybrid_fits = payment.hybrid.len() <= payment.announced(txn)
        && (payment.hybrid.iter().enumerate())
            .all(|(i, half)| symbols[i % symbols.len()].colors.contains(half))
        && match payment.stage {
            PayStage::Offer => true,
            PayStage::Options => payment.hybrid.is_empty(),
            PayStage::Hybrid => payment.hybrid.is_empty() && !symbols.is_empty(),
            _ => payment.symbol(txn).is_none(),
        };
    if expected != payment.cost
        || !(x_fits && times_fit && hybrid_fits)
        || early && !payment.receipts.is_empty()
        || matches!(payment.stage, PayStage::Mana | PayStage::Spend) != (!early && !picking)
        || picking && payment.spending.is_some() != payment.cost.mana.is_some()
        || !picking
            && (payment.spending.is_some()
                || !payment.picked.is_empty()
                || !payment.taken.is_empty())
        || picking && payment.stage != next.unwrap_or(PayStage::Order) && !drawn
        || payment.draw.is_some() && payment.stage != PayStage::Draw
        || payment.stage == PayStage::AnnounceX && !payment.wants_x(txn)?
        || payment.receipts.iter().any(|r| r.player != payment.payer)
    {
        return Err(INVARIANT.into());
    }
    if let (Some(draw), Some(cost)) = (&payment.draw, payment.asked()) {
        let count = Quantity::from(cost.least_count() as i64);
        txn.validate_seat_sample(payment.payer, &payment.choices(txn)?, &count, draw)?;
    }
    match &payment.for_ {
        PayFor::Step { .. } => {}
        PayFor::Action(action) => action.validate(txn, payment)?,
        PayFor::Declaration(declaration) => declaration.validate(txn, payment)?,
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
