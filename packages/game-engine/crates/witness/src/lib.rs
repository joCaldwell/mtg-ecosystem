//! Shared helpers for the mtg-witness card witnesses in `tests/cards`.
//! Development-only: exact frozen source compiled by mtg-compiler and run
//! through mtg-core's `testkit` surface.
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]
pub mod scenario;
use mtg_compiler::CompileResult;
use mtg_contracts::{
    Catalog, Definition,
    kir::{Tiers, definition_tiers},
};
use mtg_core::testkit::{Board, FixtureCatalog};
pub use scenario::{check, exec, reject_forged, run, run_cases, setup};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

/// The header for the exact rows in the current fixture directory.
pub const CURRENT_MANIFEST: &str = mtg_compiler::fixtures::CURRENT_HEADER;

/// Include a frozen card fixture JSON row by its Scryfall oracle/record UUID.
#[macro_export]
macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// Compile a frozen witness row under `manifest`, memoized per test process.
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

/// Compile a fixture row under the newest registered header that pins its exact bytes.
pub fn compile_pinned(raw: &str) -> CompileResult {
    type Cache = Mutex<HashMap<String, CompileResult>>;
    static PINNED_CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = PINNED_CACHE.get_or_init(Default::default);
    if let Some(hit) = cache.lock().unwrap().get(raw) {
        return hit.clone();
    }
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
    let result = compile(&header, raw);
    cache.lock().unwrap().insert(raw.to_owned(), result.clone());
    result
}

/// Lower and validate a frozen fixture row under its pinned manifest.
#[track_caller]
pub fn lower(raw: &str) -> Definition {
    let result = compile_pinned(raw);
    let CompileResult::Lowered { definition } = result else {
        panic!("frozen witness failed to lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

/// Lower a frozen fixture row and assert its exact execution `Tiers`.
#[track_caller]
pub fn lower_tiers(raw: &str, expected: Tiers) -> Definition {
    let definition = lower(raw);
    assert_eq!(
        definition_tiers(&definition).unwrap(),
        expected,
        "{}",
        definition.name
    );
    definition
}

/// Merge `definitions` into the frozen witness catalog, replacing duplicate oracle IDs.
#[track_caller]
pub fn catalog_defs(definitions: impl IntoIterator<Item = Definition>) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in definitions {
        catalog
            .definitions
            .retain(|existing| existing.oracle_id != definition.oracle_id);
        catalog.definitions.push(definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    catalog
}

/// Build a witness catalog adding lowered frozen `raws`.
#[track_caller]
pub fn catalog(raws: &[&str]) -> Catalog {
    catalog_defs(raws.iter().map(|raw| lower(raw)))
}

/// Build a witness catalog adding frozen `raws`, each verified at `Tiers::EXECUTES`.
#[track_caller]
pub fn catalog_executes(raws: &[&str]) -> Catalog {
    catalog_defs(raws.iter().map(|raw| lower_tiers(raw, Tiers::EXECUTES)))
}

/// Start a precombat-main witness `Board` whose catalog merges `definitions`.
#[track_caller]
pub fn board_defs(definitions: impl IntoIterator<Item = Definition>) -> Board {
    Board::from_catalog(catalog_defs(definitions), "witness")
}

/// Start a precombat-main witness `Board` adding lowered frozen `raws`.
#[track_caller]
pub fn board(raws: &[&str]) -> Board {
    Board::from_catalog(catalog(raws), "witness")
}

/// Start a precombat-main witness `Board` adding `Tiers::EXECUTES` frozen `raws`.
#[track_caller]
pub fn board_executes(raws: &[&str]) -> Board {
    Board::from_catalog(catalog_executes(raws), "witness")
}
