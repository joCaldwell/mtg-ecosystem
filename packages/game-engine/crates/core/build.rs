// Pure data embedding: match profiles and banned lists. Fixture catalogs
// compile on demand via `fixture_catalogs` rather than being tracked JSON.
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn read_to_string(path: impl AsRef<Path>) -> std::io::Result<String> {
    println!("cargo:rerun-if-changed={}", path.as_ref().display());
    fs::read_to_string(path)
}

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../..");
    let fixtures = root.join("packages/game-engine/tests/fixtures");
    println!(
        "cargo:rerun-if-changed={}",
        fixtures.join("profiles").display()
    );
    let mut names = std::collections::BTreeSet::new();
    let mut paths = fs::read_dir(fixtures.join("profiles"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect::<Vec<_>>();
    paths.sort();

    let mut banned_files = std::collections::BTreeMap::new();
    let mut profiles = vec![];
    for path in &paths {
        let raw = read_to_string(path).unwrap();
        let profile: serde_json::Value = serde_json::from_str(&raw)
            .unwrap_or_else(|e| panic!("invalid profile JSON {}: {e}", path.display()));
        let name = profile["name"].as_str().expect("profile name").to_owned();
        assert!(
            names.insert(name.clone()),
            "duplicate profile name {name:?} in {}",
            path.display()
        );
        let selected = path.parent().unwrap().join(
            profile["commander_policy"]["banned_list"]
                .as_str()
                .expect("profile banned list"),
        );
        let canonical = fs::canonicalize(&selected).unwrap();
        assert!(
            canonical.parent() == Some(fs::canonicalize(&fixtures).unwrap().as_path())
                && canonical
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("commander-banned-")
                && canonical.extension().is_some_and(|e| e == "json"),
            "profile {} selects a file outside the banned-list data: {}",
            path.display(),
            selected.display()
        );
        banned_files.insert(canonical.clone(), read_to_string(&selected).unwrap());
        let catalog_manifest = profile["catalog_manifest"]
            .as_str()
            .expect("profile catalog manifest");
        let catalog_name = Path::new(catalog_manifest)
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("catalog manifest stem")
            .to_owned();
        profiles.push((raw, catalog_name, canonical));
    }
    let mut generated = String::from(
        "pub static MATCH_PROFILES: std::sync::LazyLock<Vec<MatchProfile>> = std::sync::LazyLock::new(|| { let mut profiles = vec![\n",
    );
    for (raw, catalog_name, banned_path) in profiles {
        let banned_index = banned_files.keys().position(|p| p == &banned_path).unwrap();
        generated += &format!(
            "MatchProfile::load({raw:?}, crate::fixture_catalog_json({catalog_name:?}), BANNED_LISTS[{banned_index}]).expect(\"test-validated profile\"),\n"
        );
    }
    generated += "]; profiles.sort_by(|a, b| a.name.cmp(&b.name)); profiles });\n";
    generated += "pub const BANNED_LISTS: &[&str] = &[\n";
    for raw in banned_files.values() {
        generated += &format!("{raw:?},\n");
    }
    generated += "];\n";
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("match_profiles.rs"),
        generated,
    )
    .unwrap();

    for (key, name) in [
        ("OPT_LEVEL", "MTG_CORE_OPT_LEVEL"),
        ("PROFILE", "MTG_CORE_PROFILE"),
    ] {
        println!(
            "cargo:rustc-env={name}={}",
            env::var(key).unwrap_or_default()
        );
    }
}
