//! CR 701.20a, 701.20e: an inspection lasts while the instructions that read
//! its cards resolve.
//!
//! A look or a reveal step lowers to a [`Node::Inspect`] with an empty body
//! (`rules::look::inspect`, `rules::reveal::inspect`); the later steps of its
//! block that read "it" or "that card" lower as reads of its variable. Once
//! the block's control is applied, each such inspection takes its following
//! siblings, through the last one that reads its variable, as its body. A
//! card a player alone looked at is then shown to them exactly while those
//! instructions resolve, and every later instruction runs after it ends.
//! Steps that read nothing of it ("Look at target player's hand. Draw a
//! card.") stay outside. A reveal of cards an earlier look bound ("you may
//! reveal it and put it into your hand") lasts through the steps that read
//! those cards (CR 701.20a: shown as long as necessary to complete it).
//!
//! A choice among inspected cards ("you choose a nonland card from it")
//! lowers with an empty body too, and takes the following siblings that
//! read the cards it chose ("that player discards that card") the same
//! way (CR 608.2d). So does a choice of a player ("choose an opponent"),
//! through the last sibling that reads that player, and a chosen value only
//! the conditions of later steps read ("if that card has the chosen name").
//! A choice between
//! instructions is never folded.
//!
//! A sibling whose reads the kernel scan cannot inspect rejects under
//! `compose.inspection:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::Node;
use std::collections::BTreeSet;

fn reject<T>(detail: &str) -> Result<T, Failure> {
    Err(unsupported("compose.inspection", detail))
}

fn empty(body: &Node) -> bool {
    matches!(body, Node::Seq(members) if members.is_empty())
}

/// Whether `node` binds cards, a player or a value for the siblings that read
/// them: an inspection or a choice, before its body is folded. It may be
/// optional ("you may look at"), show what chance picked, hold the choice
/// among the cards a search shows, or stand once for each way to search.
fn unfolded_binder(node: &Node) -> bool {
    match node.unnamed() {
        Node::Optional { node, .. } => {
            !matches!(node.unnamed(), Node::Optional { .. }) && shows(node) && unfolded_binder(node)
        }
        Node::Choose {
            domain: kir::ChoiceDomain::Instructions { options, .. },
            body,
            ..
        } => {
            empty(body)
                && options
                    .iter()
                    .all(|option| shows(option) && unfolded_binder(option))
        }
        Node::Inspect { body, .. }
        | Node::Choose {
            domain:
                kir::ChoiceDomain::Objects { .. }
                | kir::ChoiceDomain::Players { .. }
                | kir::ChoiceDomain::Value { .. },
            body,
            keep: None,
            ..
        } => empty(body) || opens(node) && unfolded_binder(body),
        _ => false,
    }
}

/// Whether `node` shows cards, or offers ways to.
fn shows(node: &Node) -> bool {
    match node.unnamed() {
        Node::Inspect { .. } => true,
        Node::Choose {
            domain: kir::ChoiceDomain::Instructions { options, .. },
            ..
        } => options.iter().all(shows),
        _ => false,
    }
}

/// Whether the body of `node` is the binder its readers go into: a search is
/// a look and a choice in one step, and the reveal of some cards of a hand a
/// pick and a look.
fn opens(node: &Node) -> bool {
    match node.unnamed() {
        Node::Inspect {
            source: kir::InspectSource::Search { .. },
            body,
            ..
        } => matches!(&**body, Node::Choose { .. }),
        Node::Choose { body, .. } => matches!(
            &**body,
            Node::Inspect {
                source: kir::InspectSource::Objects { .. },
                ..
            }
        ),
        _ => false,
    }
}

/// The variables whose reads read the cards an [`unfolded_binder`] binds: its
/// own, and, for an inspection, those its source names ("reveal it" shows the
/// card an earlier look bound, and "put it into your hand" then reads that
/// look's variable).
fn shown_vars(node: &Node) -> Result<BTreeSet<u32>, Failure> {
    Ok(match node.unnamed() {
        Node::Optional { node, .. } => shown_vars(node)?,
        Node::Choose {
            domain: kir::ChoiceDomain::Instructions { options, .. },
            ..
        } => shown_vars(options.first().expect("a way to search"))?,
        Node::Inspect {
            var, source, body, ..
        } => {
            let mut vars = match opens(node) {
                true => shown_vars(body)?,
                false => match kir::bound_reads(node) {
                    Some(reads) => reads,
                    None => return reject("unscanned_reader"),
                },
            };
            vars.insert(*var);
            if let kir::InspectSource::LibraryTop {
                until: Some(until), ..
            } = source
            {
                vars.insert(until.found);
            }
            vars
        }
        Node::Choose { var, body, .. } => match opens(node) {
            true => shown_vars(body)?,
            false => BTreeSet::from([*var]),
        },
        _ => unreachable!("a binder"),
    })
}

