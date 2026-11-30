//! Blocker probe: every blocker of every commander-legal card, not only the
//! first. Run it with `scripts/blocker-probe.py`, which labels the output by
//! concept and compares two runs. The probe reads cards through the test-only
//! hooks in `compose/probe.rs`; it never changes what the compiler accepts.
//!
//! For each card that does not lower:
//! 1. Read the card without its grammar-failed lines, which are reported
//!    from the archive as grammar blockers.
//! 2. Run the account, collecting every decline of the declining block.
//!    Remove that block and rerun until the account proves the rest.
//! 3. Lower with deferred blockers: each binding failure, the first failure
//!    of each block, and any card-wide failure.
//! 4. For each failed block, remove one sentence or mode (an `effects` or
//!    `modes` element and its printed segment) at a time to expose the next
//!    failure, up to `DEPTH` times. Codes the removal itself causes are
//!    skipped; the label script flags reference codes found this way.
//!
//! Output: JSON lines. The first holds the archive digest; then one line per
//! legal, non-excluded card in archive order.
use super::*;
use crate::Failure;
use crate::compose::{probe, probe_blockers};
use crate::ingest::{CardSource, ParseResult};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::Write;

const DEPTH: usize = 4;

/// A card edit: whole blocks removed, then sentences or modes removed.
#[derive(Clone, Default)]
struct Plan {
    /// (face, block) in the read card.
    removed: BTreeSet<(usize, usize)>,
    /// (face, block, JSON pointer, printed segment).
    steps: Vec<(usize, usize, String, usize)>,
}

