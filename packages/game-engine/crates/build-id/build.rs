// Engine build identity computed once in a tiny leaf crate so edits to
// unrelated crates never invalidate downstream `.rmeta` or force full
// recompilation of mtg-server / mtg-sim. See crates/build_identity.rs.
#[path = "../build_identity.rs"]
mod build_identity;

fn main() {
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    build_identity::emit(&manifest.join("../../../.."));
}
