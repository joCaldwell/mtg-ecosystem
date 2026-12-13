//! The bulk catalog shipped beside the server: the pool of the hosted dynamic
//! profile (`mtg_core::HOSTED_DYNAMIC_PROFILE`). The SHA-256 of its
//! `manifest.json` is that profile's `catalog_sha256`.
use mtg_contracts::{
    Catalog, Color, Sha256Sink, SourceProvenance,
    bulk_catalog::{
        ARCHIVE_MAX_RECORDS, BulkArtifact, BulkManifest, MANIFEST_MAX_BYTES, ProvenanceText,
        read_bulk_file,
    },
    strict_read,
};
use mtg_core::{DeckEntry, DeckRole, Decklist, DynamicDeckEntry, inspect_dynamic_deck};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Read,
    os::unix::fs::FileExt,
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
    let index = ProvenanceIndex::build(directory, artifact)?;
    projection_indexed(artifact, &index, directory, decks)
}

/// Same as [`projection`], reusing a verified [`ProvenanceIndex`] so projecting
/// a match reads only the ~250 selected cards from `provenance.json`.
pub fn projection_indexed(
    artifact: &BulkArtifact,
    provenance: &ProvenanceIndex,
    directory: &Path,
    decks: &[Decklist; 4],
) -> Result<Catalog, String> {
    if manifest_sha256(directory)? != artifact.manifest_sha256() {
        return Err("bulk manifest changed since load".into());
    }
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
    provenance.attach_projection(directory, &mut catalog, bulk)?;
    Ok(catalog)
}

const MAX_PROVENANCE_ENTRY_BYTES: usize = 2 * 1024 * 1024;
const READ_BUF_BYTES: usize = 64 * 1024;

/// Byte-offset table into `provenance.json`, in catalog definition order.
/// Keeps ~200 KiB in RAM instead of deserializing the full ~106 MiB sidecar.
#[derive(Clone, Debug)]
pub struct ProvenanceIndex {
    provenance_bytes: u64,
    entries: Vec<(u64, u32)>,
}