/// Puts `readers` into the body of an [`unfolded_binder`], or a copy into each
/// way to search.
fn fill(node: &mut Node, readers: Vec<Node>) {
    let inner = opens(node);
    match node {
        Node::Keep { node, .. } | Node::Optional { node, .. } => fill(node, readers),
        Node::Choose {
            domain: kir::ChoiceDomain::Instructions { options, .. },
            ..
        } => (options.iter_mut()).for_each(|option| fill(option, readers.clone())),
        Node::Inspect { body, .. } | Node::Choose { body, .. } if inner => fill(body, readers),
        Node::Inspect { body, .. } | Node::Choose { body, .. } => **body = Node::Seq(readers),
        _ => unreachable!("a binder"),
    }
}

/// The position, among `siblings`, of the last one that reads any of
/// `vars`, or the cards an unfolded choice among them binds (CR 608.2c:
/// "that card" reads the choice, which reads the inspection). `steps`: and
/// the last one that reads what those did.
fn last_reader<'n>(
    siblings: impl IntoIterator<Item = &'n Node> + Clone,
    vars: &BTreeSet<u32>,
    steps: bool,
) -> Result<Option<usize>, Failure> {
    let mut vars = vars.clone();
    let mut last = None;
    for (index, node) in siblings.clone().into_iter().enumerate() {
        match kir::bound_reads(node) {
            Some(reads) if !reads.is_disjoint(&vars) => {
                last = Some(index);
                if matches!(node.unnamed(), Node::Choose { .. }) && unfolded_binder(node) {
                    vars.extend(shown_vars(node)?);
                }
            }
            Some(_) => {}
            None => return reject("unscanned_reader"),
        }
    }
    let Some(mut last) = last.filter(|_| steps) else {
        return Ok(last);
    };
    // CR 608.2c: a later sibling that reads what one of these did ("exile
    // it. You may play that card") belongs to them.
    let mut named = BTreeSet::new();
    for (index, node) in siblings.into_iter().enumerate() {
        let Some(reads) = kir::past_reads(node) else {
            return reject("unscanned_reader");
        };
        // CR 603.7a, 603.12: a trigger they create waits outside.
        let created = matches!(
            node.unnamed(),
            Node::Delayed { .. } | Node::Reflexive { .. }
        );
        if !created && !reads.is_disjoint(&named) {
            last = last.max(index);
        }
        if index <= last {
            named.extend((node.kept()).map(|id| kir::Past::Step { id }));
        }
    }
    Ok(Some(last))
}

/// CR 608.2c, 603.7c, 603.12: when what `binder` leads to is one action, a
/// search and its move are one step. Then the search itself has the name of
/// that action, and what reads only the action follows it: a shuffle happens
/// though nothing is found, and a trigger is created by an instruction of its
/// own. The number of `siblings` that go inside; `None` for any other binder.
fn whole_step<'n>(
    binder: &Node,
    siblings: impl IntoIterator<Item = &'n Node> + Clone,
) -> Result<Option<usize>, Failure> {
    let created = |node: &Node| {
        matches!(
            node.unnamed(),
            Node::Delayed { .. } | Node::Reflexive { .. }
        )
    };
    if binder.kept().is_some() || !binder.searches() && !siblings.clone().into_iter().any(created) {
        return Ok(None);
    }
    let Some(last) = last_reader(siblings.clone(), &shown_vars(binder)?, false)? else {
        return Ok(None);
    };
    let inside: Vec<_> = siblings.into_iter().take(last + 1).cloned().collect();
    let mut names = inside.iter().filter_map(Node::kept);
    let alone = names.next().is_some() && names.next().is_none();
    let unread = inside.iter().all(|node| {
        kir::past_reads(node).is_some_and(|reads| {
            !(inside.iter().filter_map(Node::kept))
                .any(|id| reads.contains(&kir::Past::Step { id }))
        })
    });
    let mut whole = binder.clone();
    fill(&mut whole, inside);
    Ok((alone && unread && kir::step_of(&whole).is_some()).then_some(last + 1))
}

/// Takes the name of the one named step inside `node`.
fn unname(node: &mut Node) -> Option<u32> {
    if let Node::Keep { id, node: step } = node {
        let id = *id;
        let step = std::mem::replace(&mut **step, Node::Seq(vec![]));
        *node = step;
        return Some(id);
    }
    let mut found = None;
    let Ok(()) = node.try_children_mut(kir::Edges::RESOLUTION, &mut |child| {
        found = found.or_else(|| unname(child));
        Ok::<_, std::convert::Infallible>(())
    });
    found
}

