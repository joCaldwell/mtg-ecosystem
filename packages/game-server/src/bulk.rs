//! The bulk catalog shipped beside the server: the pool of the hosted dynamic
//! profile (`mtg_core::HOSTED_DYNAMIC_PROFILE`). The SHA-256 of its
//! `manifest.json` is that profile's `catalog_sha256`.
use mtg_contracts::{
    Catalog, Color, Sha256Sink, SourceProvenance,
    bulk_catalog::{
        ARCHIVE_MAX_RECORDS, BulkArtifact, BulkManifest, MANIFEST_MAX_BYTES, ProvenanceText,
        read_bulk_file,
    },
    sha256, strict_read,
};
use mtg_core::{DeckEntry, DeckRole, Decklist, DynamicDeckEntry, inspect_dynamic_deck};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt, PermissionsExt},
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
    let index = ProvenanceIndex::load_or_build(directory, artifact, None)?;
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

const PIDX_MAGIC: &[u8; 8] = b"MTGPIDX1";
const PIDX_HEADER_BYTES: usize = 8 + 64 * 4 + 8 + 4;
const PIDX_TRAILER_BYTES: usize = 64;
const MAX_PROVENANCE_ENTRY_BYTES: usize = 2 * 1024 * 1024;
const READ_BUF_BYTES: usize = 64 * 1024;

/// Byte-offset table into `provenance.json`, in catalog definition order.
/// Keeps ~200 KiB in RAM instead of deserializing the full ~106 MiB sidecar.
#[derive(Clone, Debug)]
pub struct ProvenanceIndex {
    manifest_sha256: String,
    provenance_sha256: String,
    provenance_bytes: u64,
    entries: Vec<(u64, u32)>,
}

