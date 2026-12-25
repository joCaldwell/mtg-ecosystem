//! Reproducible whole-archive intake measurement; no header substitution.
use crate::{
    CompileResult,
    bulk::OutcomePhase,
    compile_result, compose,
    ingest::{CurrentEvidence, Line, VerifiedRow, archive_threads, fold_rows},
};
use mtg_contracts::bulk_catalog::BulkStatus;
use mtg_contracts::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CoverageError {
    Io { reason: String },
    UnknownArchive { reason: String },
    ArchiveHashMismatch,
    InvalidRecord { line: usize, reason: String },
}
impl std::fmt::Display for CoverageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            serde_json::to_string(self).map_err(|_| std::fmt::Error)?
        )
    }
}
impl std::error::Error for CoverageError {}
fn io(e: std::io::Error) -> CoverageError {
    CoverageError::Io {
        reason: e.to_string(),
    }
}

fn pinned_archive(bytes: &[u8]) -> Result<(&str, &'static AcceptedArchive, String), CoverageError> {
    let text = std::str::from_utf8(bytes).map_err(|e| CoverageError::InvalidRecord {
        line: 1,
        reason: e.to_string(),
    })?;
    let header = text
        .lines()
        .next()
        .ok_or_else(|| CoverageError::UnknownArchive {
            reason: "empty archive".into(),
        })?;
    let accepted = crate::ingest::current_manifest(header)
        .map_err(|reason| CoverageError::UnknownArchive { reason })?;
    let hash = sha256(bytes);
    if accepted.file_sha256 != hash {
        return Err(CoverageError::ArchiveHashMismatch);
    }
    Ok((text, accepted, hash))
}

fn verified_rows(
    archive: &AcceptedArchive,
    text: &str,
    mut visit: impl FnMut(usize, &VerifiedRow) -> Result<(), CoverageError>,
) -> Result<(), CoverageError> {
    let mut lines = text.split_inclusive('\n');
    let invalid = |line, reason| CoverageError::InvalidRecord { line, reason };
    let mut evidence = CurrentEvidence::new(archive, lines.next().map_or(0, str::len))
        .map_err(|reason| invalid(1, reason))?;
    for (index, line) in lines.enumerate() {
        let number = index + 2;
        let raw = line
            .strip_suffix('\n')
            .ok_or_else(|| invalid(number, "schema-5 row is missing LF".into()))?;
        let verified = evidence
            .record(raw, line.len(), number)
            .map_err(|reason| invalid(number, reason))?;
        visit(number, &verified)?;
    }
    evidence.finish().map_err(|reason| invalid(1, reason))
}

pub struct InspectedRecord {
    pub oracle_id: String,
    pub name: String,
    pub oracle_text: Option<String>,
    pub result: CompileResult,
}

pub struct TriedRecord {
    pub oracle_id: String,
    pub name: String,
    pub commander_legal: bool,
    pub oracle_text: Option<String>,
    pub status: String,
    pub reason: String,
    pub blockers: Vec<Blocker>,
    pub result: CompileResult,
}

/// Extract a JSON string literal immediately following `key` (e.g. `"\"name\":"`).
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

fn source_oracle_text(source: &Value) -> Option<String> {
    if let Some(text) = source["oracle_text"].as_str() {
        return Some(text.to_owned());
    }
    let faces = source["card_faces"].as_array()?;
    let joined: Vec<&str> = faces
        .iter()
        .filter_map(|face| face["oracle_text"].as_str())
        .collect();
    (!joined.is_empty()).then(|| joined.join("\n//\n"))
}

