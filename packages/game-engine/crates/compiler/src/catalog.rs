//! Offline data-manifest catalog construction. No profile admission lives here.
use crate::{CompileResult, compile_result, fixtures};
use mtg_contracts::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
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
    pub records: Vec<String>,
    pub expected_ir: String,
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

/// SHA-256 of a card file's row, without its line terminator.
fn record_sha256(raw: &str) -> String {
    sha256(raw.strip_suffix('\n').unwrap_or(raw).as_bytes())
}

/// The Oracle ID a fixture card file is named after.
fn card_id(path: &Path) -> Result<&str, String> {
    path.file_name()
        .and_then(|name| name.to_str()?.strip_suffix(".json"))
        .filter(|id| bulk_catalog::is_oracle_id(id))
        .ok_or_else(|| format!("{}: fixture card is not named by Oracle ID", path.display()))
}

/// Hashes of the embedded fixture card rows.
#[derive(Clone, Default)]
pub(crate) struct Reviewed {
    rows: BTreeSet<String>,
}
impl Reviewed {
    fn add(&mut self, path: &Path, raw: &str) -> Result<(), String> {
        card_id(path)?;
        if !self.rows.insert(record_sha256(raw)) {
            return Err(format!("{}: duplicate fixture row", path.display()));
        }
        Ok(())
    }
    pub(crate) fn contains(&self, record_sha256: &str) -> bool {
        self.rows.contains(record_sha256)
    }
}

// Each build embeds the reviewed cards. Disk catalogs cannot grant admission
// by substituting their own card bytes.
fn embedded_records(base: &str, mut reviewed: Reviewed) -> Result<Reviewed, String> {
    let dir = Path::new(base).join("cards");
    for &(name, raw) in fixtures::FILES.iter() {
        let path = Path::new(name);
        if path.parent() == Some(&dir) {
            reviewed.add(path, raw)?;
        }
    }
    Ok(reviewed)
}

pub(crate) static REVIEWED: LazyLock<Result<Reviewed, String>> =
    LazyLock::new(|| embedded_records("", Reviewed::default()));

pub(crate) fn lower_archive_fixture(
    archive: &AcceptedArchive,
    raw: &str,
) -> Result<Definition, crate::Failure> {
    let verified = crate::ingest::verify_current_fixture(raw)?;
    crate::compose::lower(archive, &verified)
}

/// Reproduce a pinned compiler witness, including records registered only for tests.
#[cfg(any(test, feature = "frozen-witness"))]
pub fn compile_frozen_witness(raw: &str) -> CompileResult {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex, OnceLock},
    };
    type Cache = Mutex<HashMap<String, Arc<OnceLock<CompileResult>>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let slot = {
        let mut map = CACHE.get_or_init(Default::default).lock().unwrap();
        map.entry(raw.to_owned())
            .or_insert_with(|| Arc::new(OnceLock::new()))
            .clone()
    };
    slot.get_or_init(|| {
        compile_result((|| {
            static WITNESSES: LazyLock<Result<Reviewed, String>> =
                LazyLock::new(|| embedded_records("witness-only", (*REVIEWED).clone()?));
            let pins = WITNESSES
                .as_ref()
                .map_err(|e| crate::invalid("manifest", e))?;
            let verified = crate::ingest::verify_pinned_fixture(raw, pins)?;
            crate::compose::lower(fixture_archive(), &verified)
        })())
    })
    .clone()
}

fn compiled(
    file: &str,
    archive: &AcceptedArchive,
    raw: &str,
    pins: &Reviewed,
) -> Result<Definition, CatalogError> {
    let result = crate::ingest::verify_pinned_fixture(raw, pins)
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
) -> Result<(CatalogManifest, Catalog), CatalogError> {
    let manifest: CatalogManifest =
        strict_read(&read(path)?).map_err(|reason| CatalogError::InvalidManifest {
            path: path.to_owned(),
            reason,
        })?;
    let base = path.parent().ok_or("manifest has no parent")?;
    let source_dir = base.parent().ok_or("catalogs directory has no parent")?;
    let archive = fixture_archive();
    let pins = REVIEWED.as_ref().map_err(Clone::clone)?;
    let mut files = BTreeSet::new();
    let mut definitions = vec![];
    for file in &manifest.records {
        let p = relative(base, file);
        if !files.insert(p.clone()) {
            return Err(format!("duplicate catalog record {file}").into());
        }
        if p.parent() != Some(&source_dir.join("cards")) {
            return Err(format!("{file}: wrong fixture path").into());
        }
        let raw = read(&p)?;
        let definition = compiled(file, archive, &raw, pins)?;
        if definition.oracle_id != card_id(&p)?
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
    catalog.validate_for_archive(archive)?;
    Ok((manifest, catalog))
}

/// Lower the embedded fixture card rows selected by an embedded manifest.
pub fn embedded_catalog(name: &str) -> Result<Catalog, CatalogError> {
    let manifest = Path::new("catalogs").join(format!("{name}.json"));
    build_with(&manifest, embedded_file).map(|(_, catalog)| catalog)
}

/// Build (and optionally write) a catalog manifest's compiled IR.
pub fn generate_catalog(path: &Path, write: bool) -> Result<serde_json::Value, CatalogError> {
    let (manifest, catalog) = build_with(path, read_file)?;
    let base = path.parent().ok_or("manifest has no parent")?;
    let expected = relative(base, &manifest.expected_ir);
    let hash = digest(&catalog)?;
    let bytes = expected_json(&manifest, &catalog)?;
    if write {
        fs::write(&expected, &bytes).map_err(|e| e.to_string())?;
    } else if read_file(&expected)? != bytes {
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

#[cfg(test)]
mod guard_tests {
    use super::*;

    #[test]
    fn manifests_lower_and_reject_malformed_inputs() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/catalogs");
        let mut manifests: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        manifests.sort();
        for path in manifests {
            let m: CatalogManifest = strict_read(&read_file(&path).unwrap()).unwrap();
            let emb = embedded_catalog(path.file_stem().unwrap().to_str().unwrap()).unwrap();
            assert!(
                !emb.definitions.is_empty()
                    && emb.definitions.len() == m.records.len()
                    && emb.schema_version == CURRENT_IR_VERSION
            );
        }

        let manifest = serde_json::json!({"schema_version":CURRENT_IR_VERSION,"output_order":"canonical",
            "records":["../cards/d21a89eb-7c5b-459a-acc7-12b20b13bf79.json","../cards/6eb7a870-b626-4326-9e4c-45193f8ce138.json"],
            "expected_ir":"unused.json"}).to_string();
        for ch in ["none", "duplicate", "missing", "record", "version"] {
            let res = build_with(Path::new("catalogs/compose.json"), |p| {
                let raw = if p == Path::new("catalogs/compose.json") {
                    manifest.clone()
                } else {
                    embedded_file(p)?
                };
                let card = "cards/d21a89eb-7c5b-459a-acc7-12b20b13bf79.json";
                if p == Path::new(card) && ch == "missing" {
                    return Err("missing card".into());
                }
                if p == Path::new(card) && ch == "record" {
                    return Ok(format!(" {raw}"));
                }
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
                Ok(raw)
            });
            assert!(
                if ch == "none" {
                    res.unwrap().1.definitions.len() == 2
                } else {
                    res.is_err()
                },
                "{ch}"
            );
        }
    }
}
