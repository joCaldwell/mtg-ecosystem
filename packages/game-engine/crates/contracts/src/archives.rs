//! Accepted source identities are reviewed data, shared by lowering and IR validation.
use crate::{sha256, strict_read};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArchiveCut {
    R7,
}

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
#[serde(deny_unknown_fields)]
pub struct AcceptedArchive {
    pub cut: ArchiveCut,
    /// A measured cut whose producer is still under review. It authorizes
    /// archive intake and comparison but no tracked fixture rows, so no
    /// default consumer can select it before promotion clears the flag.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub candidate: bool,
    pub manifest_file: String,
    pub manifest_sha256: String,
    pub file_sha256: String,
    pub parser_revision: String,
    pub parser_source_sha256: String,
    pub corpus_sha256: String,
    #[serde(rename = "r6")]
    pub pins: ArchivePins,
    /// Reviewed raw-record hashes bound to this origin, independent of the
    /// mutable archive filename on a provenance row. Extraction extends these
    /// only after verifying the retained full archive hash and original bytes.
    pub record_sha256: std::collections::BTreeSet<String>,
}
static ARCHIVES: LazyLock<Result<Vec<AcceptedArchive>, String>> = LazyLock::new(|| {
    parse_archive_registry(include_str!(
        "../../../tests/fixtures/accepted-archives.json"
    ))
});

pub fn parse_archive_registry(raw: &str) -> Result<Vec<AcceptedArchive>, String> {
    validate_registry(strict_read(raw)?)
}

fn validate_registry(archives: Vec<AcceptedArchive>) -> Result<Vec<AcceptedArchive>, String> {
    let mut identities = std::collections::BTreeSet::new();
    for a in &archives {
        if a.candidate && !a.record_sha256.is_empty() {
            return Err("a candidate cut cannot authorize fixture records".into());
        }
        let pins = &a.pins;
        // Bulk v2 carries the registered producer commit, never the compiling checkout's revision.
        if a.parser_revision.len() != 40
            || !a
                .parser_revision
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || !(1..=crate::bulk_catalog::ARCHIVE_MAX_BYTES).contains(&pins.file_bytes)
            || !(1..=crate::bulk_catalog::ARCHIVE_MAX_LINE_BYTES).contains(&pins.max_line_bytes)
            || !(1..=crate::bulk_catalog::ARCHIVE_MAX_RECORDS)
                .contains(&(pins.input_records as usize))
            || pins.name_catalog_names == 0
            || ![
                &pins.canonical_records_sha256,
                &pins.printed_schema_sha256,
                &pins.printed_vocabulary_sha256,
                &pins.printed_generator_sha256,
                &pins.printed_records_sha256,
                &pins.name_catalog_sha256,
            ]
            .into_iter()
            .all(|hash| crate::bulk_catalog::is_sha256(hash))
        {
            return Err("invalid archive cut registration".into());
        }
        for h in [
            &a.manifest_sha256,
            &a.parser_source_sha256,
            &a.corpus_sha256,
            &a.file_sha256,
        ]
        .into_iter()
        .chain(a.record_sha256.iter())
        {
            if h.len() != 64
                || !h
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err("invalid accepted archive SHA-256".into());
            }
        }
        if !identities.insert(&a.manifest_sha256) {
            return Err("duplicate accepted archive identity".into());
        }
    }
    Ok(archives)
}
pub fn accepted_archives() -> Result<&'static [AcceptedArchive], String> {
    ARCHIVES.as_ref().map(Vec::as_slice).map_err(Clone::clone)
}
pub fn accepted_manifest(manifest: &str) -> Result<&'static AcceptedArchive, String> {
    registered_manifest(manifest, accepted_archives()?)
}

pub fn registered_manifest<'a>(
    manifest: &str,
    registry: &'a [AcceptedArchive],
) -> Result<&'a AcceptedArchive, String> {
    let m: serde_json::Value = strict_read(manifest)?;
    let hash = sha256(manifest.strip_suffix('\n').unwrap_or(manifest).as_bytes());
    let a = registry
        .iter()
        .find(|a| a.manifest_sha256 == hash)
        .ok_or("unsupported archive version, source identity, or rules edition")?;
    validate_header(&m, a)?;
    Ok(a)
}