/// Stream the registered archive, verify its SHA-256 against the pinned header,
/// and verify + lower only rows whose exact card name or Oracle ID is in `selectors`.
/// Unless `all_legalities` is true, non-Commander-legal rows (including excluded tokens)
/// are skipped to match `coverage` counts. Returns `(matched_records, missing_selectors)`.
pub fn try_records(
    archive: &Path,
    selectors: &[String],
    with_blockers: bool,
    all_legalities: bool,
) -> Result<(Vec<TriedRecord>, Vec<String>), CoverageError> {
    use std::io::{BufRead, BufReader};
    let file = fs::File::open(archive).map_err(io)?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut sink = Sha256Sink::new();
    let mut line_buf = String::new();
    let header_len = reader.read_line(&mut line_buf).map_err(io)?;
    if header_len == 0 {
        return Err(CoverageError::UnknownArchive {
            reason: "empty archive".into(),
        });
    }
    sink.update(line_buf.as_bytes());
    let header = line_buf.trim_end_matches(['\r', '\n']);
    let accepted = crate::ingest::current_manifest(header)
        .map_err(|reason| CoverageError::UnknownArchive { reason })?;

    let want: BTreeSet<&str> = selectors.iter().map(String::as_str).collect();
    let mut candidates: Vec<(usize, String, usize)> = Vec::new();
    let mut number = 1usize;
    loop {
        line_buf.clear();
        let read = reader.read_line(&mut line_buf).map_err(io)?;
        if read == 0 {
            break;
        }
        number += 1;
        sink.update(line_buf.as_bytes());
        let raw = line_buf
            .strip_suffix('\n')
            .ok_or_else(|| CoverageError::InvalidRecord {
                line: number,
                reason: "schema-5 row is missing LF".into(),
            })?;
        let id = json_string_after(raw, "\"oracleIdentity\":");
        let name = raw
            .find("\"source\":")
            .and_then(|pos| json_string_after(&raw[pos..], "\"name\":"));
        let maybe_match = match (&id, &name) {
            (Some(id), Some(name)) => want.contains(id.as_ref()) || want.contains(name.as_ref()),
            (Some(id), None) => want.contains(id.as_ref()) || raw.contains("\"name\":"),
            _ => true,
        };
        if maybe_match {
            candidates.push((number, raw.to_owned(), read));
        }
    }
    if sink.finalize_hex() != accepted.file_sha256 {
        return Err(CoverageError::ArchiveHashMismatch);
    }

    let mut matched_selectors = BTreeSet::new();
    let mut records = Vec::with_capacity(candidates.len());
    for (line_number, raw, line_bytes) in candidates {
        let row = CurrentEvidence::verify_one(accepted, &raw, line_bytes, line_number).map_err(
            |reason| CoverageError::InvalidRecord {
                line: line_number,
                reason,
            },
        )?;
        let id = row.origin.oracle_identity.as_str();
        let name = row.source["name"].as_str().unwrap_or_default();
        let id_hit = want.contains(id);
        let name_hit = want.contains(name);
        if !id_hit && !name_hit {
            continue;
        }
        let commander_legal = row.source["legalities"]["commander"].as_str() == Some("legal");
        if !all_legalities && !commander_legal {
            continue;
        }
        if id_hit {
            matched_selectors.insert(id.to_owned());
        }
        if name_hit {
            matched_selectors.insert(name.to_owned());
        }
        let oracle_text = source_oracle_text(&row.source);
        let (status, reason, result, blockers) = if let Some(excluded) = exclusion(&row) {
            (
                BulkStatus::Unparsed.as_str().to_owned(),
                excluded.clone(),
                CompileResult::Unsupported {
                    path: "exclusion".into(),
                    reason: excluded,
                },
                vec![],
            )
        } else {
            let compiled = compile_result(compose::lower(accepted, &row));
            match &compiled {
                CompileResult::Lowered { .. } => (
                    BulkStatus::LoweredValidated.as_str().to_owned(),
                    String::new(),
                    compiled,
                    vec![],
                ),
                CompileResult::Unsupported { path, .. } if path == "status" => {
                    let blockers = if with_blockers {
                        unparsed_blockers(&row)
                    } else {
                        vec![]
                    };
                    (
                        BulkStatus::Unparsed.as_str().to_owned(),
                        "status:unparsed".into(),
                        compiled,
                        blockers,
                    )
                }
                CompileResult::Unsupported { path, reason } => {
                    let code = reason_code(path, reason, None);
                    let blockers = if with_blockers {
                        blocker_probe::blockers(accepted, &row, &code)
                    } else {
                        vec![]
                    };
                    (
                        BulkStatus::Unsupported.as_str().to_owned(),
                        code,
                        compiled,
                        blockers,
                    )
                }
                CompileResult::Invalid { path, reason } => (
                    BulkStatus::Invalid.as_str().to_owned(),
                    reason_code(path, reason, None),
                    compiled,
                    vec![],
                ),
            }
        };
        records.push(TriedRecord {
            oracle_id: id.to_owned(),
            name: name.to_owned(),
            commander_legal,
            oracle_text,
            status,
            reason,
            blockers,
            result,
        });
    }

    let mut missing = Vec::new();
    let mut seen_missing = BTreeSet::new();
    for sel in selectors {
        if !matched_selectors.contains(sel) && seen_missing.insert(sel.as_str()) {
            missing.push(sel.clone());
        }
    }
    Ok((records, missing))
}

