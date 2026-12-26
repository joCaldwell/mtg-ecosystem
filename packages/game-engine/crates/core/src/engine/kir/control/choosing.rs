//! CR 608.2d: the questions of a resolving choice, asked one at a time, and
//! the record their answers make. One player's choice is one question; a
//! choice for each player (CR 101.4, 101.4b-c) and a vote (CR 701.38a) ask
//! every member in turn, and the body then acts once on all the answers.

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

/// A choice as its node states it.
struct Choice<'n> {
    var: u32,
    chooser: &'n ChoiceBy,
    domain: &'n ChoiceDomain,
    body: &'n Node,
    keep: Option<u32>,
}

impl Choice<'_> {
    /// CR 608.2d: each member says yes or no ("each player may").
    fn yes_or_no(&self) -> bool {
        matches!(self.chooser, ChoiceBy::Each { .. })
            && matches!(self.domain, ChoiceDomain::Players { .. })
    }

    fn vote(&self) -> bool {
        matches!(self.chooser, ChoiceBy::Each { vote: true, .. })
    }
}

fn choice(node: &Node) -> Result<Choice<'_>, String> {
    match node {
        Node::Choose {
            var,
            chooser: chooser @ (ChoiceBy::Decision { .. } | ChoiceBy::Each { .. }),
            domain,
            body,
            keep,
        } => Ok(Choice {
            var: *var,
            chooser,
            domain,
            body,
            keep: *keep,
        }),
        _ => Err("missing choice node".into()),
    }
}

/// `task` with the asked member bound, as the member's question reads it.
fn asking(task: &Task, choice: &Choice<'_>, asked: Asked) -> Task {
    let mut probe = task.clone();
    if let ChoiceBy::Each { member, .. } = choice.chooser {
        probe
            .bindings
            .insert(*member, Binding::Players(vec![asked.for_]));
    }
    probe
}

/// What there is to ask a member.
enum Offer {
    Ask,
    /// CR 609.3: nothing is possible, so nobody is asked and nothing is
    /// recorded.
    Skip,
    /// The one possible answer, made without asking.
    Only(Picked),
}

fn offer(txn: &RulesTxn, task: &Task, choice: &Choice<'_>, asked: Asked) -> Result<Offer, String> {
    let ask = |possible| if possible { Offer::Ask } else { Offer::Skip };
    Ok(match choice.domain {
        ChoiceDomain::Value {
            kind: ValueDomain::CounterKind { on },
        } => ask(!task.offered_kinds(txn, on)?.is_empty()),
        ChoiceDomain::Value { .. } | ChoiceDomain::Words { .. } => Offer::Ask,
        ChoiceDomain::Instructions { .. } => ask(!txn
            .possible_options(task, choice.domain, Some(asked.by))?
            .is_empty()),
        // CR 700.3d: either pile may be empty; only when both are is there
        // nothing to choose.
        ChoiceDomain::Pile { set, .. } => {
            if txn.control_objects(task, set)?.is_empty() {
                Offer::Only(Picked::Nothing)
            } else {
                Offer::Ask
            }
        }
        // CR 608.2d: a member who can't act is not offered the action.
        ChoiceDomain::Players { .. } if choice.yes_or_no() => {
            let mut acting = task.child(0);
            acting
                .bindings
                .insert(choice.var, Binding::Players(vec![asked.for_]));
            ask(txn.performable(&acting, choice.body)?)
        }
        // An empty domain offers nothing, and a domain whose every
        // candidate must be chosen has one answer.
        ChoiceDomain::Players { .. } => {
            let (candidates, minimum, maximum) = player_offer(txn, task, choice.domain)?;
            if maximum == 0 {
                Offer::Only(Picked::Nothing)
            } else if minimum == candidates.len() {
                Offer::Only(Picked::players(candidates))
            } else {
                Offer::Ask
            }
        }
        ChoiceDomain::Objects { .. } | ChoiceDomain::PerType { .. } => {
            let parts = parts(txn, task, choice, asked)?;
            if !parts.iter().all(Part::forced) {
                return Ok(Offer::Ask);
            }
            let taken = parts.into_iter().filter(|part| part.maximum > 0);
            Offer::Only(kept(taken.map(|part| part.candidates)))
        }
        ChoiceDomain::Division { .. } => return Err("a division asks its own question".into()),
    })
}

