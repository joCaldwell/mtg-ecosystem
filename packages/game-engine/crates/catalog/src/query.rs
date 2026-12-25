//! Everyday compiler and archive lookup commands: `try`, `inspect`, `show`, `find`.
use crate::{
    default_archive,
    diff_cmd::{CoverageIndex, DEFAULT_LIMIT, load_coverage},
};
use mtg_compiler::{CompileResult, coverage::TriedRecord};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
};

fn read_selector_lines(path: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect())
}

fn parse_limit(raw: &str) -> Result<usize, String> {
    raw.parse::<usize>()
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| format!("invalid --limit {raw:?}"))
}

fn resolve_archive(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    match explicit {
        Some(path) => Ok(path),
        None => default_archive(),
    }
}

/// Extract a JSON string literal immediately following `key` (zero-alloc when unescaped).
fn json_string_after<'a>(haystack: &'a str, key: &str) -> Option<std::borrow::Cow<'a, str>> {
    let after = haystack.find(key)? + key.len();
    let rest = haystack[after..].trim_start();
    let bytes = rest.as_bytes();
    if bytes.first() != Some(&b'"') {
        return None;
    }
    let mut i = 1;
    let mut escaped = false;
    let mut has_escape = false;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
            has_escape = true;
        } else if b == b'"' {
            return if has_escape {
                serde_json::from_str::<String>(&rest[..=i])
                    .ok()
                    .map(std::borrow::Cow::Owned)
            } else {
                Some(std::borrow::Cow::Borrowed(&rest[1..i]))
            };
        }
        i += 1;
    }
    None
}

// ---------- `try` ----------

pub(crate) fn render_try(records: &[TriedRecord], missing: &[String], limit: usize) -> String {
    let mut ok: Vec<&TriedRecord> = Vec::new();
    let mut refused: Vec<&TriedRecord> = Vec::new();
    for r in records {
        if r.status == "lowered_validated" {
            ok.push(r);
        } else {
            refused.push(r);
        }
    }
    ok.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.oracle_id.cmp(&b.oracle_id))
    });
    refused.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.oracle_id.cmp(&b.oracle_id))
    });

    let mut out = String::new();
    let _ = write!(
        out,
        "tried: {} ({} ok, {} refused",
        records.len(),
        ok.len(),
        refused.len()
    );
    if !missing.is_empty() {
        let _ = write!(out, ", {} missing", missing.len());
    }
    out.push_str(")\n");

    if !missing.is_empty() {
        let shown: Vec<&str> = missing.iter().take(limit).map(String::as_str).collect();
        let more = missing.len().saturating_sub(shown.len());
        let suffix = if more > 0 {
            format!(" ... (+{more} more)")
        } else {
            String::new()
        };
        let _ = writeln!(out, "missing: {}{suffix}", shown.join(", "));
    }

    for r in refused.iter().take(limit) {
        let extra: Vec<&str> = r
            .blockers
            .iter()
            .map(|b| b.code.as_str())
            .filter(|code| *code != r.reason)
            .collect();
        let detail = match &r.result {
            CompileResult::Unsupported { path, reason }
            | CompileResult::Invalid { path, reason }
                if !reason.is_empty() && reason != &r.reason && path != "status" =>
            {
                format!(" ({path}: {reason})")
            }
            _ => String::new(),
        };
        if extra.is_empty() {
            let _ = writeln!(
                out,
                "FAIL  {} | {} | {}{detail}",
                r.name, r.status, r.reason
            );
        } else {
            let _ = writeln!(
                out,
                "FAIL  {} | {} | {}{detail} | blockers: {}",
                r.name,
                r.status,
                r.reason,
                extra.join(", ")
            );
        }
    }
    if refused.len() > limit {
        let _ = writeln!(
            out,
            "... ({} more refused; pass --limit N or --all)",
            refused.len() - limit
        );
        let mut by_reason: BTreeMap<(&str, &str), Vec<&str>> = BTreeMap::new();
        for r in &refused {
            by_reason
                .entry((&r.status, &r.reason))
                .or_default()
                .push(&r.name);
        }
        let mut sorted: Vec<_> = by_reason.into_iter().collect();
        sorted.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
        let _ = writeln!(out, "top refusal reasons:");
        for ((status, reason), names) in sorted.into_iter().take(limit) {
            let sample: Vec<&str> = names.iter().copied().take(3).collect();
            let _ = writeln!(
                out,
                "  {:>4}  {status}: {reason} ({})",
                names.len(),
                sample.join(", ")
            );
        }
    }

    if !ok.is_empty() && (records.len() <= limit || refused.is_empty()) {
        for r in ok.iter().take(limit) {
            let _ = writeln!(out, "OK    {}", r.name);
        }
        if ok.len() > limit {
            let _ = writeln!(
                out,
                "... ({} more ok; pass --limit N or --all)",
                ok.len() - limit
            );
        }
    }
    out
}