/// Verify the registered current archive and lower only the named cards or Oracle IDs.
pub fn inspect_records(
    archive: &Path,
    names: &[String],
) -> Result<Vec<InspectedRecord>, CoverageError> {
    let (records, _) = try_records(archive, names, false, true)?;
    Ok(records
        .into_iter()
        .map(|r| InspectedRecord {
            oracle_id: r.oracle_id,
            name: r.name,
            oracle_text: r.oracle_text,
            result: r.result,
        })
        .collect())
}

#[derive(Debug, Serialize)]
pub struct ReasonCount {
    pub status: String,
    pub reason: String,
    pub count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct CoverageSummary {
    pub report_version: u32,
    pub archive_sha256: String,
    pub archive_manifest_sha256: String,
    pub parser_revision: String,
    pub ir_version: u32,
    pub total: usize,
    pub commander_legal: usize,
    pub lowered_validated: usize,
    pub lowered_validated_percent: f64,
    pub statuses: BTreeMap<String, usize>,
    pub reasons: Vec<ReasonCount>,
    /// Present only for a selected-row run. Counts and records then cover the
    /// matched rows only; whole-archive runs omit the field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<CoverageSelection>,
}
/// Identity of an Oracle-ID selection. `oracle_ids_sha256` hashes the sorted,
/// distinct IDs, each followed by `\n`.
#[derive(Debug, Serialize)]
pub struct CoverageSelection {
    pub oracle_ids_sha256: String,
    pub requested: usize,
    pub matched: usize,
    pub missing: Vec<String>,
}
impl CoverageSelection {
    pub fn ids_sha256(ids: &BTreeSet<String>) -> String {
        sha256(
            ids.iter()
                .fold(String::new(), |out, id| out + id + "\n")
                .as_bytes(),
        )
    }
}
/// Machine codes omit printed block indices, serde line/column numbers and
/// expected-variant lists. Unknown discriminants retain their AST tag; other
/// boundaries retain their compiler field path and a punctuation-free detail.
pub(crate) fn reason_code(path: &str, reason: &str, abilities: Option<&Value>) -> String {
    let reason = reason.split(" at line ").next().unwrap_or(reason);
    let reason = reason.split(" at source block ").next().unwrap_or(reason);
    for prefix in ["unknown variant `", "unknown field `"] {
        if let Some(rest) = reason.strip_prefix(prefix)
            && let Some((value, _)) = rest.split_once('`')
        {
            // `abilities` here is the failed typed node, not a whole-card
            // search domain. Buffered enum locations are recovered by diagnostics.
            let tag = abilities.and_then(Value::as_object).and_then(|o| {
                [
                    "kind",
                    "trigger",
                    "effect",
                    "keyword",
                    "amount",
                    "ref",
                    "cost",
                    "player",
                    "modifier",
                    "static",
                    "event",
                    "replacement",
                    "mana",
                    "shield",
                    "prevent",
                    "to",
                    "cls",
                ]
                .into_iter()
                .find(|key| o.get(*key).and_then(Value::as_str) == Some(value))
            });
            return tag
                .map(|key| format!("{key}:{value}"))
                .unwrap_or_else(|| format!("{}.{value}", stable_path(path)));
        }
    }
    if [
        "evidence:",
        "operand:",
        "verb:",
        "cell:",
        "subtype:",
        "multi_face_layout:",
        "keyword:",
        "kind:",
        "trigger:",
        "effect:",
        "ref:",
        "amount:",
        "static:",
        "cost:",
        "player:",
        "modifier:",
        "event:",
        "replacement:",
        "mana:",
        "shield:",
        "prevent:",
        "to:",
        "cls:",
        "abilities[",
        "abilities.",
    ]
    .iter()
    .any(|prefix| reason.starts_with(prefix))
    {
        return reason.into();
    }
    let slug = reason
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
        .to_lowercase();
    let path = stable_path(path);
    format!("{path}:{slug}")
}
pub(crate) fn stable_path(path: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in path.chars() {
        if c == '[' {
            inside = true;
            out.push_str("[*]");
        } else if c == ']' {
            inside = false;
        } else if !inside {
            out.push(c);
        }
    }
    out
}
fn escape_tsv(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

/// The archive scope exclusion of a verified row, as a reason code.
fn exclusion(row: &VerifiedRow) -> Option<String> {
    row.exclusion
        .as_ref()
        .map(|reason| format!("archive_excluded:{reason}"))
}

pub(crate) enum RecordAssessment {
    Definition(Definition),
    Gap {
        status: BulkStatus,
        reason: String,
        phase: OutcomePhase,
        /// JSON pointer into the archive record (read phase) or the
        /// compiler's field path (lower phase), when one is known.
        location: Option<String>,
    },
}

pub(crate) fn assess_record(accepted: &AcceptedArchive, row: &VerifiedRow) -> RecordAssessment {
    let gap = |status, reason, phase, location| RecordAssessment::Gap {
        status,
        reason,
        phase,
        location,
    };
    if let Some(reason) = exclusion(row) {
        return gap(BulkStatus::Unparsed, reason, OutcomePhase::Scope, None);
    }
    // A verified aggregate is always an array, so a card-wide reason code
    // carries no node tag; block blockers read their own printed block.
    match compile_result(compose::lower(accepted, row)) {
        // Lowering validates the definition before returning it. A catalog
        // with this one definition and the current pins adds no checks.
        CompileResult::Lowered { definition } => RecordAssessment::Definition(*definition),
        CompileResult::Unsupported { path, reason: _ } if path == "status" => gap(
            BulkStatus::Unparsed,
            "status:unparsed".into(),
            OutcomePhase::Read,
            row.failed_face_location(),
        ),
        CompileResult::Unsupported { path, reason } => gap(
            BulkStatus::Unsupported,
            reason_code(&path, &reason, None),
            OutcomePhase::Lower,
            Some(path),
        ),
        CompileResult::Invalid { path, reason } => gap(
            BulkStatus::Invalid,
            reason_code(&path, &reason, None),
            OutcomePhase::Lower,
            Some(path),
        ),
    }
}

/// Where a blocker stops a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockerKind {
    /// A card-wide reference-graph check `lower` enforces before any block.
    Binding,
    /// A failure of one printed block.
    Block,
    /// An integrity check before the blocks or a card-wide step after them.
    Card,
}

impl BlockerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Binding => "binding",
            Self::Block => "block",
            Self::Card => "card",
        }
    }
}