/// CR 205.2b: one permanent can fill several types' slots but is kept only once.
fn kept(slots: impl Iterator<Item = Vec<ObjectId>>) -> Picked {
    let mut objects = Vec::new();
    for object in slots.flatten() {
        if !objects.contains(&object) {
            objects.push(object);
        }
    }
    Picked::things(objects)
}

/// CR 608.2d, 800.4a: the players still in the game to choose among, and how
/// many of them.
pub(super) fn player_offer(
    txn: &RulesTxn,
    task: &Task,
    domain: &ChoiceDomain,
) -> Result<(Vec<PlayerId>, usize, usize), String> {
    let ChoiceDomain::Players {
        players,
        minimum,
        maximum,
    } = domain
    else {
        return Err("missing player choice".into());
    };
    let mut candidates = txn.control_players(task, players)?;
    candidates.retain(|player| txn.is_live(*player));
    let min = txn.amount(task, minimum)?;
    let max = txn.amount(task, maximum)?;
    if min.is_negative() || max < min {
        return Err("invalid kernel choice bounds".into());
    }
    let (min, max) = (
        capped(&min, candidates.len()),
        capped(&max, candidates.len()),
    );
    Ok((candidates, min, max))
}

/// The parts of `member`'s one question that have a candidate, in printed
/// order (CR 101.4c), each with its candidates in `asked`'s handle order.
fn parts(
    txn: &RulesTxn,
    task: &Task,
    choice: &Choice<'_>,
    asked: Asked,
) -> Result<Vec<Part>, String> {
    let probe = asking(task, choice, asked);
    let mut parts = Vec::new();
    match choice.domain {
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
            together: None,
            ..
        } => {
            let mut candidates = txn.control_objects(&probe, set)?;
            // CR 701.38a: the options are those the vote began with.
            if let Stage::Ask(AskKind::Choosing {
                vote: Some(vote), ..
            }) = task.stage
            {
                candidates.retain(|object| txn.voted_objects(vote).contains(object));
            }
            let (minimum, maximum) = finding::pick_bounds(txn, &probe, choice.domain, &candidates)?;
            parts.push(Part {
                kind: None,
                hidden: hidden_pick(txn, &probe, set, candidates.len(), minimum)?,
                minimum,
                maximum,
                candidates,
            });
        }
        _ => return Err("invalid choice for each player".into()),
    }
    parts.retain(|part| part.hidden == Some(true) || !part.candidates.is_empty());
    for part in &mut parts {
        part.candidates = ordered(txn, asked.by, std::mem::take(&mut part.candidates));
    }
    Ok(parts)
}

/// Every seat in the order a choice asks: APNAP (CR 101.4), or turn order from
/// a named first player (CR 701.38a).
fn asking_order(
    txn: &RulesTxn,
    task: &Task,
    start: Option<&PlayerExpr>,
) -> Result<Vec<PlayerId>, String> {
    let Some(start) = start else {
        return Ok(txn.apnap_seats().collect());
    };
    let [first] = txn.control_players(task, start)?[..] else {
        return Err("a choice in turn order starts with one player".into());
    };
    Ok(txn.seating().from(first).collect())
}

fn progress(task: &mut Task) -> Result<(&mut Vec<Asked>, &mut Vec<ChoiceAnswer>), String> {
    match &mut task.stage {
        Stage::Ask(AskKind::Choosing {
            remaining, answers, ..
        }) => Ok((remaining, answers)),
        _ => Err("missing choice".into()),
    }
}

