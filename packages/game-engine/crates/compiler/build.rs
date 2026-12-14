use std::{
    collections::BTreeSet,
    env, fs,
    path::{Component, Path, PathBuf},
};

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
fn json(root: &Path, name: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&fs::read(root.join(name)).ok()?).ok()
}
fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../tests/fixtures");
    // Watch directories for new manifests and per-card pins, and the
    // referenced inputs individually so repairing one retriggers the build.
    // https://doc.rust-lang.org/cargo/reference/build-scripts.html#rerun-if-changed
    println!("cargo:rerun-if-changed={}", root.join("catalogs").display());
    let mut files: BTreeSet<PathBuf> = ["accepted-archives.json", "provenance.json"]
        .into_iter()
        .map(PathBuf::from)
        .collect();
    let mut provenances = BTreeSet::from([
        PathBuf::from("provenance.json"),
        PathBuf::from("witness-only/provenance.json"),
    ]);
    if let Ok(entries) = fs::read_dir(root.join("catalogs")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.extension().is_some_and(|e| e == "json") {
                continue;
            }
            let name = Path::new("catalogs").join(path.file_name().unwrap());
            if let Some(m) = json(&root, &name)
                && let Some(p) = m["provenance"].as_str()
            {
                provenances.insert(relative(Path::new("catalogs"), p));
            }
            // Include even malformed manifests, so the CLI can diagnose them.
            files.insert(name);
        }
    }
    for provenance in provenances {
        let base = provenance.parent().unwrap();
        files.insert(provenance.clone());
        files.insert(base.join("accepted-archives.json"));
        let rows = base.join("provenance");
        println!("cargo:rerun-if-changed={}", root.join(&rows).display());
        for entry in fs::read_dir(root.join(&rows)).expect("read fixture provenance") {
            let name = entry.expect("read fixture pin").file_name();
            files.insert(rows.join(&name));
            if base != Path::new("witness-only") {
                files.insert(base.join("cards").join(name));
            }
        }
    }
    let registry = json(&root, Path::new("accepted-archives.json")).expect("read archive registry");
    let [current] = registry
        .as_array()
        .expect("archive registry array")
        .as_slice()
    else {
        panic!("archive registry must contain one current registration");
    };
    let header_file = current["manifest_file"]
        .as_str()
        .expect("current archive header name");
    assert!(
        header_file.ends_with(".json")
            && header_file
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    );
    let header = fs::read_to_string(root.join(header_file)).expect("read current archive header");
    files.insert(PathBuf::from(header_file));
    let mut generated = format!(
        "pub const CURRENT_HEADER_FILE: &str = {header_file:?};\npub const CURRENT_HEADER: &str = {header:?};\n",
    );
    generated += "pub const FILES: &[(&str, &str)] = &[\n";
    // Embed the exact inputs needed to lower each reviewed manifest.
    for name in &files {
        println!("cargo:rerun-if-changed={}", root.join(name).display());
        if let Ok(raw) = fs::read_to_string(root.join(name)) {
            if name.starts_with("witness-only") {
                generated += "#[cfg(any(test, feature = \"frozen-witness\"))]\n";
            }
            generated += &format!("({:?}, {raw:?}),\n", name.to_str().unwrap());
        }
    }
    generated += "];\n";
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("fixtures.rs"),
        generated,
    )
    .unwrap();
}
