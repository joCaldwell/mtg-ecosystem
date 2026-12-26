//! Compile an accepted archive into one pinned, compact bulk artifact.
use crate::{
    coverage::{RecordAssessment, assess_record},
    ingest::{CurrentEvidence, Line, VerifiedRow, archive_threads, fold_rows},
};
use mtg_contracts::{bulk_catalog::*, card_names::CardNameRow, *};
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, fstat, openat, statat, unlinkat};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Serialize)]
pub struct BulkBuildReport {
    pub manifest_sha256: String,
    pub manifest: BulkManifest,
}

/// Where a record's outcome was decided: archive scope/exclusion, the
/// archived reader result, compiler lowering, or IR validation after lowering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomePhase {
    Scope,
    Read,
    Lower,
    Validate,
}

/// One `outcomes.jsonl` row per archive identity, in index order and joined
/// to the index by `oracle_id`, `source_index` and `archive_line`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutcomeRow {
    pub oracle_id: String,
    pub source_index: u32,
    pub archive_line: usize,
    pub status: BulkStatus,
    pub phase: OutcomePhase,
    pub reason_code: Option<String>,
    /// A JSON pointer into the archive record for read failures, or the
    /// compiler field path for lowering failures.
    pub location: Option<String>,
}

pub const OUTCOMES_MAX_BYTES: u64 = 32 * 1024 * 1024;
/// Each published file name with the proof of its staged bytes.
pub(crate) type StagedFiles = Vec<(&'static str, JsonByteProof)>;

/// A read, verified and assessed archive, ready to publish.
pub(crate) struct Intake {
    pub identity: AcceptedArchive,
    pub catalog: Catalog,
    pub index: BulkIndex,
    pub names: Vec<CardNameRow>,
    pub counts: BTreeMap<BulkStatus, usize>,
}

/// Failure of the archive read (`Reader`) or of catalog validation (`Compiler`).
#[derive(Debug)]
pub(crate) enum IntakeError {
    Reader(String),
    Compiler(String),
}
impl IntakeError {
    pub fn into_message(self) -> String {
        match self {
            Self::Reader(e) | Self::Compiler(e) => e,
        }
    }
}

const BUFFER: usize = 64 * 1024;

fn read_line(reader: &mut impl BufRead, line: &mut Vec<u8>, max: usize) -> Result<usize, String> {
    line.clear();
    let read = reader
        .take(max as u64 + 1)
        .read_until(b'\n', line)
        .map_err(|e| e.to_string())?;
    if read > max {
        return Err("archive line byte limit exceeded".into());
    }
    Ok(read)
}

fn line_text(bytes: &[u8]) -> Result<&str, String> {
    // Match str::lines in coverage, while hashing the untouched input above.
    let trimmed = bytes
        .strip_suffix(b"\n")
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .unwrap_or(bytes);
    std::str::from_utf8(trimmed).map_err(|e| e.to_string())
}

/// The assessed catalog, index, card names, status counts and outcomes of one archive.
type IntakeRows = (
    Catalog,
    BulkIndex,
    Vec<CardNameRow>,
    BTreeMap<BulkStatus, usize>,
    Vec<OutcomeRow>,
);

/// Every row of an archive, assessed, in archive order.
#[derive(Debug, Default, PartialEq)]
struct AssessedRows {
    definitions: Vec<Definition>,
    rows: Vec<BulkIndexRow>,
    names: Vec<CardNameRow>,
    counts: BTreeMap<BulkStatus, usize>,
    outcomes: Vec<OutcomeRow>,
}

/// Read, verify and assess the rows after the header on `threads` threads.
/// `hash` and `length` already cover the header.
fn assess_rows(
    mut reader: impl BufRead,
    hash: &mut Sha256Sink,
    mut length: u64,
    evidence: &mut CurrentEvidence<'_>,
    archive: &AcceptedArchive,
    threads: usize,
) -> Result<AssessedRows, String> {
    let mut assessed = AssessedRows::default();
    let mut ids = BTreeSet::new();
    let read = |archive_line: usize| {
        let mut bytes = Vec::new();
        let read = read_line(&mut reader, &mut bytes, ARCHIVE_MAX_LINE_BYTES)?;
        if read == 0 {
            return Ok(None);
        }
        length += read as u64;
        if length > ARCHIVE_MAX_BYTES || archive_line - 2 == ARCHIVE_MAX_RECORDS {
            return Err("archive size or record count limit exceeded".into());
        }
        hash.update(&bytes);
        let row_bytes = line_text(&bytes)?.len();
        let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        Ok(Some(Line {
            text: text.into(),
            row_bytes,
        }))
    };
    let work = |line: &Line<'_>, row: &VerifiedRow| {
        let facts = BulkCardFacts::from_source(&row.source)?;
        Ok::<_, String>((
            facts,
            assess_record(archive, row),
            // An excluded record is no card of this format.
            if row.exclusion.is_none() {
                CardNameRow::from_source(&row.source)
            } else {
                Vec::new()
            },
            sha256(line.text.as_bytes()),
            sha256(line.row().as_bytes()),
        ))
    };
    fold_rows(
        evidence,
        threads,
        read,
        work,
        |archive_line, row, worked| {
            let VerifiedRow {
                origin, ast_sha256, ..
            } = row;
            let id = origin.oracle_identity;
            if !ids.insert(id.clone()) {
                return Err(format!(
                    "duplicate Oracle identity on archive line {archive_line}: {id}"
                ));
            }
            let (facts, assessment, names, raw_row_sha256, record_sha256) = worked?;
            assessed.names.extend(names);
            let (status, reason_code, phase, location) = match assessment {
                RecordAssessment::Definition(definition) => {
                    assessed.definitions.push(definition);
                    (
                        BulkStatus::LoweredValidated,
                        None,
                        OutcomePhase::Validate,
                        None,
                    )
                }
                RecordAssessment::Gap {
                    status,
                    reason,
                    phase,
                    location,
                } => {
                    if reason.is_empty()
                        || reason.len() > REASON_MAX_BYTES
                        || location
                            .as_ref()
                            .is_some_and(|l| l.is_empty() || l.len() > REASON_MAX_BYTES)
                    {
                        return Err(format!(
                            "coverage reason size on archive line {archive_line}"
                        ));
                    }
                    (status, Some(reason), phase, location)
                }
            };
            assessed.outcomes.push(OutcomeRow {
                oracle_id: id.clone(),
                source_index: origin.source_index,
                archive_line,
                status,
                phase,
                reason_code: reason_code.clone(),
                location,
            });
            assessed.rows.push(BulkIndexRow {
                oracle_id: id,
                facts,
                archive_line,
                raw_row_sha256,
                record_sha256,
                source_index: origin.source_index,
                source_sha256: origin.source_sha256,
                ast_sha256,
                status,
                reason_code,
            });
            *assessed.counts.entry(status).or_insert(0) += 1;
            Ok(())
        },
    )
    .map_err(|(_, reason)| reason)?;
    Ok(assessed)
}

