//! Offline data-manifest catalog construction. No profile admission lives here.
use crate::{
    CompileResult, compile_result, fixtures,
    ingest::{Schema5Evidence, verify_current_fixture},
};
use mtg_contracts::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CatalogError {
    InvalidManifest {
        path: PathBuf,
        reason: String,
    },
    InvalidData {
        reason: String,
    },
    UnsupportedSource {
        file: String,
        path: String,
        reason: String,
    },
    InvalidSource {
        file: String,
        path: String,
        reason: String,
    },
}
impl From<String> for CatalogError {
    fn from(reason: String) -> Self {
        Self::InvalidData { reason }
    }
}
impl From<&str> for CatalogError {
    fn from(reason: &str) -> Self {
        reason.to_owned().into()
    }
}
impl std::fmt::Display for CatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            serde_json::to_string(self).map_err(|_| std::fmt::Error)?
        )
    }
}
impl std::error::Error for CatalogError {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogManifest {
    pub schema_version: u32,
    pub output_order: OutputOrder,
    pub provenance: String,
    pub records: Vec<String>,
    pub expected_ir: String,
    pub expected_digest: String,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputOrder {
    Sorted,
    Struct,
    Canonical,
}
fn expected_json(manifest: &CatalogManifest, catalog: &Catalog) -> Result<String, String> {
    let json = match manifest.output_order {
        OutputOrder::Sorted => {
            serde_json::to_string_pretty(&serde_json::to_value(catalog).map_err(|e| e.to_string())?)
        }
        OutputOrder::Struct => serde_json::to_string_pretty(catalog),
        OutputOrder::Canonical => return Ok(format!("{}\n", canonical(catalog)?)),
    }
    .map_err(|e| e.to_string())?;
    Ok(format!("{json}\n"))
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureProvenance {
    pub fixture_version: u32,
    pub rules_edition: String,
    pub rules_sha256: String,
    pub records: Vec<FixtureRecord>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureRecord {
    pub file: String,
    pub oracle_id: String,
    pub record_sha256: String,
    pub source_sha256: String,
    pub ast_sha256: Option<String>,
    pub archive: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_line: Option<usize>,
}
fn relative(base: &Path, name: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for c in base.join(name).components() {
        match c {
            Component::ParentDir if out.file_name().is_some_and(|n| n != "..") => {
                out.pop();
            }
            Component::CurDir => {}
            _ => out.push(c.as_os_str()),
        }
    }
    out
}
fn read_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}
fn embedded_file(path: &Path) -> Result<String, String> {
    fixtures::FILES
        .iter()
        .find(|(name, _)| Path::new(name) == path)
        .map(|(_, raw)| (*raw).to_owned())
        .ok_or_else(|| format!("missing embedded data {}", path.display()))
}
fn origin_registry(
    raw: &str,
    registered: &[AcceptedArchive],
) -> Result<Vec<AcceptedArchive>, String> {
    let origins: Vec<AcceptedArchive> = strict_read(raw)?;
    let mut seen = BTreeSet::new();
    for origin in &origins {
        let mut metadata = origin.clone();
        metadata.record_sha256.clear();
        let matches = registered.iter().any(|accepted| {
            let mut accepted = accepted.clone();
            accepted.record_sha256.clear();
            accepted == metadata
        });
        if !matches || !seen.insert(&origin.manifest_sha256) {
            return Err("unaccepted or duplicate archive origin metadata".into());
        }
        for hash in &origin.record_sha256 {
            if hash.len() != 64
                || !hash
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err("invalid origin record SHA-256".into());
            }
        }
    }
    Ok(origins)
}

// Offline promotion verifies a replacement for the embedded predecessor.
fn fixture_registry(
    provenance: &Path,
    promotion: bool,
) -> Result<std::borrow::Cow<'static, [AcceptedArchive]>, String> {
    let embedded = accepted_archives()?;
    if !promotion {
        return Ok(embedded.into());
    }
    let dir = provenance.parent().ok_or("provenance has no parent")?;
    let proposed = parse_archive_registry(&read_file(&dir.join("accepted-archives.json"))?)?;
    let predecessor = &embedded[0];
    let new = &proposed[0];
    if new.baseline.cut == "r7"
        && new.baseline.manifest_sha256 == predecessor.manifest_sha256
        && new.baseline.file_sha256 == predecessor.file_sha256
        && new.manifest_sha256 != predecessor.manifest_sha256
        && new.file_sha256 != predecessor.file_sha256
    {
        return Ok(proposed.into());
    }
    Err("promotion requires a fresh R7 archive based on the embedded registration".into())
}

pub(crate) fn lower_archive_fixture(
    archive: &AcceptedArchive,
    raw: &str,
) -> Result<Definition, crate::Failure> {
    let verified = verify_current_fixture(archive, raw)?;
    crate::compose::lower(archive, &verified)
}

/// Reproduce a pinned R7 compiler witness, including records registered only for tests.
#[cfg(any(test, feature = "frozen-witness"))]
pub fn compile_frozen_witness(header: &str, raw: &str) -> CompileResult {
    compile_result((|| {
        let archive = accepted_manifest(header).map_err(|e| crate::invalid("manifest", e))?;
        let digest = sha256(raw.strip_suffix('\n').unwrap_or(raw).as_bytes());
        if archive.record_sha256.contains(&digest) {
            return lower_archive_fixture(archive, raw);
        }
        let witnesses = origin_registry(
            include_str!("../../../tests/fixtures/witness-only/accepted-archives.json"),
            std::slice::from_ref(archive),
        )
        .map_err(|e| crate::invalid("manifest", e))?;
        let [witness_archive] = witnesses.as_slice() else {
            return Err(crate::invalid("manifest", "expected one witness archive"));
        };
        lower_archive_fixture(witness_archive, raw)
    })())
}

fn compiled(file: &str, archive: &AcceptedArchive, raw: &str) -> Result<Definition, CatalogError> {
    match compile_result(lower_archive_fixture(archive, raw)) {
        CompileResult::Lowered { definition } => Ok(*definition),
        CompileResult::Unsupported { path, reason } => Err(CatalogError::UnsupportedSource {
            file: file.to_owned(),
            path,
            reason,
        }),
        CompileResult::Invalid { path, reason } => Err(CatalogError::InvalidSource {
            file: file.to_owned(),
            path,
            reason,
        }),
    }
}

fn build_with(
    path: &Path,
    read: impl Fn(&Path) -> Result<String, String>,
    promotion: bool,
) -> Result<(CatalogManifest, Catalog), CatalogError> {
    let manifest: CatalogManifest =
        strict_read(&read(path)?).map_err(|reason| CatalogError::InvalidManifest {
            path: path.to_owned(),
            reason,
        })?;
    let base = path.parent().ok_or("manifest has no parent")?;
    let provenance_path = relative(base, &manifest.provenance);
    let provenance: FixtureProvenance = strict_read(&read(&provenance_path)?)?;
    if provenance.fixture_version != 1
        || provenance.rules_edition != RULES_EDITION
        || provenance.rules_sha256 != RULES_SHA256
    {
        return Err("unsupported fixture provenance version or rules".into());
    }
    let source_dir = provenance_path.parent().ok_or("provenance has no parent")?;
    let registry = fixture_registry(&provenance_path, promotion)?;
    let origins = origin_registry(
        &read(&source_dir.join("accepted-archives.json"))?,
        &registry,
    )?;
    let mut witnesses = std::collections::BTreeMap::new();
    for row in &provenance.records {
        if witnesses
            .insert(relative(source_dir, &row.file), row)
            .is_some()
        {
            return Err(format!("duplicate provenance file {}", row.file).into());
        }
    }
    let mut files = BTreeSet::new();
    let mut definitions = vec![];
    for file in &manifest.records {
        let p = relative(base, file);
        if !files.insert(p.clone()) {
            return Err(format!("duplicate catalog record {file}").into());
        }
        let row = witnesses
            .get(&p)
            .ok_or_else(|| format!("missing provenance for {file}"))?;
        let raw = read(&p)?;
        if sha256(raw.trim_end().as_bytes()) != row.record_sha256 {
            return Err(format!("{file}: record hash mismatch").into());
        }
        let header = read(&relative(source_dir, &row.archive))?;
        let archive = registered_manifest(&header, &registry)?;
        if archive.manifest_file != row.archive {
            return Err(format!("{file}: archive name mismatch").into());
        }
        if !origins.iter().any(|a| {
            a.manifest_sha256 == archive.manifest_sha256
                && a.record_sha256.contains(&row.record_sha256)
        }) {
            return Err(format!(
                "{file}: record bytes are not pinned to the labelled archive origin"
            )
            .into());
        }
        let definition = compiled(file, archive, &raw)?;
        if definition.oracle_id != row.oracle_id
            || definition.provenance.source_sha256 != row.source_sha256
            || Some(definition.provenance.ast_sha256.as_str()) != row.ast_sha256.as_deref()
            || definition.provenance.archive_manifest_sha256 != archive.manifest_sha256
        {
            return Err(format!("{file}: provenance identity mismatch").into());
        }
        definitions.push(definition);
    }
    definitions.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let catalog = Catalog {
        schema_version: manifest.schema_version,
        rules_edition: RULES_EDITION.into(),
        rules_sha256: RULES_SHA256.into(),
        definitions,
    };
    catalog.validate_for_archive(&registry[0])?;
    Ok((manifest, catalog))
}
/// Lower the pinned source rows selected by an embedded manifest.
pub fn embedded_catalog(name: &str) -> Result<Catalog, CatalogError> {
    let manifest = Path::new("catalogs").join(format!("{name}.json"));
    build_with(&manifest, embedded_file, false).map(|(_, catalog)| catalog)
}

/// Without --write this is a check, including exact expected JSON bytes.
/// The digest hashes canonical IR; the manifest selects the fixture encoding.
pub fn generate_catalog(path: &Path, write: bool) -> Result<serde_json::Value, CatalogError> {
    generate_with(path, write, false)
}

/// Rebuild catalog goldens inside the staged replacement before installation.
pub fn generate_promotion_catalog(path: &Path) -> Result<serde_json::Value, CatalogError> {
    generate_with(path, true, true)
}

fn generate_with(
    path: &Path,
    write: bool,
    promotion: bool,
) -> Result<serde_json::Value, CatalogError> {
    let (manifest, catalog) = build_with(path, read_file, promotion)?;
    let base = path.parent().ok_or("manifest has no parent")?;
    let expected = relative(base, &manifest.expected_ir);
    let digest_path = relative(base, &manifest.expected_digest);
    let hash = digest(&catalog)?;
    let bytes = expected_json(&manifest, &catalog)?;
    if write {
        fs::write(&expected, &bytes).map_err(|e| e.to_string())?;
        fs::write(&digest_path, &hash).map_err(|e| e.to_string())?;
    } else if read_file(&expected)? != bytes || read_file(&digest_path)? != hash {
        return Err(format!(
            "generated catalog differs: {} ({} definitions, SHA-256 {hash}); use --write",
            path.display(),
            catalog.definitions.len()
        )
        .into());
    }
    Ok(
        serde_json::json!({"manifest":path,"definitions":catalog.definitions.len(),"schema_version":catalog.schema_version,"sha256":hash,"expected_ir":expected,"written":write}),
    )
}

/// Verify the full archive pin and compare every provenance row for this origin
/// to its original line, including whitespace and the line terminator. Other
/// accepted origins are reported separately, never claimed as verified.
pub fn verify_fixture_archive(
    archive_path: &Path,
    provenance_path: &Path,
    promotion: bool,
) -> Result<serde_json::Value, CatalogError> {
    use std::io::{BufRead, BufReader};
    let mut reader = BufReader::new(fs::File::open(archive_path).map_err(|e| e.to_string())?);
    let mut header = Vec::new();
    reader
        .read_until(b'\n', &mut header)
        .map_err(|e| e.to_string())?;
    let registry = fixture_registry(provenance_path, promotion)?;
    let accepted = registered_manifest(
        std::str::from_utf8(&header).map_err(|e| e.to_string())?,
        &registry,
    )?;
    verify_archive_with(reader, &header, accepted, provenance_path, &registry).map_err(Into::into)
}
fn verify_archive_with(
    mut reader: impl std::io::BufRead,
    header: &[u8],
    accepted: &AcceptedArchive,
    provenance_path: &Path,
    registry: &[AcceptedArchive],
) -> Result<serde_json::Value, String> {
    use sha2::{Digest, Sha256};
    let expected_hash = &accepted.file_sha256;
    let dir = provenance_path.parent().ok_or("provenance has no parent")?;
    if fs::read(dir.join(&accepted.manifest_file)).map_err(|e| e.to_string())? != header {
        return Err("fixture manifest differs from raw archive header".into());
    }
    let provenance: FixtureProvenance = strict_read(&read_file(provenance_path)?)?;
    if provenance.fixture_version != 1
        || provenance.rules_edition != RULES_EDITION
        || provenance.rules_sha256 != RULES_SHA256
    {
        return Err("unsupported fixture provenance version or rules".into());
    }
    let origins = origin_registry(&read_file(&dir.join("accepted-archives.json"))?, registry)?;
    let origin = origins
        .iter()
        .find(|a| a.manifest_sha256 == accepted.manifest_sha256)
        .ok_or("missing accepted archive origin")?;
    let mut rows = BTreeMap::new();
    for row in provenance
        .records
        .iter()
        .filter(|r| r.archive == accepted.manifest_file)
    {
        let number = row
            .archive_line
            .ok_or_else(|| format!("{}: missing archive_line", row.file))?;
        if number < 2 || rows.insert(number, row).is_some() {
            return Err("invalid or duplicate archive_line".into());
        }
        if !origin.record_sha256.contains(&row.record_sha256) {
            return Err(format!(
                "{}: record bytes are not pinned to the labelled archive origin",
                row.file
            ));
        }
    }
    if rows.is_empty() {
        return Err("no provenance records for this archive".into());
    }
    let count = rows.len();
    let mut hash = Sha256::new();
    hash.update(header);
    let mut evidence = Schema5Evidence::new(accepted, header.len())?;
    let mut line = Vec::new();
    let mut number = 1usize;
    loop {
        line.clear();
        if reader
            .read_until(b'\n', &mut line)
            .map_err(|e| e.to_string())?
            == 0
        {
            break;
        }
        number = number.checked_add(1).ok_or("archive line count overflow")?;
        hash.update(&line);
        let raw = std::str::from_utf8(&line).map_err(|e| e.to_string())?;
        let verified = evidence.record(
            raw.strip_suffix('\n').ok_or("schema-5 row is missing LF")?,
            line.len(),
            number,
        )?;
        if let Some(row) = rows.remove(&number) {
            let raw = fs::read(dir.join(&row.file)).map_err(|e| format!("{}: {e}", row.file))?;
            if raw != line {
                return Err(format!(
                    "{}: archive line {number} differs from fixture bytes",
                    row.file
                ));
            }
            let line = std::str::from_utf8(&raw).map_err(|e| e.to_string())?;
            let provenance_agrees = verified.origin.oracle_identity == row.oracle_id
                && verified.origin.source_sha256 == row.source_sha256
                && verified.ast_sha256 == row.ast_sha256;
            if sha256(line.trim_end().as_bytes()) != row.record_sha256 || !provenance_agrees {
                return Err(format!("{}: provenance identity/hash mismatch", row.file));
            }
        }
    }
    if format!("{:x}", hash.finalize()) != *expected_hash {
        return Err("archive file SHA-256 mismatch".into());
    }
    evidence.finish()?;
    if !rows.is_empty() {
        return Err("archive_line is beyond end of archive".into());
    }
    Ok(
        serde_json::json!({"archive_sha256":expected_hash,"manifest":accepted.manifest_file,"verified_records":count,"other_origin_records":provenance.records.len()-count}),
    )
}

/// Select exact names or Oracle IDs, verify the entire accepted JSONL, then
/// copy its raw lines (including their original line terminators) unchanged.
pub fn extract_fixture_records(
    archive_path: &Path,
    provenance_path: &Path,
    selectors: &[String],
    promotion: bool,
) -> Result<serde_json::Value, String> {
    use std::io::{BufRead, BufReader};
    if selectors.is_empty() {
        return Err("select at least one exact name or Oracle ID".into());
    }
    let mut reader = BufReader::new(fs::File::open(archive_path).map_err(|e| e.to_string())?);
    let mut line = Vec::new();
    reader
        .read_until(b'\n', &mut line)
        .map_err(|e| e.to_string())?;
    let header = std::str::from_utf8(&line).map_err(|e| e.to_string())?;
    let registry = fixture_registry(provenance_path, promotion)?;
    let accepted = registered_manifest(header, &registry)?;
    extract_verified(
        reader,
        line,
        accepted,
        provenance_path,
        selectors,
        &registry,
    )
}
fn extract_verified(
    mut reader: impl std::io::BufRead,
    header_bytes: Vec<u8>,
    accepted: &AcceptedArchive,
    provenance_path: &Path,
    selectors: &[String],
    registry: &[AcceptedArchive],
) -> Result<serde_json::Value, String> {
    use sha2::{Digest, Sha256};
    let header = std::str::from_utf8(&header_bytes).map_err(|e| e.to_string())?;
    let mut line = header_bytes.clone();
    let expected_hash = &accepted.file_sha256;
    let mut hash = Sha256::new();
    hash.update(&line);
    let mut evidence = Schema5Evidence::new(accepted, line.len())?;
    let dir = provenance_path.parent().ok_or("provenance has no parent")?;
    if read_file(&dir.join(&accepted.manifest_file))? != header {
        return Err("fixture manifest differs from raw archive header".into());
    }
    let mut provenance: FixtureProvenance = strict_read(&read_file(provenance_path)?)?;
    let origins_path = dir.join("accepted-archives.json");
    let mut origins = origin_registry(&read_file(&origins_path)?, registry)?;
    if provenance.fixture_version != 1
        || provenance.rules_edition != RULES_EDITION
        || provenance.rules_sha256 != RULES_SHA256
    {
        return Err("unsupported fixture provenance version or rules".into());
    }
    let mut selected = std::collections::BTreeMap::new();
    let mut hits = vec![0usize; selectors.len()];
    let mut number = 1usize;
    loop {
        line.clear();
        if reader
            .read_until(b'\n', &mut line)
            .map_err(|e| e.to_string())?
            == 0
        {
            break;
        }
        number += 1;
        hash.update(&line);
        let raw = std::str::from_utf8(&line).map_err(|e| e.to_string())?;
        let verified = evidence.record(
            raw.strip_suffix('\n').ok_or("schema-5 row is missing LF")?,
            line.len(),
            number,
        )?;
        let name = verified.source["name"]
            .as_str()
            .ok_or("missing source name")?;
        let id = &verified.origin.oracle_identity;
        let mut matches = false;
        for (selector, count) in selectors.iter().zip(&mut hits) {
            if selector == id || selector == name {
                *count += 1;
                matches = true;
            }
        }
        if matches {
            // Oracle IDs provide collision-free fixture filenames regardless of
            // punctuation, Unicode, or duplicate human-readable names.
            if id.len() != 36 || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
                return Err("invalid Oracle ID filename".into());
            }
            selected.insert(
                id.to_owned(),
                (
                    number,
                    name.to_owned(),
                    line.clone(),
                    verified.origin.source_sha256,
                    verified.ast_sha256,
                ),
            );
        }
    }
    if format!("{:x}", hash.finalize()) != *expected_hash {
        return Err("archive file SHA-256 mismatch; no fixtures written".into());
    }
    evidence.finish()?;
    for (selector, count) in selectors.iter().zip(hits) {
        if count != 1 {
            return Err(format!(
                "selector {selector:?}: expected exactly one record, found {count}; no fixtures written"
            ));
        }
    }
    let mut outputs = vec![];
    let mut report = vec![];
    for (id, (line_number, name, raw, source_sha256, ast_sha256)) in selected {
        let file = format!("cards/{id}.json");
        if dir.join(&file).exists()
            || provenance.records.iter().any(|r| {
                r.file == file || (r.oracle_id == id && r.archive == accepted.manifest_file)
            })
        {
            return Err(format!(
                "fixture/provenance already exists for {id}; no fixtures written"
            ));
        }
        let record_hash = sha256(
            std::str::from_utf8(&raw)
                .map_err(|e| e.to_string())?
                .trim_end()
                .as_bytes(),
        );
        let origin = origins
            .iter_mut()
            .find(|a| a.manifest_sha256 == accepted.manifest_sha256)
            .ok_or("missing accepted archive origin")?;
        origin.record_sha256.insert(record_hash.clone());
        provenance.records.push(FixtureRecord {
            file: file.to_owned(),
            oracle_id: id.clone(),
            record_sha256: record_hash,
            source_sha256,
            ast_sha256,
            archive: accepted.manifest_file.clone(),
            archive_line: Some(line_number),
        });
        report.push(
            serde_json::json!({"name":name,"oracle_id":id,"archive_line":line_number,"file":file}),
        );
        outputs.push((dir.join(file), raw));
    }
    // All selectors, identities, hashes and collisions are checked before writes.
    fs::create_dir_all(dir.join("cards")).map_err(|e| e.to_string())?;
    for (path, bytes) in outputs {
        fs::write(path, bytes).map_err(|e| e.to_string())?;
    }
    fs::write(
        &origins_path,
        format!(
            "{}\n",
            serde_json::to_string_pretty(&origins).map_err(|e| e.to_string())?
        ),
    )
    .map_err(|e| e.to_string())?;
    fs::write(provenance_path, provenance_text(&provenance)?).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({"archive_sha256":expected_hash,"extracted":report}))
}