pub(super) fn begin(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    let choice = choice(node)?;
    let asked: Vec<_> = match choice.chooser {
        ChoiceBy::Each {
            players,
            decider,
            start,
            ..
        } => {
            let decider = match decider {
                Some(decider) => match named_chooser(txn, &task, decider)? {
                    Some(player) => Some(player),
                    None => return txn.return_kernel(task.resume),
                },
                None => None,
            };
            let named = txn.control_players(&task, players)?;
            asking_order(txn, &task, start.as_ref())?
                .into_iter()
                .filter(|seat| named.contains(seat) && txn.is_live(*seat))
                .map(|seat| Asked {
                    by: decider.unwrap_or(seat),
                    for_: seat,
                })
                .collect()
        }
        ChoiceBy::Decision { player, .. } => match named_chooser(txn, &task, player)? {
            Some(player) => vec![Asked::own(player)],
            None => return txn.return_kernel(task.resume),
        },
        ChoiceBy::Random { .. } => return Err("chance asks nobody".into()),
    };
    let vote = match choice.domain {
        ChoiceDomain::Words { words } if choice.vote() => {
            if asked.is_empty() {
                return Err("a vote has no voter".into());
            }
            Some(txn.begin_vote(words.clone(), vec![])?)
        }
        // CR 609.3: with nothing to vote for there is no vote.
        ChoiceDomain::Objects { set, .. } if choice.vote() => {
            let objects = ordered(
                txn,
                txn.entry(txn.kernel_root()?.stack_id)?.controller,
                txn.control_objects(&task, set)?,
            );
            if objects.is_empty() {
                return txn.return_kernel(task.resume);
            }
            let named = |object: &ObjectId| {
                let names = txn.object_names(txn.current(*object)?)?;
                Ok(match names.is_empty() {
                    true => "a face-down permanent".to_owned(),
                    false => names.join(" // "),
                })
            };
            let names = objects.iter().map(named).collect::<Result<_, String>>()?;
            Some(txn.begin_vote(names, objects)?)
        }
        _ => None,
    };
    task.stage = Stage::Ask(AskKind::Choosing {
        remaining: asked.clone(),
        asked,
        answers: Vec::new(),
        vote,
        naming: false,
    });
    advance(txn, task, node)
}

/// The one player a choice is asked of, whether or not they are still here.
pub(super) fn named_chooser(
    txn: &RulesTxn,
    task: &Task,
    expression: &PlayerExpr,
) -> Result<Option<PlayerId>, String> {
    match txn.control_players(task, expression)?[..] {
        [] => Ok(None),
        [player] => Ok(Some(player)),
        _ => Err("kernel choice requires one player".into()),
    }
}

/// CR 800.4g: the players the resolving object's controller may name to choose
/// in place of one who left: another opponent, while there is one.
fn stand_ins(txn: &RulesTxn) -> Result<(PlayerId, Vec<PlayerId>), String> {
    let you = txn.entry(txn.kernel_root()?.stack_id)?.controller;
    let opponents = txn.opponents(you);
    Ok((
        you,
        if opponents.is_empty() {
            vec![you]
        } else {
            opponents
        },
    ))
}

/// CR 800.4a, 800.4g: whether nobody chooses for `player`, who has left: the
/// resolving object's controller has too, so its choices are over.
pub(super) fn nobody_chooses(txn: &RulesTxn, player: PlayerId) -> Result<bool, String> {
    let controller = txn.entry(txn.kernel_root()?.stack_id)?.controller;
    Ok(!txn.is_live(player) && !txn.is_live(controller))
}

/// CR 800.4g: who chooses what `player` was to choose: that player, or the
/// only one who can in their place. `None` while the controller must say who.
pub(super) fn stand_in(txn: &RulesTxn, player: PlayerId) -> Result<Option<PlayerId>, String> {
    if txn.is_live(player) {
        return Ok(Some(player));
    }
    Ok(match stand_ins(txn)?.1[..] {
        [only] => Some(only),
        _ => None,
    })
}

/// CR 800.4g: a substitute decides for an absent opponent, never
/// for a player who is still able to decide.
pub(super) fn optional_chooser(
    txn: &RulesTxn,
    named: PlayerId,
    by: PlayerId,
) -> Result<bool, String> {
    Ok(
        txn.is_live(by)
            && (by == named || (!txn.is_live(named) && stand_ins(txn)?.1.contains(&by))),
    )
}

