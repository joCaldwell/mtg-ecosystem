//! Offline data-manifest catalog construction. No profile admission lives here.
use crate::{CompileResult, compile_result, fixtures, ingest::Schema5Evidence};
use mtg_contracts::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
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
fn check_fixture_set(
    path: &Path,
    read: &impl Fn(&Path) -> Result<String, String>,
    registry: &[AcceptedArchive],
) -> Result<(), String> {
    let header: FixtureProvenance = strict_read(&read(path)?)?;
    if header.fixture_version != 1
        || header.rules_edition != RULES_EDITION
        || header.rules_sha256 != RULES_SHA256
    {
        return Err("unsupported fixture provenance version or rules".into());
    }
    let dir = path.parent().ok_or("provenance has no parent")?;
    if parse_archive_registry(&read(&dir.join("accepted-archives.json"))?)? != registry {
        return Err("unaccepted archive origin metadata".into());
    }
    Ok(())
}

impl FixtureRecord {
    fn parse(path: &Path, raw: &str, archive: &AcceptedArchive) -> Result<Self, String> {
        let row: Self = strict_read(raw)?;
        let name = format!("{}.json", row.oracle_id);
        if !bulk_catalog::is_oracle_id(&row.oracle_id)
            || path.file_name() != Some(name.as_ref())
            || row.file != format!("cards/{name}")
            || row.archive != archive.manifest_file
            || !bulk_catalog::is_sha256(&row.record_sha256)
        {
            return Err(format!(
                "{}: invalid fixture path, origin or hash",
                path.display()
            ));
        }
        Ok(row)
    }
}

pub(crate) type Reviewed = BTreeMap<String, FixtureRecord>;

// Each build embeds the reviewed rows in path order. Disk catalogs cannot
// grant admission by substituting their own card bytes and matching pin.
fn embedded_records(base: &str, mut pins: Reviewed) -> Result<Reviewed, String> {
    let base = Path::new(base);
    let registry = accepted_archives()?;
    check_fixture_set(&base.join("provenance.json"), &embedded_file, registry)?;
    let dir = base.join("provenance");
    for &(name, raw) in fixtures::FILES.iter() {
        let path = Path::new(name);
        if path.parent() == Some(&dir) {
            let row = FixtureRecord::parse(path, raw, &registry[0])?;
            if pins.insert(row.record_sha256.clone(), row).is_some() {
                return Err(format!("{name}: duplicate fixture hash"));
            }
        }
    }
    Ok(pins)
}

pub(crate) static REVIEWED: LazyLock<Result<Reviewed, String>> =
    LazyLock::new(|| embedded_records("", Reviewed::new()));

fn fixture_rows(dir: &Path, archive: &AcceptedArchive) -> Result<Vec<FixtureRecord>, String> {
    let names = |folder: &str| -> Result<BTreeSet<_>, String> {
        fs::read_dir(dir.join(folder))
            .map_err(|e| e.to_string())?
            .map(|e| e.map(|f| f.file_name()).map_err(|e| e.to_string()))
            .collect()
    };
    let rows = names("provenance")?;
    if rows != names("cards")? {
        return Err("fixture cards and provenance filenames differ".into());
    }
    rows.into_iter()
        .map(|name| {
            let path = dir.join("provenance").join(name);
            FixtureRecord::parse(&path, &read_file(&path)?, archive)
        })
        .collect()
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
    let verified = crate::ingest::verify_current_fixture(archive, raw)?;
    crate::compose::lower(archive, &verified)
}

/// Reproduce a pinned R7 compiler witness, including records registered only for tests.
#[cfg(any(test, feature = "frozen-witness"))]
pub fn compile_frozen_witness(header: &str, raw: &str) -> CompileResult {
    compile_frozen_witness_with_canonical(header, raw).0
}

