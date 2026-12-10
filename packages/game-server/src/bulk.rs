//! The bulk catalog shipped beside the server: the pool of the hosted dynamic
//! profile (`mtg_core::HOSTED_DYNAMIC_PROFILE`). The SHA-256 of its
//! `manifest.json` is that profile's `catalog_sha256`.
use mtg_contracts::{
    Catalog,
    bulk_catalog::{BulkArtifact, MANIFEST_MAX_BYTES, read_bulk_file},
};
use mtg_core::{DeckRole, Decklist, DynamicDeckEntry, inspect_dynamic_deck};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// `MULTIVERSE_CATALOG_DIR`, else `catalog/` in the install root, the parent
/// of the executable's `bin/`.
pub fn directory() -> Result<PathBuf, String> {
    if let Some(directory) = std::env::var_os("MULTIVERSE_CATALOG_DIR") {
        return Ok(directory.into());
    }
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(executable
        .parent()
        .and_then(Path::parent)
        .ok_or("executable has no install root")?
        .join("catalog"))
}

/// The profile's catalog identity, without loading the catalog.
pub fn manifest_sha256(directory: &Path) -> Result<String, String> {
    read_bulk_file::<serde_json::Value>(&directory.join("manifest.json"), MANIFEST_MAX_BYTES)
        .map(|(_, proof)| proof.sha256)
}

/// Loads the catalog whose manifest digest is `pin`, when given.
pub fn load(directory: &Path, pin: Option<&str>) -> Result<BulkArtifact, String> {
    BulkArtifact::load(directory, pin, crate::ENGINE_BUILD.id)
}

/// Each deck passes the dynamic inspection: every card executes, and the deck
/// is Commander-legal.
fn admissible(artifact: &BulkArtifact, decks: &[Decklist; 4]) -> Result<(), String> {
    for (seat, deck) in decks.iter().enumerate() {
        let inspection = inspect_dynamic_deck(artifact, &rows(deck))?;
        if !inspection.admissible() {
            return Err(format!(
                "seat {seat} deck is not admissible: {} cards, {} deck issues",
                inspection.card_gaps.len(),
                inspection.deck_issues.len()
            ));
        }
    }
    Ok(())
}

/// A dynamic match's catalog is exactly the shipped bulk catalog's projection
/// of its admissible decks.
pub fn verify(catalog: &Catalog, decks: &[Decklist; 4]) -> Result<(), String> {
    let directory = directory()?;
    let artifact = load(&directory, None)?;
    if projection(&artifact, &directory, decks)? != *catalog {
        return Err("catalog is not the bulk projection of its decks".into());
    }
    Ok(())
}

pub fn rows(deck: &Decklist) -> Vec<DynamicDeckEntry> {
    deck.cards
        .iter()
        .map(|row| DynamicDeckEntry {
            oracle_id: row.oracle_id.clone(),
            quantity: row.count,
            role: if row.oracle_id == deck.commander {
                DeckRole::Commander
            } else {
                DeckRole::Main
            },
        })
        .collect()
}

/// A new match's catalog: the definitions its four admissible decks hold,
/// with their pinned source text attached for the presentation.
pub fn projection(
    artifact: &BulkArtifact,
    directory: &Path,
    decks: &[Decklist; 4],
) -> Result<Catalog, String> {
    admissible(artifact, decks)?;
    let bulk = artifact.catalog().catalog();
    let mut selected = BTreeMap::new();
    for row in decks.iter().flat_map(|deck| &deck.cards) {
        let definition = bulk
            .definition_by_oracle_id(&row.oracle_id)
            .ok_or_else(|| format!("{} is not in the bulk catalog", row.oracle_id))?;
        selected.insert(row.oracle_id.as_str(), definition);
    }
    let mut catalog = Catalog {
        schema_version: bulk.schema_version,
        rules_edition: bulk.rules_edition.clone(),
        rules_sha256: bulk.rules_sha256.clone(),
        definitions: selected.into_values().cloned().collect(),
    };
    artifact
        .provenance(directory)?
        .attach_projection(&mut catalog)?;
    Ok(catalog)
}