/// `provenance.json` as tracked: a pretty header and one record per line, so
/// a registration or witness addition diffs only the rows it changes.
fn provenance_text(provenance: &FixtureProvenance) -> Result<String, String> {
    /// One-line JSON with `", "` and `": "` separators.
    struct Spaced;
    impl serde_json::ser::Formatter for Spaced {
        fn begin_object_key<W: ?Sized + std::io::Write>(
            &mut self,
            writer: &mut W,
            first: bool,
        ) -> std::io::Result<()> {
            writer.write_all(if first { b"" } else { b", " })
        }
        fn begin_object_value<W: ?Sized + std::io::Write>(
            &mut self,
            writer: &mut W,
        ) -> std::io::Result<()> {
            writer.write_all(b": ")
        }
    }
    let mut rows = vec![];
    for record in &provenance.records {
        let mut row = b"    ".to_vec();
        record
            .serialize(&mut serde_json::Serializer::with_formatter(
                &mut row, Spaced,
            ))
            .map_err(|e| e.to_string())?;
        rows.push(String::from_utf8(row).map_err(|e| e.to_string())?);
    }
    let records = if rows.is_empty() {
        "[]".to_owned()
    } else {
        format!("[\n{}\n  ]", rows.join(",\n"))
    };
    let text = |value: &str| serde_json::to_string(value).map_err(|e| e.to_string());
    Ok(format!(
        "{{\n  \"fixture_version\": {},\n  \"rules_edition\": {},\n  \"rules_sha256\": {},\n  \"records\": {records}\n}}\n",
        provenance.fixture_version,
        text(&provenance.rules_edition)?,
        text(&provenance.rules_sha256)?,
    ))
}