/// Like `compile_frozen_witness`, also returning precomputed canonical JSON
/// bytes for a validated lowered definition, backed by a content-hashed disk cache.
#[cfg(any(test, feature = "frozen-witness"))]
pub fn compile_frozen_witness_with_canonical(
    header: &str,
    raw: &str,
) -> (CompileResult, Option<std::sync::Arc<[u8]>>) {
    witness_cache::get_or_compile(header, raw, || {
        compile_result((|| {
            let archive = accepted_manifest(header).map_err(|e| crate::invalid("manifest", e))?;
            static WITNESSES: LazyLock<Result<Reviewed, String>> =
                LazyLock::new(|| embedded_records("witness-only", (*REVIEWED).clone()?));
            let pins = WITNESSES
                .as_ref()
                .map_err(|e| crate::invalid("manifest", e))?;
            let verified = crate::ingest::verify_pinned_fixture(archive, raw, pins)?;
            crate::compose::lower(archive, &verified)
        })())
    })
}

#[cfg(any(test, feature = "frozen-witness"))]
mod witness_cache {
    //! Content-hashed on-disk IR cache for `compile_frozen_witness`.
    use crate::CompileResult;
    use mtg_contracts::{Definition, Sha256Sink, canonical};
    use std::{
        collections::HashMap,
        fs,
        path::{Path, PathBuf},
        sync::{
            Arc, Mutex, OnceLock,
            atomic::{AtomicU64, Ordering},
        },
    };

    pub(super) type CachedWitness = (CompileResult, Option<Arc<[u8]>>);

