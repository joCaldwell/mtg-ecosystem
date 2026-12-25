//! Offline artifact loading and batch deck inspection.
use mtg_contracts::{
    JsonByteProof,
    bulk_catalog::{BulkArtifact, is_sha256, read_bulk_file},
    canonical,
    format::FormatId,
};
use mtg_core::BuildIdentity;
use mtg_core::{
    DeckInspection, DeckRole, DynamicDeckEntry, PlayerCount, Seats, inspect_dynamic_deck,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{fs, path::Path, sync::Arc};

const SNAPSHOT_MAX: u64 = 1024 * 1024;
const DECK_MAX: usize = 64 * 1024;

fn read_file<T: DeserializeOwned>(path: &Path, limit: u64) -> Result<(T, JsonByteProof), String> {
    read_bulk_file(path, limit)
}

pub fn load(build: BuildIdentity, directory: &Path, pin: &str) -> Result<BulkArtifact, String> {
    if !is_sha256(pin) || !fs::symlink_metadata(directory).is_ok_and(|m| m.is_dir()) {
        return Err(
            "expected a regular artifact directory and a lowercase manifest SHA-256".into(),
        );
    }
    BulkArtifact::load(directory, Some(pin), build.id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PodDecks {
    /// Left out by the files of decks to train on.
    #[serde(default = "FormatId::of_fixed_profiles")]
    pub format: FormatId,
    pub decks: Seats<Vec<DynamicDeckEntry>>,
}

pub fn read_pod_decks(path: &Path) -> Result<PodDecks, String> {
    let (pod, _) = read_file(path, (PlayerCount::MAX * DECK_MAX) as u64)?;
    Ok(pod)
}

// Accept the existing frozen production snapshot shape. Only exact identity,
// quantity and role participate in admission. Display metadata never supplies facts.
#[derive(Deserialize)]
struct DeckSnapshot {
    #[serde(rename = "deckCount")]
    deck_count: usize,
    decks: Vec<SnapshotDeck>,
}
#[derive(Deserialize)]
struct SnapshotDeck {
    id: u64,
    name: String,
    format: FormatId,
    cards: Vec<SnapshotCard>,
}
#[derive(Deserialize)]
struct SnapshotCard {
    oracle_id: String,
    quantity: u32,
    is_commander: bool,
}
#[derive(Serialize)]
pub struct InspectionRow {
    id: u64,
    name: String,
    status: &'static str,
    #[serde(flatten)]
    inspection: DeckInspection,
}
#[derive(Serialize)]
pub struct InspectionBatch {
    format_version: u32,
    bulk_manifest_sha256: String,
    catalog_digest: String,
    pub decks: Vec<InspectionRow>,
}
pub fn inspect_snapshot(artifact: &BulkArtifact, path: &Path) -> Result<InspectionBatch, String> {
    let (mut snapshot, _): (DeckSnapshot, _) = read_file(path, SNAPSHOT_MAX)?;
    snapshot.decks.sort_unstable_by_key(|d| d.id);
    if snapshot.decks.len() != snapshot.deck_count
        || !(1..=64).contains(&snapshot.deck_count)
        || snapshot.decks.windows(2).any(|r| r[0].id == r[1].id)
    {
        return Err(
            "deck snapshot count is inconsistent, exceeds the bound, or repeats an ID".into(),
        );
    }
    let cached = artifact.catalog().shared_catalog();
    let mut decks = Vec::with_capacity(snapshot.decks.len());
    for deck in snapshot.decks {
        let rows = deck
            .cards
            .into_iter()
            .map(|card| DynamicDeckEntry {
                oracle_id: card.oracle_id,
                quantity: card.quantity,
                role: if card.is_commander {
                    DeckRole::Commander
                } else {
                    DeckRole::Main
                },
            })
            .collect::<Vec<_>>();
        if deck.name.len() > 256 || canonical(&rows)?.len() > DECK_MAX {
            return Err(format!(
                "deck inspection request exceeds its byte limit for {}",
                deck.id
            ));
        }
        let inspection = inspect_dynamic_deck(artifact, deck.format, &rows);
        let entry = InspectionRow {
            id: deck.id,
            name: deck.name,
            status: if inspection.admissible() {
                "admitted"
            } else {
                "rejected"
            },
            inspection,
        };
        if canonical(&entry)?.len() > DECK_MAX {
            return Err(format!(
                "deck inspection response exceeds its byte limit for {}",
                deck.id
            ));
        }
        decks.push(entry);
    }
    if !Arc::ptr_eq(&cached, &artifact.catalog().shared_catalog()) {
        return Err("inspection did not retain the loaded catalog identity".into());
    }
    Ok(InspectionBatch {
        format_version: 2,
        bulk_manifest_sha256: artifact.manifest_sha256().into(),
        catalog_digest: artifact.catalog().digest().into(),
        decks,
    })
}
