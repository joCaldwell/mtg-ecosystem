//! CR 101.4, 101.4b, 101.4c: a choice made for each player in APNAP order.
//! Every member's choices finish before the body acts once on the kept set.

use super::execution::{capped, ordered};
use super::*;
use mtg_contracts::kir::CardTypeName;

/// One member's question: the objects it may keep and its count bounds.
struct Slot {
    kind: Option<CardTypeName>,
    candidates: Vec<ObjectId>,
    minimum: usize,
    maximum: usize,
}

struct EachNode<'n> {
    var: u32,
    member: u32,
    players: &'n PlayerExpr,
    decider: Option<&'n PlayerExpr>,
    domain: &'n ChoiceDomain,
    body: &'n Node,
}

fn each_node(node: &Node) -> Result<EachNode<'_>, String> {
    let Node::Choose {
        var,
        chooser:
            ChoiceBy::Each {
                member,
                players,
                decider,
            },
        domain,
        body,
    } = node
    else {
        return Err("missing choice for each player".into());
    };
    Ok(EachNode {
        var: *var,
        member: *member,
        players,
        decider: decider.as_ref(),
        domain,
        body,
    })
}

fn slot_count(domain: &ChoiceDomain) -> Result<usize, String> {
    match domain {
        ChoiceDomain::PerType { types, .. } => Ok(types.len()),
        ChoiceDomain::Objects { .. } | ChoiceDomain::Players { .. } => Ok(1),
        _ => Err("invalid choice for each player".into()),
    }
}

/// The candidates `member` chooses among for `slot`, in `asked`'s handle
/// order (CR 101.4c: the slots are answered in printed order).
fn slot(
    txn: &RulesTxn,
    task: &Task,
    each: &EachNode<'_>,
    member: PlayerId,
    slot: usize,
    asked: PlayerId,
) -> Result<Slot, String> {
    let mut probe = task.clone();
    probe
        .bindings
        .insert(each.member, Binding::Players(vec![member]));
    let (kind, candidates, minimum, maximum) = match each.domain {
        ChoiceDomain::PerType { set, types } => {
            let kind = *types.get(slot).ok_or("missing per-type slot")?;
            let SetExpr::Matching { zone, filter } = set else {
                return Err("invalid per-type set".into());
            };
            // CR 110.4: a type no admitted object has (battle) offers nothing.
            let candidates = match kind.card_kind() {
                Some(card) => {
                    let mut filter = filter.clone();
                    filter.0.push(Atom::Type { kind: card });
                    txn.control_objects(
                        &probe,
                        &SetExpr::Matching {
                            zone: zone.clone(),
                            filter,
                        },
                    )?
                }
                None => Vec::new(),
            };
            (Some(kind), candidates, 1, 1)
        }
        ChoiceDomain::Objects {
            set,
            minimum,
            maximum,
        } => {
            let candidates = txn.control_objects(&probe, set)?;
            let min = txn.control_amount(&probe, minimum)?;
            let max = txn.control_amount(&probe, maximum)?;
            if min.is_negative() || max < min {
                return Err("invalid kernel choice bounds".into());
            }
            let (min, max) = (
                capped(&min, candidates.len()),
                capped(&max, candidates.len()),
            );
            (None, candidates, min, max)
        }
        _ => return Err("invalid choice for each player".into()),
    };
    Ok(Slot {
        kind,
        candidates: ordered(txn, asked, candidates)?,
        minimum,
        maximum,
    })
}

/// CR 608.2d: each member says yes or no ("each player may").
fn yes_or_no(domain: &ChoiceDomain) -> bool {
    matches!(domain, ChoiceDomain::Players { .. })
}

/// The members still to choose, the open slot, the picks so far and the
/// members who said yes.
type Progress<'t> = (
    &'t mut Vec<PlayerId>,
    &'t mut usize,
    &'t mut Vec<(PlayerId, ObjectId)>,
    &'t mut Vec<PlayerId>,
);

fn progress(task: &mut Task) -> Result<Progress<'_>, String> {
    let Stage::Ask(AskKind::Each {
        remaining,
        slot,
        picks,
        accepted,
        ..
    }) = &mut task.stage
    else {
        return Err("missing choice for each player".into());
    };
    Ok((remaining, slot, picks, accepted))
}

/// CR 101.4c: one permanent can fill several slots but is kept only once.
fn record_kept(picks: &mut Vec<Pick>, member: PlayerId, objects: Vec<ObjectId>) {
    for object in objects {
        if !picks.iter().any(|&(_, kept)| kept == object) {
            picks.push((member, object));
        }
    }
}