/// Fold every inspection of the block's instructions (`instructions[base..]`)
/// around its readers.
pub(crate) fn fold(instructions: &mut Vec<Instruction>, base: usize) -> Result<(), Failure> {
    let mut at = base;
    while at < instructions.len() {
        let Instruction::Kernel { node, source_block } = &instructions[at];
        let source_block = *source_block;
        if unfolded_binder(node) {
            let vars = shown_vars(node)?;
            let later = instructions[at + 1..]
                .iter()
                .take_while(
                    |Instruction::Kernel {
                         source_block: b, ..
                     }| *b == source_block,
                )
                .map(|Instruction::Kernel { node, .. }| node);
            let whole = whole_step(node, later.clone())?;
            let last = match whole {
                Some(readers) => Some(readers - 1),
                None => last_reader(later, &vars, true)?,
            };
            if let Some(last) = last {
                let readers: Vec<Node> = instructions
                    .drain(at + 1..=at + 1 + last)
                    .map(|Instruction::Kernel { node, .. }| node)
                    .collect();
                let Instruction::Kernel { node, .. } = &mut instructions[at];
                read_inside(node, readers);
                if whole.is_some()
                    && let Some(id) = unname(node)
                {
                    let step = std::mem::replace(node, Node::Seq(vec![]));
                    *node = step.keep(id);
                }
            }
        }
        let Instruction::Kernel { node, .. } = &mut instructions[at];
        fold_node(node)?;
        at += 1;
    }
    Ok(())
}

fn fold_node(node: &mut Node) -> Result<(), Failure> {
    match node {
        Node::Seq(members) => fold_members(members),
        Node::Keep { node, .. } => fold_node(node),
        Node::Inspect {
            var,
            viewer,
            source,
            visibility: kir::InspectVisibility::Private,
            body,
        } => {
            fold_node(body)?;
            ask_unconditionally(*var, viewer, body)?;
            // CR 701.23b: nor does a search tell whether anything matched.
            let own_prefix = match source {
                kir::InspectSource::LibraryTop { player, .. } => player == viewer,
                kir::InspectSource::Search { .. } => true,
                _ => false,
            };
            private_choices(*var, own_prefix, body)
        }
        node => node.try_children_mut(kir::Edges::RESOLUTION, &mut fold_node),
    }
}

/// [`fold`] within one sequence.
pub(super) fn fold_members(members: &mut Vec<Node>) -> Result<(), Failure> {
    let mut at = 0;
    while at < members.len() {
        if unfolded_binder(&members[at])
            && let Some(last) = last_reader(&members[at + 1..], &shown_vars(&members[at])?, true)?
        {
            let end = at + 2 + last;
            let readers: Vec<Node> = members.drain(at + 1..end).collect();
            read_inside(&mut members[at], readers);
        }
        fold_node(&mut members[at])?;
        at += 1;
    }
    Ok(())
}

/// Puts `readers` into the body of `binder`. CR 608.2c: "you may look at [it].
/// If you do, ...": inside what the player accepted, they did.
fn read_inside(binder: &mut Node, readers: Vec<Node>) {
    let accepted = binder.kept().map(|id| kir::Cond::Past {
        of: kir::Past::Step { id },
        is: kir::StepDecision::Accepted,
    });
    let holds = |condition: &kir::Cond| Some(condition) == accepted.as_ref();
    let inside = |mut reader| {
        if let Node::If {
            condition,
            then,
            otherwise: None,
        } = &mut reader
        {
            if holds(condition) {
                return std::mem::replace(&mut **then, Node::Seq(vec![]));
            }
            if let kir::Cond::All { conditions } = condition {
                conditions.retain(|condition| !holds(condition));
                if let [_] = conditions[..] {
                    *condition = conditions.remove(0);
                }
            }
        }
        reader
    };
    let mut readers: Vec<_> = readers.into_iter().map(inside).collect();
    keep_out_of_shuffles(&mut readers);
    fill(binder, readers);
}

/// CR 701.24b: cards that a later step still moves from where they were shown
/// or found stay out of a shuffle before it.
fn keep_out_of_shuffles(steps: &mut [Node]) {
    let moved = |node: &Node| {
        let mut found = None;
        kir::visit_verbs(node, &mut |verb| {
            if let kir::Verb::Move { what, .. } = verb
                && let Some(shown) = what.shown_cards()
            {
                found = found.or(Some(shown.var));
            }
        });
        found
    };
    for at in 0..steps.len() {
        let (before, rest) = steps.split_at_mut(at);
        let (shuffle, later) = rest.split_first_mut().expect("a step");
        if let Node::Do(kir::Verb::Shuffle { except, .. }) = shuffle
            && except.is_none()
            && let Some(var) = later.iter().find_map(moved)
            && !before.iter().any(|step| moved(step) == Some(var))
        {
            *except = Some(kir::SetExpr::shown(var, kir::Pred::default()));
        }
    }
}