pub(crate) fn cmd_try(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut archive = None;
    let mut selectors = Vec::new();
    let mut with_blockers = false;
    let mut limit = DEFAULT_LIMIT;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--archive" => {
                i += 1;
                archive = Some(PathBuf::from(
                    args.get(i).ok_or("--archive requires a path")?,
                ));
            }
            "--names-file" | "--oracle-ids" => {
                let flag = &args[i];
                i += 1;
                let path = Path::new(
                    args.get(i)
                        .ok_or_else(|| format!("{flag} requires a path"))?,
                );
                selectors.extend(read_selector_lines(path)?);
            }
            "--blockers" => with_blockers = true,
            "--all" => limit = usize::MAX,
            "--limit" => {
                i += 1;
                limit = parse_limit(args.get(i).ok_or("--limit requires a positive integer")?)?;
            }
            flag if flag.starts_with("--") => {
                return Err(format!("unknown try flag {flag:?}").into());
            }
            name => selectors.push(name.to_owned()),
        }
        i += 1;
    }
    if selectors.is_empty() {
        return Err(
            "usage: mtg-catalog try [--archive ARCHIVE] [--names-file FILE] [--oracle-ids FILE] [--blockers] [--limit N | --all] [NAME_OR_ID...]"
                .into(),
        );
    }
    let archive = resolve_archive(archive)?;
    let (records, missing) =
        mtg_compiler::coverage::try_records(&archive, &selectors, with_blockers)?;
    print!("{}", render_try(&records, &missing, limit));
    Ok(())
}

// ---------- `inspect` ----------

pub(crate) fn cmd_inspect(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    if args == ["--schema"] {
        println!(
            "{}",
            serde_json::to_string(&mtg_contracts::catalog_schema())?
        );
        return Ok(());
    }
    let mut archive = None;
    let mut catalog_mode = false;
    let mut compact = false;
    let mut names = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--archive" => {
                i += 1;
                archive = Some(PathBuf::from(
                    args.get(i).ok_or("--archive requires a path")?,
                ));
            }
            "--catalog" => catalog_mode = true,
            "--compact" => compact = true,
            flag if flag.starts_with("--") => {
                return Err(format!("unknown inspect flag {flag:?}").into());
            }
            name => names.push(name.to_owned()),
        }
        i += 1;
    }
    if catalog_mode && compact {
        return Err("cannot combine --catalog and --compact".into());
    }
    if names.is_empty() {
        return Err(
            "usage: mtg-catalog inspect [--archive ARCHIVE] [--catalog | --compact] NAME_OR_ID... | mtg-catalog inspect --schema"
                .into(),
        );
    }
    let archive = resolve_archive(archive)?;
    let records = mtg_compiler::coverage::inspect_records(&archive, &names)?;
    if records.is_empty() {
        return Err("no requested card names or Oracle IDs found in the archive".into());
    }
    let mut definitions = Vec::new();
    for record in records {
        if catalog_mode {
            if let CompileResult::Lowered { definition } = record.result {
                definitions.push(*definition);
            }
            continue;
        }
        if compact {
            match record.result {
                CompileResult::Lowered { definition } => {
                    println!("## {} [{}]", record.name, record.oracle_id);
                    let value = serde_json::to_value(&definition)?;
                    for key in [
                        "spell",
                        "triggered",
                        "activated",
                        "mana_abilities",
                        "statics",
                        "alternative_costs",
                        "additional_costs",
                        "keywords",
                    ] {
                        if let Some(section) = value.get(key)
                            && !section.is_null()
                            && section.as_array().is_none_or(|a| !a.is_empty())
                        {
                            println!("  {key}: {}", serde_json::to_string(section)?);
                        }
                    }
                }
                CompileResult::Unsupported { path, reason } => {
                    println!(
                        "## {} [{}] UNSUPPORTED: {path}: {reason}",
                        record.name, record.oracle_id
                    );
                }
                CompileResult::Invalid { path, reason } => {
                    println!(
                        "## {} [{}] INVALID: {path}: {reason}",
                        record.name, record.oracle_id
                    );
                }
            }
            continue;
        }
        let mut result = serde_json::to_value(record.result)?;
        if let Some(provenance) = result["definition"].get_mut("provenance") {
            *provenance = Value::Null;
        }
        println!(
            "{}",
            serde_json::to_string(&serde_json::json!({
                "name": record.name,
                "oracle_id": record.oracle_id,
                "oracle_text": record.oracle_text,
                "result": result,
            }))?
        );
    }
    if catalog_mode {
        definitions.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        let catalog = mtg_contracts::Catalog {
            schema_version: mtg_contracts::CURRENT_IR_VERSION,
            rules_edition: mtg_contracts::RULES_EDITION.into(),
            rules_sha256: mtg_contracts::RULES_SHA256.into(),
            definitions,
        };
        catalog.validate()?;
        println!("{}", serde_json::to_string(&catalog)?);
    }
    Ok(())
}

