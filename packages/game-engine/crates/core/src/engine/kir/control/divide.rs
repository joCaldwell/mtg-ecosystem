//! CR 608.2d: a resolution division. The controller divides a total
//! (or, for "any number", a total they first name) among any number of
//! candidates, each chosen one receiving at least one; the body reads
//! each chosen member's share (CR 122.5 for a move).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 800.4a: the candidates still on the battlefield, in offer order.
fn offered(txn: &RulesTxn, candidates: &[ObjectId]) -> Vec<ObjectId> {
    candidates
        .iter()
        .copied()
        .filter(|&id| txn.is_battlefield_object(id))
        .collect()
}

fn division_node(
    node: &Node,
) -> Result<(u32, &PlayerExpr, &SetExpr, &kir::Amount, bool, &Node), String> {
    match node {
        Node::Choose {
            var,
            chooser: ChoiceBy::Decision { player, .. },
            domain:
                ChoiceDomain::Division {
                    among,
                    total,
                    up_to,
                },
            body,
            ..
        } => Ok((*var, player, among, total, *up_to, body)),
        _ => Err("missing division node".into()),
    }
}

fn bind(txn: &mut RulesTxn, task: &Task, var: u32, shares: Vec<(ObjectId, Quantity)>) {
    let mut child = task.child(0);
    child.bindings.insert(var, Binding::Shares(shares));
    txn.install_kernel(child);
}

/// CR 608.2d, 122.5: the chooser, offered candidates and total of a division
/// that can happen: none without a candidate or a total, or for a move
/// whose origin has left.
fn division_plan(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
) -> Result<Option<(PlayerId, Vec<ObjectId>, Quantity)>, String> {
    let (_, player, among, total, _, body) = division_node(node)?;
    let Some(chooser) = choosing::named_chooser(txn, task, player)? else {
        return Ok(None);
    };
    if let Node::Do(Verb::TransferCounters { from, .. }) = body
        && !matches!(txn.evaluated_object(task, from)?,
            Resolved::Present(id) if txn.is_battlefield_object(id))
    {
        return Ok(None);
    }
    let Resolved::Present(total) = txn.evaluated_amount(task, total)? else {
        return Ok(None);
    };
    let candidates = offered(txn, &txn.control_objects(task, among)?);
    Ok(
        (!candidates.is_empty() && total > Quantity::zero())
            .then_some((chooser, candidates, total)),
    )
}

impl RulesTxn {
    /// CR 608.2d: whether a printed "may" over this division is offered.
    #[inline]
    pub(super) fn division_possible(&self, task: &Task, node: &Node) -> Result<bool, String> {
        division_possible(self, task, node)
    }

    /// CR 608.2d: offer the division, or skip it when nothing can be
    /// divided. A sole candidate takes the whole of a fixed total.
    #[inline]
    pub(super) fn start_division(
        &mut self,
        task: Task,
        node: &Node,
        by: Option<PlayerId>,
    ) -> Result<(), String> {
        start_division(self, task, node, by)
    }

    /// CR 608.2d, 800.4a: take the named total, or the shares, which must
    /// cover the total exactly among candidates still offered.
    #[inline]
    pub(super) fn answer_division(&mut self, task: Task, node: &Node) -> Result<(), String> {
        answer_division(self, task, node)
    }

    /// CR 608.2d: the question a division stage asks: its total first for
    /// "any number", then the shares, at least zero to each candidate.
    #[inline]
    pub(super) fn division_request(
        &self,
        task: &Task,
        player: PlayerId,
    ) -> Result<Option<Decision<Rules>>, String> {
        division_request(self, task, player)
    }

    /// CR 800.4a: asked while any candidate remains.
    #[inline]
    pub(super) fn division_offered(&self, candidates: &[ObjectId]) -> bool {
        division_offered(self, candidates)
    }

    /// CR 608.2d: a saved division names its node's chooser, candidates
    /// the node's set admits, and its total: all of it, or at most all of
    /// it once an "any number" total has been named.
    #[inline]
    pub(super) fn validate_division(&self, task: &Task, node: &Node) -> Result<(), String> {
        validate_division(self, task, node)
    }
}