/// Whether `condition` reads the inspected variable `var`.
fn reads_var(condition: &kir::Cond, var: u32) -> Result<bool, Failure> {
    let probe = Node::If {
        condition: condition.clone(),
        then: Box::new(Node::Seq(vec![])),
        otherwise: None,
    };
    match kir::bound_reads(&probe) {
        Some(reads) => Ok(reads.contains(&var)),
        None => reject("unscanned_reader"),
    }
}

/// Whether performing `node` may ask a player to decide.
fn decides(node: &Node) -> bool {
    node.any_along(kir::Edges::BODIES, &mut |node| {
        matches!(
            node,
            Node::Optional { .. }
                | Node::Choose { .. }
                | Node::Pay(_)
                | Node::Do(kir::Verb::Play { .. })
        )
    })
}

/// CR 402.3, 701.20e: only `viewer` saw the cards of a private look
/// (`var`), so whether a question is asked must not depend on them: every
/// other player sees a decision pending. "If it's a land card, you may put
/// it onto the battlefield" asks its looker whatever the card is, and does
/// nothing for a card that does not match (`Optional` over `If`). That
/// rewrite is made only where no later instruction reads the recorded
/// decision (CR 118.12); one may read whether the card moved, which every
/// player saw (CR 400.2). "If you do" right after it is what accepting does,
/// so it joins the question. Any other decision
/// under a condition on the looked-at cards rejects as
/// `compose.inspection:private_match_decision`.
fn ask_unconditionally(var: u32, viewer: &kir::PlayerExpr, body: &mut Node) -> Result<(), Failure> {
    if let Node::Seq(members) = body {
        let mut at = 0;
        while at + 1 < members.len() {
            join_accepted(members, at);
            at += 1;
        }
        for at in 0..members.len() {
            let (read, later) = members[at..].split_first_mut().expect("a member");
            if (read.kept()).is_none_or(|id| !later.iter().any(|node| reads_decision(node, id))) {
                ask_first(var, viewer, read)?;
            }
        }
    }
    hidden_match_decides(var, body)
}

