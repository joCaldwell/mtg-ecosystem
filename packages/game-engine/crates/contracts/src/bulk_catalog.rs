//! Pinned offline bulk catalog format. Validation uses typed values and byte proofs.
use crate::{
    CURRENT_IR_VERSION, Catalog, Color, Definition, JsonByteProof, RULES_EDITION, RULES_SHA256,
    Sha256Sink, SourceProvenance, accepted_archives,
    card_names::CardNameRow,
    format::{FormatId, Legality, formats},
    strict_read, strict_read_seekable_verified,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Write,
    path::Path,
    sync::Arc,
};

pub const BULK_FORMAT_VERSION: u32 = 2;
pub const ARCHIVE_MAX_BYTES: u64 = 1024 * 1024 * 1024;
pub const ARCHIVE_MAX_LINE_BYTES: usize = 1024 * 1024;
pub const ARCHIVE_MAX_RECORDS: usize = 60_000;
pub const MANIFEST_MAX_BYTES: u64 = 64 * 1024;
pub const CATALOG_MAX_BYTES: u64 = 128 * 1024 * 1024;
pub const PROVENANCE_MAX_BYTES: u64 = 256 * 1024 * 1024;
pub const INDEX_MAX_BYTES: u64 = 32 * 1024 * 1024;
pub const NAMES_MAX_BYTES: u64 = 16 * 1024 * 1024;
pub const REASON_MAX_BYTES: usize = 256;

pub fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(lower_hex)
}

fn lower_hex(b: u8) -> bool {
    b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
}

pub fn is_oracle_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => lower_hex(b),
        })
}

/// Match the ordering and encoding of canonical(&Catalog) with only one
/// definition's intermediate JSON Value alive at a time.
pub fn write_catalog_canonical(catalog: &Catalog, output: impl Write) -> serde_json::Result<()> {
    write_definitions(catalog, output, |definition| {
        serde_json::to_value(definition)
    })
}

/// [`write_catalog_canonical`] of the catalog with its source text detached:
/// the bulk catalog's bytes. [`write_provenance_canonical`] writes that text.
pub fn write_detached_catalog_canonical(
    catalog: &Catalog,
    output: impl Write,
) -> serde_json::Result<()> {
    write_definitions(catalog, output, |definition| {
        let mut definition = definition.clone();
        detach(&mut definition);
        serde_json::to_value(definition)
    })
}