/// Answers forced or empty slots and asks the next open one; once every
/// member is done, binds the kept objects for the body.
fn advance(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    let each = each_node(node)?;
    let slots = slot_count(each.domain)?;
    let Stage::Ask(AskKind::Each { decider, .. }) = task.stage else {
        return Err("missing choice for each player".into());
    };
    loop {
        let (remaining, at, ..) = progress(&mut task)?;
        let Some(&member) = remaining.first() else {
            break;
        };
        // CR 800.4a: a member who left the game is skipped.
        if *at >= slots || !txn.is_live(member) {
            remaining.remove(0);
            *at = 0;
            continue;
        }
        if yes_or_no(each.domain) {
            // CR 608.2d: a member who can't act is not offered the action.
            let mut acting = task.child(0);
            acting
                .bindings
                .insert(each.var, Binding::Players(vec![member]));
            if txn.performable(&acting, each.body)? {
                txn.install_kernel(task);
                return Ok(());
            }
            *progress(&mut task)?.1 += 1;
            continue;
        }
        let at = *at;
        let open = slot(txn, &task, &each, member, at, decider.unwrap_or(member))?;
        let (_, at, picks, _) = progress(&mut task)?;
        if open.maximum == 0 || open.candidates.is_empty() {
            *at += 1;
        } else if open.candidates.len() <= open.minimum {
            record_kept(picks, member, open.candidates);
            *at += 1;
        } else {
            txn.install_kernel(task);
            return Ok(());
        }
    }
    if yes_or_no(each.domain) {
        // CR 608.2f, 800.4a: the members still in the game who said yes act
        // together, once; "who does" reads them.
        let accepted: Vec<_> = std::mem::take(progress(&mut task)?.3)
            .into_iter()
            .filter(|player| txn.is_live(*player))
            .collect();
        super::evaluated::record_players(txn, &task, accepted.clone())?;
        if accepted.is_empty() {
            return txn.return_kernel(task.resume);
        }
        let mut child = task.child(0);
        child.bindings.insert(each.var, Binding::Players(accepted));
        txn.install_kernel(child);
        return Ok(());
    }
    let (_, _, picks, _) = progress(&mut task)?;
    // Restored picks are checked for seat order only and may contain repeats.
    let mut kept = Vec::new();
    for (_, object) in picks.drain(..) {
        if !kept.contains(&object) {
            kept.push(object);
        }
    }
    let mut child = task.child(0);
    child.bindings.insert(each.var, Binding::Objects(kept));
    txn.install_kernel(child);
    Ok(())
}

impl RulesTxn {
    /// CR 101.4: the members still in the game, in APNAP order.
    #[inline]
    pub(super) fn begin_each_choice(&mut self, task: Task, node: &Node) -> Result<(), String> {
        begin_each_choice(self, task, node)
    }

    #[inline]
    pub(super) fn answer_each_choice(&mut self, task: Task, node: &Node) -> Result<(), String> {
        answer_each_choice(self, task, node)
    }

    /// CR 101.4b: the asked player sees every earlier choice.
    #[inline]
    pub(super) fn each_request(
        &self,
        task: &Task,
        player: PlayerId,
    ) -> Result<Option<Decision<Rules>>, String> {
        each_request(self, task, player)
    }

    /// The saved progress names the node's decider, its members left in
    /// APNAP order, a slot of the node, and picks only by earlier members
    /// or by the current member for earlier slots.
    #[inline]
    pub(super) fn validate_each_stage(&self, task: &Task, node: &Node) -> Result<(), String> {
        validate_each_stage(self, task, node)
    }
}

