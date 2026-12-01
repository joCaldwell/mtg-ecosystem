//! Shared helpers for the mtg-witness card witnesses in `tests/cards`.
//! Development-only: exact frozen source compiled by mtg-compiler and run
//! through mtg-core's `testkit` surface.
use mtg_compiler::CompileResult;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

/// The header for the exact rows in the current fixture directory.
pub const CURRENT_MANIFEST: &str = include_str!(
    "../../../tests/fixtures/archive-manifest-r7-candidate-1e77a2cb5ce30388f5497b3c179642728ef0c75a2e6baaf48ee83b99686b9e42.json"
);

pub mod equipped;
pub mod temporary;

/// Schedule a card witness once in each trace mode.
///
/// Filter by the witness name without `--exact` to run all four modes. The
/// original exact test name runs Detailed.
#[macro_export]
macro_rules! trace_mode_witness {
    ($name:ident, $run:ident) => {
        #[test]
        fn $name() {
            $run(::mtg_core::TraceMode::Detailed);
        }

        mod $name {
            #[test]
            fn off() {
                super::$run(::mtg_core::TraceMode::Off);
            }

            #[test]
            fn compact() {
                super::$run(::mtg_core::TraceMode::Compact);
            }

            #[test]
            fn stream() {
                super::$run(::mtg_core::TraceMode::Stream);
            }
        }
    };
}

/// Frozen witness compilation, memoized per test process. Lowering is a pure
/// function of the exact manifest and source bytes, so every witness that
/// rebuilds a scenario (per seed, trace mode or case) reuses one result.
pub fn compile(manifest: &str, raw: &str) -> CompileResult {
    type Cache = Mutex<HashMap<(String, String), CompileResult>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let key = (manifest.to_owned(), raw.to_owned());
    if let Some(hit) = cache.lock().unwrap().get(&key) {
        return hit.clone();
    }
    // Compile outside the lock; a concurrent duplicate is identical.
    let result = mtg_compiler::compile_frozen_witness(manifest, raw);
    cache.lock().unwrap().insert(key, result.clone());
    result
}

/// Compile a fixture row under the newest registered header that pins its
/// exact bytes, for witness helpers that read rows of more than one cut.
pub fn compile_pinned(raw: &str) -> CompileResult {
    let digest = mtg_contracts::sha256(raw.trim_end().as_bytes());
    let archive = mtg_contracts::accepted_archives()
        .unwrap()
        .iter()
        .rev()
        .find(|archive| archive.record_sha256.contains(&digest))
        .unwrap_or_else(|| panic!("fixture row {digest} is pinned by no registered header"));
    let path = format!(
        "{}/../../tests/fixtures/{}",
        env!("CARGO_MANIFEST_DIR"),
        archive.manifest_file
    );
    let header = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    compile(&header, raw)
}
