//! The bulk catalog shipped beside the server: the pool of the hosted dynamic
//! profile (`mtg_core::HOSTED_DYNAMIC_PROFILE`). The SHA-256 of its
//! `manifest.json` is that profile's `catalog_sha256`; the release's payload
//! digest covers the files.
use mtg_contracts::{
    Catalog,
    bulk_catalog::{BulkArtifact, MANIFEST_MAX_BYTES},
    sha256,
};
use mtg_core::{DeckRole, Decklist, DynamicDeckEntry};
use std::{
    collections::BTreeMap,
    io::Read,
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
    let mut bytes = Vec::new();
    std::fs::File::open(directory.join("manifest.json"))
        .map_err(|e| format!("bulk catalog unavailable: {e}"))?
        .take(MANIFEST_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MANIFEST_MAX_BYTES {
        return Err("bulk manifest exceeds bound".into());
    }
    Ok(sha256(&bytes))
}

pub fn load(directory: &Path) -> Result<BulkArtifact, String> {
    BulkArtifact::load(directory, None, crate::ENGINE_BUILD.id)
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

/// A new match's catalog: the definitions its four decks hold, with their
/// pinned source text attached for the presentation.
pub fn projection(
    artifact: &BulkArtifact,
    directory: &Path,
    decks: &[Decklist; 4],
) -> Result<Catalog, String> {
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
