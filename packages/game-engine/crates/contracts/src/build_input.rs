//! Engine build-identity file selection. Dependency-free so the `mtg-build-id`
//! build script includes this exact file (`#[path]`, through
//! `crates/build_identity.rs`) while the native source-closure verifier calls it
//! through `mtg_contracts::engine_build_input`.

/// Engine build identity covers production engine source only. It excludes
/// card/profile data, hosting code and test-only sources (`tests/`,
/// `examples/`, `benches/`, `tests.rs`, `*_tests.rs`, `*_tests/`, the
/// `testkit` harness module and the dev-only `crates/witness` package), which
/// never enter a production executable: every test-named module is
/// `#[cfg(test)]`, every `testkit` module is `#[cfg(feature = "testkit")]` and
/// only test crates enable that feature, all enforced by
/// `scripts/engine-structure-check.py`. Retained evidence still carries those
/// files with their own hashes; matches/snapshots separately bind the exact
/// catalog digest.
pub fn engine_build_input(path: &str) -> bool {
    matches!(path, "Cargo.toml" | "Cargo.lock" | "rust-toolchain.toml")
        || (path.starts_with("packages/game-engine/crates/")
            && !path.starts_with("packages/game-engine/crates/witness/")
            && !path.starts_with("packages/game-engine/crates/core-tests/")
            && !path.split('/').any(|p| {
                matches!(
                    p,
                    "generated"
                        | "target"
                        | "node_modules"
                        | ".git"
                        | "tests"
                        | "examples"
                        | "benches"
                )
            })
            && (path.ends_with("/Cargo.toml")
                || (path.ends_with(".rs") && !test_only_source(path))))
}

/// Test-only module naming: a `tests`/`*_tests`/`testkit` file or directory
/// component.
fn test_only_source(path: &str) -> bool {
    path.split('/').any(|part| {
        let stem = part.strip_suffix(".rs").unwrap_or(part);
        stem == "tests" || stem.ends_with("_tests") || stem == "testkit"
    })
}

#[cfg(test)]
mod tests {
    use super::engine_build_input;

    #[test]
    fn build_identity_covers_production_engine_source_only() {
        const CASES: &str = "1|Cargo.lock\n1|Cargo.toml\n1|rust-toolchain.toml\n1|packages/game-engine/crates/sim/src/new_module.rs\n1|packages/game-engine/crates/core/build.rs\n1|packages/game-engine/crates/core/src/engine/testing.rs\n1|packages/game-engine/crates/core/src/engine/attests.rs\n0|packages/game-engine/tests/fixtures/catalogs/base.json\n0|packages/game-server/src/main.rs\n0|packages/game-engine/crates/core/generated/export.rs\n0|packages/game-engine/crates/core/src/engine/tokens_tests.rs\n0|packages/game-engine/crates/core/src/engine/search/tests.rs\n0|packages/game-engine/crates/core/tests/rules/combat_adversarial.rs\n0|packages/game-engine/crates/core/examples/action_query_schema.rs\n0|packages/game-engine/crates/core/src/testkit.rs\n0|packages/game-engine/crates/witness/src/lib.rs\n0|packages/game-engine/crates/core-tests/src/lib.rs";
        for l in CASES.lines() {
            let (w, p) = l.split_once('|').unwrap();
            assert_eq!(engine_build_input(p), w == "1", "{p}");
        }
    }
}
