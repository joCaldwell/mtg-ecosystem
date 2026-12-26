use super::*;

/// The counted operand that the discourse proved a later reference names.
pub(in super::super) fn counted_operand(
    refs: &[crate::resolution::RefEntry],
) -> Result<Option<&str>, Failure> {
    use crate::resolution::{Past, RefEntry, ResolvedRef};
    let mut path = None;
    for entry in refs {
        if let RefEntry::Ref(row) = entry
            && let ResolvedRef::Past(Past::Group(at)) = &*row.r#ref
            && path.replace(at.as_str()).is_some_and(|old| old != at)
        {
            return reject("multiple_counted_sets");
        }
    }
    Ok(path)
}

/// CR 608.2c, 608.2h: the original action and every dependent action
/// read the same pool, captured before the first instruction.
pub(crate) fn bind_snapshot(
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
    let action = match node {
        Node::Keep { node, .. } => &mut **node,
        node => node,
    };
    let set = match action {
        Node::Do(Verb::Draw {
            amount: kir::Amount::Count { set },
            ..
        }) if path.ends_with("/forEach") => set,
        Node::Do(verb @ Verb::PutCounters { .. }) if path.ends_with("/on") => {
            match verb.acted_set_mut() {
                Some(set) => set,
                None => return reject("placement_group"),
            }
        }
        // A roll encloses its whole table, so it binds locally.
        Node::BindObjects { var: id, .. } if *id == var => return Ok(()),
        _ => return reject("counted_producer"),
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

/// CR 207.2c, 608.2c: a paragraph that reads what the paragraph before it
/// did is one instruction under a condition, after the one it reads.
pub(in super::super) fn capture_scope(
    refs: &[crate::resolution::RefEntry],
    instructions: &[Instruction],
    base: usize,
) -> Result<(), Failure> {
    use crate::resolution::{Past, RefEntry, ResolvedRef};
    let captures = refs.iter().any(|entry| {
        matches!(entry, RefEntry::Ref(row)
            if matches!(&*row.r#ref, ResolvedRef::Past(Past::Linked { of, .. }) if matches!(**of, Past::Group(_))))
    });
    let guarded = matches!(
        instructions,
        [
            _,
            Instruction::Kernel {
                node: Node::If {
                    otherwise: None,
                    ..
                },
                ..
            }
        ]
    );
    if captures && (base != 1 || !guarded) {
        return reject("capture_scope");
    }
    Ok(())
}

/// Attribute a wrapped node the kernel does not admit to this block
/// (`instructions[base..]`, `compose.control:kir_<error>`); definition
/// admission repeats the check.
pub(in super::super) fn admitted(
    peeled: &Peeled,
    instructions: &[Instruction],
    base: usize,
    env: &kir::Env<'_>,
) -> Result<(), Failure> {
    if peeled.is_plain() {
        return Ok(());
    }
    let mut names = kir::Names::default();
    for (index, Instruction::Kernel { node, source_block }) in instructions.iter().enumerate() {
        let last = index + 1 == instructions.len();
        let checked = kir::check_next(node, env, &mut names, last);
        if index >= base
            && (matches!(
                node.unnamed(),
                Node::Optional { .. }
                    | Node::Attempt { .. }
                    | Node::Pay(_)
                    | Node::If { .. }
                    | Node::Seq(_)
                    | Node::Repeat { .. }
            ) || node.kept().is_some()
                || kir::reads_past(node))
        {
            checked.map_err(|e| {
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
        // CR 107.3: what comes after this prefix may be all that reads its X.
        if !partial.steps.iter().any(crate::step_shape::reads_x) {
            partial.bindings = None;
        }
        out.push(partial);
    }
    crate::references::copied_sentences(sentences, out)
}

/// Nest the block's lowered instructions (`instructions[base..]`) under
/// their control. `count` lowers a prefix of the core sentences and returns
/// its instructions; each wrap's range is read from the prefixes ending at
/// its first and after its last step. A prefix must lower to the block's own
/// first instructions, apart from the names later sentences give them. Then
/// fold each inspection around its readers ([`crate::compose::inspection`]).
pub(in super::super) fn apply(
    peeled: &Peeled,
    site: &Site<'_>,
    (instructions, targets): (&mut Vec<Instruction>, &[TargetSpec]),
    base: usize,
    count: impl Fn(&[ast::Sentence]) -> Result<Vec<Instruction>, Failure>,
) -> Result<(), Failure> {
    let _names = site.vars.names.scope();
    let opened = instructions[base..].iter();
    let _values: Vec<_> = opened
        .filter_map(|Instruction::Kernel { node, .. }| crate::operands::open_value(node))
        .collect();
    let site = &Site { targets, ..*site };
    wrap(peeled, site, instructions, base, count)?;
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
            // CR 400.7: the body runs before each read, so any member
            // that may move an object may have moved the source.
            let moved = instructions
                .iter()
                .any(|Instruction::Kernel { node, .. }| may_move(node))
                || members.iter().any(may_move);
            let siblings = Siblings::new(&members, &[], site.vars);
            let condition = site.condition(path, printed, Some(&siblings), (moved, moved))?;
            let named = siblings.named();
            give(&mut members, named);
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
    /// The block's first instruction in the program.
    base: usize,
    first: usize,
    source: usize,
    repeated: bool,
}

/// CR 121.1, 608.2h: a draw moves a library card, never the battlefield
/// source whose power or counters a condition reads.
fn may_move_source(node: &Node) -> bool {
    !matches!(node.unnamed(), Node::Do(Verb::Draw { .. })) && may_move(node)
}

impl Moves {
    /// CR 614.15: for the half of a replacement at `start`. The half printed
    /// before it, from `whole`, does not happen as well.
    fn for_half(self, block: &[Instruction], whole: usize, start: usize) -> Self {
        let after = |moved: usize, could_move: fn(&Node) -> bool| {
            if moved <= whole {
                return moved;
            }
            (names::nodes(&block[start..]).position(could_move))
                .map_or(block.len(), |i| start + i + 1)
        };
        Self {
            first: after(self.first, may_move),
            source: after(self.source, may_move_source),
            ..self
        }
    }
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

/// Give `nodes` the names a later reader took for them.
pub(super) fn give(nodes: &mut [Node], named: Vec<(usize, u32)>) {
    for (index, id) in named {
        let node = std::mem::replace(&mut nodes[index], Node::Seq(vec![]));
        nodes[index] = node.keep(id);
    }
}

/// Add a wrap to its siblings `nodes`: its body is its one rendered node,
/// or their sequence. A name its one node has becomes the wrap's, so a
/// reader after the wrap finds what the node did, if it did it.
fn push_wrap(
    child: &Tree<'_>,
    mut body: Vec<Node>,
    (nodes, starts): (&mut Vec<Node>, &mut Vec<usize>),
    (site, moves): (&Site<'_>, Moves),
) -> Result<(), Failure> {
    let later = match child.kind {
        Some(Kind::Condition {
            otherwise: None, ..
        })
        | Some(Kind::Optional { .. }) => created_after(&mut body),
        _ => vec![],
    };
    // What shows cards has its readers here, or alone is read after.
    crate::compose::inspection::fold_members(&mut body)?;
    // CR 118.12: a pure definition is independent of acceptance. Keep it
    // before the offer, leaving the decision attached to the action itself.
    if matches!(child.kind, Some(Kind::Optional { .. }))
        && let [Node::Keep { node, .. }, _] = body.as_slice()
        && matches!(**node, Node::Read { .. })
    {
        nodes.push(body.remove(0));
        starts.push(moves.base + child.start);
    }
    let (body, name) = match (body.pop(), body.is_empty()) {
        (
            Some(Node::Keep {
                id: Some(id), node, ..
            }),
            true,
        ) => (*node, Some(id)),
        (Some(node), true) => (node, None),
        (last, _) => {
            body.extend(last);
            (Node::Seq(body), None)
        }
    };
    let moved_before = moves.first <= child.start;
    let siblings = Siblings::new(nodes, starts, site.vars);
    let node = site.node(
        child.kind.expect("wrap"),
        body,
        &siblings,
        (moved_before, moves.source <= child.start || moves.repeated),
    )?;
    let named = siblings.named();
    give(nodes, named);
    // CR 118.12: a payment and what reads it are steps of their own.
    let mut steps = match (child.kind, node) {
        (Some(Kind::Asks { .. }), Node::Seq(steps)) => steps,
        (_, node) => vec![node],
    };
    let last = steps.pop();
    nodes.extend(steps);
    nodes_after(nodes, last.expect("a wrap"), name, !later.is_empty());
    nodes.extend(later);
    starts.resize(nodes.len(), moves.base + child.start);
    Ok(())
}

/// Adds the wrapped `node`, called `name`, to its siblings. `split` when what
/// follows it must stand beside each of its steps.
fn nodes_after(nodes: &mut Vec<Node>, node: Node, name: Option<u32>, split: bool) {
    // CR 608.2c: keep the readers siblings of the action that decided them,
    // whose results they read. Each reads the same decision, in printed order.
    if let Node::If {
        condition: condition @ Cond::Past { .. },
        then,
        otherwise: None,
    } = &node
        && let Node::Seq(readers) = &**then
        && (split || kir::past_reads(then).is_none_or(|reads| !reads.is_empty()))
    {
        nodes.extend(readers.iter().map(|reader| {
            let guarded = Node::If {
                condition: condition.clone(),
                then: Box::new(reader.unnamed().clone()),
                otherwise: None,
            };
            match reader.kept() {
                Some(id) => guarded.keep(id),
                None => guarded,
            }
        }));
    } else if let Node::If {
        condition:
            Cond::Past {
                of,
                is: kir::StepDecision::Accepted,
            },
        then,
        otherwise: None,
    } = &node
        && about_steps(then, &[*of])
    {
        nodes.push((**then).clone());
    } else {
        nodes.push(match name {
            Some(id) => node.keep(id),
            None => node,
        });
    }
}

/// CR 603.7a, 603.12: whether `node` only creates a trigger, or changes
/// objects, that `steps` made: without them it does nothing.
fn about_steps(node: &Node, steps: &[kir::Past]) -> bool {
    let of = |id: Option<u32>| id.is_some_and(|id| steps.contains(&kir::Past::Step { id }));
    match node.unnamed() {
        Node::Delayed { take, .. } => {
            !take.is_empty() && take.iter().all(|take| of(take.kept().map(|(_, of)| of)))
        }
        Node::Reflexive { when, .. } => steps.contains(&when.of),
        Node::Do(Verb::Continuous(kir::Lasting {
            hold: kir::Fixed { what, .. },
            ..
        })) => of(what.kept_id()),
        _ => false,
    }
}

/// CR 603.7a, 608.2c: the closing instructions of a guarded body up to its
/// last created trigger, when they are only about what its earlier steps
/// did. They follow the guard as well as end its body: a body that was not
/// performed leaves them nothing.
fn created_after(body: &mut Vec<Node>) -> Vec<Node> {
    if !(body.last()).is_some_and(|last| {
        matches!(
            last.unnamed(),
            Node::Delayed { .. } | Node::Reflexive { .. }
        )
    }) {
        return vec![];
    }
    let made: Vec<_> = (body.iter())
        .filter_map(|node| node.kept().map(|id| kir::Past::Step { id }))
        .collect();
    let about = (body.iter().rev())
        .take_while(|node| about_steps(node, &made))
        .count();
    // The guard takes the name of its body's one step.
    match body.len() - about {
        0 => vec![],
        kept => body.split_off(kept),
    }
}

/// Render the block's instructions `tree.start..tree.end`.
fn render(
    tree: &Tree<'_>,
    block: &[Instruction],
    site: (&Site<'_>, Moves),
) -> Result<Vec<Node>, Failure> {
    let (mut nodes, mut starts) = (vec![], vec![]);
    let mut at = tree.start;
    let mut children = tree.children.iter().peekable();
    while at < tree.end {
        if let Some(child) = children.next_if(|c| c.start == at) {
            let site = match tree.kind {
                Some(Kind::Instead { .. }) => {
                    (site.0, site.1.for_half(block, tree.start, child.start))
                }
                _ => site,
            };
            push_wrap(
                child,
                render(child, block, site)?,
                (&mut nodes, &mut starts),
                site,
            )?;
            at = child.end;
        } else {
            let Instruction::Kernel { node, .. } = &block[at];
            nodes.push(node.clone());
            starts.push(site.1.base + at);
            at += 1;
        }
    }
    Ok(nodes)
}

fn wrap(
    peeled: &Peeled,
    site: &Site<'_>,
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
    let total = block.len();
    // CR 400.7, 608.2c: first boundary after a possible move. An
    // instruction before this block already affects boundary zero.
    let first_move = |could_move: fn(&Node) -> bool| {
        if instructions
            .iter()
            .any(|Instruction::Kernel { node, .. }| could_move(node))
        {
            0
        } else {
            names::nodes(&block)
                .position(could_move)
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
            let prefix = prefix(&peeled.sentences, sentence, step);
            let prefix = crate::references::lowered_again(|| count(&prefix))?;
            if prefix.len() > total
                || names::nodes(&prefix)
                    .zip(names::nodes(&block))
                    .any(|(a, b)| !crate::rules::same_but_entry(a.unnamed(), b.unnamed()))
            {
                return reject("wrap_splits_instruction");
            }
            prefix.len()
        };
        positions.insert((sentence, step), found);
        Ok(found)
    };
    // Ranges, outermost first.
    let mut ranges = Vec::with_capacity(peeled.wraps.len());
    for (order, wrap) in peeled.wraps.iter().enumerate() {
        let (start, end) = (
            position(wrap.sentence, wrap.start)?,
            position(wrap.last, wrap.end)?,
        );
        if start >= end || end > total {
            return reject("empty_wrapped_range");
        }
        ranges.push((start, end, order, wrap));
    }
    ranges.sort_by_key(|(start, end, order, wrap)| {
        (*start, std::cmp::Reverse(*end), wrap.depth, *order)
    });
    let mut root = Tree {
        start: 0,
        end: total,
        kind: None,
        children: vec![],
    };
    for (start, end, _, wrap) in &ranges {
        // CR 614.15: only one of the original and its alternative happens,
        // so no later instruction can read either's result.
        let halves = names::nodes(&block[*start..*end])
            .filter_map(Node::kept)
            .collect::<std::collections::BTreeSet<_>>();
        if matches!(wrap.kind, Kind::Instead { .. })
            && names::nodes(&block[*end..]).any(|node| {
                kir::past_reads(node).is_none_or(|reads| {
                    reads
                        .iter()
                        .any(|of| of.kept_id().is_some_and(|id| halves.contains(&id)))
                })
            })
        {
            return reject("self_replacement_read");
        }
        insert_wrap(&mut root, *start, *end, &wrap.kind)?;
    }
    // CR 400.7, 608.2c: in a repeated block a later member of one pass
    // runs before the next pass's reads.
    let moves = Moves {
        base,
        first: first_move(may_move),
        source: first_move(may_move_source),
        repeated: peeled.repeat.is_some() && names::nodes(&block).any(may_move),
    };
    let names = &site.vars.names;
    names.reserve(names::nodes(instructions).chain(names::nodes(&block)));
    let nodes = render(&root, &block, (site, moves))?;
    for node in nodes {
        instructions.push(Instruction::Kernel { node, source_block });
    }
    Ok(())
}
