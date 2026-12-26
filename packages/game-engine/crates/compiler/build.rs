use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../tests/fixtures");
    println!("cargo:rerun-if-changed={}", root.join("catalogs").display());
    let mut files = BTreeSet::new();
    if let Ok(entries) = fs::read_dir(root.join("catalogs")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json") {
                files.insert(Path::new("catalogs").join(path.file_name().unwrap()));
            }
        }
    }
    for dir in [Path::new("cards"), Path::new("witness-only/cards")] {
        println!("cargo:rerun-if-changed={}", root.join(dir).display());
        for entry in fs::read_dir(root.join(dir)).expect("read fixture cards") {
            files.insert(dir.join(entry.expect("read fixture card").file_name()));
        }
    }
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let mut main_blob = Vec::new();
    let mut witness_blob = Vec::new();
    let mut generated = String::from(
        "static MAIN_BLOB: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/fixtures.bin\"));\n\
         #[cfg(any(test, feature = \"frozen-witness\"))]\n\
         static WITNESS_BLOB: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/fixtures-witness.bin\"));\n\
         pub static FILES: std::sync::LazyLock<Vec<(&'static str, &'static str)>> = std::sync::LazyLock::new(|| {\n\
             let mut out = Vec::new();\n\
             const MAIN: &[(&str, usize, usize)] = &[\n",
    );
    let mut witness_table = String::new();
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