fn intake(
    reader: impl BufRead,
    header: &[u8],
    archive: &mut AcceptedArchive,
    threads: usize,
) -> Result<IntakeRows, String> {
    let mut hash = Sha256Sink::new();
    let mut evidence = CurrentEvidence::new(archive, header.len())?;
    hash.update(header);
    let AssessedRows {
        mut definitions,
        mut rows,
        mut names,
        counts,
        mut outcomes,
    } = assess_rows(
        reader,
        &mut hash,
        header.len() as u64,
        &mut evidence,
        archive,
        threads,
    )?;
    evidence.finish()?;
    let actual_sha = hash.finalize_hex();
    if !archive.file_sha256.is_empty() && archive.file_sha256 != actual_sha {
        return Err(format!(
            "archive SHA-256 mismatch: expected {}, got {actual_sha}",
            archive.file_sha256
        ));
    }
    archive.file_sha256 = actual_sha;
    definitions.sort_unstable_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    rows.sort_unstable_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    outcomes.sort_unstable_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    names.sort_unstable();
    let catalog = Catalog {
        schema_version: CURRENT_IR_VERSION,
        rules_edition: RULES_EDITION.into(),
        rules_sha256: RULES_SHA256.into(),
        definitions,
    };
    Ok((catalog, BulkIndex { rows }, names, counts, outcomes))
}

