//! CR 605.5a, 608.2d, 608.2h: mana a resolving spell or stack ability adds.
//! The named player's amount is read once, as the effect is applied; that
//! player then names the colors and gets the mana (CR 106.4). A mana ability
//! never comes here: it resolves in its own frame (CR 605.3b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::mana_made::{ManaMade, ManaQuestion, Units};
use mtg_contracts::ManaProduction;

fn added(node: &Node) -> Result<(&PlayerExpr, &ManaProduction), String> {
    match node {
        Node::Do(Verb::AddMana {
            player, production, ..
        }) => Ok((player, production)),
        _ => Err("missing mana instruction".into()),
    }
}

/// CR 107.1b, 608.2h: what is added now, and what the recipient is asked.
fn question(
    txn: &RulesTxn,
    task: &Task,
    production: &ManaProduction,
) -> Result<ManaQuestion, String> {
    let made = ManaMade::read(
        production,
        |colors| match colors.listed() {
            Some(colors) => Ok(colors.to_vec()),
            None => Err("mana production has no resolving executor".to_string()),
        },
        |amount| {
            Ok(match txn.evaluated_amount(task, amount)? {
                Resolved::Present(amount) => amount,
                Resolved::Absent(_) => Quantity::zero(),
            })
        },
    )?;
    made.question()
}

impl RulesTxn {
    /// CR 106.4, 608.2d, 800.4a: add the mana, or ask its recipient for the
    /// colors. Nothing is added or asked for a zero amount or a player who
    /// has left.
    #[inline]
    pub(super) fn start_mana(&mut self, task: Task, node: &Node) -> Result<(), String> {
        start_mana(self, task, node)
    }

    #[inline]
    pub(super) fn answer_mana(&mut self, task: Task) -> Result<(), String> {
        answer_mana(self, task)
    }

    #[inline]
    pub(super) fn mana_request(&self, task: &Task) -> Result<Option<Decision<Rules>>, String> {
        mana_request(self, task)
    }

    /// CR 106.4: the live player the active instruction gives mana to.
    #[inline]
    pub(in crate::engine) fn resolving_mana_recipient(&self) -> Result<PlayerId, String> {
        resolving_mana_recipient(self)
    }

    /// CR 608.2d: a saved question is the one its node asks now.
    #[inline]
    pub(super) fn validate_mana(&self, task: &Task, node: &Node) -> Result<(), String> {
        validate_mana(self, task, node)
    }
}

fn start_mana(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    let (player, production) = added(node)?;
    let Some(recipient) = txn.chooser(&task, player)? else {
        return txn.return_kernel(task.resume);
    };
    match question(txn, &task, production)? {
        ManaQuestion::Nothing { units } if units.is_empty() => txn.return_kernel(task.resume),
        ManaQuestion::Nothing { units } => credit(txn, &task, recipient, units),
        question => {
            task.stage = Stage::Ask(AskKind::Mana {
                recipient,
                question,
            });
            txn.install_kernel(task);
            Ok(())
        }
    }
}

fn credit(
    txn: &mut RulesTxn,
    task: &Task,
    recipient: PlayerId,
    units: Units,
) -> Result<(), String> {
    let (node, block) = txn.node_at(task)?;
    let Node::Do(Verb::AddMana {
        spend_restriction,
        until,
        ..
    }) = node
    else {
        return Err("missing mana instruction".into());
    };
    let (rule, until) = (spend_restriction.clone().map(Arc::new), *until);
    let root = txn.kernel_root()?;
    let entry = txn.entry(root.stack_id)?;
    let source = entry.source_id()?;
    let last = entry.source_facts.as_ref();
    let units = mana_permanents::units_made(txn, source, last, rule, until, units)?;
    let cause = txn.instruction_cause(root, block)?;
    let actual = txn
        .credit_mana_production(recipient, source, cause, units, None)?
        .map(|row| row.actual);
    txn.kernel_results()?
        .push(InstructionOutcome::Effect { actual });
    txn.return_kernel(task.resume)
}

fn answer_mana(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let Stage::Ask(AskKind::Mana {
        recipient,
        question,
    }) = std::mem::take(&mut task.stage)
    else {
        return Err("missing mana stage".into());
    };
    let input = txn.rules_mut().pending.take();
    if !txn.is_live(recipient) {
        return txn.return_kernel(task.resume);
    }
    let input = input.ok_or("missing mana answer")?;
    let units = mana_permanents::answered(&question, &input)?;
    credit(txn, &task, recipient, units)
}

fn mana_request(txn: &RulesTxn, task: &Task) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Ask(AskKind::Mana {
        recipient,
        question,
    }) = &task.stage
    else {
        return Err("missing mana stage".into());
    };
    let source = txn.entry(txn.kernel_root()?.stack_id)?.source_id()?;
    let decision = txn.mana_question(*recipient, Some(source), question.amount(), question);
    decision
        .map(Some)
        .ok_or_else(|| "mana question asks nothing".into())
}

fn resolving_mana_recipient(txn: &RulesTxn) -> Result<PlayerId, String> {
    let task = txn
        .active_kernel_task()
        .ok_or("missing active kernel task")?;
    let (player, _) = added(txn.node_at(task)?.0)?;
    txn.chooser(task, player)?
        .ok_or_else(|| "mana recipient has left".into())
}

fn validate_mana(txn: &RulesTxn, task: &Task, node: &Node) -> Result<(), String> {
    let Stage::Ask(AskKind::Mana {
        recipient,
        question: asked,
    }) = &task.stage
    else {
        return Err("missing mana stage".into());
    };
    let (player, production) = added(node)?;
    if txn.control_players(task, player)? != [*recipient]
        || matches!(asked, ManaQuestion::Nothing { .. })
        // CR 608.2h, 800.4a: the amount was read before the question. Only
        // a player leaving since then can change what it counted.
        || (txn.live_players().len() == txn.state.rules.players.len()
            && question(txn, task, production)? != *asked)
    {
        return Err("invalid kernel mana question".into());
    }
    Ok(())
}