impl ProvenanceIndex {
    /// Build a verified offset index in one streaming pass over `provenance.json`
    /// while checking the exact byte length and SHA-256 recorded in `manifest.json`.
    pub fn build(directory: &Path, artifact: &BulkArtifact) -> Result<Self, String> {
        let (manifest, manifest_proof): (BulkManifest, _) =
            read_bulk_file(&directory.join("manifest.json"), MANIFEST_MAX_BYTES)?;
        if manifest_proof.sha256 != artifact.manifest_sha256() {
            return Err("bulk manifest changed since load".into());
        }
        let expected_count = artifact.catalog().catalog().definitions.len();
        let prov_path = directory.join("provenance.json");
        let meta = fs::symlink_metadata(&prov_path)
            .map_err(|e| format!("{}: {e}", prov_path.display()))?;
        if !meta.is_file() || meta.len() != manifest.provenance.bytes {
            return Err("invalid bulk provenance file or byte length".into());
        }
        let entries = scan_provenance_offsets(
            &prov_path,
            manifest.provenance.bytes,
            &manifest.provenance.sha256,
            expected_count,
        )?;
        Ok(Self {
            provenance_bytes: manifest.provenance.bytes,
            entries,
        })
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Read and strictly decode only the definitions present in `catalog`.
    pub fn attach_projection(
        &self,
        directory: &Path,
        catalog: &mut Catalog,
        full_catalog: &Catalog,
    ) -> Result<(), String> {
        if self.entries.len() != full_catalog.definitions.len() {
            return Err("bulk provenance index length differs from catalog".into());
        }
        let prov_path = directory.join("provenance.json");
        let meta = fs::symlink_metadata(&prov_path)
            .map_err(|e| format!("{}: {e}", prov_path.display()))?;
        if !meta.is_file() || meta.len() != self.provenance_bytes {
            return Err("bulk provenance file changed since load".into());
        }
        let file = File::open(&prov_path).map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        for definition in &mut catalog.definitions {
            let idx = full_catalog
                .definitions
                .binary_search_by(|d| d.oracle_id.as_str().cmp(definition.oracle_id.as_str()))
                .map_err(|_| format!("bulk provenance lacks {}", definition.oracle_id))?;
            let (offset, len) = self.entries[idx];
            let len_usize = usize::try_from(len).map_err(|_| "provenance entry too large")?;
            if len_usize > MAX_PROVENANCE_ENTRY_BYTES {
                return Err("provenance entry exceeds bound".into());
            }
            buf.resize(len_usize, 0);
            file.read_exact_at(&mut buf, offset)
                .map_err(|e| format!("provenance read failed: {e}"))?;
            let slice = std::str::from_utf8(&buf).map_err(|_| "invalid provenance UTF-8")?;
            let text: ProvenanceText = strict_read(slice)?;
            let faces = 1 + usize::from(definition.back_face.is_some());
            if text.oracle_id != definition.oracle_id || text.abilities_json.len() != faces {
                return Err(format!(
                    "bulk provenance does not match {}",
                    definition.oracle_id
                ));
            }
            let mut abilities = text.abilities_json.into_iter();
            let mut fill = |p: &mut SourceProvenance| {
                if !p.source_json.is_empty() || !p.abilities_json.is_empty() {
                    return Err("bulk catalog definition is not detached".to_owned());
                }
                p.source_json.clone_from(&text.source_json);
                p.abilities_json = abilities.next().unwrap_or_default();
                Ok(())
            };
            fill(&mut definition.provenance)?;
            if let Some(back) = &mut definition.back_face {
                fill(&mut back.provenance)?;
            }
        }
        Ok(())
    }
}

/// Streaming single-pass reader for `provenance.json`: computes the full byte
/// SHA-256 while locating each `{...}` entry inside `{"definitions":[...]}`.
fn scan_provenance_offsets(
    path: &Path,
    expected_bytes: u64,
    expected_sha256: &str,
    expected_count: usize,
) -> Result<Vec<(u64, u32)>, String> {
    struct HashScanner {
        file: File,
        buf: Vec<u8>,
        idx: usize,
        len: usize,
        sink: Sha256Sink,
        pos: u64,
        limit: u64,
    }
    impl HashScanner {
        fn refill(&mut self) -> Result<bool, String> {
            loop {
                match self.file.read(&mut self.buf) {
                    Ok(0) => {
                        self.idx = 0;
                        self.len = 0;
                        return Ok(false);
                    }
                    Ok(n) => {
                        let next_total = self
                            .pos
                            .checked_add(
                                u64::try_from(n).map_err(|_| "provenance offset overflow")?,
                            )
                            .ok_or("provenance offset overflow")?;
                        if next_total > self.limit {
                            return Err("bulk provenance byte limit exceeded".into());
                        }
                        self.sink.update(&self.buf[..n]);
                        self.idx = 0;
                        self.len = n;
                        return Ok(true);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e.to_string()),
                }
            }
        }
        #[inline]
        fn next_byte(&mut self) -> Result<Option<u8>, String> {
            if self.idx >= self.len && !self.refill()? {
                return Ok(None);
            }
            let b = self.buf[self.idx];
            self.idx += 1;
            self.pos += 1;
            Ok(Some(b))
        }
        fn skip_ws(&mut self) -> Result<Option<u8>, String> {
            while let Some(b) = self.next_byte()? {
                if !matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                    return Ok(Some(b));
                }
            }
            Ok(None)
        }
        fn expect_exact(&mut self, bytes: &[u8]) -> Result<(), String> {
            for &expected in bytes {
                if self.next_byte()? != Some(expected) {
                    return Err("invalid bulk provenance structure".into());
                }
            }
            Ok(())
        }
    }

    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut scan = HashScanner {
        file,
        buf: vec![0u8; READ_BUF_BYTES],
        idx: 0,
        len: 0,
        sink: Sha256Sink::new(),
        pos: 0,
        limit: expected_bytes,
    };