/// Open, verify and assess an accepted archive. `Compiler` marks only the
/// final catalog validation; every other failure is the archive read.
pub(crate) fn read_archive(archive: &Path) -> Result<Intake, IntakeError> {
    let reader_error = IntakeError::Reader;
    let threads = archive_threads().map_err(reader_error)?;
    let check = |metadata: fs::Metadata| {
        if !metadata.is_file() || metadata.len() > ARCHIVE_MAX_BYTES {
            return Err("invalid archive file or size".to_owned());
        }
        Ok(())
    };
    check(
        fs::symlink_metadata(archive)
            .map_err(|e| e.to_string())
            .map_err(reader_error)?,
    )
    .map_err(reader_error)?;
    let file = File::open(archive).map_err(|e| reader_error(e.to_string()))?;
    check(file.metadata().map_err(|e| reader_error(e.to_string()))?).map_err(reader_error)?;
    let mut reader = BufReader::with_capacity(BUFFER, file);
    let mut header = Vec::new();
    read_line(&mut reader, &mut header, ARCHIVE_MAX_LINE_BYTES).map_err(reader_error)?;
    let mut identity = crate::ingest::current_manifest(line_text(&header).map_err(reader_error)?)
        .map_err(reader_error)?;
    // When reading from the content-addressed store (`.../sha256/<64-hex>`),
    // verify the file's full SHA-256 matches its store address.
    if archive
        .parent()
        .and_then(|p| p.file_name())
        .is_some_and(|n| n == "sha256")
        && let Some(name) = archive.file_name().and_then(|n| n.to_str())
        && name.len() == 64
        && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        identity.file_sha256 = name.to_owned();
    }
    let (catalog, index, names, counts, _) =
        intake(reader, &header, &mut identity, threads).map_err(reader_error)?;
    catalog.validate().map_err(IntakeError::Compiler)?;
    Ok(Intake {
        identity,
        catalog,
        index,
        names,
        counts,
    })
}

/// Write the five bulk format-2 files into `stage`. The catalog and its
/// `provenance.json` sidecar are written from the catalog `read_archive`
/// validated against its source text.
pub(crate) fn write_bulk(
    stage: &Path,
    intake: &Intake,
    producer: &str,
) -> Result<BulkBuildReport, PayloadError> {
    let Intake {
        identity,
        catalog,
        index,
        names,
        counts,
        ..
    } = intake;
    let catalog_proof = write_payload(&stage.join("catalog.json"), CATALOG_MAX_BYTES, |w| {
        Ok(write_detached_catalog_canonical(catalog, w)?)
    })?;
    let provenance_proof =
        write_payload(&stage.join("provenance.json"), PROVENANCE_MAX_BYTES, |w| {
            Ok(write_provenance_canonical(catalog, w)?)
        })?;
    let index_proof = write_payload(&stage.join("index.json"), INDEX_MAX_BYTES, |w| {
        Ok(serde_json::to_writer(w, index)?)
    })?;
    let names_proof = write_payload(&stage.join("names.json"), NAMES_MAX_BYTES, |w| {
        Ok(serde_json::to_writer(w, names)?)
    })?;
    let manifest = BulkManifest {
        format_version: BULK_FORMAT_VERSION,
        ir_version: CURRENT_IR_VERSION,
        rules_edition: RULES_EDITION.into(),
        rules_sha256: RULES_SHA256.into(),
        producer_build_id: producer.into(),
        archive_sha256: identity.file_sha256.clone(),
        archive_manifest_sha256: identity.manifest_sha256.clone(),
        parser_revision: identity.parser_revision.clone(),
        parser_source_sha256: identity.parser_source_sha256.clone(),
        catalog_digest: catalog_proof.sha256.clone(),
        catalog: catalog_proof,
        index: index_proof,
        provenance: provenance_proof,
        names: names_proof,
        outcome_counts: counts.clone(),
    };
    manifest.validate(producer)?;
    validate_index(&manifest, catalog, index)?;
    let manifest_bytes = canonical(&manifest)?;
    let proof = write_payload(&stage.join("manifest.json"), MANIFEST_MAX_BYTES, |w| {
        Ok(w.write_all(manifest_bytes.as_bytes())?)
    })?;
    Ok(BulkBuildReport {
        manifest_sha256: proof.sha256,
        manifest,
    })
}

