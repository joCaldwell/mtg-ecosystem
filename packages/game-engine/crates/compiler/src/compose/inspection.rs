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
//! way (CR 608.2d). A choice between instructions is never folded.
//!
//! A sibling whose reads the kernel scan cannot inspect, or a fold that
//! would readdress a step result read, rejects under
//! `compose.inspection:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-09-25:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use kir::Node;
use std::collections::BTreeSet;

fn reject<T>(detail: &str) -> Result<T, Failure> {
    Err(unsupported("compose.inspection", detail))
}

fn empty(body: &Node) -> bool {
    matches!(body, Node::Seq(members) if members.is_empty())
}

/// Whether `node` binds cards for the siblings that read them: an
/// inspection or a choice among objects, before its body is folded.
fn unfolded_binder(node: &Node) -> bool {
    match node {
        Node::Inspect { body, .. }
        | Node::Choose {
            domain: kir::ChoiceDomain::Objects { .. },
            body,
            ..
        } => empty(body),
        _ => false,
    }
}

/// The variables whose reads read the cards `binder` binds: its own, and,
/// for an inspection, those its source names ("reveal it" shows the card an
/// earlier look bound, and "put it into your hand" then reads that look's
/// variable).
fn shown_vars(binder: &Node) -> Result<BTreeSet<u32>, Failure> {
    match binder {
        Node::Inspect { var, .. } => {
            let Some(mut vars) = kir::bound_reads(binder) else {
                return reject("unscanned_reader");
            };
            vars.insert(*var);
            Ok(vars)
        }
        Node::Choose { var, .. } => Ok(BTreeSet::from([*var])),
        _ => unreachable!("a binder"),
    }
}

/// The body of an [`unfolded_binder`].
fn binder_body(node: &mut Node) -> &mut Box<Node> {
    match node {
        Node::Inspect { body, .. } | Node::Choose { body, .. } => body,
        _ => unreachable!("a binder"),
    }
}

/// The position, among `siblings`, of the last one that reads any of
/// `vars`, or the cards an unfolded choice among them binds (CR 608.2c:
/// "that card" reads the choice, which reads the inspection).
fn last_reader<'n>(
    siblings: impl IntoIterator<Item = &'n Node>,
    vars: &BTreeSet<u32>,
) -> Result<Option<usize>, Failure> {
    let mut vars = vars.clone();
    let mut last = None;
    for (index, node) in siblings.into_iter().enumerate() {
        match kir::bound_reads(node) {
            Some(reads) if !reads.is_disjoint(&vars) => {
                last = Some(index);
                if let Node::Choose { var, .. } = node
                    && unfolded_binder(node)
                {
                    vars.insert(*var);
                }
            }
            Some(_) => {}
            None => return reject("unscanned_reader"),
        }
    }
    Ok(last)
}

/// Fold every inspection of the block's instructions (`instructions[base..]`)
/// around its readers.
pub(super) fn fold(instructions: &mut Vec<Instruction>, base: usize) -> Result<(), Failure> {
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
            let last = last_reader(later, &vars)?;
            if let Some(last) = last {
                let readers: Vec<Node> = instructions
                    .drain(at + 1..=at + 1 + last)
                    .map(|Instruction::Kernel { node, .. }| node)
                    .collect();
                let Instruction::Kernel { node, .. } = &mut instructions[at];
                **binder_body(node) = Node::Seq(readers);
            }
        }
        let Instruction::Kernel { node, .. } = &mut instructions[at];
        fold_node(node)?;
        at += 1;
    }
    Ok(())
}

pub(super) fn fold_node(node: &mut Node) -> Result<(), Failure> {
    match node {
        Node::Seq(members) => fold_members(members),
        Node::If {
            then, otherwise, ..
        } => {
            fold_node(then)?;
            otherwise.as_deref_mut().map_or(Ok(()), fold_node)
        }
        Node::Inspect {
            var,
            viewer,
            source,
            visibility: kir::InspectVisibility::Private,
            body,
        } => {
            fold_node(body)?;
            ask_unconditionally(*var, viewer, body)?;
            let own_prefix = matches!(
                source,
                kir::InspectSource::LibraryTop { player, .. } if player == viewer
            );
            private_choices(*var, own_prefix, body)
        }
        Node::Choose { body, .. }
        | Node::ForEach { body, .. }
        | Node::Inspect { body, .. }
        | Node::Optional { node: body, .. }
        | Node::UnlessPays { node: body, .. }
        | Node::IfPays { node: body, .. }
        | Node::Repeat { body, .. } => fold_node(body),
        Node::Do(_) | Node::Delayed { .. } | Node::Reflexive { .. } => Ok(()),
    }
}

