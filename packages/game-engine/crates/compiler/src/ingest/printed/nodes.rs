use super::{Failure, invalid, tokens::Line};
use mtg_oracle_ast::printed::{PrintedNode, TokenRun};
use serde_json::Value;
use std::{collections::HashSet, ops::Range};

#[derive(Default)]
pub(super) struct BlockNodes<'a> {
    ast: Option<&'a Value>,
    entries: &'a [PrintedNode],
}

fn path(node: &PrintedNode) -> &str {
    match node {
        PrintedNode::Alias(v) => &v.path,
        PrintedNode::Hull(v) => &v.path,
        PrintedNode::Implicit(v) => &v.path,
        PrintedNode::Recorded(v) => &v.path,
        PrintedNode::Unlocated(v) => &v.path,
    }
}

fn runs(node: &PrintedNode) -> (&[TokenRun], &[TokenRun]) {
    match node {
        PrintedNode::Recorded(node) => (&node.span, node.folds.as_deref().unwrap_or_default()),
        PrintedNode::Hull(node) => (&node.span, &[]),
        _ => (&[], &[]),
    }
}

/// Validate ranges before using them to place facts within a block.
fn check_runs(
    runs: &[TokenRun],
    block: &Range<usize>,
    lines: &[Line<'_>],
) -> Result<(), &'static str> {
    let mut previous: Option<[usize; 3]> = None;
    for &TokenRun(run) in runs {
        let [line, start, end] = run.map(|v| v as usize);
        if !block.contains(&line) || !lines.get(line).is_some_and(|line| end <= line.tokens.len()) {
            return Err("token run out of bounds");
        }
        if start >= end {
            return Err("empty token run");
        }
        if let Some(prev) = previous {
            match prev.cmp(&[line, start, end]) {
                std::cmp::Ordering::Equal => return Err("duplicate token run"),
                std::cmp::Ordering::Greater => return Err("token runs out of order"),
                std::cmp::Ordering::Less if prev[0] == line && prev[2] > start => {
                    return Err("overlapping token runs");
                }
                std::cmp::Ordering::Less if prev[0] == line && prev[2] == start => {
                    return Err("mergeable adjacent token runs");
                }
                std::cmp::Ordering::Less => {}
            }
        }
        previous = Some([line, start, end]);
    }
    Ok(())
}

impl<'a> BlockNodes<'a> {
    pub(super) fn verify(
        ast: &'a Value,
        entries: &'a [PrintedNode],
        block: Range<usize>,
        lines: &[Line<'_>],
    ) -> Result<Self, Failure> {
        if !ast.is_object() {
            return Err(invalid("P6", "legacy block has no AST object"));
        }
        let mut seen = HashSet::with_capacity(entries.len());
        for node in entries {
            let path = path(node);
            if !seen.insert(path) || !ast.pointer(path).is_some_and(Value::is_object) {
                return Err(invalid(
                    "P6",
                    format!("unexpected or duplicate node {path:?}"),
                ));
            }
            let (span, folds) = runs(node);
            for (label, runs) in [("span", span), ("folds", folds)] {
                check_runs(runs, &block, lines)
                    .map_err(|reason| invalid("P6", format!("node {path:?}: {label}: {reason}")))?;
            }
        }
        Ok(Self {
            ast: Some(ast),
            entries,
        })
    }

    /// Exact cost terms must be recorded in the first physical line,
    /// since they precede the colon (CR 602.1a).
    pub(super) fn recorded_costs(
        &self,
        first: usize,
        offset: usize,
        lines: &[Line<'_>],
    ) -> std::collections::BTreeMap<usize, Range<usize>> {
        self.entries
            .iter()
            .filter_map(|node| {
                let PrintedNode::Recorded(node) = node else {
                    return None;
                };
                let term = node.path.strip_prefix("/costs/")?.parse().ok()?;
                let [TokenRun([line, start, end])] = node.span.as_slice() else {
                    return None;
                };
                if *line as usize != first
                    || node.folds.as_ref().is_some_and(|folds| !folds.is_empty())
                {
                    return None;
                }
                let tokens = &lines[first].tokens;
                Some((
                    term,
                    (tokens[*start as usize].n[0] as usize - offset)
                        ..(tokens[*end as usize - 1].n[1] as usize - offset),
                ))
            })
            .collect()
    }

    /// Innermost node covering every token in the run, or the root for
    /// tokens outside any credited extent.
    pub(super) fn owner(&self, [line, start, end]: [u32; 3]) -> &str {
        let Some(ast) = self.ast else {
            return "";
        };
        self.entries
            .iter()
            .filter(|node| {
                let (spans, folds) = runs(node);
                (start..end).all(|index| {
                    spans
                        .iter()
                        .chain(folds)
                        .any(|&TokenRun([l, from, to])| l == line && from <= index && index < to)
                })
            })
            .map(path)
            .max_by_key(|path| {
                // Only object ancestors count toward depth. Among equally
                // deep nodes, use the same order as the AST pointer map.
                let depth = path
                    .match_indices('/')
                    .filter(|(index, _)| ast.pointer(&path[..*index]).is_some_and(Value::is_object))
                    .count();
                (depth, *path)
            })
            .unwrap_or("")
    }
}