/// Published file names and proofs of the five bulk format-2 files.
pub(crate) fn bulk_files(stage: &Path, report: &BulkBuildReport) -> Result<StagedFiles, String> {
    Ok(vec![
        ("catalog.json", report.manifest.catalog.clone()),
        ("index.json", report.manifest.index.clone()),
        ("provenance.json", report.manifest.provenance.clone()),
        ("names.json", report.manifest.names.clone()),
        (
            "manifest.json",
            JsonByteProof {
                bytes: fs::metadata(stage.join("manifest.json"))
                    .map_err(|e| e.to_string())?
                    .len(),
                sha256: report.manifest_sha256.clone(),
            },
        ),
    ])
}

pub fn build_ir(archive: &Path, out: &Path, producer: &str) -> Result<BulkBuildReport, String> {
    if !is_sha256(producer) {
        return Err("invalid producer identity".into());
    }
    let intake = read_archive(archive).map_err(IntakeError::into_message)?;
    publish(out, false, |stage| {
        let report = write_bulk(stage, &intake, producer).map_err(PayloadError::into_message)?;
        let files = bulk_files(stage, &report)?;
        Ok((report, files))
    })
    .map_err(PublishError::into_message)
}

pub(crate) struct ProofWriter {
    file: BufWriter<File>,
    limit: u64,
    bytes: u64,
    hash: Sha256Sink,
}
impl Write for ProofWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.limit - self.bytes {
            return Err(io::Error::other("bulk output byte limit exceeded"));
        }
        let written = self.file.write(bytes)?;
        self.hash.update(&bytes[..written]);
        self.bytes += written as u64;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
#[derive(Debug)]
pub(crate) enum PayloadError {
    Encode(String),
    Io(String),
}

impl PayloadError {
    fn into_message(self) -> String {
        match self {
            Self::Encode(e) | Self::Io(e) => e,
        }
    }
}

impl From<String> for PayloadError {
    fn from(error: String) -> Self {
        Self::Encode(error)
    }
}

impl From<io::Error> for PayloadError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<serde_json::Error> for PayloadError {
    fn from(error: serde_json::Error) -> Self {
        if error.is_io() {
            Self::Io(error.to_string())
        } else {
            Self::Encode(error.to_string())
        }
    }
}

pub(crate) fn write_payload(
    path: &Path,
    limit: u64,
    encode: impl FnOnce(&mut ProofWriter) -> Result<(), PayloadError>,
) -> Result<JsonByteProof, PayloadError> {
    let file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let mut writer = ProofWriter {
        file: BufWriter::with_capacity(BUFFER, file),
        limit,
        bytes: 0,
        hash: Sha256Sink::new(),
    };
    encode(&mut writer)?;
    writer.flush()?;
    writer.file.get_ref().sync_all()?;
    Ok(JsonByteProof {
        bytes: writer.bytes,
        sha256: writer.hash.finalize_hex(),
    })
}

fn matches_payload(path: &Path, proof: &JsonByteProof) -> bool {
    let read = || -> io::Result<bool> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() || metadata.len() != proof.bytes {
            return Ok(false);
        }
        let mut hash = Sha256Sink::new();
        let size = io::copy(&mut File::open(path)?.take(proof.bytes + 1), &mut hash)?;
        Ok(size == proof.bytes && hash.finalize_hex() == proof.sha256)
    };
    read().unwrap_or(false)
}

/// A publication failure: the staged write itself, or exposing the bundle.
#[derive(Debug)]
pub(crate) enum PublishError<E> {
    Write(E, PathBuf),
    Destination(String),
}
impl PublishError<String> {
    fn into_message(self) -> String {
        match self {
            Self::Write(e, stage) => retained_stage(&e, &stage),
            Self::Destination(e) => e,
        }
    }
}

fn identical_files(left: &Path, right: &Path) -> io::Result<bool> {
    let meta = fs::symlink_metadata(right)?;
    if !meta.is_file() || meta.len() != fs::metadata(left)?.len() {
        return Ok(false);
    }
    let mut left = BufReader::with_capacity(BUFFER, File::open(left)?);
    let mut right = File::open(right)?;
    let mut buffer = [0; BUFFER];
    loop {
        let bytes = left.fill_buf()?;
        if bytes.is_empty() {
            return Ok(right.read(&mut buffer[..1])? == 0);
        }
        right.read_exact(&mut buffer[..bytes.len()])?;
        if bytes != &buffer[..bytes.len()] {
            return Ok(false);
        }
        let len = bytes.len();
        left.consume(len);
    }
}