/// One machine-coded blocker of one record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Blocker {
    pub kind: BlockerKind,
    /// The face and its block, for a block blocker.
    pub face: Option<usize>,
    pub block: Option<usize>,
    pub code: String,
    /// How many sentences or modes the probe removed to expose it.
    pub depth: usize,
    /// The removed JSON pointers, comma-separated.
    pub after_removing: String,
    /// The failure `lower` reports (the coverage `reason`).
    pub primary: bool,
}

/// One record the compositional pipeline does not lower.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompositionGap {
    pub oracle_id: String,
    pub name: String,
    pub commander_legal: bool,
    /// Every blocker, binding checks first, then blocks in printed order.
    pub blockers: Vec<Blocker>,
}

/// Diagnostic only: for every record the compositional pipeline does not
/// lower, every blocker the probe finds ([`blocker_probe`]).
pub fn composition_gaps(archive: &Path) -> Result<Vec<CompositionGap>, CoverageError> {
    let bytes = fs::read(archive).map_err(io)?;
    let (text, accepted, _) = pinned_archive(&bytes)?;
    let mut gaps = vec![];
    verified_rows(accepted, text, |_, row| {
        if exclusion(row).is_some() {
            return Ok(());
        }
        let Err(failure) = compose::lower(accepted, row) else {
            return Ok(());
        };
        let reason = reason_code(&failure.path, &failure.reason, None);
        let blockers = blocker_probe::blockers(accepted, row, &reason);
        if blockers.is_empty() {
            return Ok(());
        }
        gaps.push(CompositionGap {
            oracle_id: row.origin.oracle_identity.clone(),
            name: row.source["name"].as_str().unwrap_or_default().to_owned(),
            commander_legal: row.source["legalities"]["commander"] == "legal",
            blockers,
        });
        Ok(())
    })?;
    Ok(gaps)
}

