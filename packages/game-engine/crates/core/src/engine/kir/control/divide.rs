//! CR 608.2d: a resolution division. The controller divides a total
//! (or, for "any number", a total they first name) among any number of
//! candidates, each chosen one receiving at least one; the body reads
//! each chosen member's share (CR 122.5 for a move).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{CounterKind, Divided};

type Shares = Vec<(Candidate<Rules>, Quantity)>;

/// CR 122.1: the counters a removal can divide itself among.
fn kinds(
    txn: &RulesTxn,
    task: &Task,
    of: &Ref,
    only: Option<&CounterKind>,
) -> Result<Shares, String> {
    let Resolved::Present(id) = txn.evaluated_object(task, of)? else {
        return Ok(vec![]);
    };
    if !txn.counter_recipient(id) {
        return Ok(vec![]);
    }
    let object = txn.current(id)?;
    let kinds = object
        .counter_kinds()
        .filter(|kind| only.is_none_or(|only| only == kind));
    Ok(kinds
        .map(|counter| {
            let count = object.counter_count(&counter);
            (Candidate::CounterKind { counter }, count)
        })
        .collect())
}

/// CR 800.4a: the candidates still there, in offer order, each with the most
/// of `total` it can have.
fn offered(
    txn: &RulesTxn,
    task: &Task,
    among: &Divided,
    candidates: &[Candidate<Rules>],
    total: &Quantity,
) -> Result<Shares, String> {
    let held = match among {
        Divided::Objects(_) => vec![],
        Divided::Kinds { of, only } => kinds(txn, task, of, only.as_ref())?,
    };
    Ok(candidates
        .iter()
        .filter_map(|candidate| {
            let most = match candidate {
                Candidate::Object { object } => {
                    (txn.is_battlefield_object(*object)).then(|| total.clone())
                }
                kind => (held.iter().find(|(held, _)| held == kind))
                    .map(|(_, count)| std::cmp::min(count, total).clone()),
            };
            most.map(|most| (candidate.clone(), most))
        })
        .collect())
}

/// CR 608.2d: every share, where only one division of `total` is possible.
fn forced(offered: &Shares, total: &Quantity) -> bool {
    let mut most = Quantity::zero();
    for (_, room) in offered {
        most.add(room);
    }
    most == *total
}

fn division_node(
    node: &Node,
) -> Result<(u32, &PlayerExpr, &Divided, &kir::Amount, bool, &Node), String> {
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

fn bind(txn: &mut RulesTxn, task: &Task, var: u32, shares: Shares) {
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
) -> Result<Option<(PlayerId, Shares, Quantity)>, String> {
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
    let Resolved::Present(mut total) = txn.number(task, total)? else {
        return Ok(None);
    };
    let candidates: Vec<_> = match among {
        Divided::Objects(among) => (txn.control_objects(task, among)?.into_iter())
            .map(|object| Candidate::Object { object })
            .collect(),
        // CR 609.3: no more than there are.
        Divided::Kinds { of, only } => {
            let held = kinds(txn, task, of, only.as_ref())?;
            let mut all = Quantity::zero();
            for (_, count) in &held {
                all.add(count);
            }
            total = std::cmp::min(total, all);
            held.into_iter().map(|(kind, _)| kind).collect()
        }
    };
    let candidates = offered(txn, task, among, &candidates, &total)?;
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
    pub(super) fn division_offered(&self, task: &Task) -> Result<bool, String> {
        Ok(!still_offered(self, task)?.is_empty())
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
    let Some((chooser, offered, total)) = division_plan(txn, &task, node)? else {
        return txn.return_kernel(task.resume);
    };
    if !up_to && forced(&offered, &total) {
        bind(txn, &task, var, offered);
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
        candidates: offered.into_iter().map(|(member, _)| member).collect(),
        total,
        up_to,
    });
    txn.install_kernel(task);
    Ok(())
}
fn answer_division(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    let (var, _, among, ..) = division_node(node)?;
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
    let offered = offered(txn, &task, among, &candidates, &total)?;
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
        let rooms = (offered.into_iter())
            .map(|(member, most)| (member, std::cmp::min(&most, value).clone()))
            .collect();
        if forced(&rooms, value) {
            bind(txn, &task, var, rooms);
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
        if !(offered.iter()).any(|(member, most)| member == candidate && share <= *most)
            || share.is_negative()
            || shares.iter().any(|(member, _)| member == candidate)
        {
            return Err("invalid division share".into());
        }
        sum.add(&share);
        if share > Quantity::zero() {
            shares.push((candidate.clone(), share));
        }
    }
    if sum != total {
        return Err("division does not cover its total".into());
    }
    shares.sort_by_key(|(member, _)| offered.iter().position(|(at, _)| at == member));
    bind(txn, &task, var, shares);
    Ok(())
}
fn division_request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Ask(AskKind::Divide { total, up_to, .. }) = &task.stage else {
        return Err("missing division stage".into());
    };
    let offered = still_offered(txn, task)?;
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
    Ok(Some(txn.divide_within(
        player,
        Reason::Divide,
        offered,
        total.clone(),
    )))
}
/// CR 800.4a: what a waiting division can still give shares to.
fn still_offered(txn: &RulesTxn, task: &Task) -> Result<Shares, String> {
    let Stage::Ask(AskKind::Divide {
        candidates, total, ..
    }) = &task.stage
    else {
        return Err("missing division stage".into());
    };
    let (_, _, among, ..) = division_node(txn.node_at(task)?.0)?;
    offered(txn, task, among, candidates, total)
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
    let Resolved::Present(most) = txn.number(task, amount)? else {
        return Err("division total is absent".into());
    };
    let (fits, there) = match among {
        Divided::Objects(among) => {
            let permitted = txn.control_objects(task, among)?;
            let there = candidates.iter().all(|member| {
                matches!(member, Candidate::Object { object }
                    if !txn.is_battlefield_object(*object) || permitted.contains(object))
            });
            (*total == most, there)
        }
        // CR 609.3: capped by the counters there were.
        Divided::Kinds { of, only } => {
            let held = kinds(txn, task, of, only.as_ref())?;
            let there = candidates.iter().all(|member| {
                matches!(member, Candidate::CounterKind { .. })
                    && (held.is_empty() || held.iter().any(|(kind, _)| kind == member))
            });
            let mut all = Quantity::zero();
            for (_, count) in &held {
                all.add(count);
            }
            let capped = held.is_empty() || *total == std::cmp::min(most.clone(), all);
            (*total <= most && capped, there)
        }
    };
    let fits = fits || (may && !*up_to && *total <= most);
    if candidates.is_empty()
        || *total <= Quantity::zero()
        || !fits
        || (*up_to && !may)
        || (candidates.iter().enumerate()).any(|(i, member)| candidates[..i].contains(member))
        || !matches!(txn.control_players(task, player)?[..], [named]
            if choosing::chooses_for(txn, *chooser, named))
        || !there
    {
        return Err("invalid kernel division".into());
    }
    Ok(())
}
