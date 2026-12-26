//! Archive header validation and fixture provenance identities.
use crate::{sha256, strict_read};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

pub const FIXTURE_ARCHIVE_SHA256: &str =
    "1111111111111111111111111111111111111111111111111111111111111111";
pub const FIXTURE_MANIFEST_SHA256: &str =
    "2222222222222222222222222222222222222222222222222222222222222222";
pub const FIXTURE_PARSER_SHA256: &str =
    "3333333333333333333333333333333333333333333333333333333333333333";
pub const FIXTURE_PARSER_REVISION: &str = "0000000000000000000000000000000000000000";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArchiveCut {
    R7,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivePins {
    pub file_bytes: u64,
    pub max_line_bytes: usize,
    pub input_records: u32,
    pub canonical_records_sha256: String,
    pub printed_schema_sha256: String,
    pub printed_vocabulary_sha256: String,
    pub printed_generator_sha256: String,
    pub printed_records_sha256: String,
    pub name_catalog_sha256: String,
    pub name_catalog_names: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArchiveBaseline {
    pub cut: String,
    pub manifest_sha256: String,
    pub file_sha256: String,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptedArchive {
    pub cut: ArchiveCut,
    pub manifest_file: String,
    pub manifest_sha256: String,
    pub file_sha256: String,
    pub parser_revision: String,
    pub parser_source_sha256: String,
    pub corpus_sha256: String,
    #[serde(rename = "r6")]
    pub pins: ArchivePins,
    pub baseline: ArchiveBaseline,
}

static FIXTURE_ARCHIVE: LazyLock<AcceptedArchive> = LazyLock::new(|| AcceptedArchive {
    cut: ArchiveCut::R7,
    manifest_file: "fixture-cards.json".into(),
    manifest_sha256: FIXTURE_MANIFEST_SHA256.into(),
    file_sha256: FIXTURE_ARCHIVE_SHA256.into(),
    parser_revision: FIXTURE_PARSER_REVISION.into(),
    parser_source_sha256: FIXTURE_PARSER_SHA256.into(),
    corpus_sha256: FIXTURE_ARCHIVE_SHA256.into(),
    pins: ArchivePins {
        file_bytes: 0,
        max_line_bytes: 0,
        input_records: 0,
        canonical_records_sha256: FIXTURE_ARCHIVE_SHA256.into(),
        printed_schema_sha256: String::new(),
        printed_vocabulary_sha256: String::new(),
        printed_generator_sha256: String::new(),
        printed_records_sha256: FIXTURE_ARCHIVE_SHA256.into(),
        name_catalog_sha256: FIXTURE_ARCHIVE_SHA256.into(),
        name_catalog_names: 0,
    },
    baseline: ArchiveBaseline {
        cut: "r7".into(),
        manifest_sha256: "0".repeat(64),
        file_sha256: "0".repeat(64),
    },
});

/// Constant archive identity used when lowering embedded fixture card records,
/// so archive cuts on `main` never churn compiled fixture IR.
pub fn fixture_archive() -> &'static AcceptedArchive {
    &FIXTURE_ARCHIVE
}

/// Validate a schema-5 R7 archive header line directly from its own JSON fields.
pub fn accepted_manifest(manifest: &str) -> Result<AcceptedArchive, String> {
    const R7_FIELDS: &[&str] = &[
        "artifactKind",
        "baseline",
        "cardsChecked",
        "cardsOk",
        "corpus",
        "cut",
        "excluded",
        "executable",
        "inputRecords",
        "linesChecked",
        "linesOk",
        "nameCatalog",
        "paperEvidence",
        "parser",
        "printed",
        "printedSummary",
        "recordType",
        "rules",
        "schemaVersion",
        "scope",
    ];
    let trimmed = manifest.strip_suffix('\n').unwrap_or(manifest);
    if trimmed.ends_with('\n') || trimmed.ends_with('\r') {
        return Err("archive header has extra line terminator".into());
    }
    let m: serde_json::Value = strict_read(trimmed)?;
    let obj = m
        .as_object()
        .ok_or("archive header must be a JSON object")?;
    if !obj.keys().all(|key| R7_FIELDS.contains(&key.as_str()))
        || m["recordType"] != "manifest"
        || m["artifactKind"] != "oracle-ast-archive"
        || m["executable"] != false
        || m["schemaVersion"] != 5
        || m["cut"] != "r7"
        || m["rules"]["edition"] != crate::RULES_EDITION
        || m["rules"]["sha256"] != crate::RULES_SHA256
        || m["printed"]["schemaVersion"] != 1
        || !m["printedSummary"].is_object()
        || !m["parser"]
            .as_object()
            .is_some_and(|parser| parser.len() == 1)
    {
        return Err("unsupported archive version, source identity, or rules edition".into());
    }
    let baseline = match obj.get("baseline") {
        Some(value) => {
            let b: ArchiveBaseline = serde_json::from_value(value.clone())
                .map_err(|_| "invalid archive baseline".to_owned())?;
            if b.cut != "r7"
                || !crate::bulk_catalog::is_sha256(&b.manifest_sha256)
                || !crate::bulk_catalog::is_sha256(&b.file_sha256)
            {
                return Err("invalid archive baseline".into());
            }
            b
        }
        None => ArchiveBaseline {
            cut: "r7".into(),
            manifest_sha256: "0".repeat(64),
            file_sha256: "0".repeat(64),
        },
    };
    let hash_field = |val: &serde_json::Value| -> Result<String, String> {
        let s = val.as_str().ok_or("missing archive SHA-256 field")?;
        if !crate::bulk_catalog::is_sha256(s) {
            return Err("invalid archive SHA-256 field".into());
        }
        Ok(s.to_owned())
    };
    let parser_source_sha256 = hash_field(&m["parser"]["sourceSha256"])?;
    let corpus_sha256 = hash_field(&m["corpus"]["sha256"])?;
    let canonical_records_sha256 = hash_field(&m["corpus"]["canonicalRecordsSha256"])?;
    let printed_schema_sha256 = hash_field(&m["printed"]["schemaSha256"])?;
    let printed_vocabulary_sha256 = hash_field(&m["printed"]["vocabularySha256"])?;
    let printed_generator_sha256 = hash_field(&m["printed"]["generatorSha256"])?;
    let printed_records_sha256 = hash_field(&m["printed"]["recordsSha256"])?;
    let name_catalog_sha256 = hash_field(&m["nameCatalog"]["sha256"])?;
    let input_records = m["inputRecords"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| (1..=crate::bulk_catalog::ARCHIVE_MAX_RECORDS).contains(&(n as usize)))
        .ok_or("invalid archive inputRecords")?;
    let name_catalog_names = m["nameCatalog"]["names"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n > 0)
        .ok_or("invalid archive nameCatalog.names")?;
    let manifest_sha256 = sha256(trimmed.as_bytes());
    Ok(AcceptedArchive {
        cut: ArchiveCut::R7,
        manifest_file: format!("archive-manifest-r7-candidate-{manifest_sha256}.json"),
        manifest_sha256,
        file_sha256: String::new(),
        parser_revision: FIXTURE_PARSER_REVISION.into(),
        parser_source_sha256,
        corpus_sha256,
        pins: ArchivePins {
            file_bytes: 0,
            max_line_bytes: 0,
            input_records,
            canonical_records_sha256,
            printed_schema_sha256,
            printed_vocabulary_sha256,
            printed_generator_sha256,
            printed_records_sha256,
            name_catalog_sha256,
            name_catalog_names,
        },
        baseline,
    })
}

pub fn accepted_provenance(manifest_sha256: &str, parser_sha256: &str) -> bool {
    crate::bulk_catalog::is_sha256(manifest_sha256) && crate::bulk_catalog::is_sha256(parser_sha256)
}