/// [`fold`] within one sequence. Its members are numbered steps (CR 608.2c),
/// so a fold must not readdress a step result any member reads.
fn fold_members(members: &mut Vec<Node>) -> Result<(), Failure> {
    let mut at = 0;
    while at < members.len() {
        if unfolded_binder(&members[at])
            && let Some(last) = last_reader(&members[at + 1..], &shown_vars(&members[at])?)?
        {
            let end = at + 2 + last;
            // A moved member's step reads resolve against the new body
            // sequence, so any of them would be renumbered; a member left
            // outside shifts only if it reads a step after the inspection.
            let readdressed = |member: &Node, moved: bool| {
                kir::step_reads(member).is_none_or(|reads| {
                    if moved {
                        !reads.is_empty()
                    } else {
                        reads.range(at as u32 + 1..).next().is_some()
                    }
                })
            };
            if members[at + 1..end]
                .iter()
                .any(|member| readdressed(member, true))
                || members[end..]
                    .iter()
                    .any(|member| readdressed(member, false))
            {
                return reject("readdressed_step");
            }
            let readers: Vec<Node> = members.drain(at + 1..end).collect();
            **binder_body(&mut members[at]) = Node::Seq(readers);
        }
        fold_node(&mut members[at])?;
        at += 1;
    }
    Ok(())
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
    match node {
        Node::Optional { .. }
        | Node::Choose { .. }
        | Node::IfPays { .. }
        | Node::UnlessPays { .. } => true,
        Node::Seq(members) => members.iter().any(decides),
        Node::If {
            then, otherwise, ..
        } => decides(then) || otherwise.as_deref().is_some_and(decides),
        Node::ForEach { body, .. } | Node::Inspect { body, .. } | Node::Repeat { body, .. } => {
            decides(body)
        }
        Node::Do(_) | Node::Delayed { .. } | Node::Reflexive { .. } => false,
    }
}

/// CR 402.3, 701.20e: only `viewer` saw the cards of a private look
/// (`var`), so whether a question is asked must not depend on them: every
/// other player sees a decision pending. "If it's a land card, you may put
/// it onto the battlefield" asks its looker whatever the card is, and does
/// nothing for a card that does not match (`Optional` over `If`). That
/// rewrite is made only for the body's last instruction, so no later
/// instruction reads the recorded decision (CR 118.12). Any other decision
/// under a condition on the looked-at cards rejects as
/// `compose.inspection:private_match_decision`.
fn ask_unconditionally(var: u32, viewer: &kir::PlayerExpr, body: &mut Node) -> Result<(), Failure> {
    if let Node::Seq(members) = body
        && let Some(last) = members.last_mut()
        && let Node::If {
            condition,
            then,
            otherwise: None,
        } = last
        && let Node::Optional { chooser, node } = then.as_mut()
        && chooser == viewer
        && reads_var(condition, var)?
    {
        let asked = Node::Optional {
            chooser: chooser.clone(),
            node: Box::new(Node::If {
                condition: condition.clone(),
                then: std::mem::replace(node, Box::new(Node::Seq(vec![]))),
                otherwise: None,
            }),
        };
        *last = asked;
    }
    hidden_match_decides(var, body)
}

fn hidden_match_decides(var: u32, node: &Node) -> Result<(), Failure> {
    match node {
        Node::If {
            condition,
            then,
            otherwise,
        } => {
            if reads_var(condition, var)?
                && (decides(then) || otherwise.as_deref().is_some_and(decides))
            {
                return reject("private_match_decision");
            }
            hidden_match_decides(var, then)?;
            otherwise
                .as_deref()
                .map_or(Ok(()), |node| hidden_match_decides(var, node))
        }
        Node::Seq(members) => members
            .iter()
            .try_for_each(|member| hidden_match_decides(var, member)),
        Node::Choose { body, .. }
        | Node::ForEach { body, .. }
        | Node::Inspect { body, .. }
        | Node::Optional { node: body, .. }
        | Node::UnlessPays { node: body, .. }
        | Node::IfPays { node: body, .. }
        | Node::Repeat { body, .. } => hidden_match_decides(var, body),
        Node::Do(_) | Node::Delayed { .. } | Node::Reflexive { .. } => Ok(()),
    }
}