// ---------- `show` ----------

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShowMode {
    Both,
    Text,
    Ast,
    Printed,
    Raw,
}

fn format_source_text(source: &Value) -> String {
    let mut out = String::new();
    if let Some(faces) = source["card_faces"].as_array() {
        for (idx, face) in faces.iter().enumerate() {
            if idx > 0 {
                out.push_str("  //\n");
            }
            let name = face["name"].as_str().unwrap_or_default();
            let mana = face["mana_cost"].as_str().unwrap_or_default();
            let typ = face["type_line"].as_str().unwrap_or_default();
            let pt = match (face["power"].as_str(), face["toughness"].as_str()) {
                (Some(p), Some(t)) => format!(" ({p}/{t})"),
                _ => String::new(),
            };
            let _ = writeln!(out, "  {name} {mana} — {typ}{pt}");
            if let Some(text) = face["oracle_text"].as_str()
                && !text.is_empty()
            {
                for line in text.lines() {
                    let _ = writeln!(out, "    {line}");
                }
            }
        }
    } else {
        let mana = source["mana_cost"].as_str().unwrap_or_default();
        let typ = source["type_line"].as_str().unwrap_or_default();
        let pt = match (source["power"].as_str(), source["toughness"].as_str()) {
            (Some(p), Some(t)) => format!(" ({p}/{t})"),
            _ => String::new(),
        };
        let _ = writeln!(out, "  {mana} — {typ}{pt}");
        if let Some(text) = source["oracle_text"].as_str()
            && !text.is_empty()
        {
            for line in text.lines() {
                let _ = writeln!(out, "    {line}");
            }
        }
    }
    out
}

fn format_parsed_faces(record: &Value) -> String {
    let mut out = String::new();
    let Some(faces) = record["faces"].as_array() else {
        if let Some(reason) = record["reason"].as_str() {
            let _ = writeln!(out, "  (excluded: {reason})");
        }
        return out;
    };
    for (fi, face) in faces.iter().enumerate() {
        let status = face["status"].as_str().unwrap_or("unknown");
        if faces.len() > 1 {
            let fname = face["result"]["name"]
                .as_str()
                .or_else(|| face["name"].as_str())
                .unwrap_or("?");
            let _ = writeln!(out, "  [face {fi}: {fname} ({status})]");
        }
        if status != "attempted" {
            let _ = writeln!(out, "  ({status})");
            continue;
        }
        let Some(lines) = face["result"]["lines"].as_array() else {
            continue;
        };
        for (li, line) in lines.iter().enumerate() {
            let text = line["text"].as_str().unwrap_or_default();
            if line["ok"].as_bool() == Some(true) {
                let _ = writeln!(out, "  [{li}] {text}");
                if let Ok(compact) = serde_json::to_string(&line["ability"]) {
                    let _ = writeln!(out, "      {compact}");
                }
            } else {
                let err = line["error"].as_str().unwrap_or("unparsed");
                let construct = line["construct"].as_str().unwrap_or("?");
                let _ = writeln!(out, "  [{li} UNPARSED] {text}");
                let _ = writeln!(out, "      error: {err} ({construct})");
            }
        }
    }
    out
}