#[cfg(test)]
mod guard_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn manifests_base_ir_rejections_and_archive_pin_checks() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/catalogs");
        let mut manifests: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        manifests.sort();
        assert_eq!(
            manifests
                .iter()
                .map(|p| p.file_stem().unwrap().to_str().unwrap())
                .collect::<Vec<_>>(),
            ["action", "base", "composition", "match", "witness"]
        );
        for path in manifests {
            let m: CatalogManifest = strict_read(&read_file(&path).unwrap()).unwrap();
            let rep = generate_catalog(&path, false).unwrap();
            let emb = embedded_catalog(path.file_stem().unwrap().to_str().unwrap()).unwrap();
            assert!(
                !emb.definitions.is_empty()
                    && digest(&emb).unwrap() == rep["sha256"]
                    && rep["definitions"] == m.records.len()
                    && rep["schema_version"] == CURRENT_IR_VERSION
            );
        }

        let base = embedded_catalog("base").unwrap();
        assert_eq!(
            serde_json::to_value(&base).unwrap(),
            serde_json::from_str::<serde_json::Value>(include_str!(
                "../../../tests/fixtures/expected-ir.json"
            ))
            .unwrap()
        );
        let cr_spell = serde_json::json!({"timing":"main_phase","resolution":"permanent","functioning_zone":"stack","targets":[],"instructions":[]});
        for d in &base.definitions {
            match d.characteristics.kind {
                CardKind::Creature => assert!(
                    serde_json::to_value(d).unwrap()["spell"] == cr_spell
                        && d.capabilities.contains(&Capability::CastCreatureV1)
                ),
                CardKind::Land => {
                    assert!(d.spell.is_none() && d.capabilities.contains(&Capability::LandPlayV1))
                }
                _ => {}
            }
        }

        let manifest = serde_json::json!({"schema_version":CURRENT_IR_VERSION,"output_order":"canonical","provenance":"../provenance.json",
            "records":["../cards/d21a89eb-7c5b-459a-acc7-12b20b13bf79.json","../cards/6eb7a870-b626-4326-9e4c-45193f8ce138.json"],
            "expected_ir":"unused.json","expected_digest":"unused.sha256"}).to_string();
        for ch in [
            "none",
            "duplicate",
            "missing",
            "record",
            "identity",
            "archive",
            "header",
            "version",
        ] {
            let res = build_with(
                Path::new("catalogs/compose.json"),
                |p| {
                    let raw = if p == Path::new("catalogs/compose.json") {
                        manifest.clone()
                    } else {
                        embedded_file(p)?
                    };
                    let mut v: serde_json::Value = strict_read(&raw)?;
                    if p == Path::new("catalogs/compose.json") {
                        if ch == "duplicate" {
                            let f = v["records"][0].clone();
                            v["records"].as_array_mut().unwrap().push(f);
                        }
                        if ch == "version" {
                            v["schema_version"] = 2.into();
                        }
                        return Ok(v.to_string());
                    }
                    if p == Path::new("provenance.json") {
                        let rows = v["records"].as_array_mut().unwrap();
                        let f = "cards/d21a89eb-7c5b-459a-acc7-12b20b13bf79.json";
                        if ch == "missing" {
                            rows.retain(|r| r["file"] != f);
                        }
                        if let Some(r) = rows.iter_mut().find(|r| r["file"] == f) {
                            match ch {
                                "record" => r["record_sha256"] = "0".repeat(64).into(),
                                "identity" => r["oracle_id"] = "wrong".into(),
                                "archive" => r["archive"] = "unknown.json".into(),
                                _ => {}
                            }
                        }
                        return Ok(v.to_string());
                    }
                    if p == Path::new(crate::fixtures::CURRENT_HEADER_FILE) && ch == "header" {
                        v["schemaVersion"] = 3.into();
                        return Ok(v.to_string());
                    }
                    Ok(raw)
                },
                false,
            );
            assert!(
                if ch == "none" {
                    res.unwrap().1.definitions.len() == 2
                } else {
                    res.is_err()
                },
                "{ch}"
            );
        }

        use serde_json::value::RawValue;
        const HDR: &str = crate::tests::CURRENT;
        let mut fields: BTreeMap<String, Box<RawValue>> = strict_read(include_str!(
            "../../../tests/fixtures/cards/b2c6aa39-2d2a-459c-a555-fb48ba993373.json"
        ))
        .unwrap();
        fields.insert(
            "sourceIndex".into(),
            RawValue::from_string("0".into()).unwrap(),
        );
        let src: serde_json::Value = strict_read(fields["source"].get()).unwrap();
        let id: String = strict_read(fields["oracleIdentity"].get()).unwrap();
        let printed = fields.get("printedSha256").map_or("excluded".into(), |r| {
            strict_read::<String>(r.get()).unwrap()
        });
        let raw = format!("{}\n", serde_json::to_string(&fields).unwrap()).into_bytes();
        let mut base = accepted_manifest(HDR).unwrap().clone();
        base.file_sha256 = sha256(&[HDR.as_bytes(), &raw].concat());
        (
            base.pins.file_bytes,
            base.pins.max_line_bytes,
            base.pins.input_records,
            base.pins.name_catalog_names,
        ) = (
            (HDR.len() + raw.len()) as u64,
            HDR.len().max(raw.len()),
            1,
            1,
        );
        base.pins.canonical_records_sha256 =
            sha256(format!("{}\n", fields["source"].get()).as_bytes());
        base.pins.printed_records_sha256 = sha256(format!("0\t{id}\t{printed}\n").as_bytes());
        base.pins.name_catalog_sha256 =
            sha256(format!("{}\n", src["name"].as_str().unwrap()).as_bytes());

        let accepted = accepted_archives().unwrap();
        let empty = serde_json::to_vec(&FixtureProvenance {
            fixture_version: 1,
            rules_edition: RULES_EDITION.into(),
            rules_sha256: RULES_SHA256.into(),
            records: vec![],
        })
        .unwrap();
        for (i, ch) in [
            "none",
            "terminator",
            "line",
            "missing_line",
            "past_end",
            "identity",
            "record_hash",
            "file_hash",
            "origin",
        ]
        .into_iter()
        .enumerate()
        {
            let s = std::env::temp_dir().join(format!("mtg-catalog-{}-{i}", std::process::id()));
            let _ = fs::remove_dir_all(&s);
            fs::create_dir(&s).unwrap();
            let mut acc = base.clone();
            fs::write(s.join(&acc.manifest_file), HDR.as_bytes()).unwrap();
            fs::write(
                s.join("accepted-archives.json"),
                serde_json::to_vec(accepted).unwrap(),
            )
            .unwrap();
            let path = s.join("provenance.json");
            fs::write(&path, &empty).unwrap();
            let rep = extract_verified(
                Cursor::new(&raw),
                HDR.as_bytes().to_vec(),
                &acc,
                &path,
                &["Island".into()],
                accepted,
            )
            .unwrap();
            let mut p: FixtureProvenance = strict_read(&read_file(&path).unwrap()).unwrap();
            match ch {
                "terminator" => fs::write(
                    s.join(rep["extracted"][0]["file"].as_str().unwrap()),
                    [raw.as_slice(), b"\n"].concat(),
                )
                .unwrap(),
                "line" => p.records[0].archive_line = Some(1),
                "missing_line" => p.records[0].archive_line = None,
                "past_end" => p.records[0].archive_line = Some(3),
                "identity" => p.records[0].oracle_id = "wrong".into(),
                "record_hash" => p.records[0].record_sha256 = "0".repeat(64),
                "file_hash" => acc.file_sha256 = "0".repeat(64),
                "origin" => p.records[0].archive = "archive-manifest-current.json".into(),
                _ => {}
            }
            fs::write(&path, serde_json::to_vec(&p).unwrap()).unwrap();
            let v = verify_archive_with(Cursor::new(&raw), HDR.as_bytes(), &acc, &path, accepted);
            let _ = fs::remove_dir_all(&s);
            assert!(
                if ch == "none" {
                    v.unwrap()["verified_records"] == 1
                } else {
                    v.is_err()
                },
                "{ch}"
            );
        }
    }
}