/// CR 402.3, 701.20e: a choice among the cards only `var`'s viewer saw.
/// Whether it asks anything must not depend on them: a choice over a
/// filtered pool is asked only when some card matches, so it rejects as
/// `compose.inspection:private_match_decision`; an unfiltered pool's size
/// is public. A chosen card may then move only to a public zone: a library
/// or a hand would need the looker's memory to follow it, so that rejects
/// as `compose.inspection:private_hidden_destination`.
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
    match node {
        Node::Choose {
            var: chosen,
            domain:
                kir::ChoiceDomain::Objects {
                    set:
                        kir::SetExpr::Revealed {
                            var: pool, filter, ..
                        },
                    ..
                },
            body,
            ..
        } if *pool == var => {
            if own_prefix {
                if splits_library(*pool, *chosen, body) {
                    return reject("private_library_split");
                }
            } else if !filter.is_empty() {
                return reject("private_match_decision");
            } else if hides(*chosen, body) {
                return reject("private_hidden_destination");
            }
            private_choices(var, own_prefix, body)
        }
        Node::Seq(members) => members
            .iter()
            .try_for_each(|member| private_choices(var, own_prefix, member)),
        Node::If {
            then, otherwise, ..
        } => {
            private_choices(var, own_prefix, then)?;
            otherwise
                .as_deref()
                .map_or(Ok(()), |node| private_choices(var, own_prefix, node))
        }
        Node::Choose { body, .. }
        | Node::ForEach { body, .. }
        | Node::Inspect { body, .. }
        | Node::Optional { node: body, .. }
        | Node::UnlessPays { node: body, .. }
        | Node::IfPays { node: body, .. }
        | Node::Repeat { body, .. } => private_choices(var, own_prefix, body),
        Node::Do(_) | Node::Delayed { .. } | Node::Reflexive { .. } => Ok(()),
    }
}

/// Whether `node` puts both the cards `chosen` binds among `pool`'s and the
/// rest of `pool`'s cards into their owner's library (CR 401.4).
fn splits_library(pool: u32, chosen: u32, node: &Node) -> bool {
    let mut moved = (false, false);
    library_moves(pool, chosen, node, &mut moved);
    moved == (true, true)
}

fn library_moves(pool: u32, chosen: u32, node: &Node, moved: &mut (bool, bool)) {
    use kir::Destination as D;
    match node {
        Node::Do(kir::Verb::Move {
            what: kir::SetExpr::Revealed { var, except, .. },
            to:
                D::OwnerLibraryTop
                | D::OwnerLibraryBottom
                | D::OwnerLibraryBottomRandom
                | D::OwnerLibraryShuffled,
        }) => {
            if *var == chosen {
                moved.0 = true;
            } else if *var == pool && *except == Some(chosen) {
                moved.1 = true;
            }
        }
        Node::Do(_) | Node::Delayed { .. } | Node::Reflexive { .. } => {}
        Node::Seq(members) => members
            .iter()
            .for_each(|member| library_moves(pool, chosen, member, moved)),
        Node::If {
            then, otherwise, ..
        } => {
            library_moves(pool, chosen, then, moved);
            if let Some(otherwise) = otherwise {
                library_moves(pool, chosen, otherwise, moved);
            }
        }
        Node::Choose { body, .. }
        | Node::ForEach { body, .. }
        | Node::Inspect { body, .. }
        | Node::Optional { node: body, .. }
        | Node::UnlessPays { node: body, .. }
        | Node::IfPays { node: body, .. }
        | Node::Repeat { body, .. } => library_moves(pool, chosen, body, moved),
    }
}

/// Whether `node` moves the cards `chosen` binds into a hidden zone
/// (CR 400.2).
fn hides(chosen: u32, node: &Node) -> bool {
    use kir::Destination as D;
    match node {
        Node::Do(kir::Verb::Move { to, .. }) => {
            matches!(
                to,
                D::OwnerHand
                    | D::OwnerLibraryTop
                    | D::OwnerLibraryBottom
                    | D::OwnerLibraryBottomRandom
                    | D::OwnerLibraryShuffled
                    | D::OneTappedRestOwnerHand
            ) && kir::bound_reads(node).is_none_or(|reads| reads.contains(&chosen))
        }
        Node::Do(_) | Node::Delayed { .. } | Node::Reflexive { .. } => false,
        Node::Seq(members) => members.iter().any(|member| hides(chosen, member)),
        Node::If {
            then, otherwise, ..
        } => hides(chosen, then) || otherwise.as_deref().is_some_and(|node| hides(chosen, node)),
        Node::Choose { body, .. }
        | Node::ForEach { body, .. }
        | Node::Inspect { body, .. }
        | Node::Optional { node: body, .. }
        | Node::UnlessPays { node: body, .. }
        | Node::IfPays { node: body, .. }
        | Node::Repeat { body, .. } => hides(chosen, body),
    }
}