/// CR 800.4g: asks the controller who makes the choice `gone` was to make.
pub(super) fn name_stand_in(txn: &mut RulesTxn, mut task: Task, gone: PlayerId) {
    task.stage = Stage::Ask(AskKind::Choosing {
        asked: vec![Asked::own(gone)],
        remaining: vec![Asked::own(gone)],
        answers: Vec::new(),
        vote: None,
        naming: true,
    });
    txn.install_kernel(task);
}

pub(super) fn naming_request(txn: &RulesTxn) -> Result<Decision<Rules>, String> {
    let (you, others) = stand_ins(txn)?;
    let others = others
        .into_iter()
        .map(|player| Candidate::Player { player });
    Ok(txn.pick(you, Reason::ResolveEntityChoice, others.collect(), 1, 1))
}

/// `by` answers everything the player who left was still to answer.
fn replace_chooser(task: &mut Task, by: PlayerId) -> Result<(), String> {
    let Stage::Ask(AskKind::Choosing {
        asked,
        remaining,
        naming,
        ..
    }) = &mut task.stage
    else {
        return Err("missing choice".into());
    };
    let gone = remaining.first().ok_or("missing member")?.by;
    let done = asked.len() - remaining.len();
    for asked in asked[done..].iter_mut().chain(remaining) {
        if asked.by == gone {
            asked.by = by;
        }
    }
    *naming = false;
    Ok(())
}

/// The controller has named who chooses.
fn answer_naming(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    let input = txn.rules_mut().pending.take();
    if !txn.is_live(txn.entry(txn.kernel_root()?.stack_id)?.controller) {
        return txn.return_kernel(task.resume);
    }
    let allowed = stand_ins(txn)?.1;
    let by = match &allowed[..] {
        [only] => *only,
        _ => match input.ok_or("missing answer to a choice")?.players()?[..] {
            [by] if allowed.contains(&by) => by,
            // CR 800.4a: the one named left before this was read.
            _ => {
                txn.install_kernel(task);
                return Ok(());
            }
        },
    };
    match node {
        Node::Optional { up_to: false, .. } => {
            task.stage = Stage::Ask(AskKind::Optional { chooser: by });
            txn.install_kernel(task);
            Ok(())
        }
        Node::Choose {
            chooser: ChoiceBy::Decision { .. },
            domain: ChoiceDomain::Objects { .. } | ChoiceDomain::Division { .. },
            ..
        } => {
            task.stage = Stage::Run;
            super::execution::choose_by(txn, task, node, Some(by))
        }
        _ => {
            replace_chooser(&mut task, by)?;
            advance(txn, task, node)
        }
    }
}

/// Records what a member with no real choice must choose and asks the next
/// member who has one; once every member is done, performs the body.
fn advance(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    let choice = choice(node)?;
    while let Some(&asked) = progress(&mut task)?.0.first() {
        let offer = offered(txn, &task, &choice, asked)?;
        if matches!(offer, Offer::Ask) {
            // CR 800.4g: someone else answers for a player who has left.
            match stand_in(txn, asked.by)? {
                Some(by) => replace_chooser(&mut task, by)?,
                None => {
                    let Stage::Ask(AskKind::Choosing { naming, .. }) = &mut task.stage else {
                        return Err("missing choice".into());
                    };
                    *naming = true;
                }
            }
            txn.install_kernel(task);
            return Ok(());
        }
        if let (Offer::Only(picked), Stage::Ask(AskKind::Choosing { vote, .. })) =
            (&offer, &task.stage)
            && let Some(record) = *vote
        {
            txn.cast_ballot(record, asked.answered(picked.clone()))?;
        }
        let (remaining, answers) = progress(&mut task)?;
        match offer {
            Offer::Ask => {}
            Offer::Skip => {}
            Offer::Only(picked) => answers.push(asked.answered(picked)),
        }
        remaining.remove(0);
    }
    finish(txn, task, &choice)
}

/// CR 800.4a: what there is to ask, nothing of a member who left the game.
fn offered(
    txn: &RulesTxn,
    task: &Task,
    choice: &Choice<'_>,
    asked: Asked,
) -> Result<Offer, String> {
    let gone = matches!(choice.chooser, ChoiceBy::Each { .. }) && !txn.is_live(asked.for_);
    if gone || nobody_chooses(txn, asked.by)? {
        return Ok(Offer::Skip);
    }
    let offer = offer(txn, task, choice, asked)?;
    let votes = matches!(
        &task.stage,
        Stage::Ask(AskKind::Choosing { vote: Some(_), .. })
    );
    // CR 701.38a: with nothing left to vote for, nobody votes.
    Ok(match offer {
        Offer::Only(Picked::Nothing) if votes => Offer::Skip,
        offer => offer,
    })
}

