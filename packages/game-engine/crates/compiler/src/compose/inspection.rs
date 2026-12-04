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

fn fold_node(node: &mut Node) -> Result<(), Failure> {
    match node {
        Node::Seq(members) => fold_members(members),
        Node::If {
            then, otherwise, ..
        } => {
            fold_node(then)?;
            otherwise.as_deref_mut().map_or(Ok(()), fold_node)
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
            if members[at + 1..].iter().any(|member| {
                kir::step_reads(member)
                    .is_none_or(|reads| reads.range(at as u32 + 1..).next().is_some())
            }) {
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
