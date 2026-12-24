//! CR 101.4, 101.4b, 101.4c: a choice made for each player in APNAP order.
//! Every member's choices finish before the body acts once on the kept set.

use super::execution::{capped, hidden_pick, ordered};
use super::*;
use mtg_contracts::kir::CardTypeName;

/// One part of a member's question: the objects it may keep and its count
/// bounds, for one type when the domain names types.
struct Part {
    kind: Option<CardTypeName>,
    candidates: Vec<ObjectId>,
    minimum: usize,
    maximum: usize,
    /// CR 402.3: from a hand, whether to ask ([`hidden_pick`]).
    hidden: Option<bool>,
}

impl Part {
    /// Nothing is left to choose: none may be taken, or all must be.
    fn forced(&self) -> bool {
        match self.hidden {
            Some(asked) => !asked,
            None => self.maximum == 0 || self.candidates.len() <= self.minimum,
        }
    }

    fn admits(&self, objects: &[ObjectId]) -> bool {
        (self.minimum..=self.maximum).contains(&objects.len())
            && objects.iter().collect::<BTreeSet<_>>().len() == objects.len()
            && objects.iter().all(|o| self.candidates.contains(o))
    }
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

/// The parts of `member`'s one question that have a candidate, in printed
/// order (CR 101.4c), each with its candidates in `asked`'s handle order.
fn parts(
    txn: &RulesTxn,
    task: &Task,
    each: &EachNode<'_>,
    member: PlayerId,
    asked: PlayerId,
) -> Result<Vec<Part>, String> {
    let mut probe = task.clone();
    probe
        .bindings
        .insert(each.member, Binding::Players(vec![member]));
    let mut parts = Vec::new();
    match each.domain {
        ChoiceDomain::PerType { set, types } => {
            let SetExpr::Matching { zone, filter } = set else {
                return Err("invalid per-type set".into());
            };
            for &kind in types {
                // CR 110.4: a type no admitted object has (battle) offers nothing.
                let Some(card) = kind.card_kind() else {
                    continue;
                };
                let mut filter = filter.clone();
                filter.0.push(Atom::Type { kind: card });
                let set = SetExpr::Matching {
                    zone: zone.clone(),
                    filter,
                };
                parts.push(Part {
                    kind: Some(kind),
                    candidates: txn.control_objects(&probe, &set)?,
                    minimum: 1,
                    maximum: 1,
                    hidden: None,
                });
            }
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
            let minimum = capped(&min, candidates.len());
            parts.push(Part {
                kind: None,
                hidden: hidden_pick(txn, &probe, set, candidates.len(), minimum)?,
                minimum,
                maximum: capped(&max, candidates.len()),
                candidates,
            });
        }
        _ => return Err("invalid choice for each player".into()),
    }
    parts.retain(|part| part.hidden == Some(true) || !part.candidates.is_empty());
    for part in &mut parts {
        part.candidates = ordered(txn, asked, std::mem::take(&mut part.candidates));
    }
    Ok(parts)
}

/// CR 608.2d: each member says yes or no ("each player may").
fn yes_or_no(domain: &ChoiceDomain) -> bool {
    matches!(domain, ChoiceDomain::Players { .. })
}

/// The members still to choose, the picks so far and the answers so far.
type Progress<'t> = (
    &'t mut Vec<PlayerId>,
    &'t mut Vec<(PlayerId, ObjectId)>,
    &'t mut Vec<(PlayerId, bool)>,
);

fn progress(task: &mut Task) -> Result<Progress<'_>, String> {
    let Stage::Ask(AskKind::Each {
        remaining,
        picks,
        answers,
        ..
    }) = &mut task.stage
    else {
        return Err("missing choice for each player".into());
    };
    Ok((remaining, picks, answers))
}

/// CR 205.2b: one permanent can fill several types' slots but is kept only once.
fn record_kept(picks: &mut Vec<Pick>, member: PlayerId, objects: Vec<ObjectId>) {
    for object in objects {
        if !picks.iter().any(|&(_, kept)| kept == object) {
            picks.push((member, object));
        }
    }
}

