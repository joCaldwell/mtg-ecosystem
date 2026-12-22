use super::*;

/// The counted operand that the discourse proved a later reference names.
pub(in super::super) fn counted_operand(
    refs: &[crate::resolution::RefEntry],
) -> Result<Option<&str>, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};
    let mut path = None;
    for entry in refs {
        if let RefEntry::Ref(row) = entry
            && let ResolvedRef::StepResult(result) = &*row.r#ref
            && result.role == StepResultRole::Group
            && path
                .replace(result.step.as_str())
                .is_some_and(|old| old != result.step)
        {
            return reject("multiple_counted_sets");
        }
    }
    Ok(path)
}

/// CR 608.2h: place the snapshot immediately before the count. The
/// original count and every dependent action now read the same pool.
pub(in super::super) fn bind_counted(
    instructions: &mut Vec<Instruction>,
    base: usize,
    path: &str,
    var: u32,
) -> Result<(), Failure> {
    let Some(index) = crate::references::instruction_enclosing(path).filter(|i| *i >= base) else {
        return reject("missing_counted_instruction");
    };
    let Some(Instruction::Kernel { node, source_block }) = instructions.get_mut(index) else {
        return reject("missing_counted_instruction");
    };
    let source_block = *source_block;
    let amount = match node {
        Node::Do(Verb::Draw { amount, .. }) if path.ends_with("/forEach") => amount,
        // A roll encloses its whole table, so it binds locally.
        Node::BindObjects { var: id, .. } if *id == var => return Ok(()),
        _ => return reject("counted_producer"),
    };
    let kir::Amount::Count { set } = amount else {
        return reject("counted_amount");
    };
    let set = std::mem::replace(
        set,
        SetExpr::Pool {
            pool: Ref::BoundVar { id: var },
        },
    );
    let mut actions: Vec<_> = instructions
        .drain(index..)
        .map(|Instruction::Kernel { node, .. }| node)
        .collect();
    let body = if actions.len() == 1 {
        actions.remove(0)
    } else {
        Node::Seq(actions)
    };
    instructions.push(Instruction::Kernel {
        source_block,
        node: Node::BindObjects {
            var,
            set,
            body: Box::new(body),
        },
    });
    Ok(())
}