/// CR 608.2c: "If [match], you may [action]. If you do, [more]": the sentence
/// at `at + 1` moves into the question at `at`, whose only reader it is.
fn join_accepted(members: &mut Vec<Node>, at: usize) {
    let Some(id) = members[at].kept() else {
        return;
    };
    let accepted = kir::Cond::Past {
        of: kir::Past::Step { id },
        is: kir::StepDecision::Accepted,
    };
    let unread = |node: &Node| {
        kir::past_reads(node).is_some_and(|reads| !reads.contains(&kir::Past::Step { id }))
    };
    let joins = matches!(
        &members[at + 1],
        Node::If { condition, then, otherwise: None } if *condition == accepted && unread(then)
    ) && members[at + 2..].iter().all(unread);
    if !joins {
        return;
    }
    let mut later = members.split_off(at + 1);
    let action = match &mut members[at] {
        Node::Keep { node, .. } => match node.as_mut() {
            Node::If {
                then,
                otherwise: None,
                ..
            } => match then.as_mut() {
                Node::Optional {
                    up_to: false, node, ..
                } => Some(node),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    };
    let Some(action) = action else {
        members.append(&mut later);
        return;
    };
    let mut done = vec![std::mem::replace(action.as_mut(), Node::Seq(vec![]))];
    let Node::If { then: more, .. } = later.remove(0) else {
        return;
    };
    match *more {
        Node::Seq(more) => done.extend(more),
        more => done.push(more),
    }
    **action = Node::Seq(done);
    members.truncate(at + 1);
    members.append(&mut later);
}

/// Turn a question under a condition on the cards of `var` into that
/// question over the condition.
fn ask_first(var: u32, viewer: &kir::PlayerExpr, node: &mut Node) -> Result<(), Failure> {
    if let Node::Keep { node, .. } = node {
        return ask_first(var, viewer, node);
    }
    if let Node::If {
        condition,
        then,
        otherwise: None,
    } = node
        && let Node::Optional {
            chooser,
            up_to: false,
            node: action,
        } = then.as_mut()
        && chooser == viewer
        && reads_var(condition, var)?
    {
        let asked = Node::Optional {
            chooser: chooser.clone(),
            up_to: false,
            node: Box::new(Node::If {
                condition: condition.clone(),
                then: std::mem::replace(action, Box::new(Node::Seq(vec![]))),
                otherwise: None,
            }),
        };
        *node = asked;
    }
    Ok(())
}

/// Whether `node` reads what was decided of the step named `id`.
fn reads_decision(node: &Node, id: u32) -> bool {
    fn read(condition: &kir::Cond, step: kir::Past) -> bool {
        match condition {
            kir::Cond::Past { of, .. } => *of == step,
            kir::Cond::Not { condition } => read(condition, step),
            kir::Cond::All { conditions } => conditions.iter().any(|at| read(at, step)),
            _ => false,
        }
    }
    node.any_along(
        kir::Edges::BODIES,
        &mut |node| matches!(node, Node::If { condition, .. } if read(condition, kir::Past::Step { id })),
    )
}

fn hidden_match_decides(var: u32, node: &Node) -> Result<(), Failure> {
    node.try_walk(kir::Edges::BODIES, &mut |node| {
        if let Node::If {
            condition,
            then,
            otherwise,
        } = node
            && reads_var(condition, var)?
            && (decides(then) || otherwise.as_deref().is_some_and(decides))
        {
            return reject("private_match_decision");
        }
        Ok(())
    })
}

/// CR 402.3, 701.20e: a choice among the cards only `var`'s viewer saw.
/// Whether it asks anything must not depend on them: a choice over a
/// filtered pool is asked only when some card matches, so it rejects as
/// `compose.inspection:private_match_decision`; an unfiltered pool's size
/// is public. A chosen card may then move only to a public zone, or where the
/// looker orders it into a library: a hand would need their memory to follow
/// it, so that rejects as `compose.inspection:private_hidden_destination`.
///
/// The viewer's own library prefix (`own_prefix`) is the exception: its
/// choice is asked whenever the prefix is not empty, whatever its filter
/// matches (`AskKind::PickInspected`), and the viewer owns every zone its
/// cards can reach, so it follows them there. Only the partition of a
/// choice whose chosen cards and rest both stay in that library
/// ("put one on top and the rest on the bottom") would reach a seat that
/// remembered a card's position (CR 401.4), so that rejects as
/// `compose.inspection:private_library_split`.
fn private_choices(var: u32, own_prefix: bool, node: &Node) -> Result<(), Failure> {
    node.try_walk(kir::Edges::BODIES, &mut |node| match node {
        Node::Choose {
            var: chosen,
            domain: kir::ChoiceDomain::Objects { set, .. },
            body,
            ..
        } if let Some(shown) = set.shown_cards()
            && shown.var == var =>
        {
            if splits_library(var, *chosen, body) {
                return reject("private_library_split");
            }
            if own_prefix {
                return Ok(());
            }
            if !shown.filter.is_empty() {
                return reject("private_match_decision");
            }
            if hides(*chosen, body) {
                return reject("private_hidden_destination");
            }
            Ok(())
        }
        _ => Ok(()),
    })
}

/// Whether `node` puts both the cards `chosen` binds among `pool`'s and the
/// rest of `pool`'s cards into their owner's library (CR 401.4).
fn splits_library(pool: u32, chosen: u32, node: &Node) -> bool {
    use kir::Destination as D;
    let mut moved = (false, false);
    let Ok(()) = node.try_walk(kir::Edges::BODIES, &mut |node| {
        if let Node::Do(kir::Verb::Move {
            what,
            to: D::Library { .. },
        }) = node
            && let Some(shown) = what.shown_cards()
        {
            if shown.var == chosen {
                moved.0 = true;
            } else if shown.var == pool && shown.except == Some(chosen) {
                moved.1 = true;
            }
        }
        Ok::<(), std::convert::Infallible>(())
    });
    moved == (true, true)
}

/// Whether `node` moves the cards `chosen` binds into a hidden zone
/// (CR 400.2). The rest, which the choice left where they were, may stay in
/// their library.
fn hides(chosen: u32, node: &Node) -> bool {
    use kir::Destination as D;
    node.any_along(kir::Edges::BODIES, &mut |node| {
        matches!(
            node,
            Node::Do(kir::Verb::Move {
                to: to @ (D::OwnerHand | D::Library { .. }),
                what,
            }) if to.orderer().is_none() && !what.shown_cards().is_some_and(|shown| {
                shown.var != chosen && shown.except == Some(chosen)
            })
        ) && kir::bound_reads(node).is_none_or(|reads| reads.contains(&chosen))
    })
}