fn division_possible(txn: &RulesTxn, task: &Task, node: &Node) -> Result<bool, String> {
    Ok(division_plan(txn, task, node)?.is_some())
}
fn start_division(
    txn: &mut RulesTxn,
    mut task: Task,
    node: &Node,
    by: Option<PlayerId>,
) -> Result<(), String> {
    let (var, _, _, _, up_to, _) = division_node(node)?;
    let Some((chooser, candidates, total)) = division_plan(txn, &task, node)? else {
        return txn.return_kernel(task.resume);
    };
    if let [sole] = candidates.as_slice()
        && !up_to
    {
        bind(txn, &task, var, vec![(*sole, total)]);
        return Ok(());
    }
    if choosing::nobody_chooses(txn, chooser)? {
        return txn.return_kernel(task.resume);
    }
    // CR 800.4g: someone else divides for a player who has left.
    let by = match by {
        None => choosing::stand_in(txn, chooser)?,
        by => by,
    };
    let Some(chooser) = by else {
        choosing::name_stand_in(txn, task, chooser);
        return Ok(());
    };
    task.stage = Stage::Ask(AskKind::Divide {
        chooser,
        candidates,
        total,
        up_to,
    });
    txn.install_kernel(task);
    Ok(())
}
fn answer_division(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    let (var, ..) = division_node(node)?;
    let Stage::Ask(AskKind::Divide {
        chooser,
        candidates,
        total,
        up_to,
    }) = std::mem::take(&mut task.stage)
    else {
        return Err("missing division stage".into());
    };
    let input = txn.rules_mut().pending.take();
    let offered = offered(txn, &candidates);
    if offered.is_empty() {
        return txn.return_kernel(task.resume);
    }
    if !txn.is_live(chooser) {
        txn.install_kernel(task);
        return Ok(());
    }
    let input = input.ok_or("missing division answer")?;
    if up_to {
        let Answer::Number { value } = &input.answer else {
            return Err("expected a division total".into());
        };
        if value.is_negative() || *value > total {
            return Err("division total out of range".into());
        }
        let some = *value > Quantity::zero();
        optional_answered(txn, &task, node, chooser, some, Some(value))?;
        if *value == Quantity::zero() {
            return txn.return_kernel(task.resume);
        }
        if let [sole] = offered.as_slice() {
            bind(txn, &task, var, vec![(*sole, value.clone())]);
            return Ok(());
        }
        task.stage = Stage::Ask(AskKind::Divide {
            chooser,
            candidates,
            total: value.clone(),
            up_to: false,
        });
        txn.install_kernel(task);
        return Ok(());
    }
    let mut shares = vec![];
    let mut sum = Quantity::zero();
    for (candidate, share) in input.allocations()? {
        let Candidate::Object { object } = candidate else {
            return Err("divided candidate is not an object".into());
        };
        if !offered.contains(object)
            || share.is_negative()
            || shares.iter().any(|(member, _)| member == object)
        {
            return Err("invalid division share".into());
        }
        sum.add(&share);
        if share > Quantity::zero() {
            shares.push((*object, share));
        }
    }
    if sum != total {
        return Err("division does not cover its total".into());
    }
    shares.sort_by_key(|(object, _)| offered.iter().position(|id| id == object));
    bind(txn, &task, var, shares);
    Ok(())
}
fn division_request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Ask(AskKind::Divide {
        candidates,
        total,
        up_to,
        ..
    }) = &task.stage
    else {
        return Err("missing division stage".into());
    };
    let offered = offered(txn, candidates);
    if offered.is_empty() {
        return Ok(None);
    }
    if *up_to {
        return Ok(Some(txn.decision(
            player,
            Reason::Divide,
            vec![],
            Shape::Number {
                min: Quantity::zero(),
                max: Some(total.clone()),
            },
        )));
    }
    Ok(Some(
        txn.divide_among(
            player,
            offered
                .into_iter()
                .map(|object| Candidate::Object { object })
                .collect(),
            total.clone(),
            Quantity::zero(),
        ),
    ))
}
fn division_offered(txn: &RulesTxn, candidates: &[ObjectId]) -> bool {
    !offered(txn, candidates).is_empty()
}
fn validate_division(txn: &RulesTxn, task: &Task, node: &Node) -> Result<(), String> {
    let (_, player, among, amount, may, _) = division_node(node)?;
    let Stage::Ask(AskKind::Divide {
        chooser,
        candidates,
        total,
        up_to,
    }) = &task.stage
    else {
        return Err("missing division stage".into());
    };
    let Resolved::Present(most) = txn.evaluated_amount(task, amount)? else {
        return Err("division total is absent".into());
    };
    let permitted = txn.control_objects(task, among)?;
    let fits = if may && !*up_to {
        *total <= most
    } else {
        *total == most
    };
    if candidates.is_empty()
        || *total <= Quantity::zero()
        || !fits
        || (*up_to && !may)
        || candidates.iter().collect::<BTreeSet<_>>().len() != candidates.len()
        || !matches!(txn.control_players(task, player)?[..], [named]
            if choosing::chooses_for(txn, *chooser, named))
        || candidates
            .iter()
            .any(|id| txn.is_battlefield_object(*id) && !permitted.contains(id))
    {
        return Err("invalid kernel division".into());
    }
    Ok(())
}
