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
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let mut main_blob = Vec::new();
    let mut witness_blob = Vec::new();
    let mut generated = format!(
        "pub const CURRENT_HEADER_FILE: &str = {header_file:?};\npub const CURRENT_HEADER: &str = {header:?};\n\
         static MAIN_BLOB: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/fixtures.bin\"));\n\
         #[cfg(any(test, feature = \"frozen-witness\"))]\n\
         static WITNESS_BLOB: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/fixtures-witness.bin\"));\n\
         pub static FILES: std::sync::LazyLock<Vec<(&'static str, &'static str)>> = std::sync::LazyLock::new(|| {{\n\
             let mut out = Vec::new();\n\
             const MAIN: &[(&str, usize, usize)] = &[\n",
    );
    let mut witness_table = String::new();
    // Embed the exact inputs needed to lower each reviewed manifest as raw byte
    // blobs instead of 20 MB of escaped Rust string literals.
    for name in &files {
        println!("cargo:rerun-if-changed={}", root.join(name).display());
        if let Ok(raw) = fs::read_to_string(root.join(name)) {
            let key = name.to_str().unwrap();
            let bytes = raw.as_bytes();
            if name.starts_with("witness-only") {
                let start = witness_blob.len();
                witness_blob.extend_from_slice(bytes);
                witness_table += &format!("({key:?}, {start}, {}),\n", bytes.len());
            } else {
                let start = main_blob.len();
                main_blob.extend_from_slice(bytes);
                generated += &format!("({key:?}, {start}, {}),\n", bytes.len());
            }
        }
    }
    generated += "];\n\
        out.extend(MAIN.iter().map(|&(name, start, len)| (name, std::str::from_utf8(&MAIN_BLOB[start..start + len]).expect(\"utf8 fixture\"))));\n\
        #[cfg(any(test, feature = \"frozen-witness\"))]\n\
        {\n\
            const WITNESS: &[(&str, usize, usize)] = &[\n";
    generated += &witness_table;
    generated += "];\n\
            out.extend(WITNESS.iter().map(|&(name, start, len)| (name, std::str::from_utf8(&WITNESS_BLOB[start..start + len]).expect(\"utf8 fixture\"))));\n\
        }\n\
        out\n\
    });\n";
    fs::write(out_dir.join("fixtures.bin"), main_blob).unwrap();
    fs::write(out_dir.join("fixtures-witness.bin"), witness_blob).unwrap();
    fs::write(out_dir.join("fixtures.rs"), generated).unwrap();
}
