use super::*;
use crate::Failure;
use crate::compose::{probe, probe_blockers};
use crate::ingest::CardSource;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::Write;

#[derive(Clone, Default)]
struct Plan {
    removed: BTreeSet<(usize, usize)>,
    steps: Vec<(usize, usize, String, usize)>,
}

#[derive(Default, PartialEq)]
struct Outcome {
    blocks: BTreeMap<(usize, usize), Vec<(&'static str, String)>>,
    bindings: Vec<String>,
    card: Vec<(&'static str, String)>,
}

fn layer(c: &str) -> &'static str {
    if c.starts_with("account:") {
        "resolver-account"
    } else if c.starts_with("ref:") {
        "resolver-binding"
    } else if c.starts_with("composition") || c.contains("kernel") || c.contains("kir_") {
        "checker"
    } else if c.starts_with("cell:") {
        "engine"
    } else {
        "lowering"
    }
}

fn artifact(c: &str) -> bool {
    "spans printed_action_span printed_number_is_absent disagrees_with_the_ast invalid_source_ast_provenance line_count face_abilities"
        .split(' ')
        .any(|p| c.contains(p))
}

fn segments(text: &str, modes: bool) -> Vec<(usize, usize)> {
    let mut out = vec![];
    if modes {
        let mut at = 0;
        for p in text.split_inclusive('\n') {
            if p.trim_start().starts_with('•') {
                out.push((at, at + p.len()));
            }
            at += p.len();
        }
        return out;
    }
    let (mut start, mut q, bytes) = (0, false, text.as_bytes());
    for (i, ch) in text.char_indices() {
        if matches!(ch, '"' | '“' | '”') {
            q = !q;
        } else if ch == '.' && !q && matches!(bytes.get(i + 1), None | Some(b' ' | b'\n')) {
            out.push((start, i + 1));
            start = i + 1;
        }
    }
    if !text[start..].trim().is_empty() {
        out.push((start, text.len()));
    }
    out
}

fn removable(v: &Value) -> Vec<String> {
    fn walk(v: &Value, p: &str, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                for (k, val) in m {
                    let at = format!("{p}/{k}");
                    if let Value::Array(a) = val
                        && matches!(k.as_str(), "effects" | "modes")
                        && a.len() >= 2
                    {
                        out.extend((0..a.len()).map(|i| format!("{at}/{i}")));
                    }
                    walk(val, &at, out);
                }
            }
            Value::Array(a) => {
                for (i, x) in a.iter().enumerate() {
                    walk(x, &format!("{p}/{i}"), out);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    walk(v, "", &mut out);
    out.reverse();
    out
}

fn read(row: &VerifiedRow, plan: &Plan) -> Result<CardSource, Failure> {
    let mut card = crate::ingest::read_card(row)?;
    for (face, blk, ptr, seg) in &plan.steps {
        let line = &mut card.faces[*face].1.lines[*blk];
        if let Some((par, idx)) = ptr.rsplit_once('/')
            && let (Some(Value::Array(a)), Ok(i)) =
                (line.ability.pointer_mut(par), idx.parse::<usize>())
            && i < a.len()
        {
            a.remove(i);
        }
        let modes = ptr.contains("/modes/");
        if let Some(&(a, b)) = segments(&line.text, modes).get(*seg) {
            let r = format!("{}{}", &line.text[..a], &line.text[b..]);
            line.text = if modes { r } else { r.trim().into() };
        }
    }
    for (f, b) in plan.removed.iter().rev() {
        card.faces[*f].1.lines.remove(*b);
    }
    let edited = !plan.steps.is_empty() || !plan.removed.is_empty();
    if edited {
        for (_, f) in &mut card.faces {
            let asts: Vec<&Value> = f.lines.iter().map(|l| &l.ability).collect();
            f.abilities =
                serde_json::value::RawValue::from_string(serde_json::to_string(&asts).unwrap())
                    .unwrap();
            f.ok = true;
        }
    }
    probe::with(|p| p.skip_printed_lines = edited || row.ast_sha256.is_none());
    Ok(card)
}

fn run(acc: &AcceptedArchive, row: &VerifiedRow, lengths: &[usize], start: &Plan) -> Outcome {
    let (mut plan, mut out) = (start.clone(), Outcome::default());
    loop {
        let card = match read(row, &plan) {
            Ok(c) => c,
            Err(f) => {
                out.card
                    .push(("ingest", reason_code(&f.path, &f.reason, None)));
                return out;
            }
        };
        let kept: Vec<Vec<usize>> = lengths
            .iter()
            .enumerate()
            .map(|(f, &n)| {
                (0..n)
                    .filter(|b| !plan.removed.contains(&(f, *b)))
                    .collect()
            })
            .collect();
        let asts: Vec<Vec<Value>> = card
            .faces
            .iter()
            .map(|(_, f)| f.lines.iter().map(|l| l.ability.clone()).collect())
            .collect();
        probe::with(|p| {
            p.declines.clear();
            p.stage = probe::Stage::Read;
        });
        let (found, failure) = probe_blockers(acc, card);
        let (stage, declines) = probe::with(|p| (p.stage, std::mem::take(&mut p.declines)));
        if let (Some(f), probe::Stage::Account { face, block }) = (&failure, stage) {
            let code = reason_code(&f.path, &f.reason, None);
            let Some(blk) = block.and_then(|b| kept[face].get(b).copied()) else {
                out.card.push((layer(&code), code));
                return out;
            };
            let mut codes = vec![(layer(&code), code)];
            for d in declines {
                let c = reason_code("account", &format!("account:{d}"), None);
                if !codes.iter().any(|(_, k)| *k == c) {
                    codes.push((layer(&c), c));
                }
            }
            out.blocks.insert((face, blk), codes);
            plan.removed.insert((face, blk));
            continue;
        }
        out.bindings.extend(
            found
                .bindings
                .iter()
                .map(|f| reason_code(&f.path, &f.reason, None)),
        );
        for (idx, f) in &found.blocks {
            let (mut face, mut loc) = (0, *idx);
            while face < kept.len() && loc >= kept[face].len() {
                loc -= kept[face].len();
                face += 1;
            }
            if face < kept.len() {
                let c = reason_code(&f.path, &f.reason, asts[face].get(loc));
                out.blocks
                    .entry((face, kept[face][loc]))
                    .or_default()
                    .push((layer(&c), c));
            }
        }
        if let Some(f) = failure {
            let c = reason_code(&f.path, &f.reason, None);
            if !c.contains("invalid_source_ast_provenance") {
                out.card.push((
                    if stage == probe::Stage::Read {
                        "ingest"
                    } else {
                        layer(&c)
                    },
                    c,
                ));
            }
        }
        return out;
    }
}

fn deepen(
    acc: &AcceptedArchive,
    row: &VerifiedRow,
    lengths: &[usize],
    first: &Outcome,
    at: (usize, usize),
) -> Vec<(&'static str, String, usize, String)> {
    let Some((_, mut cur)) = first.blocks.get(&at).and_then(|cs| cs.first()).cloned() else {
        return vec![];
    };
    let (mut plan, mut found) = (Plan::default(), vec![]);
    for depth in 1..=4 {
        let Ok(card) = read(row, &plan) else { break };
        let line = &card.faces[at.0].1.lines[at.1];
        let mut moved = false;
        'cand: for ptr in removable(&line.ability) {
            for seg in (0..segments(&line.text, ptr.contains("/modes/")).len()).rev() {
                let mut next = plan.clone();
                next.steps.push((at.0, at.1, ptr.clone(), seg));
                let outcome = run(acc, row, lengths, &next);
                if outcome.card != first.card {
                    continue;
                }
                let codes = outcome.blocks.get(&at).cloned().unwrap_or_default();
                let head = codes.first().map(|(_, c)| c.clone());
                if head.as_deref() == Some(cur.as_str()) {
                    continue 'cand;
                }
                if head.as_deref().is_some_and(artifact) {
                    continue;
                }
                let rem = next
                    .steps
                    .iter()
                    .map(|s| s.2.as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                found.extend(
                    codes
                        .into_iter()
                        .filter(|(_, c)| !artifact(c))
                        .map(|(l, c)| (l, c, depth, rem.clone())),
                );
                (plan, moved) = (next, true);
                match head {
                    Some(h) => cur = h,
                    None => return found,
                }
                break 'cand;
            }
        }
        if !moved {
            break;
        }
    }
    found
}

fn record(acc: &AcceptedArchive, row: &VerifiedRow) -> Value {
    let lines = row.probe_lines();
    let grammar: Vec<Value> = lines
        .iter()
        .enumerate()
        .flat_map(|(f, ls)| {
            ls.iter()
                .enumerate()
                .filter(|(_, l)| !l.0)
                .map(move |(l, (_, t, e))| json!({"face":f,"line":l,"text":t,"error":e}))
        })
        .collect();
    let base = Plan::default();
    let Ok(card) = read(row, &base) else {
        let card: Vec<Value> = run(acc, row, &[], &base)
            .card
            .iter()
            .map(|(l, c)| json!({"layer":l,"code":c}))
            .collect();
        return json!({"grammar":grammar,"card":card,"bindings":[],"blocks":[]});
    };
    let lengths: Vec<usize> = card.faces.iter().map(|(_, f)| f.lines.len()).collect();
    let texts: Vec<Vec<String>> = card
        .faces
        .iter()
        .map(|(_, f)| f.lines.iter().map(|l| l.text.clone()).collect())
        .collect();
    let printed: Vec<Vec<usize>> = lines
        .iter()
        .map(|f| {
            f.iter()
                .enumerate()
                .filter(|(_, l)| l.0)
                .map(|(i, _)| i)
                .collect()
        })
        .collect();
    let out = run(acc, row, &lengths, &base);
    let blocks: Vec<Value> = out.blocks.iter().map(|(&(f, b), codes)| {
        let mut bs: Vec<Value> = codes.iter().map(|(l, c)| json!({"layer":l,"code":c,"depth":0})).collect();
        bs.extend(deepen(acc, row, &lengths, &out, (f, b)).into_iter().map(|(l, c, d, rem)| json!({"layer":l,"code":c,"depth":d,"after_removing":rem})));
        json!({"face":f,"line":printed.get(f).and_then(|ls| ls.get(b)),"text":texts.get(f).and_then(|ts| ts.get(b)),"blockers":bs})
    }).collect();
    let card_v: Vec<Value> = out
        .card
        .iter()
        .map(|(l, c)| json!({"layer":l,"code":c}))
        .collect();
    json!({"grammar":grammar,"card":card_v,"bindings":out.bindings,"blocks":blocks})
}

#[test]
#[ignore = "whole-archive probe; run through scripts/blocker-probe.py"]
fn blocker_probe() {
    let var = |k| std::env::var(k).unwrap_or_else(|_| panic!("{k} is required"));
    let only: Option<BTreeSet<String>> = std::env::var("BLOCKER_PROBE_ONLY").ok().map(|p| {
        std::fs::read_to_string(p)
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
        if only.as_ref().is_some_and(|o| !o.contains(id))
            || row.source["legalities"]["commander"] != "legal"
            || exclusion(row).is_some()
        {
            return Ok(());
        }
        probe::with(|p| *p = probe::Probe::default());
        let mut line = if crate::compose::lower(accepted, row).is_ok() {
            lowered += 1;
            json!({"status": "lowers"})
        } else {
            blocked += 1;
            probe::with(|p| {
                p.collect = true;
                p.partial_faces = true;
            });
            let mut l = record(accepted, row);
            l["status"] = json!("blocked");
            l
        };
        (line["oracle_id"], line["name"]) = (json!(id), row.source["name"].clone());
        writeln!(out, "{line}").unwrap();
        Ok(())
    })
    .unwrap();
    probe::with(|p| *p = probe::Probe::default());
    eprintln!("blocker probe: {lowered} lower, {blocked} blocked");
}
