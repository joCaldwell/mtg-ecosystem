// Server code identity only; engine build identity lives in the leaf
// `mtg-build-id` crate so unrelated engine edits never invalidate mtg-server.

use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn collect(path: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(path).expect("server source directory") {
        let path = entry.expect("server source entry").path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}
fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let mut files = vec![
        root.join("Cargo.toml"),
        root.join("build.rs"),
        root.join("sdk/schema/protocol.schema.json"),
        root.join("tools/client-artifacts.ts"),
        root.join("tools/pool-symbols.json"),
        root.join("tools/presentation.schema.json"),
    ];
    collect(&root.join("src"), &mut files);
    files.sort();
    println!("cargo:rerun-if-changed=src");
    println!(
        "cargo:rustc-env=MTG_PRESENTATION_PRODUCER_SHA256={:x}",
        Sha256::digest(fs::read(root.join("tools/client-artifacts.ts")).unwrap())
    );
    let mut hash = Sha256::new();
    for path in files {
        println!("cargo:rerun-if-changed={}", path.display());
        hash.update(
            path.strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .as_bytes(),
        );
        hash.update([0]);
        hash.update(fs::read(path).expect("server build input"));
        hash.update([0]);
    }
    println!("cargo:rustc-env=MTG_SERVER_CODE_ID={:x}", hash.finalize());
}
