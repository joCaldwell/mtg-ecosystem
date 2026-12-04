// Engine build identity, hashed once here for every executable (mtg-sim,
// mtg-server) instead of in each of their build scripts. See
// crates/build_identity.rs.
#[path = "../build_identity.rs"]
mod build_identity;

fn main() {
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    build_identity::emit(&manifest.join("../../../.."));
}