/// CR 207.2c, 608.2c: the condition guards only the new paragraph.
/// Keep both source blocks in the account, and label the joint sequence
/// with its first instruction's block.
pub(in super::super) fn join_capture(
    refs: &[crate::resolution::RefEntry],
    instructions: &mut Vec<Instruction>,
    base: usize,
) -> Result<usize, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};
    if !refs.iter().any(|entry| matches!(entry, RefEntry::Ref(row)
        if matches!(&*row.r#ref, ResolvedRef::LinkedResult(link) if link.role == StepResultRole::Group))) {
        return Ok(base);
    }
    if base != 1
        || instructions.len() != 2
        || !matches!(
            &instructions[1],
            Instruction::Kernel {
                node: Node::If {
                    otherwise: None,
                    ..
                },
                ..
            }
        )
    {
        return reject("capture_scope");
    }
    let source_block = instructions[0].source_block();
    let nodes = instructions
        .drain(..)
        .map(|Instruction::Kernel { node, .. }| node)
        .collect();
    instructions.push(Instruction::Kernel {
        node: Node::Seq(nodes),
        source_block,
    });
    Ok(0)
}

/// Attribute a wrapped node the kernel does not admit to this block
/// (`compose.control:kir_<error>`); definition admission repeats the check.
pub(in super::super) fn admitted(
    peeled: &Peeled,
    instructions: &[Instruction],
    env: &kir::Env<'_>,
) -> Result<(), Failure> {
    if peeled.is_plain() {
        return Ok(());
    }
    for Instruction::Kernel { node, source_block } in instructions {
        if matches!(
            node,
            Node::Optional { .. }
                | Node::UnlessPays { .. }
                | Node::IfPays { .. }
                | Node::If { .. }
                | Node::Seq(_)
                | Node::Repeat { .. }
        ) {
            kir::check(node, env).map_err(|e| {
                unsupported(
                    "compose.control",
                    format!("kir {}", e.at_source_block(*source_block)),
                )
            })?;
        }
    }
    Ok(())
}

/// The core sentences before step `step` of sentence `sentence`.
fn prefix(
    sentences: &[ast::Sentence],
    sentence: usize,
    step: usize,
) -> crate::references::Copied<Vec<ast::Sentence>> {
    let mut out = sentences[..sentence].to_vec();
    if step > 0 {
        let mut partial = sentences[sentence].clone();
        partial.steps.truncate(step);
        out.push(partial);
    }
    crate::references::copied_sentences(sentences, out)
}

/// The block's units: each member of a top-level sequence, and each other
/// instruction. A sentence that reads an earlier step's result joins the
/// producer and itself into one sequence (`card_result::join_instructions`),
/// so a wrap measured in instructions could not reach one of its members.
fn units(instructions: &[Instruction]) -> Vec<(usize, &Node)> {
    let mut out = vec![];
    for (index, Instruction::Kernel { node, .. }) in instructions.iter().enumerate() {
        match node {
            Node::Seq(members) if !members.is_empty() => {
                out.extend(members.iter().map(|member| (index, member)))
            }
            node => out.push((index, node)),
        }
    }
    out
}

/// Nest the block's lowered instructions (`instructions[base..]`) under
/// their control. `count` lowers a prefix of the core sentences and returns
/// its instructions; each wrap's range is read, in units, from the prefixes
/// ending at its first and after its last step. A prefix must lower to the
/// block's own first units, or a later sentence regrouped them. Then fold
/// each inspection around its readers ([`crate::compose::inspection`]).
pub(in super::super) fn apply(
    peeled: &Peeled,
    site: &Site<'_>,
    (instructions, targets): (&mut Vec<Instruction>, &[TargetSpec]),
    base: usize,
    count: impl Fn(&[ast::Sentence]) -> Result<Vec<Instruction>, Failure>,
) -> Result<(), Failure> {
    wrap(peeled, (site, targets), instructions, base, count)?;
    crate::compose::inspection::fold(instructions, base)?;
    repeat(peeled, site, instructions, base)
}

/// CR 608.2c: "repeat this process" performs the block's instructions as one
/// body, then reads the closing sentence's condition over that pass's steps
/// (its decision or result reads name the body's members). "Once" / "N
/// times" caps the repeats; the kernel checker proves an uncapped repeat
/// ends (`kir::check`, `repeat:unbounded`).
fn repeat(
    peeled: &Peeled,
    site: &Site<'_>,
    instructions: &mut Vec<Instruction>,
    base: usize,
) -> Result<(), Failure> {
    let Some(tail) = &peeled.repeat else {
        return Ok(());
    };
    let block: Vec<Instruction> = instructions.drain(base..).collect();
    let Some(Instruction::Kernel { source_block, .. }) = block.first() else {
        return reject("empty_wrapped_range");
    };
    let source_block = *source_block;
    let mut members = Vec::with_capacity(block.len());
    for Instruction::Kernel {
        node,
        source_block: b,
    } in block
    {
        if b != source_block {
            return reject("mixed_source_blocks");
        }
        members.push(node);
    }
    if let [Node::Seq(_)] = members.as_slice()
        && let Some(Node::Seq(only)) = members.pop()
    {
        members = only;
    }
    let again = match &tail.condition {
        None => Cond::All { conditions: vec![] },
        Some((path, printed, unless)) => {
            let mut used = false;
            // CR 400.7: the body runs before each read, so any member
            // that may move an object may have moved the source.
            let moved = instructions
                .iter()
                .any(|Instruction::Kernel { node, .. }| may_move(node))
                || members.iter().any(may_move);
            let condition = site.condition(
                path,
                printed,
                Some((&members, &mut used)),
                None,
                (moved, !moved, *unless),
            )?;
            if *unless {
                Cond::Not {
                    condition: Box::new(condition),
                }
            } else {
                condition
            }
        }
    };
    instructions.push(Instruction::Kernel {
        node: Node::Repeat {
            body: Box::new(Node::Seq(members)),
            again,
            more: tail.times.map(|value| kir::Amount::Fixed {
                value: Quantity::from(value),
            }),
        },
        source_block,
    });
    Ok(())
}

#[derive(Clone, Copy)]
struct Moves {
    first: usize,
    source: usize,
    repeated: bool,
}

/// A forest of properly nested ranges.
#[derive(Clone)]
struct Tree<'w> {
    start: usize,
    end: usize,
    kind: Option<&'w Kind<'w>>,
    children: Vec<Tree<'w>>,
}