/// Performs what the answers decide: the chosen instruction, or the body.
fn finish(txn: &mut RulesTxn, mut task: Task, choice: &Choice<'_>) -> Result<(), String> {
    let Stage::Ask(AskKind::Choosing {
        mut answers, vote, ..
    }) = std::mem::take(&mut task.stage)
    else {
        return Err("missing choice".into());
    };
    if let ChoiceDomain::Instructions { .. } = choice.domain {
        return match answers[..] {
            [
                ChoiceAnswer {
                    picked: Picked::Option(index),
                    ..
                },
            ] => {
                txn.install_kernel(task.child(index + 1));
                Ok(())
            }
            _ => txn.return_kernel(task.resume),
        };
    }
    if choice.yes_or_no() {
        // CR 608.2f, 800.4a: the members still in the game who said yes act
        // together, once; "who does" reads them.
        answers.retain(|answer| txn.is_live(answer.for_));
        let accepted: Vec<_> = answers
            .iter()
            .filter(|answer| answer.picked != Picked::Nothing)
            .map(|answer| answer.for_)
            .collect();
        super::evaluated::record_players(txn, &task, accepted.clone())?;
        if accepted.is_empty() {
            return txn.return_kernel(task.resume);
        }
    }
    if vote.is_some() && matches!(choice.domain, ChoiceDomain::Objects { .. }) {
        answers = votes::leading(&answers);
    }
    // CR 609.3: an impossible selection of one player skips its body only.
    if matches!(choice.domain, ChoiceDomain::Players { minimum, maximum, .. }
        if !choice.yes_or_no() && minimum == maximum && *minimum == Amount::fixed(1))
        && answers
            .iter()
            .all(|answer| answer.picked == Picked::Nothing)
    {
        return txn.return_kernel(task.resume);
    }
    // CR 609.3: a value nobody could name is read by nothing.
    if answers.is_empty() && matches!(choice.domain, ChoiceDomain::Value { .. }) {
        return txn.return_kernel(task.resume);
    }
    // CR 400.7, 607.2d: only the permanent whose ability this is keeps it.
    if let (Some(link), [answer]) = (choice.keep, &answers[..])
        && let Resolved::Present(source) = txn.evaluated_object(&task, &Ref::Source)?
    {
        txn.keep_choice(source, link, answer.clone(), choice.chooser.is_secret());
    }
    // What each chose in secret is shown once all have chosen; one a
    // permanent keeps stays secret. Ballots and each "you may" are told as
    // they are given.
    let secretly = choice.chooser.is_secret();
    if !(secretly && choice.keep.is_some()) && vote.is_none() && !choice.yes_or_no() {
        publish::table_events::choices_made(txn, secretly, &answers);
    }
    let mut child = task.child(0);
    let picked: Vec<_> = (answers.iter())
        .flat_map(|answer| answer.picked.objects().to_vec())
        .collect();
    let mut binding = Binding::Answers { answers, vote };
    // CR 701.20a: a pile of revealed cards stays revealed.
    if let ChoiceDomain::Pile { first, .. } = choice.domain
        && let Some(Binding::Inspected { shown_to, .. }) = task.bindings.get(first)
    {
        binding = Binding::Inspected {
            cards: picked,
            shown_to: *shown_to,
            searched: false,
        };
    }
    child.bindings.insert(choice.var, binding);
    txn.install_kernel(child);
    Ok(())
}

