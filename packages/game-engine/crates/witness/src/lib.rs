//! Shared helpers for the mtg-witness card witnesses in `tests/cards`.
//! Development-only: exact frozen source compiled by mtg-compiler and run
//! through mtg-core's `testkit` surface.
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]
pub mod scenario;
use mtg_compiler::CompileResult;
use mtg_contracts::{
    Catalog, Definition, HybridOutcome, HybridPayment,
    kir::{Tiers, definition_tiers},
};
use mtg_core::testkit::{
    Board, Candidate, Decision, FixtureCatalog, PreparedCatalog, Rules, Space, ValidatedDefinition,
};
pub use scenario::check::player_with;
pub use scenario::{check, exec, reject_forged, run, run_cases, setup};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

/// Include a frozen card fixture JSON row by its Scryfall oracle/record UUID;
/// `witness_only` reads it from the witness-only fixture set's folder.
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
    (witness_only $id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/witness-only/cards/",
            $id,
            ".json"
        ))
    };
}

/// Lower, validate, and canonicalize a frozen witness row once per process.
#[track_caller]
fn lower_validated(raw: &str) -> ValidatedDefinition {
    type Cache = Mutex<HashMap<String, Arc<OnceLock<ValidatedDefinition>>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let slot = {
        let mut map = CACHE.get_or_init(Default::default).lock().unwrap();
        map.entry(raw.to_owned())
            .or_insert_with(|| Arc::new(OnceLock::new()))
            .clone()
    };
    slot.get_or_init(|| {
        let result = mtg_compiler::compile_frozen_witness(raw);
        let CompileResult::Lowered { definition } = result else {
            panic!("frozen witness failed to lower: {result:?}");
        };
        ValidatedDefinition::new(*definition)
    })
    .clone()
}

/// Lower and validate a frozen fixture row under its pinned manifest.
#[track_caller]
pub fn lower(raw: &str) -> Definition {
    lower_validated(raw).into_definition()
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

fn ensure_provider() {
    mtg_core::install_catalog_provider(|name| {
        mtg_compiler::embedded_catalog(name).map_err(|e| e.to_string())
    });
}

fn merge_witness_defs(definitions: impl IntoIterator<Item = Definition>) -> Catalog {
    ensure_provider();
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
    catalog
}

/// Merge `definitions` into the frozen witness catalog, replacing duplicate oracle IDs.
#[track_caller]
pub fn catalog_defs(definitions: impl IntoIterator<Item = Definition>) -> Catalog {
    let catalog = merge_witness_defs(definitions);
    catalog.validate().unwrap();
    catalog
}

/// Build a validated, digested witness catalog adding frozen `raws`, memoized per process.
#[track_caller]
pub(crate) fn prepared_catalog(raws: &[&str], executes_only: bool) -> PreparedCatalog {
    ensure_provider();
    type Cache = Mutex<HashMap<(bool, Vec<String>), PreparedCatalog>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let key = (
        executes_only,
        raws.iter().map(|s| (*s).to_owned()).collect(),
    );
    let cache = CACHE.get_or_init(Default::default);
    if let Some(hit) = cache.lock().unwrap().get(&key) {
        return hit.clone();
    }
    let defs = raws.iter().map(|raw| {
        let validated = lower_validated(raw);
        if executes_only {
            let def = validated.definition();
            assert_eq!(
                definition_tiers(def).unwrap(),
                Tiers::EXECUTES,
                "{}",
                def.name
            );
        }
        validated
    });
    let built = PreparedCatalog::merge_witness_validated(defs);
    cache.lock().unwrap().insert(key, built.clone());
    built
}

/// Build a witness catalog adding lowered frozen `raws`.
#[track_caller]
pub fn catalog(raws: &[&str]) -> Catalog {
    prepared_catalog(raws, false).catalog().clone()
}

/// Start a precombat-main witness `Board` whose catalog merges `definitions`.
#[track_caller]
pub fn board_defs(definitions: impl IntoIterator<Item = Definition>) -> Board {
    Board::from_catalog(catalog_defs(definitions), "witness")
}

/// The cost-outcome candidate announcing one choice per hybrid symbol totals.
pub fn outcome<S: Space>(payments: &[HybridPayment]) -> Candidate<S> {
    let o = HybridOutcome::of(payments.to_vec());
    Candidate::CostOutcome {
        cost: o.cost,
        life: o.life,
    }
}

/// Whether a cast option's label starts with this keyword.
pub(crate) fn names(label: &str, keyword: &str) -> bool {
    label
        .split(' ')
        .next()
        .is_some_and(|word| word.to_lowercase().ends_with(keyword))
}

/// The index of the offered cost outcome that announces `payments`.
pub(crate) fn outcome_at(d: &Decision<Rules>, payments: Vec<HybridPayment>) -> u32 {
    let o = HybridOutcome::of(payments);
    let at = d.candidates.iter().position(
        |c| matches!(c, Candidate::CostOutcome { cost, life } if o.announces(cost, life)),
    );
    at.expect("no offered cost outcome announces these payments") as u32
}
