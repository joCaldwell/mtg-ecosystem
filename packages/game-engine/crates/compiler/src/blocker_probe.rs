//! Blocker probe: every blocker of a card that does not lower, not only the
//! first. `catalog coverage` runs it for each unsupported row and writes one
//! `blockers.tsv` row per blocker; nothing else reaches it. It reads cards
//! through the hooks in `compose/probe.rs` and never changes what the
//! compiler accepts.
//!
//! For each card:
//! 1. Run the account, collecting every decline of the declining block.
//!    Remove that block and rerun until the account proves the rest.
//! 2. Lower with deferred blockers: each binding failure, the first failure
//!    of each block, and any card-wide failure.
//! 3. For each failed block, remove one sentence or mode (an `effects` or
//!    `modes` element and its printed segment) at a time to expose the next
//!    failure, up to `DEPTH` times. Codes the removal itself causes are
//!    skipped; `scripts/rework-baseline.py` flags reference codes found
//!    this way as suspected artifacts.
//!
//! The only JSON this module holds is the archived input it edits:
//! `removable`, `remove_pointer` and `rebuild` remove elements from a read
//! card before composition (scripts/rework_sweep_guardrails.py lists them).
use super::*;
use crate::Failure;
use crate::compose::{probe, probe_blockers};
use crate::ingest::{CardSource, ParseResult};
use serde_json::Value;
use std::collections::BTreeSet;

const DEPTH: usize = 4;

/// A card edit: whole blocks removed, then sentences or modes removed.
#[derive(Clone, Default)]
struct Plan {
    /// (face, block) in the read card.
    removed: BTreeSet<(usize, usize)>,
    /// (face, block, JSON pointer, printed segment).
    steps: Vec<(usize, usize, String, usize)>,
}

/// A failure's code, and its code without a block's node tag (the spelling
/// of the coverage `reason`).
type Code = (String, String);

#[derive(Default, PartialEq)]
struct Outcome {
    /// (face, block) -> codes; the first is the block's first failure.
    blocks: BTreeMap<(usize, usize), Vec<Code>>,
    bindings: Vec<Code>,
    card: Vec<Code>,
}

fn code(failure: &Failure) -> Code {
    let code = reason_code(&failure.path, &failure.reason, None);
    (code.clone(), code)
}

/// Codes a removal can cause by itself: printed-text accounting that the
/// edited AST no longer matches, and the AST provenance digest.
fn removal_artifact(code: &str) -> bool {
    [
        "spans",
        "printed_action_span",
        "printed_number_is_absent",
        "disagrees_with_the_ast",
        "invalid_source_ast_provenance",
        "line_count",
        "face_abilities",
    ]
    .iter()
    .any(|part| code.contains(part))
}

/// Printed segments of a block: sentences outside quotes, or for a mode
/// removal its bullet lines.
fn segments(text: &str, modes: bool) -> Vec<(usize, usize)> {
    let mut out = vec![];
    if modes {
        let mut at = 0;
        for part in text.split_inclusive('\n') {
            if part.trim_start().starts_with('•') {
                out.push((at, at + part.len()));
            }
            at += part.len();
        }
        return out;
    }
    let (mut start, mut quoted) = (0, false);
    let bytes = text.as_bytes();
    for (i, ch) in text.char_indices() {
        match ch {
            '"' | '“' | '”' => quoted = !quoted,
            '.' if !quoted && matches!(bytes.get(i + 1), None | Some(b' ' | b'\n')) => {
                out.push((start, i + 1));
                start = i + 1;
            }
            _ => {}
        }
    }
    if !text[start..].trim().is_empty() {
        out.push((start, text.len()));
    }
    out
}

fn drop_segment(text: &str, modes: bool, segment: usize) -> String {
    let Some(&(a, b)) = segments(text, modes).get(segment) else {
        return text.to_owned();
    };
    let rest = format!("{}{}", &text[..a], &text[b..]);
    if modes { rest } else { rest.trim().to_owned() }
}

fn remove_pointer(value: &mut Value, pointer: &str) {
    let Some((parent, index)) = pointer.rsplit_once('/') else {
        return;
    };
    if let (Some(Value::Array(items)), Ok(index)) =
        (value.pointer_mut(parent), index.parse::<usize>())
        && index < items.len()
    {
        items.remove(index);
    }
}