pub(super) fn answer(txn: &mut RulesTxn, mut task: Task, node: &Node) -> Result<(), String> {
    if matches!(
        task.stage,
        Stage::Ask(AskKind::Choosing { naming: true, .. })
    ) {
        return answer_naming(txn, task, node);
    }
    // CR 608.2d, 610.3: a card returning as a departed player's permanent leaves
    // can change the offer an answer was accepted for, so ask again.
    let pending = txn.state.rules.pending.as_ref();
    let stale = pending.is_some_and(|input| txn.validate_pending(input).is_err());
    let input = txn.rules_mut().pending.take();
    let choice = choice(node)?;
    let Stage::Ask(AskKind::Choosing {
        ref remaining,
        vote,
        ..
    }) = task.stage
    else {
        return Err("missing choice".into());
    };
    let asked = *remaining.first().ok_or("missing member")?;
    // CR 800.4a, 800.4g: a member who left while asked is skipped, a single
    // chooser replaced, and one with nothing left to choose no longer asked.
    let open = txn.is_live(asked.by) && matches!(offered(txn, &task, &choice, asked)?, Offer::Ask);
    if !open {
        return advance(txn, task, node);
    }
    if stale {
        txn.install_kernel(task);
        return Ok(());
    }
    let input = input.ok_or("missing answer to a choice")?;
    let picked = picked(txn, &task, node, &choice, asked, input)?;
    let answer = asked.answered(picked);
    if let Some(record) = vote {
        txn.cast_ballot(record, answer.clone())?;
    }
    let (remaining, answers) = progress(&mut task)?;
    remaining.remove(0);
    answers.push(answer);
    advance(txn, task, node)
}

/// The answer `input` gives, checked against what was offered.
fn picked(
    txn: &mut RulesTxn,
    task: &Task,
    node: &Node,
    choice: &Choice<'_>,
    asked: Asked,
    input: PendingInput,
) -> Result<Picked, String> {
    match choice.domain {
        ChoiceDomain::Value { kind } => picked_value(txn, task, kind, &input).map(Picked::Value),
        ChoiceDomain::Words { words } => match input.one()? {
            Candidate::Instruction { index } if usize::from(*index) < words.len() => {
                Ok(if choice.vote() {
                    Picked::Option(u32::from(*index))
                } else {
                    let word = words[usize::from(*index)].clone();
                    Picked::Value(PickedValue::Word { word })
                })
            }
            _ => Err("expected one of the named words".into()),
        },
        ChoiceDomain::Instructions { .. } => {
            let Candidate::Instruction { index } = *input.one()? else {
                return Err("expected an instruction option".into());
            };
            // CR 608.2d: the answer is one of the options offered.
            if !txn
                .possible_options(task, choice.domain, Some(asked.by))?
                .contains(&index)
            {
                return Err("instruction option not possible".into());
            }
            Ok(Picked::Option(u32::from(index)))
        }
        ChoiceDomain::Pile { set, .. } => {
            let Candidate::Instruction { index } = *input.one()? else {
                return Err("expected one of the piles".into());
            };
            let [first, second] = txn.piles(task, choice.domain)?;
            if set.shown_cards().is_some()
                && let Some(events) = &mut txn.table_events
            {
                events.push(publish::table_events::Beat::PileChosen(asked.by, index));
            }
            match index {
                0 => Ok(Picked::things(first)),
                1 => Ok(Picked::things(second)),
                _ => Err("expected one of two piles".into()),
            }
        }
        ChoiceDomain::Players { .. } if choice.yes_or_no() => {
            let yes = input.flag(Flag::Accept)?;
            optional_answered(txn, task, node, asked.for_, yes, None)?;
            Ok(Picked::players(
                yes.then_some(asked.for_).into_iter().collect(),
            ))
        }
        ChoiceDomain::Players { .. } => {
            let (mut offered, minimum, maximum) = player_offer(txn, task, choice.domain)?;
            let chosen = input.players()?;
            if !(minimum..=maximum).contains(&chosen.len())
                || chosen.iter().collect::<BTreeSet<_>>().len() != chosen.len()
                || chosen.iter().any(|player| !offered.contains(player))
            {
                return Err("invalid kernel player choice".into());
            }
            // Bind in the offer's (APNAP) order, not the answer's.
            offered.retain(|player| chosen.contains(player));
            Ok(Picked::players(offered))
        }
        ChoiceDomain::Objects { .. } | ChoiceDomain::PerType { .. } => {
            let parts = parts(txn, task, choice, asked)?;
            let picks = input.objects_by_slot()?;
            if picks.len() != parts.len()
                || !parts.iter().zip(&picks).all(|(part, o)| part.admits(o))
            {
                return Err("invalid choice for each player".into());
            }
            Ok(kept(picks.into_iter()))
        }
        ChoiceDomain::Division { .. } => Err("a division asks its own question".into()),
    }
}