impl ProvenanceIndex {
    /// Load a verified derived offset cache for this exact build + manifest, or
    /// build it in one streaming pass over `provenance.json`.
    pub fn load_or_build(
        directory: &Path,
        artifact: &BulkArtifact,
        cache_dir: Option<&Path>,
    ) -> Result<Self, String> {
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
        let cache_path = cache_dir
            .map(|dir| pidx_cache_path(dir, &manifest_proof.sha256))
            .transpose()?;
        if let Some(ref path) = cache_path
            && let Some(cached) = try_read_pidx(
                path,
                &manifest_proof.sha256,
                &manifest.provenance.sha256,
                manifest.provenance.bytes,
                expected_count,
            )
        {
            verify_file_proof(
                &prov_path,
                manifest.provenance.bytes,
                &manifest.provenance.sha256,
            )?;
            return Ok(cached);
        }
        let entries = scan_provenance_offsets(
            &prov_path,
            manifest.provenance.bytes,
            &manifest.provenance.sha256,
            expected_count,
        )?;
        let index = Self {
            manifest_sha256: manifest_proof.sha256,
            provenance_sha256: manifest.provenance.sha256,
            provenance_bytes: manifest.provenance.bytes,
            entries,
        };
        if let Some(ref path) = cache_path {
            let _ = write_pidx(path, &index);
        }
        Ok(index)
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

fn verify_file_proof(
    path: &Path,
    expected_bytes: u64,
    expected_sha256: &str,
) -> Result<(), String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut sink = Sha256Sink::new();
    let mut buf = vec![0u8; READ_BUF_BYTES];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        total = total
            .checked_add(u64::try_from(n).map_err(|_| "file byte overflow")?)
            .ok_or("file byte overflow")?;
        if total > expected_bytes {
            return Err("bulk provenance byte length mismatch".into());
        }
        sink.update(&buf[..n]);
    }
    if total != expected_bytes || sink.finalize_hex() != expected_sha256 {
        return Err("bulk provenance byte proof mismatch".into());
    }
    Ok(())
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

fn pidx_cache_path(cache_dir: &Path, manifest_sha256: &str) -> Result<PathBuf, String> {
    let meta = fs::symlink_metadata(cache_dir).map_err(|e| e.to_string())?;
    let uid = fs::metadata("/proc/self").map_err(|e| e.to_string())?.uid();
    if !meta.is_dir() || meta.uid() != uid || meta.permissions().mode() & 0o777 != 0o700 {
        return Err("bulk cache directory must be 0700 and owned by current user".into());
    }
    let key = sha256(
        format!(
            "pidx-v1\0{}\0{}\0{manifest_sha256}",
            crate::ENGINE_BUILD.id,
            crate::SERVER_BUILD_ID.as_str()
        )
        .as_bytes(),
    );
    Ok(cache_dir.join(format!("{}.pidx", &key[..32])))
}

fn try_read_pidx(
    path: &Path,
    manifest_sha256: &str,
    provenance_sha256: &str,
    provenance_bytes: u64,
    expected_count: usize,
) -> Option<ProvenanceIndex> {
    let meta = fs::symlink_metadata(path).ok()?;
    let uid = fs::metadata("/proc/self").ok()?.uid();
    if !meta.is_file() || meta.uid() != uid || meta.permissions().mode() & 0o777 != 0o600 {
        return None;
    }
    let expected_size = PIDX_HEADER_BYTES
        .checked_add(expected_count.checked_mul(12)?)?
        .checked_add(PIDX_TRAILER_BYTES)?;
    if meta.len() != u64::try_from(expected_size).ok()? {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.len() != expected_size {
        return None;
    }
    let (body, trailer) = bytes.split_at(bytes.len() - PIDX_TRAILER_BYTES);
    if sha256(body).as_bytes() != trailer {
        return None;
    }
    if &body[0..8] != PIDX_MAGIC
        || &body[8..72] != crate::ENGINE_BUILD.id.as_bytes()
        || &body[72..136] != crate::SERVER_BUILD_ID.as_bytes()
        || &body[136..200] != manifest_sha256.as_bytes()
        || &body[200..264] != provenance_sha256.as_bytes()
    {
        return None;
    }
    let stored_bytes = u64::from_le_bytes(body[264..272].try_into().ok()?);
    let count = u32::from_le_bytes(body[272..276].try_into().ok()?) as usize;
    if stored_bytes != provenance_bytes || count != expected_count {
        return None;
    }
    let mut entries = Vec::with_capacity(count);
    let mut pos = PIDX_HEADER_BYTES;
    for _ in 0..count {
        let offset = u64::from_le_bytes(body[pos..pos + 8].try_into().ok()?);
        let len = u32::from_le_bytes(body[pos + 8..pos + 12].try_into().ok()?);
        let end = offset.checked_add(u64::from(len))?;
        if end > provenance_bytes || (len as usize) > MAX_PROVENANCE_ENTRY_BYTES {
            return None;
        }
        entries.push((offset, len));
        pos += 12;
    }
    Some(ProvenanceIndex {
        manifest_sha256: manifest_sha256.to_owned(),
        provenance_sha256: provenance_sha256.to_owned(),
        provenance_bytes,
        entries,
    })
}

fn write_pidx(path: &Path, index: &ProvenanceIndex) -> Result<(), String> {
    let count = u32::try_from(index.entries.len()).map_err(|_| "provenance count overflow")?;
    let mut bytes =
        Vec::with_capacity(PIDX_HEADER_BYTES + index.entries.len() * 12 + PIDX_TRAILER_BYTES);
    bytes.extend_from_slice(PIDX_MAGIC);
    bytes.extend_from_slice(crate::ENGINE_BUILD.id.as_bytes());
    bytes.extend_from_slice(crate::SERVER_BUILD_ID.as_bytes());
    bytes.extend_from_slice(index.manifest_sha256.as_bytes());
    bytes.extend_from_slice(index.provenance_sha256.as_bytes());
    bytes.extend_from_slice(&index.provenance_bytes.to_le_bytes());
    bytes.extend_from_slice(&count.to_le_bytes());
    for &(offset, len) in &index.entries {
        bytes.extend_from_slice(&offset.to_le_bytes());
        bytes.extend_from_slice(&len.to_le_bytes());
    }
    let digest = sha256(&bytes);
    bytes.extend_from_slice(digest.as_bytes());
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    file.write_all(&bytes).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent()
        && let Ok(entries) = fs::read_dir(parent)
    {
        for entry in entries.flatten() {
            let candidate = entry.path();
            if candidate != path && candidate.extension().and_then(|e| e.to_str()) == Some("pidx") {
                let _ = fs::remove_file(candidate);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mtg_contracts::bulk_catalog::{
        BulkProvenance, write_detached_catalog_canonical, write_provenance_canonical,
    };

    #[test]
    fn streaming_provenance_index_matches_bulk_attach_and_caches_per_build() {
        let full = Catalog::read(include_str!(
            "../../game-engine/tests/fixtures/expected-match-ir.json"
        ))
        .unwrap();
        let mut detached = full.clone();
        let sidecar = BulkProvenance::detach(&mut detached);
        let dir = std::env::temp_dir().join(format!("mtg-pidx-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let prov_path = dir.join("provenance.json");
        let mut prov_bytes = Vec::new();
        write_provenance_canonical(&full, &mut prov_bytes).unwrap();
        fs::write(&prov_path, &prov_bytes).unwrap();
        let prov_sha = sha256(&prov_bytes);
        let mut detached_bytes = Vec::new();
        write_detached_catalog_canonical(&full, &mut detached_bytes).unwrap();
        let manifest_sha = sha256(&detached_bytes);

        let entries = scan_provenance_offsets(
            &prov_path,
            prov_bytes.len() as u64,
            &prov_sha,
            full.definitions.len(),
        )
        .unwrap();
        let index = ProvenanceIndex {
            manifest_sha256: manifest_sha.clone(),
            provenance_sha256: prov_sha.clone(),
            provenance_bytes: prov_bytes.len() as u64,
            entries,
        };
        // Projection of a subset attaches byte-for-byte identical provenance.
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

        // Cache round trip verifies header/checksum and rejects wrong manifest or tamper.
        let pidx = pidx_cache_path(&dir, &manifest_sha).unwrap();
        write_pidx(&pidx, &index).unwrap();
        assert!(
            try_read_pidx(
                &pidx,
                &manifest_sha,
                &prov_sha,
                prov_bytes.len() as u64,
                full.definitions.len()
            )
            .is_some()
        );
        assert!(
            try_read_pidx(
                &pidx,
                &"0".repeat(64),
                &prov_sha,
                prov_bytes.len() as u64,
                full.definitions.len()
            )
            .is_none()
        );
        let mut bad = prov_bytes.clone();
        bad[0] = b' ';
        fs::write(&prov_path, &bad).unwrap();
        assert!(verify_file_proof(&prov_path, prov_bytes.len() as u64, &prov_sha).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