fn format_printed_blocks(record: &Value) -> String {
    let mut out = String::new();
    let Some(faces) = record["printed"]["faces"].as_array() else {
        return out;
    };
    for (fi, face) in faces.iter().enumerate() {
        let _ = writeln!(out, "  [printed face {fi}]");
        if let Some(blocks) = face["blocks"].as_array() {
            for (bi, block) in blocks.iter().enumerate() {
                let status = block["status"].as_str().unwrap_or("?");
                let ends: Vec<String> = block["facts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|f| f["fact"] == "punct" && f["role"] == "sentence-end")
                    .map(|f| format!("{}@{}", f["tok"].as_str().unwrap_or("."), f["at"]))
                    .collect();
                let nodes: Vec<String> = block["nodes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(12)
                    .map(|n| {
                        format!(
                            "{}:{}@{:?}",
                            n["basis"].as_str().unwrap_or("?"),
                            n["path"].as_str().unwrap_or(""),
                            n.get("span").unwrap_or(&Value::Null)
                        )
                    })
                    .collect();
                let _ = writeln!(
                    out,
                    "    block {bi} ({status}) ends=[{}] nodes=[{}]",
                    ends.join(", "),
                    nodes.join("; ")
                );
            }
        }
    }
    out
}

fn render_show_record(record: &Value, mode: ShowMode, cov: Option<&CoverageIndex>) -> String {
    if mode == ShowMode::Raw {
        return format!(
            "{}\n",
            serde_json::to_string_pretty(record).unwrap_or_default()
        );
    }
    let id = record["oracleIdentity"].as_str().unwrap_or_default();
    let source = &record["source"];
    let name = source["name"].as_str().unwrap_or_default();
    let status = record["status"].as_str().unwrap_or_default();
    let legal = source["legalities"]["commander"].as_str().unwrap_or("?");
    let mut out = String::new();
    let _ = writeln!(
        out,
        "## {name} [{id}] (parse: {status}, commander: {legal})"
    );
    if let Some(cov) = cov
        && let Some(row) = cov.rows.get(id)
    {
        let extra = cov
            .blockers
            .get(id)
            .map(|b| b.join(", "))
            .unwrap_or_default();
        if extra.is_empty() {
            let _ = writeln!(out, "  coverage: {} {}", row.status, row.reason);
        } else {
            let _ = writeln!(
                out,
                "  coverage: {} {} | blockers: {extra}",
                row.status, row.reason
            );
        }
    }
    match mode {
        ShowMode::Both => {
            out.push_str(&format_source_text(source));
            out.push_str(&format_parsed_faces(record));
        }
        ShowMode::Text => out.push_str(&format_source_text(source)),
        ShowMode::Ast => out.push_str(&format_parsed_faces(record)),
        ShowMode::Printed => {
            out.push_str(&format_source_text(source));
            out.push_str(&format_printed_blocks(record));
        }
        ShowMode::Raw => {}
    }
    out
}

pub(crate) fn cmd_show(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut archive = None;
    let mut coverage_dir = None;
    let mut mode = ShowMode::Both;
    let mut limit = DEFAULT_LIMIT;
    let mut selectors = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--archive" => {
                i += 1;
                archive = Some(PathBuf::from(
                    args.get(i).ok_or("--archive requires a path")?,
                ));
            }
            "--coverage" => {
                i += 1;
                coverage_dir = Some(PathBuf::from(
                    args.get(i).ok_or("--coverage requires a path")?,
                ));
            }
            "--text" => mode = ShowMode::Text,
            "--ast" => mode = ShowMode::Ast,
            "--printed" => mode = ShowMode::Printed,
            "--raw" => mode = ShowMode::Raw,
            "--all" => limit = usize::MAX,
            "--limit" => {
                i += 1;
                limit = parse_limit(args.get(i).ok_or("--limit requires a positive integer")?)?;
            }
            "--names-file" | "--oracle-ids" => {
                let flag = &args[i];
                i += 1;
                selectors.extend(read_selector_lines(Path::new(
                    args.get(i)
                        .ok_or_else(|| format!("{flag} requires a path"))?,
                ))?);
            }
            flag if flag.starts_with("--") => {
                return Err(format!("unknown show flag {flag:?}").into());
            }
            name => selectors.push(name.to_owned()),
        }
        i += 1;
    }
    if selectors.is_empty() {
        return Err(
            "usage: mtg-catalog show [--archive ARCHIVE] [--text | --ast | --printed | --raw] [--coverage DIR] [--limit N | --all] NAME_OR_ID..."
                .into(),
        );
    }
    let archive = resolve_archive(archive)?;
    let cov = coverage_dir.as_deref().map(load_coverage).transpose()?;
    let output = run_show(&archive, &selectors, mode, cov.as_ref(), limit)?;
    print!("{output}");
    Ok(())
}

