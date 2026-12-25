//! CR 116.2, 118.12, 508.1h, 509.1d: what a payment is for: its price, what
//! its mana is spent on, and where the game goes once it is paid or isn't.
use super::*;
use crate::engine::kir::Task;
use declaration_cost::Declaration;
use face_down::SpecialAction;
use mtg_contracts::kir::Cost;

/// What a payment is for, and all that place needs to go on.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "for", rename_all = "snake_case", deny_unknown_fields)]
pub enum PayFor {
    /// CR 118.12: the step of the resolving `stack` saved at `resume`.
    Step { stack: StackId, resume: FrameLink },
    /// CR 116.2: a special action, while its player has priority.
    Action(Box<SpecialAction>),
    /// CR 508.1h-k, 509.1d-g: the creatures declared as attackers or blockers.
    Declaration(Box<Declaration>),
}

impl PayFor {
    /// The price of what a player does by themselves; a step prints its own.
    pub(super) fn price(&self) -> Option<&Cost> {
        match self {
            Self::Step { .. } => None,
            Self::Action(action) => Some(&action.price),
            Self::Declaration(declaration) => Some(&declaration.price),
        }
    }

    pub(in crate::engine) fn resume(&self) -> Option<FrameLink> {
        match self {
            Self::Step { resume, .. } => Some(*resume),
            _ => None,
        }
    }
}

impl Paying {
    /// The declaration this pays for.
    pub(in crate::engine) fn declaration(&self) -> Option<&Declaration> {
        match &self.for_ {
            PayFor::Declaration(declaration) => Some(declaration),
            _ => None,
        }
    }

    /// The special action this pays for.
    pub(in crate::engine) fn action(&self) -> Option<&SpecialAction> {
        match &self.for_ {
            PayFor::Action(action) => Some(action),
            _ => None,
        }
    }

    /// The step of the resolving effect this pays for.
    pub(in crate::engine) fn task<'a>(&self, txn: &'a RulesTxn) -> Result<&'a Task, String> {
        let resume = self.for_.resume().ok_or("a payment no effect asks for")?;
        match txn.saved_frame(resume)? {
            Frame::Kernel { task } => Ok(task),
            _ => Err("missing payment step".into()),
        }
    }

    /// The object whose cost this is.
    pub(super) fn source(&self, txn: &RulesTxn) -> Result<Option<ObjectId>, String> {
        Ok(match &self.for_ {
            PayFor::Step { .. } => txn.entry(txn.kernel_root()?.stack_id)?.source,
            PayFor::Action(action) => Some(action.object),
            PayFor::Declaration(_) => None,
        })
    }

    /// CR 106.6: what this payment's mana is spent on.
    pub(in crate::engine) fn mana_use(&self, txn: &RulesTxn) -> Result<payments::ManaUse, String> {
        let xs = (self.price(txn)?.mana.as_ref()).is_some_and(|mana| mana.xs > 0);
        let marks = payments::CostMarks::of(&self.due()).with_x(xs);
        match &self.for_ {
            PayFor::Action(action) => {
                payments::ManaUse::special(txn, self.payer, action.kind, action.object, marks)
            }
            // The locked total keeps no symbols, so mana spendable only on
            // {X} costs is refused here even for a tax printed as {X}.
            PayFor::Declaration(_) => {
                payments::ManaUse::other(txn, self.payer, payments::CostMarks::default())
            }
            PayFor::Step { .. } => payments::ManaUse::other(txn, self.payer, marks),
        }
    }

    /// Whether what is paid for can still be done: a mana ability's cost can
    /// have removed the object of a special action or an exerted creature.
    pub(super) fn stands(&self, txn: &RulesTxn) -> bool {
        match &self.for_ {
            PayFor::Step { .. } => true,
            PayFor::Action(action) => action.stands(txn, self.payer),
            PayFor::Declaration(declaration) => declaration.exertable(txn, self.payer),
        }
    }

    pub(super) fn anchor(&self, txn: &RulesTxn) -> Option<PaymentAnchor<Rules>> {
        match &self.for_ {
            // CR 608.2d, 118.12: the payment belongs to the resolving entry,
            // unnamed once that entry has left the stack (detached).
            &PayFor::Step { stack, .. } => (txn.state.rules.stack.iter())
                .any(|entry| entry.id == stack)
                .then_some(PaymentAnchor::Stack { stack }),
            // CR 116.2b, 709.5e: a special action uses no stack.
            PayFor::Action(action) => Some(PaymentAnchor::Object {
                object: action.object,
            }),
            PayFor::Declaration(_) => Some(PaymentAnchor::Declaration),
        }
    }

    /// The cause of the batch that pays, and what happens right after in it.
    pub(super) fn completes(
        &self,
        txn: &RulesTxn,
    ) -> Result<(BatchCause, Vec<ProposedEvent>), String> {
        Ok(match &self.for_ {
            PayFor::Step { .. } => {
                let block = txn.node_at(self.task(txn)?)?.1;
                let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
                (cause, vec![])
            }
            PayFor::Action(action) => action.completes(self.payer, self.x.as_ref()),
            PayFor::Declaration(declaration) => {
                (BatchCause::Combat, declaration.events(txn, self.payer)?)
            }
        })
    }
}

/// Goes on once the player has done, or not `done`, what they chose to pay
/// for.
pub(super) fn go_on(txn: &mut RulesTxn, payment: &Paying, done: bool) -> Result<(), String> {
    match &payment.for_ {
        PayFor::Step { .. } => Err("a step goes on by itself".into()),
        PayFor::Action(_) => {
            if done {
                // CR 117.3c: the player receives priority again.
                txn.rules_mut().passes.clear();
                txn.rules_mut().priority = payment.payer;
            }
            txn.rules_mut().frame = Frame::Priority;
            Ok(txn.stabilize()?)
        }
        PayFor::Declaration(declaration) => declaration.go_on(txn, done),
    }
}
