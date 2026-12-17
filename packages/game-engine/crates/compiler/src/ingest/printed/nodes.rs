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

/// The step a path lies in (`/effects/N/steps/M`, through member steps).
fn step_of(path: &str) -> Option<&str> {
    fn index(rest: &str) -> Option<&str> {
        let digits = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        (digits > 0).then(|| &rest[digits..])
    }
    let mut rest = index(path.strip_prefix("/effects/")?)?;
    let mut step = None;
    while let Some(after) = rest.strip_prefix("/steps/").and_then(index) {
        rest = after;
        step = Some(&path[..path.len() - rest.len()]);
    }
    step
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

    /// Keep the ability path on each single-run cost and its object (CR
    /// 602.1a). A quoted ability can begin after the block's first line.
    pub(super) fn recorded_costs(
        &self,
        first: usize,
        offset: usize,
        lines: &[Line<'_>],
    ) -> std::collections::BTreeMap<String, Range<usize>> {
        self.entries
            .iter()
            .filter_map(|node| {
                let PrintedNode::Recorded(node) = node else {
                    return None;
                };
                let (ability, term) = node.path.rsplit_once("/costs/").or_else(|| {
                    node.path
                        .strip_prefix("/keywords/0/cost/")
                        .map(|term| ("", term))
                })?;
                term.strip_suffix("/what")
                    .unwrap_or(term)
                    .parse::<usize>()
                    .ok()?;
                let [TokenRun([line, start, end])] = node.span.as_slice() else {
                    return None;
                };
                if (ability.is_empty() && *line as usize != first)
                    || node.folds.as_ref().is_some_and(|folds| !folds.is_empty())
                {
                    return None;
                }
                let tokens = &lines[*line as usize].tokens;
                Some((
                    node.path.clone(),
                    (tokens[*start as usize].n[0] as usize - offset)
                        ..(tokens[*end as usize - 1].n[1] as usize - offset),
                ))
            })
            .collect()
    }

    /// CR 608.2c ("in the order written"): each AST node's printed start,
    /// as a byte offset into the block's text. A recorded or hull node
    /// starts at its first token; an alias where the node it repeats
    /// starts; an implicit node (printed by no word of its own) where its
    /// step starts. An unlocated node, or an alias or implicit node whose
    /// anchor is unlocated, has no start.
    pub(super) fn starts(
        &self,
        offset: usize,
        lines: &[Line<'_>],
    ) -> std::collections::BTreeMap<String, Option<usize>> {
        let start = |runs: &[TokenRun]| {
            let TokenRun([line, start, _]) = runs.first()?;
            Some(lines[*line as usize].tokens[*start as usize].n[0] as usize - offset)
        };
        let mut starts: std::collections::BTreeMap<String, Option<usize>> = self
            .entries
            .iter()
            .map(|node| {
                let at = match node {
                    PrintedNode::Recorded(node) => start(&node.span),
                    PrintedNode::Hull(node) => start(&node.span),
                    _ => None,
                };
                (path(node).to_owned(), at)
            })
            .collect();
        for node in self.entries {
            let anchor = match node {
                PrintedNode::Alias(alias) => starts.get(&alias.of).copied().flatten(),
                PrintedNode::Implicit(implicit) => {
                    step_of(&implicit.path).and_then(|step| starts.get(step).copied().flatten())
                }
                _ => continue,
            };
            starts.insert(path(node).to_owned(), anchor);
        }
        starts
    }

    /// Each recorded node's printed end in the block text.
    pub(super) fn ends(
        &self,
        offset: usize,
        lines: &[Line<'_>],
    ) -> std::collections::BTreeMap<String, usize> {
        self.entries
            .iter()
            .filter_map(|node| {
                let (span, _) = runs(node);
                let TokenRun([line, _, end]) = span.last()?;
                Some((
                    path(node).to_owned(),
                    lines[*line as usize].tokens[*end as usize - 1].n[1] as usize - offset,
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