    if scan.skip_ws()? != Some(b'{') {
        return Err("invalid bulk provenance root".into());
    }
    if scan.skip_ws()? != Some(b'"') {
        return Err("invalid bulk provenance key".into());
    }
    scan.expect_exact(br#"definitions""#)?;
    if scan.skip_ws()? != Some(b':') || scan.skip_ws()? != Some(b'[') {
        return Err("invalid bulk provenance definitions array".into());
    }

    let mut entries = Vec::with_capacity(expected_count.min(ARCHIVE_MAX_RECORDS));
    let mut need_element = false;
    loop {
        match scan.skip_ws()? {
            Some(b']') if !need_element => break,
            Some(b'{') => {
                if entries.len() >= ARCHIVE_MAX_RECORDS {
                    return Err("bulk provenance exceeds record limit".into());
                }
                let start = scan.pos - 1;
                let mut depth: u32 = 1;
                let mut in_str = false;
                let mut escaped = false;
                while depth > 0 {
                    if scan.idx >= scan.len && !scan.refill()? {
                        return Err("unexpected EOF in bulk provenance entry".into());
                    }
                    let slice = &scan.buf[scan.idx..scan.len];
                    let mut consumed = 0usize;
                    for &b in slice {
                        consumed += 1;
                        if in_str {
                            if escaped {
                                escaped = false;
                            } else if b == b'\\' {
                                escaped = true;
                            } else if b == b'"' {
                                in_str = false;
                            }
                        } else {
                            match b {
                                b'"' => in_str = true,
                                b'{' => {
                                    depth = depth
                                        .checked_add(1)
                                        .ok_or("provenance nesting overflow")?;
                                }
                                b'}' => {
                                    depth -= 1;
                                    if depth == 0 {
                                        break;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    scan.idx += consumed;
                    scan.pos += consumed as u64;
                }
                let len = scan.pos - start;
                let len_u32 = u32::try_from(len).map_err(|_| "provenance entry too large")?;
                if usize::try_from(len_u32).unwrap_or(usize::MAX) > MAX_PROVENANCE_ENTRY_BYTES {
                    return Err("provenance entry exceeds bound".into());
                }
                entries.push((start, len_u32));
                match scan.skip_ws()? {
                    Some(b',') => need_element = true,
                    Some(b']') => break,
                    _ => return Err("invalid bulk provenance delimiter".into()),
                }
            }
            _ => return Err("invalid bulk provenance element".into()),
        }
    }
    if scan.skip_ws()? != Some(b'}') || scan.skip_ws()?.is_some() {
        return Err("invalid bulk provenance trailer".into());
    }
    if scan.pos != expected_bytes || scan.sink.finalize_hex() != expected_sha256 {
        return Err("bulk provenance byte proof mismatch".into());
    }
    if entries.len() != expected_count {
        return Err("bulk provenance and catalog definitions differ".into());
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mtg_contracts::{
        bulk_catalog::{BulkProvenance, write_provenance_canonical},
        sha256,
    };

    #[test]
    fn streaming_provenance_index_matches_bulk_attach() {
        let full = Catalog::read(include_str!(
            "../../game-engine/tests/fixtures/expected-match-ir.json"
        ))
        .unwrap();
        let mut detached = full.clone();
        let sidecar = BulkProvenance::detach(&mut detached);
        let dir = std::env::temp_dir().join(format!("mtg-pidx-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let prov_path = dir.join("provenance.json");
        let mut prov_bytes = Vec::new();
        write_provenance_canonical(&full, &mut prov_bytes).unwrap();
        fs::write(&prov_path, &prov_bytes).unwrap();
        let prov_sha = sha256(&prov_bytes);

        let entries = scan_provenance_offsets(
            &prov_path,
            prov_bytes.len() as u64,
            &prov_sha,
            full.definitions.len(),
        )
        .unwrap();
        let index = ProvenanceIndex {
            provenance_bytes: prov_bytes.len() as u64,
            entries,
        };
        let mut subset = Catalog {
            definitions: detached.definitions.iter().step_by(2).cloned().collect(),
            ..detached.clone()
        };
        let mut expected = subset.clone();
        sidecar.attach_projection(&mut expected).unwrap();
        index
            .attach_projection(&dir, &mut subset, &detached)
            .unwrap();
        assert_eq!(subset, expected);

        let mut bad = prov_bytes.clone();
        bad[0] = b' ';
        fs::write(&prov_path, &bad).unwrap();
        assert!(
            scan_provenance_offsets(
                &prov_path,
                prov_bytes.len() as u64,
                &prov_sha,
                full.definitions.len()
            )
            .is_err()
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