fn begin_each_choice(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    let each = each_node(node)?;
    let decider = match each.decider {
        Some(decider) => match txn.chooser(&task, decider)? {
            Some(player) => Some(player),
            None => return txn.return_kernel(task.resume),
        },
        None => None,
    };
    let named = txn.control_players(&task, each.players)?;
    let remaining = txn
        .apnap_seats()
        .filter(|seat| named.contains(seat) && txn.is_live(*seat))
        .collect();
    task.stage = Stage::Ask(AskKind::Each {
        decider,
        remaining,
        slot: 0,
        picks: Vec::new(),
        accepted: Vec::new(),
    });
    advance(txn, task, node)
}
fn answer_each_choice(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    let input = txn.rules_mut().pending.take();
    let Stage::Ask(AskKind::Each {
        decider,
        ref remaining,
        slot: at,
        ..
    }) = task.stage
    else {
        return Err("missing choice for each player".into());
    };
    if decider.is_some_and(|player| !txn.is_live(player)) {
        return txn.return_kernel(task.resume);
    }
    let member = *remaining.first().ok_or("missing member")?;
    let each = each_node(node)?;
    if !txn.is_live(member) {
        // CR 800.4a: a member who left while asked is skipped.
    } else if yes_or_no(each.domain) {
        if input.ok_or("missing choice for each player")?.flag(Flag::Accept)? {
            progress(&mut task)?.3.push(member);
        }
    } else {
        let open = slot(
            txn,
            &task,
            &each,
            member,
            at,
            decider.unwrap_or(member),
        )?;
        if !open.candidates.is_empty() {
            let objects = input.ok_or("missing choice for each player")?.objects()?;
            if !(open.minimum..=open.maximum).contains(&objects.len())
                || objects.iter().collect::<BTreeSet<_>>().len() != objects.len()
                || objects.iter().any(|o| !open.candidates.contains(o))
            {
                return Err("invalid choice for each player".into());
            }
            record_kept(progress(&mut task)?.2, member, objects);
        }
    }
    *progress(&mut task)?.1 += 1;
    advance(txn, task, node)
}
fn each_request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Ask(AskKind::Each {
        remaining,
        slot: at,
        ..
    }) = &task.stage
    else {
        return Err("missing choice for each player".into());
    };
    let member = *remaining.first().ok_or("missing member")?;
    let each = each_node(txn.node_at(task)?.0)?;
    // CR 608.2d: the member says whether they act.
    if yes_or_no(each.domain) {
        return Ok(Some(txn.pick_flags(
            player,
            Reason::OptionalEffect,
            &[Flag::Accept, Flag::Decline],
        )));
    }
    let open = slot(
        txn,
        task,
        &each,
        member,
        *at,
        player,
    )?;
    if open.candidates.is_empty() {
        return Ok(None);
    }
    let bound = |n| u32::try_from(n).map_err(|_| "too many public candidates");
    Ok(Some(
        txn.pick(
            player,
            Reason::ChooseForEach {
                member,
                slot: open.kind,
            },
            open.candidates
                .into_iter()
                .map(|object| Candidate::Object { object })
                .collect(),
            bound(open.minimum)?,
            bound(open.maximum)?,
        ),
    ))
}
fn validate_each_stage(txn: &RulesTxn, task: &Task, node: &Node) -> Result<(), String> {
    let each = each_node(node)?;
    let Stage::Ask(AskKind::Each {
        decider,
        remaining,
        slot: at,
        picks,
        accepted,
    }) = &task.stage
    else {
        return Err("missing choice for each player".into());
    };
    let yes_no = yes_or_no(each.domain);
    if yes_no && !picks.is_empty() || !yes_no && !accepted.is_empty() {
        return Err("invalid choice-for-each progress".into());
    }
    let named = match each.decider {
        Some(expression) => Some(txn.control_players(task, expression)?),
        None => None,
    };
    if named != decider.map(|player| vec![player]) || *at >= slot_count(each.domain)? {
        return Err("invalid choice-for-each progress".into());
    }
    // CR 800.4a: a member who has left since the choice began keeps
    // its seat in the saved order; the denoted players are only the live ones.
    let members = txn.control_players(task, each.players)?;
    let order: Vec<_> = txn.apnap_seats().collect();
    let position = |player: &PlayerId| {
        (members.contains(player) || !txn.is_live(*player))
            .then(|| order.iter().position(|seat| seat == player))
            .flatten()
    };
    let mut seats = remaining.iter().map(position);
    let mut last = None;
    for seat in seats.by_ref() {
        match seat {
            Some(seat) if last.is_none_or(|last| seat > last) => last = Some(seat),
            _ => return Err("invalid choice-for-each progress".into()),
        }
    }
    let current = remaining
        .first()
        .and_then(position)
        .ok_or("invalid choice-for-each progress")?;
    let mut earlier = None;
    for (player, _) in picks {
        match position(player) {
            Some(seat)
                if seat <= current
                    && (seat < current || *at > 0)
                    && earlier.is_none_or(|earlier| seat >= earlier) =>
            {
                earlier = Some(seat)
            }
            _ => return Err("invalid choice-for-each progress".into()),
        }
    }
    // CR 608.2d: only earlier members said yes, each once, in APNAP order.
    let mut earlier = None;
    for player in accepted {
        match position(player) {
            Some(seat) if seat < current && earlier.is_none_or(|earlier| seat > earlier) => {
                earlier = Some(seat)
            }
            _ => return Err("invalid choice-for-each progress".into()),
        }
    }
    Ok(())
}