fn picked_value(
    txn: &RulesTxn,
    task: &Task,
    domain: &ValueDomain,
    input: &PendingInput,
) -> Result<PickedValue, String> {
    let value = kept::picked_value(input)?;
    if let (PickedValue::CounterKind { counter }, ValueDomain::CounterKind { on }) =
        (&value, domain)
        && !task.offered_kinds(txn, on)?.contains(counter)
    {
        return Err("expected a chosen value".into());
    }
    if !value.within(domain) {
        return Err("chosen value outside its domain".into());
    }
    Ok(value)
}

/// CR 101.4a-b: the asked player sees every earlier choice, but not what
/// was picked from a hand.
pub(super) fn request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Ask(AskKind::Choosing { remaining, .. }) = &task.stage else {
        return Err("missing choice".into());
    };
    let asked = *remaining.first().ok_or("missing member")?;
    let node = txn.node_at(task)?.0;
    let choice = choice(node)?;
    let bound = |n| u32::try_from(n).map_err(|_| "too many public candidates");
    match choice.domain {
        ChoiceDomain::Value { .. }
        | ChoiceDomain::Words { .. }
        | ChoiceDomain::Instructions { .. }
        | ChoiceDomain::Pile { .. } => {
            return queries::value_choice_request(txn, task, player);
        }
        // CR 608.2d: the member says whether they act.
        ChoiceDomain::Players { .. } if choice.yes_or_no() => {
            return Ok(Some(txn.pick_flags(
                player,
                Reason::OptionalEffect,
                &[Flag::Accept, Flag::Decline],
            )));
        }
        // CR 608.2d: one answer names every chosen player.
        ChoiceDomain::Players { .. } => {
            let (offered, minimum, maximum) = player_offer(txn, task, choice.domain)?;
            if offered.is_empty() {
                return Ok(None);
            }
            return Ok(Some(
                txn.pick(
                    player,
                    Reason::ResolveEntityChoice,
                    offered
                        .into_iter()
                        .map(|player| Candidate::Player { player })
                        .collect(),
                    bound(minimum)?,
                    bound(maximum)?,
                ),
            ));
        }
        _ => {}
    }
    let parts = parts(txn, task, &choice, asked)?;
    if parts.is_empty() {
        return Ok(None);
    }
    // CR 205.2b: a permanent of several types is one candidate, allowed in
    // each of their slots.
    let offered: BTreeSet<_> = parts.iter().flat_map(|part| &part.candidates).collect();
    let offered = ordered(txn, player, offered.into_iter().copied().collect());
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
            match task.finds(node) {
                true => Reason::SearchLibrary,
                false => Reason::ChooseForEach {
                    member: asked.for_,
                    types: parts.iter().filter_map(|part| part.kind).collect(),
                },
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

/// The saved progress asks the players the node names, in its order, and
/// holds one fitting answer for each member who has answered.
pub(super) fn validate(txn: &RulesTxn, task: &Task, node: &Node) -> Result<(), String> {
    let invalid = || Err("invalid choice progress".to_string());
    let choice = choice(node)?;
    let Stage::Ask(AskKind::Choosing {
        asked,
        remaining,
        answers,
        vote,
        naming,
    }) = &task.stage
    else {
        return Err("missing choice".into());
    };
    let Some(done) = asked.len().checked_sub(remaining.len()) else {
        return invalid();
    };
    let done = &asked[..done];
    if remaining.is_empty() || asked[done.len()..] != remaining[..] {
        return invalid();
    }
    match choice.chooser {
        ChoiceBy::Decision { player, .. } => {
            let [only] = asked[..] else {
                return invalid();
            };
            if txn.control_players(task, player)? != [only.for_]
                || !chooses_for(txn, only.by, only.for_)
            {
                return Err("kernel choice differs from its chooser".into());
            }
        }
        ChoiceBy::Each {
            players,
            decider,
            start,
            ..
        } => {
            let decider = match decider {
                Some(expression) => match txn.control_players(task, expression)?[..] {
                    [player] => Some(player),
                    _ => return invalid(),
                },
                None => None,
            };
            // CR 800.4a: a member who has left since the choice began keeps
            // its seat in the saved order; the denoted players are only the live ones.
            let members = txn.control_players(task, players)?;
            let mut order = asking_order(txn, task, start.as_ref())?.into_iter();
            if !asked.iter().all(|asked| {
                chooses_for(txn, asked.by, decider.unwrap_or(asked.for_))
                    && (members.contains(&asked.for_) || !txn.is_live(asked.for_))
                    && order.any(|seat| seat == asked.for_)
            }) {
                return invalid();
            }
        }
        ChoiceBy::Random { .. } => return invalid(),
    }
    // CR 800.4g: the controller names someone only for a player who has left.
    if *naming && txn.is_live(remaining[0].by) {
        return invalid();
    }
    let mut seats = done.iter();
    if !answers.iter().all(|answer| {
        seats.any(|asked| asked.for_ == answer.for_ && Some(asked.by) == answer.by)
            && fits(answer, choice.domain)
    }) {
        return invalid();
    }
    // CR 701.23a: each searcher found no more than they could, among their own.
    if let ChoiceDomain::Objects { set, maximum, .. } = choice.domain
        && task.searched(set).is_some()
    {
        for (answer, asked) in (answers.iter())
            .filter_map(|answer| Some((answer, done.iter().find(|a| a.for_ == answer.for_)?)))
            .filter(|(answer, _)| txn.is_live(answer.for_))
        {
            let (found, probe) = (answer.picked.objects(), asking(task, &choice, *asked));
            let there = txn.control_objects(&probe, set)?;
            let most = super::execution::capped(&txn.amount(&probe, maximum)?, there.len());
            if found.len() > most || !found.iter().all(|card| there.contains(card)) {
                return invalid();
            }
        }
    }
    match (vote, choice.domain) {
        (None, _) if !choice.vote() => Ok(()),
        // CR 701.38a: the vote is this resolution's own record between the
        // node's words. Every player still in the game votes; a ballot cast
        // before its voter left stays (CR 800.4a).
        (Some(record), ChoiceDomain::Words { words })
            if choice.vote()
                && txn.own_ballots(*record, Some(words))? == answers
                && (txn.seating().all())
                    .filter(|seat| txn.is_live(*seat))
                    .all(|seat| {
                        remaining.iter().any(|asked| asked.for_ == seat)
                            || answers.iter().any(|answer| answer.for_ == seat)
                    }) =>
        {
            Ok(())
        }
        (Some(record), ChoiceDomain::Objects { .. })
            if choice.vote() && txn.own_ballots(*record, None)? == answers =>
        {
            Ok(())
        }
        _ => Err("invalid vote progress".into()),
    }
}

/// CR 800.4g: whether `by` may answer what `player` was to choose.
pub(super) fn chooses_for(txn: &RulesTxn, by: PlayerId, player: PlayerId) -> bool {
    by == player || !txn.is_live(player)
}

/// Whether a saved answer is one the domain can have.
pub(super) fn fits(answer: &ChoiceAnswer, domain: &ChoiceDomain) -> bool {
    answer.picked.is_canonical()
        && match (&answer.picked, domain) {
            (Picked::Value(value), ChoiceDomain::Value { kind }) => value.within(kind),
            (Picked::Value(PickedValue::Word { word }), ChoiceDomain::Words { words }) => {
                words.contains(word)
            }
            (Picked::Option(index), ChoiceDomain::Words { words }) => {
                (*index as usize) < words.len()
            }
            (
                Picked::Things(_) | Picked::Nothing,
                ChoiceDomain::Objects { .. }
                | ChoiceDomain::PerType { .. }
                | ChoiceDomain::Pile { .. },
            )
            | (Picked::Players(_) | Picked::Nothing, ChoiceDomain::Players { .. }) => true,
            _ => false,
        }
}