/// The account's answer for each referring word of one card that lowers.
#[derive(serde::Serialize)]
pub struct CardMeanings {
    pub name: String,
    pub oracle_text: String,
    pub meanings: Vec<crate::compose::meanings::Meaning>,
}

/// Diagnostic only: what the account answered for the words of every card
/// that lowers, one card at a time.
pub fn meanings(archive: &Path, mut each: impl FnMut(CardMeanings)) -> Result<(), CoverageError> {
    let bytes = fs::read(archive).map_err(io)?;
    let (text, accepted, _) = pinned_archive(&bytes)?;
    verified_rows(accepted, text, |_, row| {
        if exclusion(row).is_some() {
            return Ok(());
        }
        let (result, meanings) =
            crate::compose::meanings::recorded(|| compose::lower(accepted, row));
        if result.is_ok() && !meanings.is_empty() {
            each(CardMeanings {
                name: row.source["name"].as_str().unwrap_or_default().to_owned(),
                oracle_text: row.source["oracle_text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                meanings,
            });
        }
        Ok(())
    })
}

/// One block blocker per failed line, by the parse construct that failed
/// there; the first is the record's reported location.
fn unparsed_blockers(row: &VerifiedRow) -> Vec<Blocker> {
    let lines = row.unparsed_lines();
    lines
        .into_iter()
        .enumerate()
        .map(|(n, (face, block, code))| Blocker {
            kind: BlockerKind::Block,
            face: Some(face),
            block,
            code,
            depth: 0,
            after_removing: String::new(),
            primary: n == 0,
        })
        .collect()
}

/// What the coverage receipts say about one row.
struct CoverageRow {
    name: String,
    legal: bool,
    result: RecordAssessment,
    blockers: Vec<Blocker>,
}

fn assess_coverage(accepted: &AcceptedArchive, row: &VerifiedRow) -> Result<CoverageRow, String> {
    let name = row.source["name"].as_str().ok_or("missing source.name")?;
    let legal = row.source["legalities"]["commander"]
        .as_str()
        .ok_or("missing source.legalities.commander")?
        == "legal";
    let result = assess_record(accepted, row);
    let blockers = match &result {
        RecordAssessment::Gap {
            status: BulkStatus::Unsupported,
            reason,
            ..
        } => blocker_probe::blockers(accepted, row, reason),
        RecordAssessment::Gap {
            status: BulkStatus::Unparsed,
            phase: OutcomePhase::Read,
            ..
        } => unparsed_blockers(row),
        _ => vec![],
    };
    Ok(CoverageRow {
        name: name.to_owned(),
        legal,
        result,
        blockers,
    })
}

pub fn coverage(archive: &Path, out: &Path) -> Result<CoverageSummary, CoverageError> {
    coverage_selected(archive, out, None)
}

/// Assess only rows whose `oracleIdentity` is selected. The whole archive is
/// still hashed and every row verified against its accepted manifest, so
/// accepted bytes are pinned; unselected rows are not lowered.
pub fn coverage_selected(
    archive: &Path,
    out: &Path,
    only: Option<&BTreeSet<String>>,
) -> Result<CoverageSummary, CoverageError> {
    let threads = archive_threads().map_err(|reason| CoverageError::Io { reason })?;
    let bytes = fs::read(archive).map_err(io)?;
    let (text, accepted, hash) = pinned_archive(&bytes)?;
    let mut summary = CoverageSummary {
        report_version: 1,
        archive_sha256: hash,
        archive_manifest_sha256: accepted.manifest_sha256.clone(),
        parser_revision: accepted.parser_revision.clone(),
        ir_version: mtg_contracts::CURRENT_IR_VERSION,
        total: 0,
        commander_legal: 0,
        lowered_validated: 0,
        lowered_validated_percent: 0.0,
        statuses: ["lowered_validated", "unsupported", "invalid", "unparsed"]
            .into_iter()
            .map(|s| (s.to_owned(), 0))
            .collect(),
        reasons: vec![],
        selection: None,
    };
    let mut matched = BTreeSet::new();
    let mut reasons: BTreeMap<(String, String), (usize, Vec<String>)> = BTreeMap::new();
    let mut tsv = String::from("oracle_id\tname\tstatus\treason\n");
    let mut blockers = String::from(
        "oracle_id\tcommander_legal\tkind\tface\tblock\tcode\tdepth\tafter_removing\tprimary\n",
    );
    let invalid = |(line, reason)| CoverageError::InvalidRecord { line, reason };
    let mut lines = text.split_inclusive('\n');
    let mut evidence = CurrentEvidence::new(accepted, lines.next().map_or(0, str::len))
        .map_err(|reason| invalid((1, reason)))?;
    let read = |_| {
        lines
            .next()
            .map(|line| {
                let row = line
                    .strip_suffix('\n')
                    .ok_or("schema-5 row is missing LF")?;
                Ok(Line {
                    text: line.into(),
                    row_bytes: row.len(),
                })
            })
            .transpose()
    };
    // `None` for a row the selection leaves out.
    let work = |_: &Line<'_>, row: &VerifiedRow| {
        if only.is_some_and(|only| !only.contains(&row.origin.oracle_identity)) {
            return None;
        }
        Some(assess_coverage(accepted, row))
    };
    fold_rows(&mut evidence, threads, read, work, |_, row, assessed| {
        let Some(assessed) = assessed else {
            return Ok(());
        };
        let id = row.origin.oracle_identity.as_str();
        if only.is_some() && !matched.insert(id.to_owned()) {
            return Err("selected oracleIdentity is not unique".into());
        }
        let CoverageRow {
            name,
            legal,
            result,
            blockers: found,
        } = assessed?;
        {
            let dash = |n: Option<usize>| n.map_or("-".into(), |n| n.to_string());
            for blocker in found {
                blockers.push_str(&format!(
                    "{}\t{legal}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    escape_tsv(id),
                    blocker.kind.as_str(),
                    dash(blocker.face),
                    dash(blocker.block),
                    escape_tsv(&blocker.code),
                    blocker.depth,
                    escape_tsv(&blocker.after_removing),
                    blocker.primary,
                ));
            }
        }
        let (status, reason) = match result {
            RecordAssessment::Definition(_) => {
                (BulkStatus::LoweredValidated.as_str(), String::new())
            }
            RecordAssessment::Gap { status, reason, .. } => (status.as_str(), reason),
        };
        summary.total += 1;
        if legal {
            summary.commander_legal += 1;
            *summary.statuses.entry(status.into()).or_default() += 1;
            if status == "lowered_validated" {
                summary.lowered_validated += 1;
            } else {
                let (count, examples) = reasons.entry((status.into(), reason.clone())).or_default();
                *count += 1;
                examples.push(name.clone());
            }
        }
        tsv.push_str(&format!(
            "{}\t{}\t{status}\t{}\n",
            escape_tsv(id),
            escape_tsv(&name),
            escape_tsv(&reason)
        ));
        Ok(())
    })
    .map_err(invalid)?;
    evidence.finish().map_err(|reason| invalid((1, reason)))?;
    if let Some(only) = only {
        summary.selection = Some(CoverageSelection {
            oracle_ids_sha256: CoverageSelection::ids_sha256(only),
            requested: only.len(),
            matched: matched.len(),
            missing: only.difference(&matched).cloned().collect(),
        });
    }
    summary.lowered_validated_percent = if summary.commander_legal == 0 {
        0.0
    } else {
        100.0 * summary.lowered_validated as f64 / summary.commander_legal as f64
    };
    summary.reasons = reasons
        .into_iter()
        .map(|((status, reason), (count, mut examples))| {
            examples.sort();
            examples.dedup();
            examples.truncate(5);
            ReasonCount {
                status,
                reason,
                count,
                examples,
            }
        })
        .collect();
    summary.reasons.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then(a.reason.cmp(&b.reason))
            .then(a.status.cmp(&b.status))
    });
    for r in summary.reasons.iter_mut().skip(30) {
        r.examples.clear();
    }
    let json = format!(
        "{}\n",
        serde_json::to_string_pretty(&summary).expect("serializable summary")
    );
    publish_receipts(out, &tsv, &blockers, &json).map_err(io)?;
    Ok(summary)
}