    fn hash_tree(dir: &Path, sink: &mut Sha256Sink) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                hash_tree(&path, sink);
            } else if matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("rs" | "toml" | "json")
            ) && let Ok(bytes) = fs::read(&path)
            {
                sink.update(path.to_string_lossy().as_bytes());
                sink.update(b"\0");
                sink.update(&bytes);
                sink.update(b"\0");
            }
        }
    }

    fn cache_dir() -> Option<&'static Path> {
        static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
        DIR.get_or_init(|| {
            if std::env::var_os("MTG_WITNESS_NO_IR_CACHE").is_some() {
                return None;
            }
            let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
            let target_dir = std::env::var_os("CARGO_TARGET_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| repo_root.join("target/engine"));
            let mut sink = Sha256Sink::new();
            sink.update(b"witness-ir-cache-v2\0");
            // Generated `oracle-ast` is ~117 MiB of Rust; use its compile-time
            // identity digests instead of reading all generated files on startup.
            sink.update(mtg_oracle_ast::printed::PRINTED_SCHEMA_SHA256.as_bytes());
            sink.update(b"\0");
            sink.update(mtg_oracle_ast::printed::PRINTED_GENERATOR_SHA256.as_bytes());
            sink.update(b"\0");
            sink.update(mtg_oracle_ast::vocab::PRINTED_VOCABULARY_SHA256.as_bytes());
            sink.update(b"\0");
            for rel in [
                "packages/game-engine/crates/compiler",
                "packages/game-engine/crates/contracts",
                "packages/game-engine/crates/de",
            ] {
                hash_tree(&repo_root.join(rel), &mut sink);
            }
            for rel in [
                "packages/game-engine/crates/oracle-ast/Cargo.toml",
                "packages/game-engine/crates/oracle-ast/src/lib.rs",
                "Cargo.lock",
                "packages/game-engine/tests/fixtures/provenance.json",
                "packages/game-engine/tests/fixtures/accepted-archives.json",
            ] {
                if let Ok(bytes) = fs::read(repo_root.join(rel)) {
                    sink.update(rel.as_bytes());
                    sink.update(b"\0");
                    sink.update(&bytes);
                    sink.update(b"\0");
                }
            }
            let fingerprint = sink.finalize_hex();
            let dir = target_dir.join("witness-ir-cache").join(&fingerprint[..16]);
            fs::create_dir_all(&dir).ok()?;
            Some(dir)
        })
        .as_deref()
    }

    fn entry_path(header: &str, raw: &str) -> Option<PathBuf> {
        let dir = cache_dir()?;
        let mut sink = Sha256Sink::new();
        sink.update(header.as_bytes());
        sink.update(b"\0");
        sink.update(raw.as_bytes());
        Some(dir.join(format!("{}.bin", sink.finalize_hex())))
    }

    fn read_entry(path: &Path) -> Option<CachedWitness> {
        let bytes = fs::read(path).ok()?;
        match bytes.split_first()? {
            (b'L', body) => {
                let def: Definition = serde_json::from_slice(body).ok()?;
                Some((
                    CompileResult::Lowered {
                        definition: Box::new(def),
                    },
                    Some(Arc::<[u8]>::from(body)),
                ))
            }
            (b'O', body) => {
                let result: CompileResult = serde_json::from_slice(body).ok()?;
                Some((result, None))
            }
            _ => None,
        }
    }

    fn write_entry(path: &Path, cached: &CachedWitness) {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let bytes = match (&cached.0, &cached.1) {
            (CompileResult::Lowered { .. }, Some(canonical_def)) => {
                let mut out = Vec::with_capacity(1 + canonical_def.len());
                out.push(b'L');
                out.extend_from_slice(canonical_def);
                out
            }
            _ => {
                let Ok(body) = serde_json::to_vec(&cached.0) else {
                    return;
                };
                let mut out = Vec::with_capacity(1 + body.len());
                out.push(b'O');
                out.extend_from_slice(&body);
                out
            }
        };
        let tmp = path.with_extension(format!(
            "tmp.{}.{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        if fs::write(&tmp, bytes).is_ok() && fs::rename(&tmp, path).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }

    pub(super) fn get_or_compile(
        header: &str,
        raw: &str,
        compile: impl FnOnce() -> CompileResult,
    ) -> CachedWitness {
        type Cache = Mutex<HashMap<(String, String), Arc<OnceLock<CachedWitness>>>>;
        static CACHE: OnceLock<Cache> = OnceLock::new();
        let slot = {
            let mut map = CACHE.get_or_init(Default::default).lock().unwrap();
            map.entry((header.to_owned(), raw.to_owned()))
                .or_insert_with(|| Arc::new(OnceLock::new()))
                .clone()
        };
        slot.get_or_init(|| {
            let path = entry_path(header, raw);
            if let Some(hit) = path.as_deref().and_then(read_entry) {
                return hit;
            }
            let result = compile();
            let canonical_bytes = match &result {
                CompileResult::Lowered { definition } => {
                    definition.validate().ok().and_then(|()| {
                        canonical(definition)
                            .ok()
                            .map(|s| Arc::<[u8]>::from(s.into_bytes()))
                    })
                }
                _ => None,
            };
            let cached = (result, canonical_bytes);
            if let Some(path) = path.as_deref() {
                write_entry(path, &cached);
            }
            cached
        })
        .clone()
    }
}

fn compiled(
    file: &str,
    archive: &AcceptedArchive,
    raw: &str,
    pins: &Reviewed,
) -> Result<Definition, CatalogError> {
    let result = crate::ingest::verify_pinned_fixture(archive, raw, pins)
        .and_then(|verified| crate::compose::lower(archive, &verified));
    match compile_result(result) {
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
    let source_dir = provenance_path.parent().ok_or("provenance has no parent")?;
    let registry = fixture_registry(&provenance_path, promotion)?;
    check_fixture_set(&provenance_path, &read, &registry)?;
    // Registration builds the proposed cut from its freshly verified staging tree.
    let staged;
    let pins = if promotion {
        staged = fixture_rows(source_dir, &registry[0])?
            .into_iter()
            .map(|row| (row.record_sha256.clone(), row))
            .collect();
        &staged
    } else {
        REVIEWED.as_ref().map_err(Clone::clone)?
    };
    let mut files = BTreeSet::new();
    let mut definitions = vec![];
    for file in &manifest.records {
        let p = relative(base, file);
        if !files.insert(p.clone()) {
            return Err(format!("duplicate catalog record {file}").into());
        }
        let pin = source_dir
            .join("provenance")
            .join(p.file_name().ok_or("missing card filename")?);
        let row = FixtureRecord::parse(&pin, &read(&pin)?, &registry[0])?;
        if relative(source_dir, &row.file) != p {
            return Err(format!("{file}: wrong fixture path").into());
        }
        let raw = read(&p)?;
        if sha256(raw.strip_suffix('\n').unwrap_or(&raw).as_bytes()) != row.record_sha256 {
            return Err(format!("{file}: record hash mismatch").into());
        }
        let header = read(&relative(source_dir, &row.archive))?;
        let archive = registered_manifest(&header, &registry)?;
        let definition = compiled(file, archive, &raw, pins)?;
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
/// to its original line, including whitespace and the line terminator.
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
    check_fixture_set(provenance_path, &read_file, registry)?;
    let mut rows = BTreeMap::new();
    for row in fixture_rows(dir, accepted)? {
        let number = row
            .archive_line
            .ok_or_else(|| format!("{}: missing archive_line", row.file))?;
        if number < 2 || rows.insert(number, row).is_some() {
            return Err("invalid or duplicate archive_line".into());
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
        serde_json::json!({"archive_sha256":expected_hash,"manifest":accepted.manifest_file,"verified_records":count,"other_origin_records":0}),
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
    check_fixture_set(provenance_path, &read_file, registry)?;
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
            if !bulk_catalog::is_oracle_id(id) {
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
        let pin = dir.join("provenance").join(format!("{id}.json"));
        if dir.join(&file).exists() || pin.exists() {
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
        let row = FixtureRecord {
            file: file.to_owned(),
            oracle_id: id.clone(),
            record_sha256: record_hash,
            source_sha256,
            ast_sha256,
            archive: accepted.manifest_file.clone(),
            archive_line: Some(line_number),
        };
        let mut bytes = serde_json::to_vec(&row).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        outputs.push((pin, bytes));
        report.push(
            serde_json::json!({"name":name,"oracle_id":id,"archive_line":line_number,"file":file}),
        );
        outputs.push((dir.join(file), raw));
    }
    // All selectors, identities, hashes and collisions are checked before writes.
    fs::create_dir_all(dir.join("cards")).map_err(|e| e.to_string())?;
    fs::create_dir_all(dir.join("provenance")).map_err(|e| e.to_string())?;
    for (path, bytes) in outputs {
        fs::write(path, bytes).map_err(|e| e.to_string())?;
    }
    Ok(serde_json::json!({"archive_sha256":expected_hash,"extracted":report}))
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
                    if p == Path::new("provenance/d21a89eb-7c5b-459a-acc7-12b20b13bf79.json") {
                        match ch {
                            "missing" => return Err("missing pin".into()),
                            "record" => v["record_sha256"] = "0".repeat(64).into(),
                            "identity" => v["oracle_id"] = "wrong".into(),
                            "archive" => v["archive"] = "unknown.json".into(),
                            _ => {}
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
            let pin = s.join(format!("provenance/{id}.json"));
            let mut p: FixtureRecord = strict_read(&read_file(&pin).unwrap()).unwrap();
            match ch {
                "terminator" => fs::write(
                    s.join(rep["extracted"][0]["file"].as_str().unwrap()),
                    [raw.as_slice(), b"\n"].concat(),
                )
                .unwrap(),
                "line" => p.archive_line = Some(1),
                "missing_line" => p.archive_line = None,
                "past_end" => p.archive_line = Some(3),
                "identity" => p.oracle_id = "wrong".into(),
                "record_hash" => p.record_sha256 = "0".repeat(64),
                "file_hash" => acc.file_sha256 = "0".repeat(64),
                "origin" => p.archive = "archive-manifest-current.json".into(),
                _ => {}
            }
            fs::write(&pin, serde_json::to_vec(&p).unwrap()).unwrap();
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