fn run_show(
    archive: &Path,
    selectors: &[String],
    mode: ShowMode,
    cov: Option<&CoverageIndex>,
    limit: usize,
) -> Result<String, String> {
    let want: BTreeSet<&str> = selectors.iter().map(String::as_str).collect();
    let file = fs::File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut line = String::new();
    let mut matched = Vec::new();
    let mut found_selectors = BTreeSet::new();

    // Skip archive header if present.
    if reader
        .read_line(&mut line)
        .map_err(|e| format!("{}: {e}", archive.display()))?
        == 0
    {
        return Err(format!("{}: empty archive", archive.display()));
    }
    let first_is_card =
        line.contains("\"recordType\":\"card\"") || line.contains("\"recordType\": \"card\"");
    let mut process = |raw: &str| -> Result<(), String> {
        let id = json_string_after(raw, "\"oracleIdentity\":");
        let name = raw
            .find("\"source\":")
            .and_then(|pos| json_string_after(&raw[pos..], "\"name\":"));
        let candidate = match (&id, &name) {
            (Some(id), Some(name)) => {
                want.contains(id.as_ref())
                    || want.contains(name.as_ref())
                    || (name.contains(" // ") && name.split(" // ").any(|part| want.contains(part)))
            }
            _ => true,
        };
        if !candidate {
            return Ok(());
        }
        let value: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        if value["recordType"].as_str() != Some("card") {
            return Ok(());
        }
        let rid = value["oracleIdentity"].as_str().unwrap_or_default();
        let rname = value["source"]["name"].as_str().unwrap_or_default();
        let face_hit = (value["status"].as_str() != Some("excluded"))
            .then(|| {
                value["source"]["card_faces"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|f| f["name"].as_str())
                    .find(|fnm| want.contains(*fnm))
            })
            .flatten();
        if want.contains(rid) {
            found_selectors.insert(rid.to_owned());
        }
        if want.contains(rname) {
            found_selectors.insert(rname.to_owned());
        }
        if let Some(fnm) = face_hit {
            found_selectors.insert(fnm.to_owned());
        }
        if want.contains(rid) || want.contains(rname) || face_hit.is_some() {
            matched.push(value);
        }
        Ok(())
    };
    if first_is_card {
        process(line.trim_end_matches(['\r', '\n']))?;
    }
    loop {
        line.clear();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| format!("{}: {e}", archive.display()))?;
        if read == 0 {
            break;
        }
        process(line.trim_end_matches(['\r', '\n']))?;
    }

    matched.sort_by(|a, b| {
        a["source"]["name"]
            .as_str()
            .cmp(&b["source"]["name"].as_str())
            .then_with(|| {
                a["oracleIdentity"]
                    .as_str()
                    .cmp(&b["oracleIdentity"].as_str())
            })
    });

    let missing: Vec<&str> = selectors
        .iter()
        .map(String::as_str)
        .filter(|s| !found_selectors.contains(*s))
        .collect();
    let mut out = String::new();
    if mode != ShowMode::Raw {
        let _ = write!(out, "shown: {} matched", matched.len());
        if !missing.is_empty() {
            let _ = write!(out, " ({} missing)", missing.len());
        }
        out.push('\n');
        if !missing.is_empty() {
            let sample: Vec<&str> = missing.iter().copied().take(limit).collect();
            let _ = writeln!(out, "missing: {}", sample.join(", "));
        }
    }
    for value in matched.iter().take(limit) {
        out.push_str(&render_show_record(value, mode, cov));
    }
    if matched.len() > limit {
        let _ = writeln!(
            out,
            "... ({} more matched; pass --limit N or --all)",
            matched.len() - limit
        );
    }
    Ok(out)
}

// ---------- `find` ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FindRow<'a> {
    #[serde(default)]
    record_type: &'a str,
    #[serde(default)]
    oracle_identity: &'a str,
    #[serde(default)]
    status: &'a str,
    source: FindSource,
    #[serde(default)]
    faces: Option<Box<RawValue>>,
}

#[derive(Deserialize)]
struct FindSource {
    #[serde(default)]
    name: String,
    #[serde(default)]
    type_line: String,
    #[serde(default)]
    oracle_text: String,
    #[serde(default)]
    legalities: FindLegalities,
    #[serde(default)]
    card_faces: Option<Vec<FindFace>>,
}

#[derive(Default, Deserialize)]
struct FindLegalities {
    #[serde(default)]
    commander: String,
}

#[derive(Deserialize)]
struct FindFace {
    #[serde(default)]
    name: String,
    #[serde(default)]
    type_line: String,
    #[serde(default)]
    oracle_text: String,
}

struct FindOptions {
    archive: PathBuf,
    text: Option<Regex>,
    ast: Option<Regex>,
    coverage: Option<CoverageIndex>,
    reason: Option<Regex>,
    refused_only: bool,
    compiled_only: bool,
    unparsed_only: bool,
    all_legalities: bool,
    show_text: bool,
    oracle_ids_only: bool,
    limit: usize,
}

struct FindHit {
    oracle_id: String,
    name: String,
    text: String,
    cov_status: Option<String>,
    cov_reason: Option<String>,
    blockers: Vec<String>,
}

