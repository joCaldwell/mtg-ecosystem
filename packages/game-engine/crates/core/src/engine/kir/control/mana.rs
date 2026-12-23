//! CR 605.5a, 608.2d, 608.2h: mana a resolving spell or stack ability adds.
//! The named player's amount is read once, as the effect is applied; that
//! player then names the colors and gets the mana (CR 106.4). A mana ability
//! never comes here: it resolves in its own frame (CR 605.3b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::ManaProduction;

/// The printed part of a production, before its amount is read.
struct Printed<'n> {
    colors: Vec<Color>,
    /// One, where the production prints no amount.
    amount: Option<&'n Amount>,
    colors_chosen: ColorsChosen,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColorsChosen {
    /// The whole amount of every printed symbol.
    None,
    /// The whole amount of one color.
    One,
    /// A color for each mana.
    Each,
}

fn printed<'n>(
    txn: &RulesTxn,
    recipient: PlayerId,
    production: &'n ManaProduction,
) -> Result<Printed<'n>, String> {
    let (colors, amount, colors_chosen) = match production {
        ManaProduction::Fixed { symbols } => (symbols.clone(), None, ColorsChosen::None),
        ManaProduction::Repeated { symbols, count } => {
            (symbols.clone(), Some(&**count), ColorsChosen::None)
        }
        ManaProduction::AnyColor => (
            txn.mana_colors(recipient, production, None)?,
            None,
            ColorsChosen::One,
        ),
        ManaProduction::Choose {
            colors,
            amount,
            source_chosen: false,
        } => (colors.clone(), Some(&**amount), ColorsChosen::One),
        ManaProduction::Combination { colors, count } => {
            (colors.clone(), Some(&**count), ColorsChosen::Each)
        }
        _ => return Err("mana production has no resolving executor".into()),
    };
    Ok(Printed {
        colors,
        amount,
        colors_chosen,
    })
}

fn added(node: &Node) -> Result<(&PlayerExpr, &ManaProduction), String> {
    match node {
        Node::Do(Verb::AddMana {
            player, production, ..
        }) => Ok((player, production)),
        _ => Err("missing mana instruction".into()),
    }
}

/// CR 107.1b, 608.2h: how much is added now; none when nothing is.
fn read_amount(
    txn: &RulesTxn,
    task: &Task,
    amount: Option<&Amount>,
) -> Result<Option<Quantity>, String> {
    let amount = match amount {
        None => Quantity::from(1),
        Some(amount) => match txn.evaluated_amount(task, amount)? {
            Resolved::Present(amount) => amount,
            Resolved::Absent(_) => return Ok(None),
        },
    };
    Ok((amount > Quantity::zero()).then_some(amount))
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
    let Printed {
        colors,
        amount,
        colors_chosen,
    } = printed(txn, recipient, production)?;
    let Some(amount) = read_amount(txn, &task, amount)? else {
        return txn.return_kernel(task.resume);
    };
    if colors_chosen == ColorsChosen::None {
        let units = colors
            .into_iter()
            .map(|color| (color, amount.clone()))
            .collect();
        return credit(txn, &task, recipient, units);
    }
    task.stage = Stage::Ask(AskKind::Mana {
        recipient,
        colors,
        amount,
        split: colors_chosen == ColorsChosen::Each,
    });
    txn.install_kernel(task);
    Ok(())
}

fn credit(
    txn: &mut RulesTxn,
    task: &Task,
    recipient: PlayerId,
    units: Vec<(Color, Quantity)>,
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
        colors,
        amount,
        split,
    }) = std::mem::take(&mut task.stage)
    else {
        return Err("missing mana stage".into());
    };
    let input = txn.rules_mut().pending.take();
    if !txn.is_live(recipient) {
        return txn.return_kernel(task.resume);
    }
    let input = input.ok_or("missing mana answer")?;
    let offered = |candidate: &Candidate<Rules>| match candidate {
        Candidate::Color { color } if colors.contains(color) => Ok(*color),
        _ => Err("mana color was not offered"),
    };
    let units = if split {
        let mut units = vec![];
        let mut sum = Quantity::zero();
        for (candidate, share) in input.allocations()? {
            if share.is_negative() {
                return Err("negative mana share".into());
            }
            sum.add(&share);
            if share > Quantity::zero() {
                units.push((offered(candidate)?, share));
            }
        }
        if sum != amount {
            return Err("mana split does not cover its amount".into());
        }
        units
    } else {
        vec![(offered(input.one()?)?, amount)]
    };
    credit(txn, &task, recipient, units)
}

fn mana_request(txn: &RulesTxn, task: &Task) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Ask(AskKind::Mana {
        recipient,
        colors,
        amount,
        split,
    }) = &task.stage
    else {
        return Err("missing mana stage".into());
    };
    let reason = Reason::ManaColor {
        source: Some(txn.entry(txn.kernel_root()?.stack_id)?.source_id()?),
        amount: Some(amount.clone()),
    };
    Ok(Some(if *split {
        txn.mana_split(*recipient, reason, colors.clone(), amount.clone())
    } else {
        let candidates = colors
            .iter()
            .map(|&color| Candidate::Color { color })
            .collect();
        txn.pick(*recipient, reason, candidates, 1, 1)
    }))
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
        colors,
        amount,
        split,
    }) = &task.stage
    else {
        return Err("missing mana stage".into());
    };
    let (player, production) = added(node)?;
    let now = printed(txn, *recipient, production)?;
    let asked = if *split {
        ColorsChosen::Each
    } else {
        ColorsChosen::One
    };
    if txn.control_players(task, player)? != [*recipient]
        || now.colors != *colors
        || now.colors_chosen != asked
        || *amount <= Quantity::zero()
        // CR 608.2h, 800.4a: the amount was read before the question. Only
        // a player leaving since then can change what it counted.
        || (txn.live_players().len() == txn.state.rules.players.len()
            && read_amount(txn, task, now.amount)?.as_ref() != Some(amount))
    {
        return Err("invalid kernel mana question".into());
    }
    Ok(())
}