/// Removable elements: members of `effects` or `modes` arrays with at least
/// two members, last first (a later sentence rarely antecedes an earlier).
fn removable(value: &Value) -> Vec<String> {
    fn walk(value: &Value, path: &str, out: &mut Vec<String>) {
        match value {
            Value::Object(members) => {
                for (key, member) in members {
                    let at = format!("{path}/{key}");
                    if let Value::Array(items) = member
                        && matches!(key.as_str(), "effects" | "modes")
                        && items.len() >= 2
                    {
                        out.extend((0..items.len()).map(|i| format!("{at}/{i}")));
                    }
                    walk(member, &at, out);
                }
            }
            Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    walk(item, &format!("{path}/{i}"), out);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    walk(value, "", &mut out);
    out.reverse();
    out
}

fn rebuild(face: &mut ParseResult) {
    let asts: Vec<&Value> = face.lines.iter().map(|line| &line.ability).collect();
    face.abilities =
        serde_json::value::RawValue::from_string(serde_json::to_string(&asts).unwrap()).unwrap();
    face.ok = true;
}

fn read(row: &VerifiedRow, plan: &Plan) -> Result<CardSource, Failure> {
    let mut card = crate::ingest::read_card(row)?;
    for (face, block, pointer, segment) in &plan.steps {
        let line = &mut card.faces[*face].1.lines[*block];
        remove_pointer(&mut line.ability, pointer);
        line.text = drop_segment(&line.text, pointer.contains("/modes/"), *segment);
        // The edited text keeps its "~": its printed offsets no longer hold.
        line.printed_names.clear();
    }
    for (face, block) in plan.removed.iter().rev() {
        card.faces[*face].1.lines.remove(*block);
    }
    let edited = !plan.steps.is_empty() || !plan.removed.is_empty();
    if edited {
        card.faces.iter_mut().for_each(|(_, face)| rebuild(face));
    }
    // An edited card no longer matches its printed lines.
    probe::with(|p| p.skip_printed_lines = edited);
    Ok(card)
}

fn run(accepted: &AcceptedArchive, row: &VerifiedRow, lengths: &[usize], start: &Plan) -> Outcome {
    let mut plan = start.clone();
    let mut out = Outcome::default();
    // The unedited row's blocks name a failed block's node tag: edits remove
    // only nested `effects`/`modes` elements, never a block's own fields.
    let blocks: Vec<_> = row.blocks().collect();
    let tagged = blocks.len() == lengths.iter().sum::<usize>();
    loop {
        let card = match read(row, &plan) {
            Ok(card) => card,
            Err(failure) => {
                out.card.push(code(&failure));
                return out;
            }
        };
        // Blocks left in the read card, by face: their index before removal.
        let kept: Vec<Vec<usize>> = (lengths.iter().enumerate())
            .map(|(face, &n)| {
                (0..n)
                    .filter(|block| !plan.removed.contains(&(face, *block)))
                    .collect()
            })
            .collect();
        probe::with(|p| {
            p.declines.clear();
            p.stage = probe::Stage::Read;
        });
        let mut found = probe_blockers(accepted, card);
        let failure = found.card.take();
        let (stage, declines) = probe::with(|p| (p.stage, std::mem::take(&mut p.declines)));
        if let (Some(failure), probe::Stage::Account { face, block }) = (&failure, stage) {
            let first = code(failure);
            let Some(block) = block.and_then(|block| kept[face].get(block).copied()) else {
                out.card.push(first);
                return out;
            };
            let mut codes = vec![first];
            for decline in declines {
                let decline = reason_code("account", &format!("account:{decline}"), None);
                if !codes.iter().any(|(known, _)| *known == decline) {
                    codes.push((decline.clone(), decline));
                }
            }
            out.blocks.insert((face, block), codes);
            plan.removed.insert((face, block));
            continue;
        }
        out.bindings.extend(found.bindings.iter().map(code));
        for (index, failure) in &found.blocks {
            let (mut face, mut local) = (0, *index);
            while face < kept.len() && local >= kept[face].len() {
                local -= kept[face].len();
                face += 1;
            }
            if face < kept.len() {
                let block = kept[face][local];
                let node = (tagged)
                    .then(|| blocks.get(lengths[..face].iter().sum::<usize>() + block))
                    .flatten()
                    .copied();
                let tagged = reason_code(&failure.path, &failure.reason, node);
                let (_, plain) = code(failure);
                out.blocks
                    .entry((face, block))
                    .or_default()
                    .push((tagged, plain));
            }
        }
        if let Some(failure) = failure {
            let code = code(&failure);
            if !code.0.contains("invalid_source_ast_provenance") {
                out.card.push(code);
            }
        }
        return out;
    }
}

/// Removal depth: each deeper failure of one block, with the removed
/// pointers that exposed it.
fn deepen(
    accepted: &AcceptedArchive,
    row: &VerifiedRow,
    lengths: &[usize],
    first: &Outcome,
    at: (usize, usize),
) -> Vec<(Code, usize, String)> {
    let Some((mut current, _)) = first
        .blocks
        .get(&at)
        .and_then(|codes| codes.first())
        .cloned()
    else {
        return vec![];
    };
    let mut plan = Plan::default();
    let mut found = vec![];
    for depth in 1..=DEPTH {
        let Ok(card) = read(row, &plan) else { break };
        let line = &card.faces[at.0].1.lines[at.1];
        let mut moved = false;
        'candidates: for pointer in removable(&line.ability) {
            let count = segments(&line.text, pointer.contains("/modes/")).len();
            for segment in (0..count).rev() {
                let mut next = plan.clone();
                next.steps.push((at.0, at.1, pointer.clone(), segment));
                let outcome = run(accepted, row, lengths, &next);
                if outcome.card != first.card {
                    continue;
                }
                let codes = outcome.blocks.get(&at).cloned().unwrap_or_default();
                let head = codes.first().map(|(code, _)| code.clone());
                if head.as_deref() == Some(current.as_str()) {
                    continue 'candidates;
                }
                if head.as_deref().is_some_and(removal_artifact) {
                    continue;
                }
                let removed: Vec<&str> = next.steps.iter().map(|step| step.2.as_str()).collect();
                found.extend(
                    (codes.into_iter())
                        .filter(|(code, _)| !removal_artifact(code))
                        .map(|code| (code, depth, removed.join(","))),
                );
                plan = next;
                moved = true;
                match head {
                    Some(head) => current = head,
                    None => return found,
                }
                break 'candidates;
            }
        }
        if !moved {
            break;
        }
    }
    found
}

/// Every blocker of a row that does not lower: bindings, then each failed
/// block (its own failures, then those found by removal), then card-wide
/// failures. The first blocker whose plain code is `reason`, the failure
/// `lower` reports, is marked primary.
pub(super) fn blockers(
    accepted: &AcceptedArchive,
    row: &VerifiedRow,
    reason: &str,
) -> Vec<Blocker> {
    probe::with(|p| {
        *p = probe::Probe::default();
        p.collect = true;
    });
    let mut found = probe_row(accepted, row);
    probe::with(|p| *p = probe::Probe::default());
    let mut out: Vec<Blocker> = vec![];
    let mut push =
        |kind, at: Option<(usize, usize)>, (code, plain): Code, depth, after_removing| {
            let primary = !out.iter().any(|b: &Blocker| b.primary) && plain == reason;
            out.push(Blocker {
                kind,
                face: at.map(|at| at.0),
                block: at.map(|at| at.1),
                code,
                depth,
                after_removing,
                primary,
            });
        };
    for code in found.0.bindings {
        push(BlockerKind::Binding, None, code, 0, String::new());
    }
    for (at, codes) in found.0.blocks {
        for code in codes {
            push(BlockerKind::Block, Some(at), code, 0, String::new());
        }
        for (code, depth, removed) in found.1.remove(&at).unwrap_or_default() {
            push(BlockerKind::Block, Some(at), code, depth, removed);
        }
    }
    for code in found.0.card {
        push(BlockerKind::Card, None, code, 0, String::new());
    }
    out
}

type Deeper = BTreeMap<(usize, usize), Vec<(Code, usize, String)>>;

fn probe_row(accepted: &AcceptedArchive, row: &VerifiedRow) -> (Outcome, Deeper) {
    let base = Plan::default();
    let Ok(card) = read(row, &base) else {
        return (run(accepted, row, &[], &base), Deeper::new());
    };
    let lengths: Vec<usize> = (card.faces.iter())
        .map(|(_, face)| face.lines.len())
        .collect();
    let outcome = run(accepted, row, &lengths, &base);
    let deeper = (outcome.blocks.keys())
        .map(|&at| (at, deepen(accepted, row, &lengths, &outcome, at)))
        .collect();
    (outcome, deeper)
}