fn publish_receipts(
    out: &Path,
    records: &str,
    blockers: &str,
    summary: &str,
) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);

    let files = [
        ("records.tsv", records),
        ("blockers.tsv", blockers),
        ("summary.json", summary),
    ];
    match fs::symlink_metadata(out) {
        Ok(meta) if meta.is_dir() && fs::read_dir(out)?.next().is_none() => {}
        Ok(meta) => {
            if meta.is_dir()
                && files.iter().all(|(name, contents)| {
                    let path = out.join(name);
                    fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
                        && fs::read(path).is_ok_and(|bytes| bytes == contents.as_bytes())
                })
            {
                return Ok(());
            }
            return Err(Error::new(
                ErrorKind::AlreadyExists,
                format!(
                    "coverage output {} is occupied; choose a fresh directory",
                    out.display()
                ),
            ));
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }

    let parent = out
        .parent()
        .ok_or_else(|| Error::other("missing output parent"))?;
    fs::create_dir_all(parent)?;
    let stage = loop {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".coverage-stage-{}-{id}", std::process::id()));
        if path == out {
            continue;
        }
        match fs::create_dir(&path) {
            Ok(()) => break path,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    // Sibling directories share a filesystem. A competing complete publication
    // makes the destination nonempty, so rename cannot overwrite its contents.
    let result = (|| {
        for (name, contents) in files {
            fs::write(stage.join(name), contents)?;
        }
        fs::rename(&stage, out)
    })();
    if result.is_err() {
        fs::remove_dir_all(stage)?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipts_and_row_lowering_isolation() {
        let dir = std::env::temp_dir().join(format!("coverage-publication-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let out = dir.join("output");
        publish_receipts(&out, "r1", "b1", "s1").unwrap();
        publish_receipts(&out, "r1", "b1", "s1").unwrap();
        assert!(publish_receipts(&out, "r2", "b2", "s2").is_err());
        assert_eq!(fs::read_to_string(out.join("records.tsv")).unwrap(), "r1");
        assert_eq!(fs::read_to_string(out.join("summary.json")).unwrap(), "s1");
        fs::remove_file(out.join("records.tsv")).unwrap();
        fs::write(out.join("notes"), "keep").unwrap();
        assert!(publish_receipts(&out, "r2", "b2", "s2").is_err());
        assert!(
            !out.join("records.tsv").exists()
                && fs::read_to_string(out.join("notes")).unwrap() == "keep"
        );
        fs::remove_dir_all(dir).unwrap();

        const EATER: &str =
            include_str!("../../../tests/fixtures/cards/3c414ace-fd04-4fac-9379-24f5910f20e4.json");
        const OTHERS: [&str; 2] = [
            include_str!("../../../tests/fixtures/cards/d21a89eb-7c5b-459a-acc7-12b20b13bf79.json"),
            include_str!("../../../tests/fixtures/cards/6aa96a6e-9a88-4662-aa26-b4c16c0ef650.json"),
        ];
        let arc = mtg_contracts::accepted_manifest(crate::tests::CURRENT).unwrap();
        let assess = |raw: &str| match assess_record(
            arc,
            &crate::ingest::verify_current_fixture(arc, raw).unwrap(),
        ) {
            RecordAssessment::Definition(_) => "lowered".into(),
            RecordAssessment::Gap { reason, .. } => reason,
        };
        let first = assess(EATER);
        for round in 0..16usize {
            let churn: Vec<Vec<u8>> = (0..64).map(|s| vec![0; 8 * (s + round)]).collect();
            for other in OTHERS {
                assess(other);
            }
            drop(churn);
            assert_eq!(assess(EATER), first, "round {round}");
        }
        assert_eq!(first, "lowered");
    }
}

#[cfg(test)]
mod cut_tests {
    use super::*;

    /// CAP-105: an unparsed line reports its failing construct; pooled play
    /// permissions and seat directions parse and refuse by name.
    #[test]
    fn unparsed_constructs_and_named_refusals() {
        let arc = mtg_contracts::accepted_manifest(crate::tests::CURRENT).unwrap();
        let row = |raw: &str| crate::ingest::verify_current_fixture(arc, raw).unwrap();
        let specter = row(include_str!(
            "../../../tests/fixtures/cards/529ace49-c50e-4d3e-ac29-91e08af57fdc.json"
        ));
        let codes = |blockers: Vec<Blocker>| -> Vec<_> {
            blockers
                .into_iter()
                .map(|b| (b.face, b.block, b.code))
                .collect()
        };
        assert_eq!(
            codes(unparsed_blockers(&specter)),
            [(Some(0), Some(1), "unparsed:refs.parseObjectRelation".into())]
        );
        for (raw, block, code) in [
            (
                include_str!(
                    "../../../tests/fixtures/cards/51c511c0-783a-456d-a7e2-959f6e8ddfc8.json"
                ),
                2,
                "static:play-permission:from-among",
            ),
            (
                include_str!(
                    "../../../tests/fixtures/cards/3a30089d-cd2d-49be-9b06-7a2454117692.json"
                ),
                2,
                "account:account_seat_direction",
            ),
        ] {
            let row = row(raw);
            let RecordAssessment::Gap { reason, .. } = assess_record(arc, &row) else {
                panic!("lowered")
            };
            assert!(
                codes(blocker_probe::blockers(arc, &row, &reason)).contains(&(
                    Some(0),
                    Some(block),
                    code.into()
                ))
            );
        }
    }
}

// `src/blocker_probe.rs`: the repository ignores `coverage/` directories.
#[path = "blocker_probe.rs"]
mod blocker_probe;