fn insert_wrap<'w>(
    tree: &mut Tree<'w>,
    start: usize,
    end: usize,
    kind: &'w Kind,
) -> Result<(), Failure> {
    if let Some(last) = tree.children.last_mut()
        && start < last.end
    {
        if end > last.end {
            return reject("overlapping_control");
        }
        return insert_wrap(last, start, end, kind);
    }
    tree.children.push(Tree {
        start,
        end,
        kind: Some(kind),
        children: vec![],
    });
    Ok(())
}

/// Whether `node` reads an earlier step, or may.
fn reads_step(node: &Node) -> bool {
    kir::step_reads(node).is_none_or(|reads| !reads.is_empty())
}

/// Verify that each wrap covers either whole instructions or a valid slice
/// inside one sequence without renumbering step reads.
fn check_wrap_ranges(
    block: &[Instruction],
    block_units: &[(usize, &Node)],
    first: &[usize],
    ranges: &[(usize, usize, usize, &Wrap<'_>)],
) -> Result<(), Failure> {
    for (start, end, _, wrap) in ranges {
        let (from, to) = (block_units[*start].0, block_units[end - 1].0);
        if first[from] == *start && first[to + 1] == *end {
            continue;
        }
        let Instruction::Kernel {
            node: Node::Seq(members),
            ..
        } = &block[from]
        else {
            return reject("wrap_splits_instruction");
        };
        if from != to {
            return reject("wrap_splits_instruction");
        }
        // CR 608.2c: a wrap over several members becomes one member, which
        // would renumber every later read of a step at or after its start.
        // A member whose reads cannot be inspected has no such proof.
        let may = ranges.iter().any(|(may_start, may_end, _, may)| {
            may_start + 1 == *start && may_end == start && matches!(may.kind, Kind::Optional { .. })
        });
        let (start, end) = (start - first[from], end - first[from]);
        let from_start =
            |reads: std::collections::BTreeSet<u32>| reads.range(start as u32..).next().is_some();
        // CR 614.15: only one of the original and its alternative happens,
        // so no later step can read either's result or decision.
        if matches!(wrap.kind, Kind::Instead { .. })
            && members[end..].iter().any(|member| {
                kir::step_reads(member)
                    .is_none_or(|reads| reads.range(start as u32..end as u32).next().is_some())
            })
        {
            return reject("self_replacement_read");
        }
        if end - start > 1
            && members[start..]
                .iter()
                .any(|member| kir::step_reads(member).is_none_or(from_start))
        {
            return reject("wrap_renumbers_reads");
        }
        // A body of several members is its own `Seq`, which starts its own
        // numbering, so a member in it reading any step would be readdressed.
        // An alternative's single members are each a control body instead.
        if end - start > 1
            // A decision over readers of its own tap or optional action
            // distributes over them below: no new sequence or renumbering.
            && !(matches!(wrap.kind, Kind::Condition { condition: ast::Condition::YouDo(_), unless: false, otherwise: None, .. })
                && members[..start].last().is_some_and(|node| may || node.tap_choice().is_some()))
            && !matches!(wrap.kind, Kind::Instead { .. })
            && members[start..end].iter().any(reads_step)
        {
            return reject("wrap_renumbers_reads");
        }
    }
    Ok(())
}

/// A wrap's node: its body is its one rendered node, or their sequence.
fn wrap_node(
    child: &Tree<'_>,
    (mut body, linked): (Vec<Node>, bool),
    nodes: &[Node],
    uses_result: &mut bool,
    (site, targets, moves): (&Site<'_>, &[TargetSpec], Moves),
) -> Result<Node, Failure> {
    let body = if body.len() == 1 && !linked {
        body.remove(0)
    } else {
        Node::Seq(body)
    };
    let moved_before = moves.first <= child.start;
    site.node(
        child.kind.expect("wrap"),
        body,
        nodes,
        (moved_before, moves.source <= child.start || moves.repeated),
        uses_result,
        targets,
    )
}

/// Render units `tree.start..tree.end` of one sequence's `members`,
/// whose first unit is `offset`; a wrap's siblings are that sequence's.
fn render_in_sequence(
    tree: &Tree<'_>,
    members: &[Node],
    offset: usize,
    site: (&Site<'_>, &[TargetSpec], Moves),
) -> Result<(Vec<Node>, bool), Failure> {
    let (mut nodes, mut uses_result) = (vec![], false);
    let mut at = tree.start;
    let mut children = tree.children.iter().peekable();
    while at < tree.end {
        if let Some(child) = children.next_if(|c| c.start == at) {
            let body = render_in_sequence(child, members, offset, site)?;
            let node = wrap_node(child, body, &nodes, &mut uses_result, site)?;
            // CR 608.2c: keep the readers siblings of their tap or optional
            // action. Each reads the same recorded decision, in printed order.
            if let Node::If {
                condition: condition @ Cond::Decision { step, .. },
                then,
                otherwise: None,
            } = &node
                && let Node::Seq(readers) = &**then
                && nodes
                    .get(*step as usize)
                    .and_then(kir::decided_step)
                    .is_some_and(|(decided, _)| match decided {
                        Node::Optional { .. } => readers.iter().any(reads_step),
                        decided => decided.tap_choice().is_some(),
                    })
            {
                nodes.extend(readers.iter().cloned().map(|reader| Node::If {
                    condition: condition.clone(),
                    then: Box::new(reader),
                    otherwise: None,
                }));
            } else {
                nodes.push(node);
            }
            at = child.end;
        } else {
            nodes.push(members[at - offset].clone());
            at += 1;
        }
    }
    Ok((nodes, uses_result))
}

/// Render units `tree.start..tree.end` of whole instructions. A
/// sequence holding wraps renders them in place among its members.
fn render_tree(
    tree: &Tree<'_>,
    block: &[Instruction],
    units: &[(usize, &Node)],
    first: &[usize],
    site: (&Site<'_>, &[TargetSpec], Moves),
) -> Result<(Vec<Node>, bool), Failure> {
    let (mut nodes, mut uses_result) = (vec![], false);
    let mut at = tree.start;
    let mut children = tree.children.iter().peekable();
    while at < tree.end {
        let index = units[at].0;
        let next = first[index + 1];
        if let Some(child) =
            children.next_if(|c| c.start == at && first[units[c.end - 1].0 + 1] == c.end)
        {
            let body = render_tree(child, block, units, first, site)?;
            let node = wrap_node(child, body, &nodes, &mut uses_result, site)?;
            nodes.push(node);
            at = child.end;
            continue;
        }
        let Instruction::Kernel { node, .. } = &block[index];
        let inner: Vec<Tree<'_>> = std::iter::from_fn(|| children.next_if(|c| c.end <= next))
            .cloned()
            .collect();
        if let (false, Node::Seq(seq)) = (inner.is_empty(), node) {
            let tree = Tree {
                start: at,
                end: next,
                kind: None,
                children: inner,
            };
            nodes.push(Node::Seq(render_in_sequence(&tree, seq, at, site)?.0));
        } else {
            nodes.push(node.clone());
        }
        at = next;
    }
    Ok((nodes, uses_result))
}

fn wrap(
    peeled: &Peeled,
    (site, targets): (&Site<'_>, &[TargetSpec]),
    instructions: &mut Vec<Instruction>,
    base: usize,
    count: impl Fn(&[ast::Sentence]) -> Result<Vec<Instruction>, Failure>,
) -> Result<(), Failure> {
    if peeled.is_plain() {
        return Ok(());
    }
    let block: Vec<Instruction> = instructions.drain(base..).collect();
    let source_block = match block.first() {
        Some(Instruction::Kernel { source_block, .. }) => *source_block,
        None => return reject("empty_wrapped_range"),
    };
    if block.iter().any(
        |Instruction::Kernel {
             source_block: b, ..
         }| *b != source_block,
    ) {
        return reject("mixed_source_blocks");
    }
    let block_units = units(&block);
    let total = block_units.len();
    // CR 400.7, 608.2c: first boundary after a possible move. An
    // instruction before this block already affects boundary zero.
    let first_move = |could_move: fn(&Node) -> bool| {
        if instructions
            .iter()
            .any(|Instruction::Kernel { node, .. }| could_move(node))
        {
            0
        } else {
            block_units
                .iter()
                .position(|(_, node)| could_move(node))
                .map_or(total, |i| i + 1)
        }
    };
    let mut positions = BTreeMap::new();
    let mut position = |sentence: usize, step: usize| -> Result<usize, Failure> {
        // A boundary after a sentence's last step is the next sentence's start.
        let (sentence, step) = if step == peeled.sentences[sentence].steps.len() {
            (sentence + 1, 0)
        } else {
            (sentence, step)
        };
        if let Some(found) = positions.get(&(sentence, step)) {
            return Ok(*found);
        }
        let found = if sentence == 0 && step == 0 {
            0
        } else if sentence == peeled.sentences.len() && step == 0 {
            total
        } else {
            let prefix = count(&prefix(&peeled.sentences, sentence, step))?;
            let prefix = units(&prefix);
            if prefix.len() > total
                || prefix
                    .iter()
                    .zip(&block_units)
                    .any(|((_, a), (_, b))| a != b)
            {
                return reject("wrap_splits_instruction");
            }
            prefix.len()
        };
        positions.insert((sentence, step), found);
        Ok(found)
    };
    // Unit ranges, outermost first.
    let mut ranges = Vec::with_capacity(peeled.wraps.len());
    for (order, wrap) in peeled.wraps.iter().enumerate() {
        let (start, end) = (
            position(wrap.sentence, wrap.start)?,
            position(wrap.sentence, wrap.end)?,
        );
        if start >= end || end > total {
            return reject("empty_wrapped_range");
        }
        ranges.push((start, end, order, wrap));
    }
    ranges.sort_by_key(|(start, end, order, wrap)| {
        (*start, std::cmp::Reverse(*end), wrap.depth, *order)
    });
    // Each instruction's first unit; a range either covers whole
    // instructions or lies inside one sequence.
    let mut first = vec![total; block.len() + 1];
    for (unit, (index, _)) in block_units.iter().enumerate().rev() {
        first[*index] = unit;
    }
    check_wrap_ranges(&block, &block_units, &first, &ranges)?;
    let mut root = Tree {
        start: 0,
        end: total,
        kind: None,
        children: vec![],
    };
    for (start, end, _, wrap) in &ranges {
        insert_wrap(&mut root, *start, *end, &wrap.kind)?;
    }
    // CR 400.7, 608.2c: in a repeated block a later member of one pass
    // runs before the next pass's reads.
    let moves = Moves {
        first: first_move(may_move),
        // CR 121.1, 608.2h: a draw moves a library card, never the
        // battlefield source whose power or counters this condition reads.
        source: first_move(|node| !matches!(node, Node::Do(Verb::Draw { .. })) && may_move(node)),
        repeated: peeled.repeat.is_some() && block_units.iter().any(|(_, node)| may_move(node)),
    };
    let (mut nodes, linked) =
        render_tree(&root, &block, &block_units, &first, (site, targets, moves))?;
    if linked {
        nodes = vec![Node::Seq(nodes)];
    }
    for node in nodes {
        instructions.push(Instruction::Kernel { node, source_block });
    }
    Ok(())
}
