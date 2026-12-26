// Embed the exact SHA-256 content stamp of `mtg-catalog`'s code and embedded
// fixture inputs so callers (including `mtg-core-tests`) can verify a binary
// matches the current checkout without trusting file mtimes or a shared target dir.
#[path = "../catalog_stamp.rs"]
mod catalog_stamp;

use std::{env, path::PathBuf};

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../..");
    let (stamp, files) = catalog_stamp::compute(&root);
    for path in files {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    for dir in catalog_stamp::FIXTURE_DIRS {
        println!("cargo:rerun-if-changed={}", root.join(dir).display());
    }
    println!("cargo:rustc-env=MTG_CATALOG_INPUT_STAMP={stamp}");
}