fn write_definitions(
    catalog: &Catalog,
    mut output: impl Write,
    value: impl Fn(&Definition) -> serde_json::Result<Value>,
) -> serde_json::Result<()> {
    let output: &mut dyn Write = &mut output;
    let write = |output: &mut dyn Write, bytes: &[u8]| {
        output.write_all(bytes).map_err(serde_json::Error::io)
    };
    write(output, br#"{"definitions":["#)?;
    for (index, definition) in catalog.definitions.iter().enumerate() {
        if index > 0 {
            write(output, b",")?;
        }
        serde_json::to_writer(&mut *output, &value(definition)?)?;
    }
    write(output, br#"],"rules_edition":"#)?;
    serde_json::to_writer(&mut *output, &catalog.rules_edition)?;
    write(output, br#","rules_sha256":"#)?;
    serde_json::to_writer(&mut *output, &catalog.rules_sha256)?;
    write(output, br#","schema_version":"#)?;
    serde_json::to_writer(&mut *output, &catalog.schema_version)?;
    write(output, b"}")
}

/// One bulk definition's source text, in catalog order: the archive source
/// and each face's AST, front first. The catalog keeps their pins
/// (`source_sha256`, `ast_sha256`) and the manifest pins the file.
/// Fields are in canonical (sorted) order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProvenanceText {
    pub abilities_json: Vec<String>,
    pub oracle_id: String,
    pub source_json: String,
}

impl ProvenanceText {
    /// Restore one detached definition, including any part derived from
    /// the same printed face (CR 719.3). Both catalog readers use this path.
    pub fn attach(self, definition: &mut Definition) -> Result<(), String> {
        let faces = definition.layout.raw_parts();
        if self.oracle_id != definition.oracle_id || self.abilities_json.len() != faces {
            return Err(format!(
                "bulk provenance does not match {}",
                definition.oracle_id
            ));
        }
        let mut abilities = self.abilities_json.into_iter();
        let mut fill = |p: &mut SourceProvenance| {
            if !p.source_json.is_empty() || !p.abilities_json.is_empty() {
                return Err("bulk catalog definition is not detached".to_owned());
            }
            p.source_json.clone_from(&self.source_json);
            p.abilities_json = abilities.next().unwrap_or_default();
            Ok(())
        };
        fill(&mut definition.provenance)?;
        if let Some(back) = &mut definition.back_face {
            fill(&mut back.provenance)?;
            if definition.layout.prototype() {
                back.provenance
                    .abilities_json
                    .clone_from(&definition.provenance.abilities_json);
            }
        }
        Ok(())
    }
}

/// The bulk `provenance.json` sidecar. The bulk catalog's definitions carry
/// empty `source_json` and `abilities_json`; this file holds that text, pinned
/// by each definition's `source_sha256` and `ast_sha256` and by the manifest.
/// Only tools that read source text load it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkProvenance {
    pub definitions: Vec<ProvenanceText>,
}
impl BulkProvenance {
    /// Move every definition's source text out of `catalog`.
    pub fn detach(catalog: &mut Catalog) -> Self {
        Self {
            definitions: catalog.definitions.iter_mut().map(detach).collect(),
        }
    }

    /// Return the text to a detached catalog, definition by definition.
    /// The caller then runs `Catalog::validate`, which checks it against the pins.
    pub fn attach(self, catalog: &mut Catalog) -> Result<(), String> {
        if self.definitions.len() != catalog.definitions.len() {
            return Err("bulk provenance and catalog definitions differ".into());
        }
        for (text, definition) in self.definitions.into_iter().zip(&mut catalog.definitions) {
            text.attach(definition)?;
        }
        Ok(())
    }
}

impl BulkProvenance {
    /// Return the text to a detached projection: each of `catalog`'s
    /// definitions takes its own text, found by Oracle ID.
    pub fn attach_projection(self, catalog: &mut Catalog) -> Result<(), String> {
        let wanted = catalog
            .definitions
            .iter()
            .map(|d| d.oracle_id.as_str())
            .collect::<BTreeSet<_>>();
        let mut texts = BTreeMap::new();
        for text in self.definitions {
            if wanted.contains(text.oracle_id.as_str()) {
                texts.insert(text.oracle_id.clone(), text);
            }
        }
        let mut ordered = Vec::with_capacity(catalog.definitions.len());
        for d in &catalog.definitions {
            ordered.push(
                texts
                    .remove(&d.oracle_id)
                    .ok_or_else(|| format!("bulk provenance lacks {}", d.oracle_id))?,
            );
        }
        Self {
            definitions: ordered,
        }
        .attach(catalog)
    }
}

/// Take a definition's source text, leaving its pins in the catalog.
fn detach(definition: &mut Definition) -> ProvenanceText {
    let source_json = std::mem::take(&mut definition.provenance.source_json);
    let mut abilities_json = vec![std::mem::take(&mut definition.provenance.abilities_json)];
    if let Some(back) = &mut definition.back_face {
        back.provenance.source_json.clear();
        let text = std::mem::take(&mut back.provenance.abilities_json);
        if definition.layout.raw_parts() == 2 {
            abilities_json.push(text);
        }
    }
    ProvenanceText {
        abilities_json,
        oracle_id: definition.oracle_id.clone(),
        source_json,
    }
}

/// Write the canonical `provenance.json` of an attached catalog, one
/// definition's text alive at a time.
pub fn write_provenance_canonical(
    catalog: &Catalog,
    mut output: impl Write,
) -> serde_json::Result<()> {
    let output: &mut dyn Write = &mut output;
    let write = |output: &mut dyn Write, bytes: &[u8]| {
        output.write_all(bytes).map_err(serde_json::Error::io)
    };
    write(output, br#"{"definitions":["#)?;
    for (index, definition) in catalog.definitions.iter().enumerate() {
        if index > 0 {
            write(output, b",")?;
        }
        serde_json::to_writer(&mut *output, &detach(&mut definition.clone()))?;
    }
    write(output, b"]}")
}

/// Immutable, validated IR and its canonical digest for sharing in-process.
#[derive(Clone, Debug)]
pub struct ValidatedCatalog {
    catalog: Arc<Catalog>,
    digest: String,
}
impl ValidatedCatalog {
    pub fn new(catalog: Catalog) -> Result<Self, String> {
        catalog.validate()?;
        Self::from_validated(catalog)
    }

    /// A bulk catalog or a projection of one (`Catalog::validate_detached`).
    pub fn detached(catalog: Catalog) -> Result<Self, String> {
        catalog.validate_detached()?;
        Self::from_validated(catalog)
    }

    fn from_validated(catalog: Catalog) -> Result<Self, String> {
        let mut hash = Sha256Sink::new();
        write_catalog_canonical(&catalog, &mut hash).map_err(|e| e.to_string())?;
        Ok(Self {
            catalog: Arc::new(catalog),
            digest: hash.finalize_hex(),
        })
    }
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }
    pub fn shared_catalog(&self) -> Arc<Catalog> {
        Arc::clone(&self.catalog)
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BulkStatus {
    LoweredValidated,
    Unsupported,
    Invalid,
    Unparsed,
}
impl BulkStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LoweredValidated => "lowered_validated",
            Self::Unsupported => "unsupported",
            Self::Invalid => "invalid",
            Self::Unparsed => "unparsed",
        }
    }
}

/// A card's standing in every format of `formats.json`, keyed by the format's
/// legality key. A missing key is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "BTreeMap<String, Legality>",
    into = "BTreeMap<String, Legality>"
)]
pub struct Legalities(Vec<Legality>);
impl Legalities {
    pub fn of(&self, format: FormatId) -> Legality {
        let at = formats()
            .iter()
            .position(|row| row.legality == format.legality);
        self.0[at.expect("a listed format")]
    }
}
impl TryFrom<BTreeMap<String, Legality>> for Legalities {
    type Error = String;
    fn try_from(mut keys: BTreeMap<String, Legality>) -> Result<Self, String> {
        let rows = formats().iter().map(|row| {
            keys.remove(&row.legality)
                .ok_or_else(|| format!("missing {} legality", row.name))
        });
        let rows = rows.collect::<Result<_, _>>()?;
        match keys.into_keys().next() {
            Some(key) => Err(format!("legality of an unlisted format: {key}")),
            None => Ok(Self(rows)),
        }
    }
}
impl From<Legalities> for BTreeMap<String, Legality> {
    fn from(value: Legalities) -> Self {
        let keys = formats().iter().map(|row| row.legality.clone());
        keys.zip(value.0).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkCardFacts {
    pub name: String,
    pub legalities: Legalities,
    pub conspiracy: bool,
    pub ante: bool,
    /// CR 903.3: this card may be designated a commander.
    pub commander: bool,
    /// CR 702.124m: a legendary Time Lord Doctor creature card with no other
    /// creature types.
    pub time_lord_doctor: bool,
    /// CR 702.124k: a legendary Background enchantment card.
    pub background: bool,
    /// CR 702.124a: the partner abilities this commander card prints.
    pub partners: Vec<PartnerAbility>,
    pub color_identity: Vec<Color>,
}

/// CR 702.124a, h-m: a partner ability, read from its exact Oracle keyword line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PartnerAbility {
    Partner,
    /// "Partner—[text]": pairs only with the same text.
    Variant {
        text: String,
    },
    /// "Partner with [name]".
    With {
        name: String,
    },
    ChooseABackground,
    DoctorsCompanion,
}
impl PartnerAbility {
    /// A keyword line with any trailing reminder text removed.
    fn from_line(line: &str) -> Option<Self> {
        let line = match line.split_once(" (") {
            Some((keyword, reminder)) if reminder.ends_with(')') => keyword,
            _ => line,
        };
        Some(match line {
            "Partner" => Self::Partner,
            "Choose a Background" => Self::ChooseABackground,
            "Doctor's companion" => Self::DoctorsCompanion,
            _ => {
                if let Some(text) = line.strip_prefix("Partner—") {
                    Self::Variant { text: text.into() }
                } else {
                    Self::With {
                        name: line.strip_prefix("Partner with ")?.into(),
                    }
                }
            }
        })
    }
}
impl BulkCardFacts {
    pub fn from_source(source: &Value) -> Result<Self, String> {
        let name = source["name"]
            .as_str()
            .filter(|name| !name.is_empty() && name.len() <= 256)
            .ok_or("invalid bulk source name")?;
        // Scryfall lists formats this repo doesn't have: read only ours.
        let printed = &source["legalities"];
        let legalities = formats()
            .iter()
            .filter_map(|row| {
                let value = Legality::deserialize(printed.get(&row.legality)?);
                Some(value.map(|value| (row.legality.clone(), value)))
            })
            .collect::<Result<BTreeMap<_, _>, _>>()
            .map_err(|_| "invalid source legality")?
            .try_into()?;
        // Same finite-pool restrictions as embedded profile intake.
        let type_line = source["type_line"]
            .as_str()
            .ok_or("missing source type line")?;
        let conspiracy = type_line
            .split_whitespace()
            .any(|term| term == "Conspiracy");
        // CR 712.6a, 716.4, 710.2, 723.4 and 903.3: a double-faced card's
        // front face, or an adventurer's, flip card's or preparation card's
        // normal characteristics, determine command eligibility.
        let front = &source["card_faces"][0];
        let modal_front = matches!(
            source["layout"].as_str(),
            Some("modal_dfc" | "transform" | "adventure" | "flip" | "prepare")
        ) && front.is_object();
        let (face_name, oracle_text, type_line) = if modal_front {
            (
                front["name"].as_str().ok_or("missing modal front name")?,
                front["oracle_text"]
                    .as_str()
                    .ok_or("missing modal front text")?,
                front["type_line"]
                    .as_str()
                    .ok_or("missing modal front types")?,
            )
        } else {
            (
                name,
                source["oracle_text"].as_str().unwrap_or_default(),
                type_line,
            )
        };
        let ante = oracle_text
            .split(|c: char| !c.is_alphabetic())
            .any(|term| term.eq_ignore_ascii_case("ante"));

        // CR 205.3m, 702.73, 702.124h/m and 903.3. Scryfall's keywords
        // also marks "Partner with" as Partner. The exact standalone Oracle
        // keyword line is the authority for these supported single-face forms.
        // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
        let (types, subtypes) = type_line.split_once(" — ").unwrap_or((type_line, ""));
        let single_face = !type_line.contains(" // ") && source["card_faces"].is_null();
        let legendary =
            (single_face || modal_front) && types.split_whitespace().any(|t| t == "Legendary");
        let legendary_creature = legendary && types.split_whitespace().any(|t| t == "Creature");
        // CR 903.3: a legendary creature card, Vehicle card, or Spacecraft
        // card with a power/toughness box.
        let printed = if modal_front { front } else { source };
        let subtype = |name: &str| subtypes.split_whitespace().any(|t| t == name);
        // CR 903.3a: "[This card] can be your commander." as a whole line;
        // a permission that adds further deck rules is not read. A card that
        // is a creature off the battlefield is a creature card (Grist).
        let permission = oracle_text.lines().any(|line| {
            line.strip_suffix(" can be your commander.")
                .is_some_and(|subject| !subject.contains(['.', '—']))
        });
        let creature_card = oracle_text.lines().any(|line| {
            line.starts_with("As long as ")
                && line.contains(" isn't on the battlefield, it's a ")
                && line.ends_with(" creature in addition to its other types.")
        });
        let commander = legendary_creature
            || legendary
                && (permission
                    || creature_card
                    || subtype("Vehicle")
                    || subtype("Spacecraft")
                        && printed["power"].is_string()
                        && printed["toughness"].is_string());
        let changeling = source["keywords"]
            .as_array()
            .is_some_and(|keywords| keywords.iter().any(|keyword| keyword == "Changeling"));
        let all_types = oracle_text.lines().any(|line| {
            line.strip_prefix(face_name)
                .is_some_and(|rest| rest.starts_with(" is every creature type"))
        });
        let time_lord_doctor = legendary_creature
            && !changeling
            && !all_types
            && matches!(subtypes, "Time Lord Doctor" | "Doctor Time Lord");
        let background = legendary
            && types.split_whitespace().any(|t| t == "Enchantment")
            && subtype("Background");
        // CR 702.124h-m: each ability needs a commander card; Doctor's
        // companion needs a legendary creature card.
        let partners = oracle_text
            .lines()
            .filter_map(PartnerAbility::from_line)
            .filter(|ability| {
                commander && (legendary_creature || *ability != PartnerAbility::DoctorsCompanion)
            })
            .collect();
        let mut color_identity: Vec<Color> =
            serde_json::from_value(source["color_identity"].clone())
                .map_err(|_| "missing or invalid source color identity")?;
        if color_identity.contains(&Color::C) {
            return Err("colorless is not a color identity component".into());
        }
        color_identity.sort_unstable();
        color_identity.dedup();
        Ok(Self {
            name: name.into(),
            legalities,
            conspiracy,
            ante,
            commander,
            time_lord_doctor,
            background,
            partners,
            color_identity,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkIndexRow {
    pub oracle_id: String,
    pub facts: BulkCardFacts,
    pub archive_line: usize,
    /// Exact input bytes, including a line terminator when present.
    pub raw_row_sha256: String,
    /// Existing fixture/reparse pin excluding the line terminator.
    pub record_sha256: String,
    pub source_index: u32,
    pub source_sha256: String,
    pub ast_sha256: Option<String>,
    pub status: BulkStatus,
    pub reason_code: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkIndex {
    pub rows: Vec<BulkIndexRow>,
}
impl BulkIndex {
    pub fn lookup(&self, id: &str) -> Option<&BulkIndexRow> {
        self.rows
            .binary_search_by(|row| row.oracle_id.as_str().cmp(id))
            .ok()
            .map(|i| &self.rows[i])
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkManifest {
    pub format_version: u32,
    pub ir_version: u32,
    pub rules_edition: String,
    pub rules_sha256: String,
    pub producer_build_id: String,
    pub archive_sha256: String,
    pub archive_manifest_sha256: String,
    pub parser_revision: String,
    pub parser_source_sha256: String,
    pub catalog: JsonByteProof,
    pub index: JsonByteProof,
    /// The `provenance.json` sidecar: the catalog's source text.
    pub provenance: JsonByteProof,
    /// `names.json`: every card name a player may choose (CR 201.4).
    pub names: JsonByteProof,
    pub catalog_digest: String,
    pub outcome_counts: BTreeMap<BulkStatus, usize>,
}
impl BulkManifest {
    pub fn validate(&self, expected_producer: &str) -> Result<(), String> {
        if self.format_version != BULK_FORMAT_VERSION
            || self.ir_version != CURRENT_IR_VERSION
            || self.rules_edition != RULES_EDITION
            || self.rules_sha256 != RULES_SHA256
            || !is_sha256(expected_producer)
            || self.producer_build_id != expected_producer
        {
            return Err("bulk version, rules or producer mismatch".into());
        }
        if !accepted_archives()?.iter().any(|archive| {
            archive.file_sha256 == self.archive_sha256
                && archive.manifest_sha256 == self.archive_manifest_sha256
                && archive.parser_revision == self.parser_revision
                && archive.parser_source_sha256 == self.parser_source_sha256
        }) {
            return Err("bulk archive or parser identity is not accepted".into());
        }
        if !(1..=CATALOG_MAX_BYTES).contains(&self.catalog.bytes)
            || !(1..=INDEX_MAX_BYTES).contains(&self.index.bytes)
            || !(1..=PROVENANCE_MAX_BYTES).contains(&self.provenance.bytes)
            || !(1..=NAMES_MAX_BYTES).contains(&self.names.bytes)
            || !is_sha256(&self.catalog.sha256)
            || !is_sha256(&self.index.sha256)
            || !is_sha256(&self.provenance.sha256)
            || !is_sha256(&self.names.sha256)
            || self.catalog.sha256 != self.catalog_digest
        {
            return Err("bulk payload proof is invalid".into());
        }
        Ok(())
    }
}

pub struct BulkArtifact {
    manifest_sha256: String,
    catalog: ValidatedCatalog,
    index: BulkIndex,
}
impl BulkArtifact {
    /// Native callers decode from bounded readers and provide both matching
    /// raw byte proofs. The catalog's source text stays in the sidecar: its
    /// producer checked the definitions against it, the manifest pins both
    /// files, and only sidecar readers (the tier scan) load and check it.
    pub fn verify(
        (manifest, manifest_proof): (BulkManifest, JsonByteProof),
        expected_manifest: &str,
        expected_producer: &str,
        (catalog, catalog_proof): (Catalog, JsonByteProof),
        (index, index_proof): (BulkIndex, JsonByteProof),
    ) -> Result<Self, String> {
        if !(1..=MANIFEST_MAX_BYTES).contains(&manifest_proof.bytes)
            || !is_sha256(expected_manifest)
            || manifest_proof.sha256 != expected_manifest
        {
            return Err("bulk manifest pin mismatch".into());
        }
        manifest.validate(expected_producer)?;
        if manifest.catalog != catalog_proof || manifest.index != index_proof {
            return Err("bulk payload byte proof mismatch".into());
        }
        let catalog = ValidatedCatalog::detached(catalog)?;
        if catalog.digest() != manifest.catalog_digest {
            return Err("bulk canonical catalog digest mismatch".into());
        }
        validate_index_with(&manifest, catalog.catalog(), &index, |_| Ok(None))?;
        Ok(Self {
            manifest_sha256: manifest_proof.sha256,
            catalog,
            index,
        })
    }

    /// Load `manifest.json`, `catalog.json` and `index.json` from `directory`.
    /// `pin` is the manifest's expected SHA-256; without one the manifest's
    /// own digest identifies the artifact (a packaged release pins it instead).
    pub fn load(directory: &Path, pin: Option<&str>, producer: &str) -> Result<Self, String> {
        let manifest: (BulkManifest, _) =
            read_bulk_file(&directory.join("manifest.json"), MANIFEST_MAX_BYTES)?;
        let pin = pin.unwrap_or(&manifest.1.sha256).to_owned();
        if manifest.1.sha256 != pin {
            return Err("bulk manifest pin mismatch".into());
        }
        manifest.0.validate(producer)?;
        let catalog = read_bulk_file(&directory.join("catalog.json"), manifest.0.catalog.bytes)?;
        let index = read_bulk_file(&directory.join("index.json"), manifest.0.index.bytes)?;
        Self::verify(manifest, &pin, producer, catalog, index)
    }

    /// The pinned `provenance.json` sidecar beside a loaded artifact.
    pub fn provenance(&self, directory: &Path) -> Result<BulkProvenance, String> {
        let manifest: (BulkManifest, _) =
            read_bulk_file(&directory.join("manifest.json"), MANIFEST_MAX_BYTES)?;
        if manifest.1.sha256 != self.manifest_sha256 {
            return Err("bulk manifest changed since load".into());
        }
        let (provenance, proof) = read_bulk_file(
            &directory.join("provenance.json"),
            manifest.0.provenance.bytes,
        )?;
        if proof != manifest.0.provenance {
            return Err("bulk provenance byte proof mismatch".into());
        }
        Ok(provenance)
    }

    pub fn manifest_sha256(&self) -> &str {
        &self.manifest_sha256
    }
    pub fn catalog(&self) -> &ValidatedCatalog {
        &self.catalog
    }
    pub fn lookup(&self, id: &str) -> Option<&BulkIndexRow> {
        self.index.lookup(id)
    }
}

/// The pinned `names.json` in `directory`, without its catalog.
pub fn read_card_names(directory: &Path, producer: &str) -> Result<Vec<CardNameRow>, String> {
    let (manifest, _): (BulkManifest, _) =
        read_bulk_file(&directory.join("manifest.json"), MANIFEST_MAX_BYTES)?;
    manifest.validate(producer)?;
    let (names, proof) = read_bulk_file(&directory.join("names.json"), manifest.names.bytes)?;
    if proof != manifest.names {
        return Err("bulk card names byte proof mismatch".into());
    }
    Ok(names)
}

/// One regular bulk file, strictly decoded with its byte proof.
pub fn read_bulk_file<T: DeserializeOwned>(
    path: &Path,
    limit: u64,
) -> Result<(T, JsonByteProof), String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(format!(
            "invalid regular input file or byte limit: {}",
            path.display()
        ));
    }
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    strict_read_seekable_verified(&mut file, limit).map_err(|e| format!("{}: {e}", path.display()))
}

struct IndexSource {
    oracle_id_matches: bool,
    facts: Result<BulkCardFacts, String>,
}

impl IndexSource {
    fn new(definition: &Definition, source: &Value) -> Self {
        Self {
            oracle_id_matches: source["oracle_id"] == definition.oracle_id,
            facts: BulkCardFacts::from_source(source),
        }
    }
}

/// Check an index row against its definition, and against the definition's
/// printed source when the caller holds it.
fn validate_definition(
    manifest: &BulkManifest,
    row: &BulkIndexRow,
    d: &Definition,
    source: Option<IndexSource>,
) -> Result<(), String> {
    let p = &d.provenance;
    let source_differs = match source {
        Some(source) => !source.oracle_id_matches || row.facts != source.facts?,
        None => false,
    };
    if row.oracle_id != d.oracle_id
        || source_differs
        || if let Some(back) = d.back_face.as_ref().filter(|_| d.layout.raw_parts() == 2) {
            row.facts.name != format!("{} // {}", d.name, back.name)
        } else {
            row.facts.name != d.name
        }
        || row.facts.color_identity.len() != d.characteristics.color_identity.len()
        || !row
            .facts
            .color_identity
            .iter()
            .all(|c| d.characteristics.color_identity.contains(c))
        || row.source_index != p.source_index
        || row.source_sha256 != p.source_sha256
        || row.ast_sha256.as_deref() != Some(p.ast_sha256.as_str())
        || p.archive_manifest_sha256 != manifest.archive_manifest_sha256
        || p.parser_sha256 != manifest.parser_source_sha256
    {
        return Err(format!(
            "bulk definition provenance mismatch for {}",
            row.oracle_id
        ));
    }
    Ok(())
}

pub fn validate_index(
    manifest: &BulkManifest,
    catalog: &Catalog,
    index: &BulkIndex,
) -> Result<(), String> {
    validate_index_with(manifest, catalog, index, |definition| {
        // A standalone index check does not own a validated catalog source.
        let source: Value = strict_read(&definition.provenance.source_json)?;
        Ok(Some(IndexSource::new(definition, &source)))
    })
}

fn validate_index_with(
    manifest: &BulkManifest,
    catalog: &Catalog,
    index: &BulkIndex,
    mut source: impl FnMut(&Definition) -> Result<Option<IndexSource>, String>,
) -> Result<(), String> {
    if !(1..=ARCHIVE_MAX_RECORDS).contains(&index.rows.len())
        || !index
            .rows
            .windows(2)
            .all(|r| r[0].oracle_id < r[1].oracle_id)
    {
        return Err("bulk index must contain unique, sorted Oracle identities".into());
    }
    let mut archive_lines = vec![false; index.rows.len()];
    let mut counts = BTreeMap::new();
    let mut definitions = catalog.definitions.iter();
    for row in &index.rows {
        let line = row
            .archive_line
            .checked_sub(2)
            .and_then(|i| archive_lines.get_mut(i));
        if line.is_none_or(|seen| std::mem::replace(seen, true))
            || !is_oracle_id(&row.oracle_id)
            || row.facts.name.is_empty()
            || row.facts.name.len() > 256
            || !is_sha256(&row.source_sha256)
            || !is_sha256(&row.raw_row_sha256)
            || !is_sha256(&row.record_sha256)
            || row.ast_sha256.as_ref().is_some_and(|s| !is_sha256(s))
        {
            return Err("invalid bulk index row identity".into());
        }
        *counts.entry(row.status).or_insert(0) += 1;
        match (row.status, &row.reason_code) {
            (BulkStatus::LoweredValidated, None) => {
                let d = definitions
                    .next()
                    .ok_or("bulk index success has no definition")?;
                validate_definition(manifest, row, d, source(d)?)?;
            }
            (BulkStatus::LoweredValidated, Some(_)) => {
                return Err("bulk index success has a reason code".into());
            }
            (_, Some(reason)) if !reason.is_empty() && reason.len() <= REASON_MAX_BYTES => {}
            _ => return Err("bulk index gap has no bounded reason code".into()),
        }
    }
    if definitions.next().is_some() || counts != manifest.outcome_counts {
        return Err("bulk index and manifest outcomes differ".into());
    }
    Ok(())
}