fn compile_case_insensitive(pattern: &str) -> Result<Regex, String> {
    Regex::new(&format!("(?i){pattern}")).map_err(|e| format!("invalid regex {pattern:?}: {e}"))
}

fn card_searchable_text(source: &FindSource) -> String {
    if let Some(faces) = &source.card_faces {
        let mut parts = Vec::with_capacity(faces.len());
        for f in faces {
            parts.push(format!("{} — {}\n{}", f.name, f.type_line, f.oracle_text));
        }
        parts.join("\n//\n")
    } else {
        format!(
            "{} — {}\n{}",
            source.name, source.type_line, source.oracle_text
        )
    }
}

fn run_find(opts: &FindOptions) -> Result<String, String> {
    // Precompute allowed Oracle IDs from coverage flags if provided, skipping
    // JSON parsing on non-matching archive rows.
    let allowed_ids: Option<BTreeSet<String>> = opts.coverage.as_ref().map(|cov| {
        cov.rows
            .iter()
            .filter(|(id, row)| {
                let is_ok = row.status == "lowered_validated";
                if opts.refused_only && is_ok {
                    return false;
                }
                if opts.compiled_only && !is_ok {
                    return false;
                }
                if let Some(re) = &opts.reason {
                    let hit_reason = re.is_match(&row.reason);
                    let hit_blocker = cov
                        .blockers
                        .get(*id)
                        .is_some_and(|codes| codes.iter().any(|c| re.is_match(c)));
                    if !hit_reason && !hit_blocker {
                        return false;
                    }
                }
                true
            })
            .map(|(id, _)| id.clone())
            .collect()
    });

    let file =
        fs::File::open(&opts.archive).map_err(|e| format!("{}: {e}", opts.archive.display()))?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut line = String::new();
    let mut total_all = 0usize;
    let mut legal_count = 0usize;
    let mut hits: Vec<FindHit> = Vec::new();

    if reader
        .read_line(&mut line)
        .map_err(|e| format!("{}: {e}", opts.archive.display()))?
        == 0
    {
        return Err(format!("{}: empty archive", opts.archive.display()));
    }
    let first_is_card =
        line.contains("\"recordType\":\"card\"") || line.contains("\"recordType\": \"card\"");

    let mut visit = |raw: &str| -> Result<(), String> {
        if let Some(allowed) = &allowed_ids {
            if let Some(id) = json_string_after(raw, "\"oracleIdentity\":")
                && !allowed.contains(id.as_ref())
            {
                return Ok(());
            }
        }
        if opts.unparsed_only && !raw.contains("\"status\":\"unsupported\"") {
            return Ok(());
        }
        if let Some(ast_re) = &opts.ast
            && !ast_re.is_match(raw)
        {
            return Ok(());
        }
        let row: FindRow<'_> = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        if row.record_type != "card" {
            return Ok(());
        }
        if let Some(allowed) = &allowed_ids
            && !allowed.contains(row.oracle_identity)
        {
            return Ok(());
        }
        if opts.unparsed_only && row.status != "unsupported" {
            return Ok(());
        }
        if let Some(ast_re) = &opts.ast {
            let faces_raw = row.faces.as_deref().map(RawValue::get).unwrap_or("");
            if !ast_re.is_match(faces_raw) {
                return Ok(());
            }
        }
        let full_text = card_searchable_text(&row.source);
        if let Some(text_re) = &opts.text
            && !text_re.is_match(&full_text)
        {
            return Ok(());
        }
        let is_legal = row.source.legalities.commander == "legal";
        total_all += 1;
        if is_legal {
            legal_count += 1;
        }
        if !opts.all_legalities && !is_legal {
            return Ok(());
        }
        let (cov_status, cov_reason, blockers) = if let Some(cov) = &opts.coverage {
            let crow = cov.rows.get(row.oracle_identity);
            (
                crow.map(|r| r.status.clone()),
                crow.map(|r| r.reason.clone()),
                cov.blockers
                    .get(row.oracle_identity)
                    .cloned()
                    .unwrap_or_default(),
            )
        } else {
            (None, None, vec![])
        };
        hits.push(FindHit {
            oracle_id: row.oracle_identity.to_owned(),
            name: row.source.name,
            text: full_text,
            cov_status,
            cov_reason,
            blockers,
        });
        Ok(())
    };

    if first_is_card {
        visit(line.trim_end_matches(['\r', '\n']))?;
    }
    loop {
        line.clear();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| format!("{}: {e}", opts.archive.display()))?;
        if read == 0 {
            break;
        }
        visit(line.trim_end_matches(['\r', '\n']))?;
    }

    hits.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.oracle_id.cmp(&b.oracle_id))
    });

    let mut out = String::new();
    if opts.oracle_ids_only {
        for hit in hits.iter().take(opts.limit) {
            let _ = writeln!(out, "{}", hit.oracle_id);
        }
        return Ok(out);
    }

    if opts.all_legalities {
        let _ = writeln!(out, "matches: {total_all} ({legal_count} commander-legal)");
    } else {
        let _ = writeln!(
            out,
            "matches: {legal_count} commander-legal ({total_all} total)"
        );
    }
    for hit in hits.iter().take(opts.limit) {
        let _ = write!(out, "  {} [{}]", hit.name, hit.oracle_id);
        if let Some(status) = &hit.cov_status {
            let reason = hit.cov_reason.as_deref().unwrap_or("");
            if reason.is_empty() {
                let _ = write!(out, " | {status}");
            } else {
                let _ = write!(out, " | {status}: {reason}");
            }
            let extra: Vec<&str> = hit
                .blockers
                .iter()
                .map(String::as_str)
                .filter(|c| *c != reason)
                .collect();
            if !extra.is_empty() {
                let _ = write!(out, " | {}", extra.join(", "));
            }
        }
        out.push('\n');
        if opts.show_text {
            for l in hit.text.lines() {
                let _ = writeln!(out, "    {l}");
            }
        }
    }
    if hits.len() > opts.limit {
        let _ = writeln!(
            out,
            "... ({} more; pass --limit N or --all)",
            hits.len() - opts.limit
        );
    }
    Ok(out)
}

