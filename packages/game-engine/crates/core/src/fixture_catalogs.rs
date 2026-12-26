//! On-demand fixture catalog loading.
//!
//! Binaries that link `mtg-compiler` (`mtg-server`, `mtg-sim`, `mtg-env`,
//! `mtg-witness`) install an in-memory provider via [`install_catalog_provider`].
//! Test crates that stay decoupled from `mtg-compiler` (`mtg-core-tests`) fall
//! back to `generated/catalogs/<name>.json`, keyed by the SHA-256 content stamp
//! of all compiler, contract, AST-generator and fixture inputs and built via a
//! verified `mtg-catalog` binary inside the engine build slots.
#[path = "../../catalog_stamp.rs"]
mod catalog_stamp;

use mtg_contracts::{Catalog, canonical};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    process::Command,
    sync::{Mutex, OnceLock},
};

pub type CatalogProvider = fn(&str) -> Result<Catalog, String>;

static PROVIDER: OnceLock<CatalogProvider> = OnceLock::new();

/// Install an in-memory fixture catalog provider (idempotent).
pub fn install_catalog_provider(provider: CatalogProvider) {
    let _ = PROVIDER.set(provider);
}

type Slot = &'static OnceLock<(Catalog, String)>;

fn cache_slot(name: &str) -> Slot {
    static SLOTS: OnceLock<Mutex<BTreeMap<String, Slot>>> = OnceLock::new();
    let mut map = SLOTS.get_or_init(Default::default).lock().unwrap();
    map.entry(name.to_owned())
        .or_insert_with(|| Box::leak(Box::new(OnceLock::new())))
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

fn binary_matches_stamp(bin: &Path, expected: &str) -> bool {
    if !bin.is_file() {
        return false;
    }
    Command::new(bin)
        .arg("input-stamp")
        .output()
        .ok()
        .is_some_and(|out| {
            out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == expected
        })
}

fn find_verified_binary(root: &Path, stamp: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent().and_then(Path::parent)
    {
        candidates.push(dir.join("mtg-catalog"));
    }
    if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
        candidates.push(PathBuf::from(target).join("debug/mtg-catalog"));
    }
    candidates.push(root.join("target/engine/debug/mtg-catalog"));
    candidates
        .into_iter()
        .find(|bin| binary_matches_stamp(bin, stamp))
}

fn ensure_generated_catalogs(root: &Path) -> PathBuf {
    let out_dir = root.join("generated/catalogs");
    fs::create_dir_all(&out_dir).expect("create generated/catalogs");
    let (stamp, _) = catalog_stamp::compute(root);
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

    let bin = find_verified_binary(root, &stamp).unwrap_or_else(|| {
        // Build through `scripts/engine-env.sh cargo` so the build stays inside
        // the machine-wide build slots and RAM guard, never bypassing them.
        let build = Command::new("sh")
            .current_dir(root)
            .args([
                "scripts/engine-env.sh",
                "cargo",
                "build",
                "--quiet",
                "--locked",
                "-p",
                "mtg-catalog",
                "--bin",
                "mtg-catalog",
            ])
            .output()
            .unwrap_or_else(|e| panic!("failed to build mtg-catalog: {e}"));
        if !build.status.success() {
            panic!(
                "building mtg-catalog failed ({}):\n{}\n{}",
                build.status,
                String::from_utf8_lossy(&build.stdout),
                String::from_utf8_lossy(&build.stderr)
            );
        }
        find_verified_binary(root, &stamp).unwrap_or_else(|| {
            panic!("built mtg-catalog binary did not report expected input stamp {stamp}")
        })
    });

    let status = Command::new(&bin)
        .current_dir(root)
        .args(["build", "--all", "--out"])
        .arg(&out_dir)
        .output()
        .unwrap_or_else(|e| panic!("failed to run {}: {e}", bin.display()));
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
