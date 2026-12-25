//! Single-card and batch compiler commands: `try` and `inspect`.
use crate::default_archive;
use mtg_compiler::{CompileResult, coverage::TriedRecord};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

const DEFAULT_LIMIT: usize = 10;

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

// ---------- `try` ----------

pub(crate) fn render_try(records: &[TriedRecord], missing: &[String], limit: usize) -> String {
    let mut name_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut ok: Vec<&TriedRecord> = Vec::new();
    let mut refused: Vec<&TriedRecord> = Vec::new();
    for r in records {
        *name_counts.entry(r.name.as_str()).or_default() += 1;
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
    let label = |r: &TriedRecord| -> String {
        if name_counts.get(r.name.as_str()).copied().unwrap_or(0) > 1 {
            format!("{} [{}]", r.name, r.oracle_id)
        } else {
            r.name.clone()
        }
    };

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
                label(r),
                r.status,
                r.reason
            );
        } else {
            let _ = writeln!(
                out,
                "FAIL  {} | {} | {}{detail} | blockers: {}",
                label(r),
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
            let _ = writeln!(out, "OK    {}", label(r));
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
    let mut all_legalities = false;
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
            "--all-legalities" => all_legalities = true,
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
            "usage: mtg-catalog try [--archive ARCHIVE] [--names-file FILE] [--oracle-ids FILE] [--blockers] [--all-legalities] [--limit N | --all] [NAME_OR_ID...]"
                .into(),
        );
    }
    let archive = resolve_archive(archive)?;
    let (records, missing) =
        mtg_compiler::coverage::try_records(&archive, &selectors, with_blockers, all_legalities)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use mtg_compiler::coverage::{Blocker, BlockerKind};

    #[test]
    fn try_bounds_output_and_disambiguates_duplicate_names() {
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
        assert!(rendered.contains("FAIL  Refused 00 | unsupported | verb:test"));
        assert!(rendered.contains("blockers: extra:blocker"));
        assert!(rendered.contains("... (2 more refused; pass --limit N or --all)"));
        assert!(rendered.contains("top refusal reasons:"));

        // When one name matches multiple records, each line shows its Oracle ID.
        let dupes = vec![
            TriedRecord {
                oracle_id: "card-id".into(),
                name: "Storm Crow".into(),
                commander_legal: true,
                oracle_text: None,
                status: "lowered_validated".into(),
                reason: String::new(),
                blockers: vec![],
                result: CompileResult::Unsupported {
                    path: String::new(),
                    reason: String::new(),
                },
            },
            TriedRecord {
                oracle_id: "token-id".into(),
                name: "Storm Crow".into(),
                commander_legal: false,
                oracle_text: None,
                status: "unparsed".into(),
                reason: "archive_excluded:layout:token".into(),
                blockers: vec![],
                result: CompileResult::Unsupported {
                    path: "exclusion".into(),
                    reason: "archive_excluded:layout:token".into(),
                },
            },
        ];
        let disambiguated = render_try(&dupes, &[], DEFAULT_LIMIT);
        assert!(disambiguated.contains("OK    Storm Crow [card-id]\n"));
        assert!(
            disambiguated.contains(
                "FAIL  Storm Crow [token-id] | unparsed | archive_excluded:layout:token\n"
            )
        );
    }
}
