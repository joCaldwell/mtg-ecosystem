//! On-demand fixture catalog loading.
//!
//! Binaries that link `mtg-compiler` (`mtg-server`, `mtg-sim`, `mtg-env`,
//! `mtg-witness`) install an in-memory provider via [`install_catalog_provider`].
//! Test crates that stay decoupled from `mtg-compiler` (`mtg-core-tests`) fall
//! back to `generated/catalogs/<name>.json`, building all five catalogs on
//! demand with `mtg-catalog build --all` whenever missing or older than the
//! compiler/contract/fixture sources.
use mtg_contracts::{Catalog, canonical};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    process::Command,
    sync::{Mutex, OnceLock},
    time::UNIX_EPOCH,
};

pub type CatalogProvider = fn(&str) -> Result<Catalog, String>;

static PROVIDER: OnceLock<CatalogProvider> = OnceLock::new();

/// Install an in-memory fixture catalog provider (idempotent).
pub fn install_catalog_provider(provider: CatalogProvider) {
    let _ = PROVIDER.set(provider);
}

fn cache_slot(name: &str) -> &'static OnceLock<(Catalog, String)> {
    static SLOTS: OnceLock<Mutex<BTreeMap<String, &'static OnceLock<(Catalog, String)>>>> =
        OnceLock::new();
    let mut map = SLOTS.get_or_init(Default::default).lock().unwrap();
    *map.entry(name.to_owned())
        .or_insert_with(|| Box::leak(Box::new(OnceLock::new())))
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

fn dir_stamp(root: &Path, dirs: &[&str]) -> (String, u128) {
    let mut entries = Vec::new();
    let mut max_mtime = 0u128;
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, u64, u128)>, max_mtime: &mut u128) {
        let Ok(read) = fs::read_dir(dir) else {
            return;
        };
        for entry in read.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out, max_mtime);
            } else if let Ok(meta) = entry.metadata() {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                if mtime > *max_mtime {
                    *max_mtime = mtime;
                }
                let rel = path
                    .strip_prefix(base)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned();
                out.push((rel, meta.len(), mtime));
            }
        }
    }
    for rel in dirs {
        walk(root, &root.join(rel), &mut entries, &mut max_mtime);
    }
    entries.sort();
    let mut text = String::new();
    for (rel, len, mtime) in entries {
        use std::fmt::Write;
        let _ = writeln!(text, "{rel}\t{len}\t{mtime}");
    }
    (mtg_contracts::sha256(text.as_bytes()), max_mtime)
}

fn ensure_generated_catalogs(root: &Path) -> PathBuf {
    let out_dir = root.join("generated/catalogs");
    fs::create_dir_all(&out_dir).expect("create generated/catalogs");
    let (stamp, max_src_mtime) = dir_stamp(
        root,
        &[
            "packages/game-engine/crates/compiler/src",
            "packages/game-engine/crates/contracts/src",
            "packages/game-engine/tests/fixtures/catalogs",
            "packages/game-engine/tests/fixtures/cards",
        ],
    );
    let stamp_file = out_dir.join(".stamp");
    let all_present = ["base", "action", "composition", "match", "witness"]
        .iter()
        .all(|n| out_dir.join(format!("{n}.json")).is_file());
    if all_present && fs::read_to_string(&stamp_file).ok().as_deref() == Some(stamp.as_str()) {
        return out_dir;
    }

    let lock_file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(out_dir.join(".lock"))
        .expect("open generated/catalogs/.lock");
    lock_file.lock().expect("lock generated/catalogs/.lock");

    let all_present = ["base", "action", "composition", "match", "witness"]
        .iter()
        .all(|n| out_dir.join(format!("{n}.json")).is_file());
    if all_present && fs::read_to_string(&stamp_file).ok().as_deref() == Some(stamp.as_str()) {
        return out_dir;
    }

    // Prefer an already-built `mtg-catalog` binary next to this test executable
    // when it is newer than all compiler/contract/fixture inputs (~80ms).
    let sibling_bin = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent()?.parent().map(|dir| dir.join("mtg-catalog")))
        .filter(|bin| {
            bin.is_file()
                && fs::metadata(bin)
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .is_some_and(|d| d.as_nanos() >= max_src_mtime)
        });

    let status = if let Some(bin) = sibling_bin {
        Command::new(&bin)
            .current_dir(root)
            .args(["build", "--all", "--out"])
            .arg(&out_dir)
            .output()
            .unwrap_or_else(|e| panic!("failed to run {}: {e}", bin.display()))
    } else {
        let cargo = std::env::var_os("MTG_ENGINE_REAL_CARGO")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("cargo"));
        Command::new(&cargo)
            .current_dir(root)
            .args([
                "run",
                "--quiet",
                "--locked",
                "-p",
                "mtg-catalog",
                "--",
                "build",
                "--all",
                "--out",
            ])
            .arg(&out_dir)
            .output()
            .unwrap_or_else(|e| panic!("failed to run cargo mtg-catalog build --all: {e}"))
    };
    if !status.status.success() {
        panic!(
            "building generated fixture catalogs failed ({}):\n{}\n{}",
            status.status,
            String::from_utf8_lossy(&status.stdout),
            String::from_utf8_lossy(&status.stderr)
        );
    }
    let tmp = out_dir.join(format!(".stamp.{}", std::process::id()));
    fs::write(&tmp, &stamp).expect("write catalog stamp");
    fs::rename(&tmp, &stamp_file).expect("rename catalog stamp");
    let _ = File::sync_all(&lock_file);
    out_dir
}

fn load_entry(name: &str) -> &'static (Catalog, String) {
    cache_slot(name).get_or_init(|| {
        if let Some(provider) = PROVIDER.get() {
            let catalog = provider(name)
                .unwrap_or_else(|e| panic!("fixture catalog provider failed for {name:?}: {e}"));
            let json = canonical(&catalog).expect("canonical fixture catalog");
            return (catalog, json);
        }
        let dir = ensure_generated_catalogs(&repo_root());
        let path = dir.join(format!("{name}.json"));
        let raw = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read generated catalog {}: {e}", path.display()));
        let catalog = Catalog::read(&raw)
            .unwrap_or_else(|e| panic!("decode generated catalog {}: {e}", path.display()));
        (catalog, raw)
    })
}

/// Borrow a lazily built/loaded fixture catalog (`base`, `action`, `composition`, `match`, `witness`).
pub fn fixture_catalog(name: &str) -> &'static Catalog {
    &load_entry(name).0
}

/// Borrow the canonical JSON text of a fixture catalog.
pub fn fixture_catalog_json(name: &str) -> &'static str {
    &load_entry(name).1
}