/// Keeps what a member with no real choice must keep and asks the next member
/// who has one; once every member is done, binds the kept objects for the body.
fn advance(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    let each = each_node(node)?;
    let Stage::Ask(AskKind::Each { decider, .. }) = task.stage else {
        return Err("missing choice for each player".into());
    };
    loop {
        let (remaining, ..) = progress(&mut task)?;
        let Some(&member) = remaining.first() else {
            break;
        };
        // CR 800.4a: a member who left the game is skipped.
        if !txn.is_live(member) {
            remaining.remove(0);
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
            progress(&mut task)?.0.remove(0);
            continue;
        }
        let parts = parts(txn, &task, &each, member, decider.unwrap_or(member))?;
        if !parts.iter().all(Part::forced) {
            txn.install_kernel(task);
            return Ok(());
        }
        let (remaining, picks, _) = progress(&mut task)?;
        for part in parts.into_iter().filter(|part| part.maximum > 0) {
            record_kept(picks, member, part.candidates);
        }
        remaining.remove(0);
    }
    if yes_or_no(each.domain) {
        // CR 608.2f, 800.4a: the members still in the game who said yes act
        // together, once; "who does" reads them.
        let accepted: Vec<_> = std::mem::take(progress(&mut task)?.2)
            .into_iter()
            .filter_map(|(player, yes)| (yes && txn.is_live(player)).then_some(player))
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
    let (_, picks, _) = progress(&mut task)?;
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

    /// CR 101.4a-b: the asked player sees every earlier choice, but not what
    /// was picked from a hand.
    #[inline]
    pub(super) fn each_request(
        &self,
        task: &Task,
        player: PlayerId,
    ) -> Result<Option<Decision<Rules>>, String> {
        each_request(self, task, player)
    }

    /// The saved progress names the node's decider, its members left in
    /// APNAP order, and picks only by earlier members.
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
        picks: Vec::new(),
        answers: Vec::new(),
    });
    advance(txn, task, node)
}
fn answer_each_choice(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    // CR 608.2d, 610.3: a card returning as a departed player's permanent leaves
    // can change the offer an answer was accepted for, so ask again.
    let pending = txn.state.rules.pending.as_ref();
    let stale = pending.is_some_and(|input| txn.validate_pending(input).is_err());
    let input = txn.rules_mut().pending.take();
    let Stage::Ask(AskKind::Each {
        decider,
        ref remaining,
        ..
    }) = task.stage
    else {
        return Err("missing choice for each player".into());
    };
    if decider.is_some_and(|player| !txn.is_live(player)) {
        return txn.return_kernel(task.resume);
    }
    if stale {
        txn.install_kernel(task);
        return Ok(());
    }
    let member = *remaining.first().ok_or("missing member")?;
    let each = each_node(node)?;
    if !txn.is_live(member) {
        // CR 800.4a: a member who left while asked is skipped.
    } else if yes_or_no(each.domain) {
        let yes = input
            .ok_or("missing choice for each player")?
            .flag(Flag::Accept)?;
        progress(&mut task)?.2.push((member, yes));
        optional_answered(txn, &task, node, member, yes, None)?;
    } else {
        let parts = parts(txn, &task, &each, member, decider.unwrap_or(member))?;
        if !parts.is_empty() {
            let picks = input
                .ok_or("missing choice for each player")?
                .objects_by_slot()?;
            if picks.len() != parts.len()
                || !parts.iter().zip(&picks).all(|(part, o)| part.admits(o))
            {
                return Err("invalid choice for each player".into());
            }
            record_kept(progress(&mut task)?.1, member, picks.concat());
        }
    }
    progress(&mut task)?.0.remove(0);
    advance(txn, task, node)
}
fn each_request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Ask(AskKind::Each { remaining, .. }) = &task.stage else {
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
    let parts = parts(txn, task, &each, member, player)?;
    if parts.is_empty() {
        return Ok(None);
    }
    // CR 205.2b: a permanent of several types is one candidate, allowed in
    // each of their slots.
    let offered: BTreeSet<_> = parts.iter().flat_map(|part| &part.candidates).collect();
    let offered = ordered(txn, player, offered.into_iter().copied().collect());
    let bound = |n| u32::try_from(n).map_err(|_| "too many public candidates");
    let slots = parts
        .iter()
        .map(|part| {
            Ok(Slot {
                role: SlotRole::Choice,
                subject: None,
                allowed: (0..)
                    .zip(&offered)
                    .filter_map(|(i, object)| part.candidates.contains(object).then_some(i))
                    .collect(),
                min: bound(part.minimum)?,
                max: bound(part.maximum)?,
                repeat: false,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Some(
        txn.decision(
            player,
            Reason::ChooseForEach {
                member,
                types: parts.iter().filter_map(|part| part.kind).collect(),
            },
            offered
                .into_iter()
                .map(|object| Candidate::Object { object })
                .collect(),
            Shape::Pick {
                slots,
                rules: vec![],
            },
        ),
    ))
}
fn validate_each_stage(txn: &RulesTxn, task: &Task, node: &Node) -> Result<(), String> {
    let each = each_node(node)?;
    let Stage::Ask(AskKind::Each {
        decider,
        remaining,
        picks,
        answers,
    }) = &task.stage
    else {
        return Err("missing choice for each player".into());
    };
    let yes_no = yes_or_no(each.domain);
    if yes_no && !picks.is_empty() || !yes_no && !answers.is_empty() {
        return Err("invalid choice-for-each progress".into());
    }
    let named = match each.decider {
        Some(expression) => Some(txn.control_players(task, expression)?),
        None => None,
    };
    if named != decider.map(|player| vec![player]) {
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
            Some(seat) if seat < current && earlier.is_none_or(|earlier| seat >= earlier) => {
                earlier = Some(seat)
            }
            _ => return Err("invalid choice-for-each progress".into()),
        }
    }
    // CR 608.2d: only earlier members answered, each once, in APNAP order.
    let mut earlier = None;
    for (player, _) in answers {
        match position(player) {
            Some(seat) if seat < current && earlier.is_none_or(|earlier| seat > earlier) => {
                earlier = Some(seat)
            }
            _ => return Err("invalid choice-for-each progress".into()),
        }
    }
    Ok(())
}
