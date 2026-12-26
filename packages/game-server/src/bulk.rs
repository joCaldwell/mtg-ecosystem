//! The bulk catalog shipped beside the server: the pool of the hosted dynamic
//! profile (`mtg_core::HOSTED_DYNAMIC_PROFILE`). The SHA-256 of its
//! `manifest.json` is that profile's `catalog_sha256`.
use crate::start::MatchStart;
use mtg_contracts::{
    Catalog, Color, Sha256Sink,
    bulk_catalog::{
        ARCHIVE_MAX_RECORDS, BulkArtifact, BulkManifest, MANIFEST_MAX_BYTES, ProvenanceText,
        read_bulk_file, read_card_names,
    },
    card_names::CardNames,
    format::FormatId,
    strict_read,
};
use mtg_core::{
    CardGapCode, CardGaps, DeckEntry, DeckRole, Decklist, DynamicDeckEntry, inspect_dynamic_deck,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Read,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    sync::OnceLock,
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

/// Every card name a player may choose, from the shipped catalog, read once.
pub fn card_names() -> Result<&'static CardNames, String> {
    static NAMES: OnceLock<Result<CardNames, String>> = OnceLock::new();
    NAMES
        .get_or_init(|| {
            read_card_names(&directory()?, crate::ENGINE_BUILD.id)
                .map(CardNames::new)
                .inspect_err(|error| eprintln!("card names: {error}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Each deck passes the dynamic inspection: every card executes, and the deck
/// is legal in the format.
fn admissible(
    artifact: &BulkArtifact,
    format: FormatId,
    decks: &mtg_core::Seats<Decklist>,
) -> Result<(), String> {
    for (seat, deck) in decks.iter().enumerate() {
        let inspection = inspect_dynamic_deck(artifact, format, &rows(deck, &[]));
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

/// A projected match's catalog is exactly the shipped bulk catalog's
/// projection of its start.
pub fn verify(catalog: &Catalog, start: &MatchStart) -> Result<(), String> {
    if project(None, start)? != *catalog {
        return Err("catalog is not the bulk projection of its start".into());
    }
    Ok(())
}

/// The projection of `start` from the shipped bulk catalog whose manifest
/// digest is `pin`, when given; one load.
pub fn project(pin: Option<&str>, start: &MatchStart) -> Result<Catalog, String> {
    let directory = directory()?;
    projection(&load(&directory, pin)?, &directory, start)
}

/// Fill a bot's deck with basics for unplayable cards and copies beyond the
/// printed or format limit. Cycle through the commanders' colours (the deck's
/// colours without commanders) in WUBRG order, or use Wastes for none.
/// Sideboard losses need no replacement. Leave other illegal cards and decks
/// with uninspectable commanders for admission to refuse.
pub fn fill(
    artifact: &BulkArtifact,
    format: FormatId,
    deck: &mut Decklist,
    sideboard: &mut Vec<DeckEntry>,
) -> Result<(), String> {
    let inspection = inspect_dynamic_deck(artifact, format, &rows(deck, sideboard));
    if !(1..=mtg_core::OWNED_LIMIT as u64).contains(&inspection.total_slots) {
        return Ok(());
    }
    let identity = match (&format.commanders, inspection.commander_color_identity) {
        (None, _) => {
            let known = deck
                .cards
                .iter()
                .filter_map(|c| artifact.lookup(&c.oracle_id));
            known
                .flat_map(|row| row.facts.color_identity.clone())
                .collect()
        }
        (Some(_), Some(identity)) => identity,
        (Some(_), None) => return Ok(()),
    };
    fill_inspected(
        artifact.catalog().catalog(),
        format,
        deck,
        sideboard,
        &identity,
        &inspection.card_gaps,
    )
}

/// Apply a bot seat's inspection to the main deck and sideboard together.
pub fn fill_inspected(
    catalog: &Catalog,
    format: FormatId,
    deck: &mut Decklist,
    sideboard: &mut Vec<DeckEntry>,
    identity: &[Color],
    gaps: &[CardGaps],
) -> Result<(), String> {
    let mut removed = BTreeSet::new();
    for gap in gaps {
        if !matches!(gap.role, DeckRole::Main | DeckRole::Sideboard) {
            continue;
        }
        for issue in &gap.issues {
            if only_unplayable(issue.code) {
                removed.insert(gap.oracle_id.as_str());
            } else if issue.code != CardGapCode::TooManyCopies {
                return Ok(());
            }
        }
    }
    // CR 100.4a. Spend each name's allowance on commanders and the main
    // deck first, then the sideboard, even across different Oracle IDs.
    let mut remaining = BTreeMap::new();
    let mut keep = |row: &DeckEntry| {
        if removed.contains(row.oracle_id.as_str()) {
            return 0;
        }
        let Some(card) = catalog.definition_by_oracle_id(&row.oracle_id) else {
            return row.count;
        };
        let Some(limit) = format.copy_limit(card) else {
            return row.count;
        };
        let left = remaining.entry(&card.name).or_insert(limit);
        let kept = row.count.min(*left);
        *left -= kept;
        kept
    };
    deck.cards
        .sort_by_key(|row| !deck.commanders.contains(&row.oracle_id));
    let mut count = 0;
    let mut cards = BTreeMap::new();
    for row in &deck.cards {
        let kept = keep(row);
        count += row.count - kept;
        if kept > 0 {
            cards.insert(row.oracle_id.clone(), kept);
        }
    }
    sideboard.retain_mut(|row| {
        row.count = keep(row);
        row.count > 0
    });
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

/// The card doesn't compile, or is newer than the catalog; its deck is legal with it.
fn only_unplayable(code: CardGapCode) -> bool {
    use CardGapCode as C;
    matches!(
        code,
        C::ArchiveMissing
            | C::ArchiveExcluded
            | C::Unparsed
            | C::CompilerUnsupported
            | C::CompilerInvalid
            | C::CopyCapacityUnreviewed
    )
}

pub fn rows(deck: &Decklist, sideboard: &[DeckEntry]) -> Vec<DynamicDeckEntry> {
    let entry = |row: &DeckEntry, role| DynamicDeckEntry {
        oracle_id: row.oracle_id.clone(),
        quantity: row.count,
        role,
    };
    let main = deck.cards.iter().map(|row| {
        let role = if deck.commanders.contains(&row.oracle_id) {
            DeckRole::Commander
        } else {
            DeckRole::Main
        };
        entry(row, role)
    });
    main.chain(sideboard.iter().map(|row| entry(row, DeckRole::Sideboard)))
        .collect()
}

/// A new match's catalog: the definitions its admissible decks hold, or
/// `board_catalog`'s (`MatchStart::prepare` judges the board), with their
/// pinned source text attached for the presentation.
pub fn projection(
    artifact: &BulkArtifact,
    directory: &Path,
    start: &MatchStart,
) -> Result<Catalog, String> {
    let index = ProvenanceIndex::build(directory, artifact)?;
    projection_indexed(artifact, &index, directory, start)
}

/// Same as [`projection`], reusing a verified [`ProvenanceIndex`] so projecting
/// a match reads only the ~250 selected cards from `provenance.json`.
pub fn projection_indexed(
    artifact: &BulkArtifact,
    provenance: &ProvenanceIndex,
    directory: &Path,
    start: &MatchStart,
) -> Result<Catalog, String> {
    if manifest_sha256(directory)? != artifact.manifest_sha256() {
        return Err("bulk manifest changed since load".into());
    }
    let bulk = artifact.catalog().catalog();
    let mut catalog = match start {
        MatchStart::Decks { config, .. } => {
            admissible(artifact, config.format, &config.decks)?;
            let rows = config.decks.iter().flat_map(|deck| &deck.cards);
            let ids: BTreeSet<_> = rows.map(|row| row.oracle_id.as_str()).collect();
            let definitions = ids
                .into_iter()
                .map(|id| bulk.definition_by_oracle_id(id).cloned())
                .collect::<Option<_>>()
                .ok_or("a card is not in the bulk catalog")?;
            Catalog {
                schema_version: bulk.schema_version,
                rules_edition: bulk.rules_edition.clone(),
                rules_sha256: bulk.rules_sha256.clone(),
                definitions,
            }
        }
        MatchStart::Board { board, .. } => mtg_core::board_catalog(bulk, board)?,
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
    #[doc(hidden)]
    pub provenance_bytes: u64,
    #[doc(hidden)]
    pub entries: Vec<(u64, u32)>,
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
            text.attach(definition)?;
        }
        Ok(())
    }
}

/// Streaming single-pass reader for `provenance.json`: computes the full byte
/// SHA-256 while locating each `{...}` entry inside `{"definitions":[...]}`.
#[doc(hidden)]
pub fn scan_provenance_offsets(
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