fn contains_only(out: &Path, files: &StagedFiles) -> io::Result<bool> {
    let mut count = 0;
    for entry in fs::read_dir(out)? {
        let name = entry?.file_name();
        if !files.iter().any(|(expected, _)| name == *expected) {
            return Ok(false);
        }
        count += 1;
    }
    Ok(count == files.len())
}

fn sync_dir(path: &Path) -> Result<(), String> {
    File::open(path)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| format!("cannot sync {}: {e}", path.display()))
}

const BUNDLE_FILES: [&str; 7] = [
    "catalog.json",
    "index.json",
    "provenance.json",
    "names.json",
    "manifest.json",
    "outcomes.jsonl",
    "compile-manifest.json",
];
const STAGE_PREFIX: &str = ".bulk-stage-";

fn stage_name(name: &std::ffi::OsStr) -> bool {
    let Some(suffix) = name
        .to_str()
        .and_then(|name| name.strip_prefix(STAGE_PREFIX))
    else {
        return false;
    };
    let mut parts = suffix.split('-');
    let (Some(digest), Some(pid), Some(nanos), Some(serial), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && pid
            .parse::<u32>()
            .is_ok_and(|n| n != 0 && n.to_string() == pid)
        && u128::from_str_radix(nanos, 16).is_ok_and(|n| format!("{n:x}") == nanos)
        && u64::from_str_radix(serial, 16).is_ok_and(|n| format!("{n:x}") == serial)
}

/// List sibling stages without following directory symlinks or removing anything.
pub fn list_stages(parent: &Path) -> io::Result<Vec<PathBuf>> {
    let mut stages = Vec::new();
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        if stage_name(&entry.file_name()) && entry.file_type()?.is_dir() {
            stages.push(entry.path());
        }
    }
    stages.sort();
    Ok(stages)
}

/// Explicitly discard one abandoned stage. Inspect all entries before unlinking
/// anything, and never recurse into nested directories or follow leaf symlinks.
pub fn remove_stage(stage: &Path) -> io::Result<()> {
    let name = stage
        .file_name()
        .filter(|name| stage_name(name))
        .ok_or_else(|| io::Error::other("expected a generated .bulk-stage directory name"))?;
    let parent_path = stage
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let parent = openat(CWD, parent_path, flags, Mode::empty())?;
    let dir = openat(&parent, name, flags | OFlags::NOFOLLOW, Mode::empty())?;
    // Rebuild the path without trailing slashes or /. for no-follow checks.
    let stage = parent_path.join(name);
    remove_open_stage(&stage, &parent, name, &dir)
}

fn remove_open_stage(
    stage: &Path,
    parent: &rustix::fd::OwnedFd,
    name: &std::ffi::OsStr,
    dir: &rustix::fd::OwnedFd,
) -> io::Result<()> {
    let no_follow = AtFlags::SYMLINK_NOFOLLOW;
    let opened = fstat(dir)?;
    let check_identity = || -> io::Result<()> {
        for current in [
            statat(CWD, stage, no_follow)?,
            statat(parent, name, no_follow)?,
        ] {
            if (current.st_dev, current.st_ino) != (opened.st_dev, opened.st_ino) {
                return Err(io::Error::other("staging directory was replaced"));
            }
        }
        Ok(())
    };
    let regular = |entry: &std::ffi::CStr| -> io::Result<()> {
        if !BUNDLE_FILES
            .iter()
            .any(|name| entry.to_bytes() == name.as_bytes())
            || FileType::from_raw_mode(statat(dir, entry, no_follow)?.st_mode)
                != FileType::RegularFile
        {
            return Err(io::Error::other(
                "staging directory contains an unexpected entry",
            ));
        }
        Ok(())
    };
    let mut entries = Vec::new();
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name != c"." && name != c".." {
            regular(name)?;
            entries.push(name.to_owned());
        }
    }
    for entry in entries {
        regular(&entry)?;
        check_identity()?;
        unlinkat(dir, &entry, AtFlags::empty())?;
    }
    check_identity()?;
    // Files were unlinked through the verified handle. POSIX has no handle-bound
    // rmdir, so a concurrent swap here can remove only an empty replacement
    // directory and leaves any replacement files intact.
    unlinkat(parent, name, AtFlags::REMOVEDIR)?;
    Ok(())
}

