//! Reproducible whole-archive intake measurement; no header substitution.
use crate::{
    CompileResult,
    bulk::OutcomePhase,
    compile_result, compose,
    ingest::{CurrentEvidence, VerifiedRow},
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
    pub name: String,
    pub oracle_text: Option<String>,
    pub result: CompileResult,
}

/// Verify the registered current archive and lower only the named cards.
pub fn inspect_records(
    archive: &Path,
    names: &[String],
) -> Result<Vec<InspectedRecord>, CoverageError> {
    let bytes = fs::read(archive).map_err(io)?;
    let (text, accepted, _) = pinned_archive(&bytes)?;
    let mut records = Vec::new();
    verified_rows(accepted, text, |_, row| {
        if let Some(name) = row.source["name"].as_str()
            && names.iter().any(|wanted| wanted == name)
        {
            records.push(InspectedRecord {
                name: name.into(),
                oracle_text: row.source["oracle_text"].as_str().map(str::to_owned),
                result: compile_result(compose::lower(accepted, row)),
            });
        }
        Ok(())
    })?;
    Ok(records)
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
    /// The first failure of one printed block.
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
    /// The printed block, for a block blocker.
    pub block: Option<usize>,
    pub code: String,
}

/// Every blocker composition names for one record: each card-wide binding
/// failure, the first failure of each printed block, and any card-wide
/// failure outside the blocks. Lowering still rejects at the first; this
/// report defers the binding checks and goes on past a failed block, so no
/// blocker is hidden behind another.
fn record_blockers(accepted: &AcceptedArchive, row: &VerifiedRow) -> Vec<Blocker> {
    let found = crate::compose::blockers(accepted, row);
    let blocks: Vec<_> = row.blocks().collect();
    let mut out: Vec<Blocker> = found
        .bindings
        .iter()
        .map(|f| Blocker {
            kind: BlockerKind::Binding,
            block: None,
            code: reason_code(&f.path, &f.reason, None),
        })
        .collect();
    out.extend(found.blocks.iter().map(|(block, f)| Blocker {
        kind: BlockerKind::Block,
        block: Some(*block),
        code: reason_code(&f.path, &f.reason, blocks.get(*block).copied()),
    }));
    out.extend(found.card.iter().map(|f| Blocker {
        kind: BlockerKind::Card,
        block: None,
        code: reason_code(&f.path, &f.reason, None),
    }));
    out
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
/// lower, every blocker composition names ([`record_blockers`]).
pub fn composition_gaps(archive: &Path) -> Result<Vec<CompositionGap>, CoverageError> {
    let bytes = fs::read(archive).map_err(io)?;
    let (text, accepted, _) = pinned_archive(&bytes)?;
    let mut gaps = vec![];
    verified_rows(accepted, text, |_, row| {
        if exclusion(row).is_some() || compose::lower(accepted, row).is_ok() {
            return Ok(());
        }
        let blockers = record_blockers(accepted, row);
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
    let mut blockers = String::from("oracle_id\tcommander_legal\tkind\tblock\tcode\n");
    verified_rows(accepted, text, |line, row| {
        let id = row.origin.oracle_identity.as_str();
        if only.is_some_and(|only| !only.contains(id)) {
            return Ok(());
        }
        if only.is_some() && !matched.insert(id.to_owned()) {
            return Err(CoverageError::InvalidRecord {
                line,
                reason: "selected oracleIdentity is not unique".into(),
            });
        }
        let name = row.source["name"]
            .as_str()
            .ok_or_else(|| CoverageError::InvalidRecord {
                line,
                reason: "missing source.name".into(),
            })?;
        let legal = row.source["legalities"]["commander"]
            .as_str()
            .ok_or_else(|| CoverageError::InvalidRecord {
                line,
                reason: "missing source.legalities.commander".into(),
            })?
            == "legal";
        let result = assess_record(accepted, row);
        if matches!(
            result,
            RecordAssessment::Gap {
                status: BulkStatus::Unsupported,
                ..
            }
        ) {
            for blocker in record_blockers(accepted, row) {
                blockers.push_str(&format!(
                    "{}\t{legal}\t{}\t{}\t{}\n",
                    escape_tsv(id),
                    blocker.kind.as_str(),
                    blocker.block.map_or("-".into(), |b| b.to_string()),
                    escape_tsv(&blocker.code)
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
                examples.push(name.to_owned());
            }
        }
        tsv.push_str(&format!(
            "{}\t{}\t{status}\t{}\n",
            escape_tsv(id),
            escape_tsv(name),
            escape_tsv(&reason)
        ));
        Ok(())
    })?;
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
    fn receipt_publication_preserves_prior_and_unrelated_output() {
        let dir = std::env::temp_dir().join(format!("coverage-publication-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let out = dir.join("output");
        publish_receipts(&out, "first records", "first blockers", "first summary").unwrap();
        publish_receipts(&out, "first records", "first blockers", "first summary").unwrap();
        assert!(
            publish_receipts(&out, "second records", "second blockers", "second summary").is_err()
        );
        assert_eq!(
            fs::read_to_string(out.join("records.tsv")).unwrap(),
            "first records"
        );
        assert_eq!(
            fs::read_to_string(out.join("summary.json")).unwrap(),
            "first summary"
        );
        fs::remove_file(out.join("records.tsv")).unwrap();
        fs::write(out.join("notes"), "keep").unwrap();
        assert!(
            publish_receipts(&out, "second records", "second blockers", "second summary").is_err()
        );
        assert!(!out.join("records.tsv").exists());
        assert_eq!(fs::read_to_string(out.join("notes")).unwrap(), "keep");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn selection_digest_hashes_sorted_ids() {
        let ids: BTreeSet<String> = ["b".into(), "a".into()].into();
        assert_eq!(CoverageSelection::ids_sha256(&ids), sha256(b"a\nb\n"));
    }

    #[test]
    fn archive_acceptance_and_raw_bytes_are_required_before_outputs() {
        let dir = std::env::temp_dir().join(format!("mtg-coverage-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("input.jsonl");
        let out = dir.join("out");
        fs::write(&archive, "{}\n").unwrap();
        assert!(matches!(
            coverage(&archive, &out),
            Err(CoverageError::UnknownArchive { .. })
        ));
        assert!(!out.exists());
        fs::write(&archive, crate::tests::SUPERSEDED).unwrap();
        assert!(matches!(
            coverage(&archive, &out),
            Err(CoverageError::UnknownArchive { reason }) if reason.contains("unsupported archive version")
        ));
        fs::write(&archive, crate::fixtures::CURRENT_HEADER).unwrap();
        assert!(matches!(
            coverage(&archive, &out),
            Err(CoverageError::ArchiveHashMismatch)
        ));
        assert!(!out.exists());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn reason_codes_do_not_depend_on_serde_locations_or_array_offsets() {
        let ast = serde_json::json!({"trigger":"phase"});
        assert_eq!(
            reason_code(
                "abilities[2]",
                "unknown variant `phase`, expected `enters` at line 1 column 19",
                Some(&ast)
            ),
            "trigger:phase"
        );
        assert_eq!(
            reason_code(
                "abilities[12]",
                "unknown field `condition` at line 1 column 99",
                Some(&ast)
            ),
            "abilities[*].condition"
        );
        assert_eq!(
            reason_code(
                "abilities[1]",
                "keyword:ward at line 1 column 123",
                Some(&ast)
            ),
            "keyword:ward"
        );
        assert_eq!(
            reason_code(
                "composition",
                "unsupported kernel operation: verb at source block 2",
                None
            ),
            "composition:unsupported_kernel_operation_verb"
        );
        assert_eq!(escape_tsv("A\tB\nC\\D"), "A\\tB\\nC\\\\D");
    }

    /// `catalog coverage` and `catalog build-ir` both judge a row with
    /// [`assess_record`]. The reference table answers by node identity, so
    /// a row's result must not depend on what the process lowered or freed
    /// before: Eater of the Dead, lowered with allocator churn and other
    /// rows between, reports one code each time.
    #[test]
    fn a_row_lowers_the_same_whatever_lowered_before() {
        const EATER_OF_THE_DEAD: &str =
            include_str!("../../../tests/fixtures/cards/3c414ace-fd04-4fac-9379-24f5910f20e4.json");
        const OTHERS: [&str; 2] = [
            include_str!("../../../tests/fixtures/cards/5996b1d0-7fe3-4fec-8730-9db901d887b1.json"),
            include_str!("../../../tests/fixtures/cards/6aa96a6e-9a88-4662-aa26-b4c16c0ef650.json"),
        ];
        let archive = mtg_contracts::accepted_manifest(crate::tests::CURRENT).unwrap();
        let assess = |raw: &str| {
            let row = crate::ingest::verify_current_fixture(archive, raw).unwrap();
            match assess_record(archive, &row) {
                RecordAssessment::Definition(_) => "lowered".to_owned(),
                RecordAssessment::Gap { reason, .. } => reason,
            }
        };
        let first = assess(EATER_OF_THE_DEAD);
        for round in 0..16usize {
            let churn: Vec<Vec<u8>> = (0..64).map(|size| vec![0; 8 * (size + round)]).collect();
            for other in OTHERS {
                assess(other);
            }
            drop(churn);
            assert_eq!(assess(EATER_OF_THE_DEAD), first, "round {round}");
        }
        // "If this creature is tapped" reads the installed condition node,
        // the account's source; the checker then rejects the resolving
        // condition's object read.
        assert_eq!(
            first,
            "compose.control:kir_unsupported_kernel_operation_resolving_condition_object"
        );
    }
}

// `src/blocker_probe.rs`: the repository ignores `coverage/` directories.
#[cfg(test)]
#[path = "blocker_probe.rs"]
mod blocker_probe;