fn validate_header(m: &serde_json::Value, a: &AcceptedArchive) -> Result<(), String> {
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
    if m["recordType"] != "manifest"
        || m["artifactKind"] != "oracle-ast-archive"
        || m["executable"] != false
        || m["parser"]["sourceSha256"] != a.parser_source_sha256
        || m["corpus"]["sha256"] != a.corpus_sha256
        || m["rules"]["edition"] != crate::RULES_EDITION
    {
        return Err("accepted archive metadata mismatch".into());
    }
    // Immutable R7 headers carry the writer's D0 provenance. The baseline is
    // a build input in inputs.lock.json and has no archive registration.
    const D0_HEADER_SHA256: &str =
        "1732e894984e0574d8ae100411c9f01fc22aca12baaa46cd64bc43d7fab7b4af";
    const D0_FILE_SHA256: &str = "3b9202f51ab3fc1e4250fbc42b7b5d8630f85b0604ec7dc75da8abf96f1a65fb";
    let pins = &a.pins;
    if m["baseline"]["cut"] == "r6"
        && m["baseline"]["manifestSha256"] == D0_HEADER_SHA256
        && m["baseline"]["fileSha256"] == D0_FILE_SHA256
        && m.as_object()
            .is_some_and(|header| header.keys().all(|key| R7_FIELDS.contains(&key.as_str())))
        && m["schemaVersion"] == 5
        && m["cut"] == "r7"
        && m["parser"]
            .as_object()
            .is_some_and(|parser| parser.len() == 1)
        && m["rules"]["sha256"] == crate::RULES_SHA256
        && m["printed"]["schemaVersion"] == 1
        && m["printed"]["schemaSha256"] == pins.printed_schema_sha256
        && m["printed"]["vocabularySha256"] == pins.printed_vocabulary_sha256
        && m["printed"]["generatorSha256"] == pins.printed_generator_sha256
        && m["printed"]["recordsSha256"] == pins.printed_records_sha256
        && m["nameCatalog"]["sha256"] == pins.name_catalog_sha256
        && m["nameCatalog"]["names"].as_u64() == Some(pins.name_catalog_names as u64)
        && m["inputRecords"] == pins.input_records
        && m["corpus"]["canonicalRecordsSha256"] == pins.canonical_records_sha256
        && m["printedSummary"].is_object()
    {
        Ok(())
    } else {
        Err("accepted r7 archive metadata mismatch".into())
    }
}
pub fn accepted_provenance(manifest_sha256: &str, parser_sha256: &str) -> bool {
    accepted_archives().is_ok_and(|archives| {
        archives.iter().any(|a| {
            a.manifest_sha256 == manifest_sha256 && a.parser_source_sha256 == parser_sha256
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r7_header_pins_its_d0_baseline_and_carries_no_binder_summary() {
        let header = include_str!(
            "../../../tests/fixtures/archive-manifest-r7-candidate-0afa21ef4e5f422c8594140c27e7c87e4c0680a3301594a47ac285e9c5f90322.json"
        );
        let r7 = accepted_archives().unwrap().first().unwrap();
        assert!(!r7.candidate && !r7.record_sha256.is_empty());
        assert_eq!(accepted_manifest(header).unwrap(), r7);
        assert!(accepted_provenance(
            &r7.manifest_sha256,
            &r7.parser_source_sha256
        ));
        assert!(!accepted_provenance(&r7.manifest_sha256, &"0".repeat(64)));
        assert!(accepted_manifest(&format!("{header}\n")).is_err());

        let m: serde_json::Value = strict_read(header).unwrap();
        assert!(validate_header(&m, r7).is_ok());
        let reject = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut m = m.clone();
            change(&mut m);
            validate_header(&m, r7).is_err()
        };
        assert!(reject(
            &|m| m["baseline"]["manifestSha256"] = "0".repeat(64).into()
        ));
        assert!(reject(
            &|m| m["baseline"]["fileSha256"] = "0".repeat(64).into()
        ));
        assert!(reject(&|m| m["baseline"]["cut"] = "unknown".into()));
        assert!(reject(&|m| m["cut"] = "unknown".into()));
        for key in ["legacy", "bindingSummary", "resolutionSummary"] {
            assert!(reject(&|m| m[key] = serde_json::json!({})), "{key}");
        }
    }
}