fn create_stage(parent: &Path, name: &std::ffi::OsStr) -> io::Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let destination = sha256(name.as_encoded_bytes());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let pid = std::process::id();
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let stage = parent.join(format!(
        "{STAGE_PREFIX}{destination}-{pid}-{nanos:x}-{serial:x}"
    ));
    fs::DirBuilder::new().mode(0o700).create(&stage)?;
    Ok(stage)
}

pub(crate) fn retained_stage(error: &str, stage: &Path) -> String {
    format!("{error}; bulk stage left at {}", stage.display())
}

/// Expose one verified bundle atomically. A losing publisher compares the
/// occupied destination with its own staged bytes and leaves its stage for inspection.
pub(crate) fn publish<R, E>(
    out: &Path,
    exact: bool,
    write: impl FnOnce(&Path) -> Result<(R, StagedFiles), E>,
) -> Result<R, PublishError<E>> {
    use rustix::fs::{RenameFlags, renameat_with};

    let destination = |e: String| PublishError::Destination(e);
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = out
        .file_name()
        .ok_or_else(|| destination("missing destination name".into()))?;
    if name.as_encoded_bytes().starts_with(STAGE_PREFIX.as_bytes()) {
        return Err(destination(
            "destination name is reserved for bundle staging".into(),
        ));
    }
    let out = parent.join(name);
    fs::create_dir_all(parent).map_err(|e| destination(format!("{}: {e}", parent.display())))?;
    let stage = create_stage(parent, name).map_err(|e| {
        destination(format!(
            "cannot create bulk stage in {}: {e}",
            parent.display()
        ))
    })?;
    let staged_destination = |e: String| destination(retained_stage(&e, &stage));
    #[cfg(test)]
    tests::publication_boundary("after-mkdir");
    let (report, files) = write(&stage).map_err(|e| PublishError::Write(e, stage.clone()))?;
    if let Some((name, _)) = files
        .iter()
        .find(|(name, proof)| !matches_payload(&stage.join(name), proof))
    {
        return Err(staged_destination(format!(
            "staged {name} does not match its proof"
        )));
    }
    if !contains_only(&stage, &files).unwrap_or(false) {
        return Err(staged_destination(
            "unexpected files in staged bundle".into(),
        ));
    }
    #[cfg(test)]
    tests::publication_boundary("after-verify");
    sync_dir(&stage).map_err(staged_destination)?;
    #[cfg(test)]
    tests::publication_boundary("before-rename");
    // NOREPLACE also protects an empty destination created concurrently.
    // https://docs.rs/rustix/1.1.6/rustix/fs/fn.renameat_with.html
    match renameat_with(CWD, &stage, CWD, &out, RenameFlags::NOREPLACE) {
        Ok(()) => {
            #[cfg(test)]
            tests::publication_boundary("after-rename");
            sync_dir(parent).map_err(destination)?;
            Ok(report)
        }
        Err(rustix::io::Errno::EXIST)
            if fs::symlink_metadata(&out).is_ok_and(|m| m.is_dir())
                && files.iter().all(|(name, _)| {
                    identical_files(&stage.join(name), &out.join(name)).unwrap_or(false)
                })
                && (!exact || contains_only(&out, &files).unwrap_or(false)) =>
        {
            sync_dir(parent).map_err(staged_destination)?;
            eprintln!(
                "identical bundle already published; bulk stage left at {}",
                stage.display()
            );
            Ok(report)
        }
        Err(error) => Err(staged_destination(format!(
            "cannot publish bulk artifact to {}: {error}; an existing destination must hold the identical bundle",
            out.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn stage(s: &Path, names: &[&'static str], body: &str) -> Result<((), StagedFiles), String> {
        Ok((
            (),
            names
                .iter()
                .map(|&n| {
                    Ok((
                        n,
                        write_payload(&s.join(n), 64, |w| {
                            Ok(w.write_all(format!("{body}{n}").as_bytes())?)
                        })
                        .map_err(PayloadError::into_message)?,
                    ))
                })
                .collect::<Result<_, String>>()?,
        ))
    }

    fn scratch(label: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("mtg-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir(&p).unwrap();
        p
    }

    fn check_bundle(path: &Path, body: &str) {
        assert!(
            fs::read_dir(path).unwrap().count() == BUNDLE_FILES.len()
                && BUNDLE_FILES
                    .iter()
                    .all(|n| fs::read(path.join(n)).unwrap() == format!("{body}{n}").as_bytes())
        );
    }

    #[test]
    fn intake_failures_and_concurrent_publish() {
        assert!(
            read_line(&mut Cursor::new(b"0123456789\n"), &mut Vec::new(), 5)
                .unwrap_err()
                .contains("limit")
        );
        assert!(crate::ingest::current_manifest(crate::tests::SUPERSEDED).is_err());
        let hdr = crate::tests::sample_header().into_bytes();
        let mut acc = accepted_manifest(line_text(&hdr).unwrap()).unwrap();
        let row = [
            include_str!("../../../tests/fixtures/cards/837182db-1bf3-4a2c-bd01-1af9d9873561.json")
                .trim_end()
                .as_bytes(),
            b"\n",
        ]
        .concat();
        assert!(
            intake(Cursor::new(row), &hdr, &mut acc, 1)
                .unwrap_err()
                .starts_with("archive line 2:")
        );
        assert!(
            intake(Cursor::new(b""), &hdr, &mut acc, 1)
                .unwrap_err()
                .contains("population, size or ordered digest mismatch")
        );

        let parent = scratch("bundle-failed");
        let dest = parent.join("bundle");
        let Err(PublishError::Write(e, st)) = publish(&dest, true, |s| {
            stage(s, &BUNDLE_FILES[..3], "")?;
            Err::<((), StagedFiles), _>("interrupted".to_owned())
        }) else {
            panic!()
        };
        assert!(e == "interrupted" && fs::read_dir(st).unwrap().count() == 3);
        let tamp = publish(&dest, true, |s| {
            let st = stage(s, &BUNDLE_FILES, "")?;
            fs::write(s.join("outcomes.jsonl"), b"tampered").map_err(|e| e.to_string())?;
            Ok::<_, String>(st)
        });
        assert!(
            matches!(tamp, Err(PublishError::Destination(_)))
                && !dest.exists()
                && list_stages(&parent).unwrap().len() == 2
        );
        fs::remove_dir_all(parent).unwrap();

        use std::os::unix::fs::MetadataExt;
        let parent = scratch("bundle-race");
        let dest = parent.join("bundle");
        let foreign = create_stage(&parent, dest.file_name().unwrap()).unwrap();
        stage(&foreign, &BUNDLE_FILES, "foreign ").unwrap();
        let bar = std::sync::Barrier::new(2);
        std::thread::scope(|sc| {
            let run = || {
                publish(&dest, true, |s| {
                    let f = stage(s, &BUNDLE_FILES, "")?;
                    let ino = fs::metadata(s).unwrap().ino();
                    bar.wait();
                    Ok::<_, String>((ino, f.1))
                })
                .unwrap()
            };
            let (a, b) = (sc.spawn(run), sc.spawn(run));
            let inos = [a.join().unwrap(), b.join().unwrap()];
            assert!(inos[0] != inos[1] && inos.contains(&fs::metadata(&dest).unwrap().ino()));
        });
        check_bundle(&dest, "");
        check_bundle(&foreign, "foreign ");
        let stages = list_stages(&parent).unwrap();
        assert!(stages.len() == 2 && stages.contains(&foreign));
        check_bundle(stages.iter().find(|s| **s != foreign).unwrap(), "");
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn rows_are_equal_at_any_thread_count() {
        const UNSUPPORTED: &str =
            include_str!("../../../tests/fixtures/cards/3a30089d-cd2d-49be-9b06-7a2454117692.json");
        const UNPARSED: &str =
            include_str!("../../../tests/fixtures/cards/529ace49-c50e-4d3e-ac29-91e08af57fdc.json");
        let mut archive = fixture_archive().clone();
        archive.pins.input_records = 40;
        let archive = &archive;
        let mut rows: Vec<String> = crate::fixtures::FILES
            .iter()
            .filter(|(name, _)| name.starts_with("cards/"))
            .map(|&(_, raw)| raw)
            .filter(|raw| ![UNSUPPORTED, UNPARSED].contains(raw))
            .step_by(40)
            .take(38)
            .chain([UNSUPPORTED, UNPARSED])
            .enumerate()
            .map(|(index, raw)| {
                let (before, after) = raw.split_once("\"sourceIndex\":").unwrap();
                let after = after.trim_start_matches(|c: char| c.is_ascii_digit());
                format!("{before}\"sourceIndex\":{index}{after}")
            })
            .collect();
        let assess = |rows: &[String], threads| {
            let mut evidence = CurrentEvidence::new(archive, 0).unwrap();
            let text = Cursor::new(rows.concat());
            let hash = &mut Sha256Sink::new();
            assess_rows(text, hash, 0, &mut evidence, archive, threads)
        };
        let one = assess(&rows, 1).unwrap();
        assert_eq!(one.rows.len(), 40);
        // A new fixture shifts the sample, which may then hold other rows that don't lower.
        assert!((30..=38).contains(&one.definitions.len()));
        assert!(one == assess(&rows, 4).unwrap());
        // The first damaged line in archive order is the error.
        for index in [30, 7] {
            rows[index] = rows[index].replacen("\"sourceSha256\":\"", "\"sourceSha256\":\"0", 1);
        }
        for threads in [1, 4] {
            let error = assess(&rows, threads).unwrap_err();
            assert_eq!(
                error,
                "archive line 9: printed.P2/source: source SHA-256 mismatch"
            );
        }
    }

    const PAUSE_AT: &str = "MTG_TEST_BULK_PAUSE_AT";
    const CHILD_DEST: &str = "MTG_TEST_BULK_DEST";

    pub(super) fn publication_boundary(site: &str) {
        if std::env::var(PAUSE_AT).as_deref() == Ok(site) {
            println!("ready for SIGKILL at {site}");
            loop {
                std::thread::park();
            }
        }
    }

    #[test]
    fn publication_kill_child() {
        if let Some(out) = std::env::var_os(CHILD_DEST) {
            publish(Path::new(&out), true, |s| {
                if std::env::var(PAUSE_AT).as_deref() == Ok("mid-write") {
                    write_payload(&s.join("catalog.json"), 64, |w| {
                        w.write_all(b"partial")?;
                        w.flush()?;
                        publication_boundary("mid-write");
                        Ok(())
                    })
                    .map_err(PayloadError::into_message)?;
                    panic!();
                }
                stage(s, &BUNDLE_FILES, "")
            })
            .unwrap();
        }
    }

    #[test]
    fn sigkill_at_each_publication_boundary_leaves_retryable_output() {
        use std::{
            os::unix::process::ExitStatusExt,
            process::{Command, Stdio},
            sync::mpsc,
            time::Duration,
        };
        for site in [
            "after-mkdir",
            "mid-write",
            "after-verify",
            "before-rename",
            "after-rename",
        ] {
            let parent = scratch(site);
            let dest = parent.join("bundle");
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "bulk::tests::publication_kill_child",
                    "--nocapture",
                ])
                .env(PAUSE_AT, site)
                .env(CHILD_DEST, &dest)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let stdout = child.stdout.take().unwrap();
            let (tx, rx) = mpsc::channel();
            let rd = std::thread::spawn(move || {
                let msg = format!("ready for SIGKILL at {site}");
                tx.send(
                    BufReader::new(stdout)
                        .lines()
                        .map_while(Result::ok)
                        .any(|l| l.contains(&msg)),
                )
                .ok();
            });
            let reached = rx.recv_timeout(Duration::from_secs(15));
            child.kill().unwrap();
            let status = child.wait().unwrap();
            rd.join().unwrap();
            assert_eq!(
                (reached, status.signal(), dest.exists()),
                (Ok(true), Some(9), site == "after-rename"),
                "{site}"
            );
            if dest.exists() {
                check_bundle(&dest, "");
            }
            let stages = list_stages(&parent).unwrap();
            assert_eq!(stages.len(), usize::from(site != "after-rename"), "{site}");
            publish(&dest, true, |s| stage(s, &BUNDLE_FILES, "")).unwrap();
            check_bundle(&dest, "");
            let retained = list_stages(&parent).unwrap();
            assert!(
                retained.len() == 1 && stages.iter().all(|s| retained.contains(s)),
                "{site}"
            );
            retained.into_iter().for_each(|s| remove_stage(&s).unwrap());
            fs::remove_dir_all(parent).unwrap();
        }
    }
}