#[derive(Default, PartialEq)]
struct Outcome {
    /// (face, block) -> [(layer, code)]; the first entry is the block's
    /// first failure.
    blocks: BTreeMap<(usize, usize), Vec<(&'static str, String)>>,
    bindings: Vec<String>,
    card: Vec<(&'static str, String)>,
}

fn layer(code: &str) -> &'static str {
    if code.starts_with("account:") {
        "resolver-account"
    } else if code.starts_with("ref:") {
        "resolver-binding"
    } else if code.starts_with("composition") || code.contains("kernel") || code.contains("kir_") {
        "checker"
    } else if code.starts_with("cell:") {
        "engine"
    } else {
        "lowering"
    }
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
    let mut card = crate::ingest::read_card(row.card_input())?;
    for (face, block, pointer, segment) in &plan.steps {
        let line = &mut card.faces[*face].1.lines[*block];
        remove_pointer(&mut line.ability, pointer);
        line.text = drop_segment(&line.text, pointer.contains("/modes/"), *segment);
    }
    for (face, block) in plan.removed.iter().rev() {
        card.faces[*face].1.lines.remove(*block);
    }
    let edited = !plan.steps.is_empty() || !plan.removed.is_empty();
    if edited {
        card.faces.iter_mut().for_each(|(_, face)| rebuild(face));
    }
    // An edited card no longer matches its printed lines.
    probe::with(|p| p.skip_printed_lines = edited || row.ast_sha256.is_none());
    Ok(card)
}

fn run(accepted: &AcceptedArchive, row: &VerifiedRow, lengths: &[usize], start: &Plan) -> Outcome {
    let mut plan = start.clone();
    let mut out = Outcome::default();
    loop {
        let card = match read(row, &plan) {
            Ok(card) => card,
            Err(failure) => {
                out.card
                    .push(("ingest", reason_code(&failure.path, &failure.reason, None)));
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
        let asts: Vec<Vec<Value>> = (card.faces.iter())
            .map(|(_, face)| face.lines.iter().map(|line| line.ability.clone()).collect())
            .collect();
        probe::with(|p| {
            p.declines.clear();
            p.stage = probe::Stage::Read;
        });
        let (found, failure) = probe_blockers(accepted, card);
        let (stage, declines) = probe::with(|p| (p.stage, std::mem::take(&mut p.declines)));
        if let (Some(failure), probe::Stage::Account { face, block }) = (&failure, stage) {
            let code = reason_code(&failure.path, &failure.reason, None);
            let Some(block) = block.and_then(|block| kept[face].get(block).copied()) else {
                out.card.push((layer(&code), code));
                return out;
            };
            let mut codes = vec![(layer(&code), code)];
            for decline in declines {
                let code = reason_code("account", &format!("account:{decline}"), None);
                if !codes.iter().any(|(_, known)| *known == code) {
                    codes.push((layer(&code), code));
                }
            }
            out.blocks.insert((face, block), codes);
            plan.removed.insert((face, block));
            continue;
        }
        for failure in &found.bindings {
            out.bindings
                .push(reason_code(&failure.path, &failure.reason, None));
        }
        for (index, failure) in &found.blocks {
            let (mut face, mut local) = (0, *index);
            while face < kept.len() && local >= kept[face].len() {
                local -= kept[face].len();
                face += 1;
            }
            if face < kept.len() {
                let code = reason_code(&failure.path, &failure.reason, asts[face].get(local));
                out.blocks
                    .entry((face, kept[face][local]))
                    .or_default()
                    .push((layer(&code), code));
            }
        }
        if let Some(failure) = failure {
            let code = reason_code(&failure.path, &failure.reason, None);
            if !code.contains("invalid_source_ast_provenance") {
                let layer = if stage == probe::Stage::Read {
                    "ingest"
                } else {
                    layer(&code)
                };
                out.card.push((layer, code));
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
) -> Vec<(&'static str, String, usize, String)> {
    let Some((_, mut current)) = first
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
                let head = codes.first().map(|(_, code)| code.clone());
                if head.as_deref() == Some(current.as_str()) {
                    continue 'candidates;
                }
                if head.as_deref().is_some_and(removal_artifact) {
                    continue;
                }
                let removed: Vec<&str> = next.steps.iter().map(|step| step.2.as_str()).collect();
                found.extend(
                    (codes.into_iter())
                        .filter(|(_, code)| !removal_artifact(code))
                        .map(|(layer, code)| (layer, code, depth, removed.join(","))),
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

fn record(accepted: &AcceptedArchive, row: &VerifiedRow) -> Value {
    let lines = row.probe_lines();
    let grammar: Vec<Value> = (lines.iter().enumerate())
        .flat_map(|(face, lines)| {
            (lines.iter().enumerate())
                .filter(|(_, (parsed, _, _))| !parsed)
                .map(move |(line, (_, text, error))| json!({"face": face, "line": line, "text": text, "error": error}))
        })
        .collect();
    let base = Plan::default();
    let Ok(card) = read(row, &base) else {
        let outcome = run(accepted, row, &[], &base);
        let card: Vec<Value> = outcome
            .card
            .iter()
            .map(|(l, c)| json!({"layer": l, "code": c}))
            .collect();
        return json!({"grammar": grammar, "card": card, "bindings": [], "blocks": []});
    };
    let lengths: Vec<usize> = card
        .faces
        .iter()
        .map(|(_, face)| face.lines.len())
        .collect();
    let texts: Vec<Vec<String>> = (card.faces.iter())
        .map(|(_, face)| face.lines.iter().map(|line| line.text.clone()).collect())
        .collect();
    // Printed line index of each block of the read card.
    let printed: Vec<Vec<usize>> = (lines.iter())
        .map(|face| {
            face.iter()
                .enumerate()
                .filter(|(_, line)| line.0)
                .map(|(i, _)| i)
                .collect()
        })
        .collect();
    let outcome = run(accepted, row, &lengths, &base);
    let blocks: Vec<Value> = (outcome.blocks.iter())
        .map(|(&(face, block), codes)| {
            let mut blockers: Vec<Value> = codes
                .iter()
                .map(|(l, c)| json!({"layer": l, "code": c, "depth": 0}))
                .collect();
            for (l, c, depth, removed) in deepen(accepted, row, &lengths, &outcome, (face, block)) {
                blockers.push(
                    json!({"layer": l, "code": c, "depth": depth, "after_removing": removed}),
                );
            }
            json!({
                "face": face,
                "line": printed.get(face).and_then(|lines| lines.get(block)),
                "text": texts.get(face).and_then(|texts| texts.get(block)),
                "blockers": blockers,
            })
        })
        .collect();
    json!({
        "grammar": grammar,
        "card": outcome.card.iter().map(|(l, c)| json!({"layer": l, "code": c})).collect::<Vec<_>>(),
        "bindings": outcome.bindings,
        "blocks": blocks,
    })
}

/// `BLOCKER_PROBE_ARCHIVE` (archive), `BLOCKER_PROBE_OUT` (JSON lines) and
/// optionally `BLOCKER_PROBE_ONLY` (a file of oracle ids to probe).
#[test]
#[ignore = "whole-archive probe; run through scripts/blocker-probe.py"]
fn blocker_probe() {
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is required"));
    let only: Option<BTreeSet<String>> = std::env::var("BLOCKER_PROBE_ONLY").ok().map(|path| {
        std::fs::read_to_string(path)
            .unwrap()
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    });
    let bytes = std::fs::read(var("BLOCKER_PROBE_ARCHIVE")).unwrap();
    let (text, accepted, digest) = pinned_archive(&bytes).unwrap();
    let mut out = std::io::BufWriter::new(std::fs::File::create(var("BLOCKER_PROBE_OUT")).unwrap());
    writeln!(out, "{}", json!({"archive_sha256": digest})).unwrap();
    let (mut lowered, mut blocked) = (0usize, 0usize);
    verified_rows(accepted, text, |_, row| {
        let id = &row.origin.oracle_identity;
        if only.as_ref().is_some_and(|only| !only.contains(id))
            || row.source["legalities"]["commander"] != "legal"
            || exclusion(row).is_some()
        {
            return Ok(());
        }
        probe::with(|p| *p = probe::Probe::default());
        let mut line = if crate::compose::lower(accepted, row.card_input()).is_ok() {
            lowered += 1;
            json!({"status": "lowers"})
        } else {
            blocked += 1;
            probe::with(|p| {
                p.collect = true;
                p.partial_faces = true;
            });
            let mut line = record(accepted, row);
            line["status"] = json!("blocked");
            line
        };
        line["oracle_id"] = json!(id);
        line["name"] = row.source["name"].clone();
        writeln!(out, "{line}").unwrap();
        Ok(())
    })
    .unwrap();
    probe::with(|p| *p = probe::Probe::default());
    eprintln!("blocker probe: {lowered} lower, {blocked} blocked");
}