pub(crate) fn cmd_find(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut archive = None;
    let mut text = None;
    let mut ast = None;
    let mut coverage_dir = None;
    let mut reason = None;
    let mut refused_only = false;
    let mut compiled_only = false;
    let mut unparsed_only = false;
    let mut all_legalities = false;
    let mut show_text = false;
    let mut oracle_ids_only = false;
    let mut limit = DEFAULT_LIMIT;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--archive" => {
                i += 1;
                archive = Some(PathBuf::from(
                    args.get(i).ok_or("--archive requires a path")?,
                ));
            }
            "--text" => {
                i += 1;
                text = Some(compile_case_insensitive(
                    args.get(i).ok_or("--text requires a regex")?,
                )?);
            }
            "--ast" => {
                i += 1;
                let pat = args.get(i).ok_or("--ast requires a regex")?;
                ast = Some(Regex::new(pat).map_err(|e| format!("invalid regex {pat:?}: {e}"))?);
            }
            "--coverage" => {
                i += 1;
                coverage_dir = Some(PathBuf::from(
                    args.get(i).ok_or("--coverage requires a path")?,
                ));
            }
            "--reason" => {
                i += 1;
                reason = Some(compile_case_insensitive(
                    args.get(i).ok_or("--reason requires a regex")?,
                )?);
            }
            "--refused" => refused_only = true,
            "--compiled" => compiled_only = true,
            "--unparsed" => unparsed_only = true,
            "--all-legalities" => all_legalities = true,
            "--show-text" => show_text = true,
            "--oracle-ids-only" => oracle_ids_only = true,
            "--all" => limit = usize::MAX,
            "--limit" => {
                i += 1;
                limit = parse_limit(args.get(i).ok_or("--limit requires a positive integer")?)?;
            }
            other => return Err(format!("unknown find argument {other:?}").into()),
        }
        i += 1;
    }
    if refused_only && compiled_only {
        return Err("cannot combine --refused and --compiled".into());
    }
    if (refused_only || compiled_only || reason.is_some()) && coverage_dir.is_none() {
        return Err("--refused, --compiled, and --reason require --coverage DIR".into());
    }
    if text.is_none()
        && ast.is_none()
        && reason.is_none()
        && !refused_only
        && !compiled_only
        && !unparsed_only
    {
        return Err(
            "usage: mtg-catalog find [--archive ARCHIVE] [--text RE] [--ast RE] [--coverage DIR] [--reason RE] [--refused | --compiled] [--unparsed] [--all-legalities] [--show-text] [--oracle-ids-only] [--limit N | --all]"
                .into(),
        );
    }
    let opts = FindOptions {
        archive: resolve_archive(archive)?,
        text,
        ast,
        coverage: coverage_dir.as_deref().map(load_coverage).transpose()?,
        reason,
        refused_only,
        compiled_only,
        unparsed_only,
        all_legalities,
        show_text,
        oracle_ids_only,
        limit,
    };
    print!("{}", run_find(&opts)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mtg_compiler::coverage::{Blocker, BlockerKind};

    fn sample_archive(dir: &Path) -> PathBuf {
        let path = dir.join("mini-archive.jsonl");
        let mut lines = vec![r#"{"recordType":"manifest","schemaVersion":5}"#.to_owned()];
        for i in 0..12 {
            let legality = if i < 11 { "legal" } else { "not_legal" };
            let effect = if i % 2 == 0 { "modal" } else { "draw" };
            let text = if i % 2 == 0 {
                "Choose one — Draw a card."
            } else {
                "Draw two cards."
            };
            lines.push(format!(
                r#"{{"recordType":"card","sourceIndex":{i},"oracleIdentity":"id-{i:02}","status":"parsed","source":{{"name":"Card {i:02}","mana_cost":"{{1}}","type_line":"Sorcery","oracle_text":"{text}","legalities":{{"commander":"{legality}"}}}},"faces":[{{"sourceFaceIndex":0,"status":"attempted","result":{{"name":"Card {i:02}","ok":true,"lines":[{{"text":"{text}","ok":true,"ability":{{"kind":"spell","effects":[{{"effect":"{effect}"}}]}}}}],"abilities":[]}}}}]}}"#
            ));
        }
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }

    #[test]
    fn show_find_and_try_bound_output_and_filter_text_and_ast() {
        let dir = std::env::temp_dir().join(format!("mtg-catalog-query-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let archive = sample_archive(&dir);

        // `show` prints printed text and parsed form and reports missing selectors.
        let shown = run_show(
            &archive,
            &["Card 00".into(), "No Such Card".into()],
            ShowMode::Both,
            None,
            DEFAULT_LIMIT,
        )
        .unwrap();
        assert!(shown.contains("shown: 1 matched (1 missing)"));
        assert!(shown.contains("## Card 00 [id-00]"));
        assert!(shown.contains("Choose one — Draw a card."));
        assert!(shown.contains(r#""effect":"modal""#));

        // `find` bounds to 10 names by default and supports `--text` and `--ast`.
        let all_draw = run_find(&FindOptions {
            archive: archive.clone(),
            text: Some(compile_case_insensitive("draw").unwrap()),
            ast: None,
            coverage: None,
            reason: None,
            refused_only: false,
            compiled_only: false,
            unparsed_only: false,
            all_legalities: false,
            show_text: false,
            oracle_ids_only: false,
            limit: DEFAULT_LIMIT,
        })
        .unwrap();
        assert!(all_draw.starts_with("matches: 11 commander-legal (12 total)\n"));
        assert!(all_draw.contains("Card 09 [id-09]"));
        assert!(!all_draw.contains("Card 10 [id-10]"));
        assert!(all_draw.contains("... (1 more; pass --limit N or --all)"));

        let modal_ast = run_find(&FindOptions {
            archive: archive.clone(),
            text: None,
            ast: Some(Regex::new(r#""effect":"modal""#).unwrap()),
            coverage: None,
            reason: None,
            refused_only: false,
            compiled_only: false,
            unparsed_only: false,
            all_legalities: false,
            show_text: false,
            oracle_ids_only: false,
            limit: DEFAULT_LIMIT,
        })
        .unwrap();
        assert!(modal_ast.starts_with("matches: 6 commander-legal (6 total)\n"));
        assert!(modal_ast.contains("Card 00 [id-00]"));
        assert!(!modal_ast.contains("Card 01 [id-01]"));

        // `try` rendering shows refusal reasons, blockers, missing cards, and bounds output.
        let mut records = Vec::new();
        for i in 0..12 {
            records.push(TriedRecord {
                oracle_id: format!("id-{i:02}"),
                name: format!("Refused {i:02}"),
                commander_legal: true,
                oracle_text: None,
                status: "unsupported".into(),
                reason: "verb:test".into(),
                blockers: vec![Blocker {
                    kind: BlockerKind::Block,
                    face: Some(0),
                    block: Some(0),
                    code: "extra:blocker".into(),
                    depth: 0,
                    after_removing: String::new(),
                    primary: false,
                }],
                result: CompileResult::Unsupported {
                    path: "abilities[0]".into(),
                    reason: "verb:test".into(),
                },
            });
        }
        let rendered = render_try(&records, &["Ghost".into()], DEFAULT_LIMIT);
        assert!(rendered.starts_with("tried: 12 (0 ok, 12 refused, 1 missing)\n"));
        assert!(rendered.contains("blockers: extra:blocker"));
        assert!(rendered.contains("... (2 more refused; pass --limit N or --all)"));
        assert!(rendered.contains("top refusal reasons:"));

        fs::remove_dir_all(&dir).unwrap();
    }
}
