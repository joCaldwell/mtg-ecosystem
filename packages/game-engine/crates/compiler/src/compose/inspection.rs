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

/// The variables whose reads read the cards `inspection` shows: its own,
/// and those its source names ("reveal it" shows the card an earlier look
/// bound, and "put it into your hand" then reads that look's variable).
fn shown_vars(inspection: &Node) -> Result<BTreeSet<u32>, Failure> {
    let Node::Inspect { var, .. } = inspection else {
        unreachable!("an inspection");
    };
    let Some(mut vars) = kir::bound_reads(inspection) else {
        return reject("unscanned_reader");
    };
    vars.insert(*var);
    Ok(vars)
}

/// The position, among `siblings`, of the last one that reads any of
/// `vars`.
fn last_reader<'n>(
    siblings: impl IntoIterator<Item = &'n Node>,
    vars: &BTreeSet<u32>,
) -> Result<Option<usize>, Failure> {
    let mut last = None;
    for (index, node) in siblings.into_iter().enumerate() {
        match kir::bound_reads(node) {
            Some(reads) if !reads.is_disjoint(vars) => last = Some(index),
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
        if let Node::Inspect { body, .. } = node
            && empty(body)
        {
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
                let Instruction::Kernel {
                    node: Node::Inspect { body, .. },
                    ..
                } = &mut instructions[at]
                else {
                    unreachable!("inspection checked above");
                };
                **body = Node::Seq(readers);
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
            visibility: kir::InspectVisibility::Private,
            body,
            ..
        } => {
            fold_node(body)?;
            ask_unconditionally(*var, viewer, body)
        }
        Node::Choose { body, .. }
        | Node::ForEach { body, .. }
        | Node::Inspect { body, .. }
        | Node::Optional { node: body, .. }
        | Node::UnlessPays { node: body, .. }
        | Node::IfPays { node: body, .. } => fold_node(body),
        Node::Do(_) | Node::Delayed { .. } | Node::Reflexive { .. } => Ok(()),
    }
}

/// [`fold`] within one sequence. Its members are numbered steps (CR 608.2c),
/// so a fold must not readdress a step result any member reads.
fn fold_members(members: &mut Vec<Node>) -> Result<(), Failure> {
    let mut at = 0;
    while at < members.len() {
        if let Node::Inspect { body, .. } = &members[at]
            && empty(body)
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
            let Node::Inspect { body, .. } = &mut members[at] else {
                unreachable!("inspection checked above");
            };
            **body = Node::Seq(readers);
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
        Node::ForEach { body, .. } | Node::Inspect { body, .. } => decides(body),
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
        | Node::IfPays { node: body, .. } => hidden_match_decides(var, body),
        Node::Do(_) | Node::Delayed { .. } | Node::Reflexive { .. } => Ok(()),
    }
}
