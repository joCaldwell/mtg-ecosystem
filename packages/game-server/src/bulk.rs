//! The bulk catalog shipped beside the server: the pool of the hosted dynamic
//! profile (`mtg_core::HOSTED_DYNAMIC_PROFILE`). The SHA-256 of its
//! `manifest.json` is that profile's `catalog_sha256`.
use mtg_contracts::Color;
use mtg_contracts::{
    Catalog,
    bulk_catalog::{BulkArtifact, MANIFEST_MAX_BYTES, read_bulk_file},
};
use mtg_core::{DeckEntry, DeckRole, Decklist, DynamicDeckEntry, inspect_dynamic_deck};
use std::{
    collections::{BTreeMap, BTreeSet},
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
    if project(None, decks)? != *catalog {
        return Err("catalog is not the bulk projection of its decks".into());
    }
    Ok(())
}

/// The projection of `decks` from the shipped bulk catalog whose manifest
/// digest is `pin`, when given; one load.
pub fn project(pin: Option<&str>, decks: &[Decklist; 4]) -> Result<Catalog, String> {
    let directory = directory()?;
    projection(&load(&directory, pin)?, &directory, decks)
}

/// A bot's precon: each main-deck card the engine cannot play becomes a basic
/// land of the commander's colour identity, taking the colours in turn in
/// WUBRG order, or Wastes for a colourless commander. A deck whose commander
/// cannot be inspected is left for admission to refuse.
pub fn fill(artifact: &BulkArtifact, deck: &mut Decklist) -> Result<(), String> {
    let inspection = inspect_dynamic_deck(artifact, &rows(deck))?;
    let Some(identity) = inspection.commander_color_identity else {
        return Ok(());
    };
    let removed = inspection
        .card_gaps
        .iter()
        .filter(|gap| gap.role == DeckRole::Main)
        .map(|gap| gap.oracle_id.as_str())
        .collect::<BTreeSet<_>>();
    let mut count = 0;
    let mut cards = BTreeMap::new();
    for row in &deck.cards {
        if removed.contains(row.oracle_id.as_str()) {
            count += row.count;
        } else {
            *cards.entry(row.oracle_id.clone()).or_insert(0) += row.count;
        }
    }
    let names = [
        (Color::W, "Plains"),
        (Color::U, "Island"),
        (Color::B, "Swamp"),
        (Color::R, "Mountain"),
        (Color::G, "Forest"),
    ]
    .into_iter()
    .filter(|(color, _)| identity.contains(color))
    .map(|(_, name)| name)
    .collect::<Vec<_>>();
    let names = if names.is_empty() {
        vec!["Wastes"]
    } else {
        names
    };
    let catalog = artifact.catalog().catalog();
    let basics = names
        .iter()
        .map(|name| {
            catalog
                .definitions
                .iter()
                .find(|d| d.name == *name && d.characteristics.basic)
                .map(|d| d.oracle_id.clone())
                .ok_or_else(|| format!("{name} is not in the bulk catalog"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    for slot in 0..count as usize {
        *cards
            .entry(basics[slot % basics.len()].clone())
            .or_insert(0) += 1;
    }
    deck.cards = cards
        .into_iter()
        .map(|(oracle_id, count)| DeckEntry { oracle_id, count })
        .collect();
    Ok(())
}

pub fn rows(deck: &Decklist) -> Vec<DynamicDeckEntry> {
    deck.cards
        .iter()
        .map(|row| DynamicDeckEntry {
            oracle_id: row.oracle_id.clone(),
            quantity: row.count,
            role: if deck.commanders.contains(&row.oracle_id) {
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
