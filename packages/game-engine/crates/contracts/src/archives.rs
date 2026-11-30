//! Accepted source identities are reviewed data, shared by lowering and IR validation.
use crate::{sha256, strict_read};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArchiveCut {
    R5,
    R6,
    /// R6 rows and header without the four retired binder fields; D0 pins
    /// the registered R6 cut each row equals once those fields are removed.
    R7,
}

impl ArchiveCut {
    /// Schema-5 cuts carry printed evidence and measured file pins.
    pub fn is_schema5(self) -> bool {
        matches!(self, Self::R6 | Self::R7)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct R6Pins {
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pending: bool,
    /// A measured cut whose producer is still under review. It authorizes
    /// archive intake and comparison but no tracked fixture rows, so no
    /// default consumer can select it before promotion clears the flag.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub candidate: bool,
    pub manifest_file: String,
    pub manifest_sha256: String,
    /// Historical full archive bytes were not retained; its committed records
    /// remain pinned individually. Extraction requires a known full-file hash.
    pub file_sha256: Option<String>,
    pub parser_revision: String,
    pub parser_source_sha256: String,
    pub corpus_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r6: Option<R6Pins>,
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
        if a.candidate && (!a.cut.is_schema5() || a.pending || !a.record_sha256.is_empty()) {
            return Err(
                "a candidate cut must be a measured schema-5 cut without record pins".into(),
            );
        }
        match (a.cut, a.pending, &a.r6) {
            (ArchiveCut::R6, true, None)
                if a.file_sha256.is_none() && a.record_sha256.is_empty() => {}
            // Bulk v2 carries the registered reviewed producer commit, never
            // the compiling checkout's revision.
            (ArchiveCut::R6 | ArchiveCut::R7, false, Some(pins))
                if a.file_sha256.is_some()
                    && a.parser_revision.len() == 40
                    && a.parser_revision
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                    && (1..=crate::bulk_catalog::ARCHIVE_MAX_BYTES).contains(&pins.file_bytes)
                    && (1..=crate::bulk_catalog::ARCHIVE_MAX_LINE_BYTES)
                        .contains(&pins.max_line_bytes)
                    && (1..=crate::bulk_catalog::ARCHIVE_MAX_RECORDS)
                        .contains(&(pins.input_records as usize))
                    && pins.name_catalog_names > 0
                    && [
                        &pins.canonical_records_sha256,
                        &pins.printed_schema_sha256,
                        &pins.printed_vocabulary_sha256,
                        &pins.printed_generator_sha256,
                        &pins.printed_records_sha256,
                        &pins.name_catalog_sha256,
                    ]
                    .into_iter()
                    .all(|hash| crate::bulk_catalog::is_sha256(hash)) => {}
            (ArchiveCut::R5, false, None) => {}
            _ => return Err("invalid archive cut registration".into()),
        }
        for h in [
            &a.manifest_sha256,
            &a.parser_source_sha256,
            &a.corpus_sha256,
        ]
        .into_iter()
        .chain(a.file_sha256.iter())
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
    let hash = sha256(manifest.trim_end().as_bytes());
    let a = registry
        .iter()
        .find(|a| !a.pending && a.manifest_sha256 == hash)
        .ok_or("unsupported archive version, source identity, or rules edition")?;
    if a.cut.is_schema5()
        && sha256(manifest.strip_suffix('\n').unwrap_or(manifest).as_bytes()) != hash
    {
        return Err("schema-5 header bytes differ from the registered header".into());
    }
    validate_header(&m, a, registry)?;
    Ok(a)
}

fn validate_header(
    m: &serde_json::Value,
    a: &AcceptedArchive,
    registry: &[AcceptedArchive],
) -> Result<(), String> {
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
    match a.cut {
        ArchiveCut::R5
            if m["schemaVersion"] == 4 && m["parser"]["revision"] == a.parser_revision =>
        {
            Ok(())
        }
        ArchiveCut::R6 | ArchiveCut::R7 if !a.pending => {
            let pins = a.r6.as_ref().ok_or("schema-5 cut has no measured pins")?;
            let r5 = registry.iter().find(|r| r.cut == ArchiveCut::R5);
            let baseline = match a.cut {
                // R6 extends the R5 rows; R7 is a registered R6 cut without
                // the binder fields, which its header may no longer summarize.
                ArchiveCut::R6 => {
                    let legacy = r5.ok_or("R6 cut has no R5 baseline")?;
                    m["legacy"]["manifestSha256"] == legacy.manifest_sha256
                        && m["legacy"]["fileSha256"].as_str() == legacy.file_sha256.as_deref()
                }
                _ => {
                    m["baseline"]["cut"] == "r6"
                        && registry.iter().any(|r| {
                            r.cut == ArchiveCut::R6
                                && !r.pending
                                && !r.candidate
                                && m["baseline"]["manifestSha256"] == r.manifest_sha256
                                && m["baseline"]["fileSha256"].as_str() == r.file_sha256.as_deref()
                        })
                        && m.as_object().is_some_and(|header| {
                            header.keys().all(|key| R7_FIELDS.contains(&key.as_str()))
                        })
                }
            };
            let cut = match a.cut {
                ArchiveCut::R6 => "r6",
                _ => "r7",
            };
            if baseline
                && m["schemaVersion"] == 5
                && m["cut"] == cut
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
                && r5.is_some_and(|r5| m["corpus"]["sha256"] == r5.corpus_sha256)
                && m["printedSummary"].is_object()
            {
                Ok(())
            } else {
                Err(format!("accepted {cut} archive metadata mismatch"))
            }
        }
        _ => Err("archive cut and schema mismatch".into()),
    }
}
pub fn accepted_provenance(manifest_sha256: &str, parser_sha256: &str) -> bool {
    accepted_archives().is_ok_and(|archives| {
        archives.iter().any(|a| {
            !a.pending
                && a.manifest_sha256 == manifest_sha256
                && a.parser_source_sha256 == parser_sha256
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepted_archives_require_the_matching_parser_and_exact_header() {
        {
            let header = include_str!("../../../tests/fixtures/archive-manifest-phase1-r5.json");
            let a = accepted_manifest(header).unwrap();
            assert!(accepted_provenance(
                &a.manifest_sha256,
                &a.parser_source_sha256
            ));
            assert!(!accepted_provenance(&a.manifest_sha256, &"0".repeat(64)));
            let mut m: serde_json::Value = strict_read(header).unwrap();
            m["parser"]["revision"] = "unaccepted".into();
            assert!(accepted_manifest(&m.to_string()).is_err());
        }
    }

    #[test]
    fn the_promoted_r6_accepts_its_exact_header_and_record_pins() {
        let r6 = accepted_archives()
            .unwrap()
            .iter()
            .find(|entry| entry.cut == ArchiveCut::R6)
            .unwrap();
        assert!(!r6.candidate && !r6.pending && !r6.record_sha256.is_empty());
        let header = include_str!(
            "../../../tests/fixtures/archive-manifest-r6-candidate-6a4226a5e7c5ed8d0044770ac4ededc8c2e5586217b80e53b454dd4a9f952b37.json"
        );
        assert_eq!(accepted_manifest(header).unwrap(), r6);
        assert!(accepted_provenance(
            &r6.manifest_sha256,
            &r6.parser_source_sha256
        ));
        let mut extra_lf = header.to_owned();
        extra_lf.push('\n');
        assert!(accepted_manifest(&extra_lf).is_err());

        let registry = accepted_archives().unwrap().to_vec();
        assert!(validate_registry(registry.clone()).is_ok());
        let edit = |change: &dyn Fn(&mut AcceptedArchive)| {
            let mut registry = registry.clone();
            change(
                registry
                    .iter_mut()
                    .find(|a| a.cut == ArchiveCut::R6)
                    .unwrap(),
            );
            validate_registry(registry)
        };
        assert!(edit(&|a| a.candidate = true).is_err());
        assert!(
            edit(&|a| {
                a.candidate = true;
                a.record_sha256.clear();
            })
            .is_ok()
        );
        assert!(edit(&|a| a.parser_revision.clear()).is_err());
        assert!(edit(&|a| a.parser_revision = "A".repeat(40)).is_err());
        let mut r5 = registry.clone();
        r5.iter_mut()
            .find(|a| a.cut == ArchiveCut::R5)
            .unwrap()
            .candidate = true;
        assert!(validate_registry(r5).is_err());
    }

    #[test]
    fn r7_header_pins_its_r6_baseline_and_carries_no_binder_summary() {
        let r7 = accepted_archives()
            .unwrap()
            .iter()
            .find(|entry| entry.cut == ArchiveCut::R7)
            .unwrap();
        assert!(!r7.candidate && !r7.pending && !r7.record_sha256.is_empty());
        let header = include_str!(
            "../../../tests/fixtures/archive-manifest-r7-candidate-0afa21ef4e5f422c8594140c27e7c87e4c0680a3301594a47ac285e9c5f90322.json"
        );
        assert_eq!(accepted_manifest(header).unwrap(), r7);
        let registry = accepted_archives().unwrap();
        let m: serde_json::Value = strict_read(header).unwrap();
        assert!(validate_header(&m, r7, registry).is_ok());
        let reject = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut m = m.clone();
            change(&mut m);
            validate_header(&m, r7, registry).is_err()
        };
        // The baseline must be a promoted R6 cut.
        let r5 = registry.iter().find(|a| a.cut == ArchiveCut::R5).unwrap();
        assert!(reject(
            &|m| m["baseline"]["manifestSha256"] = r5.manifest_sha256.clone().into()
        ));
        assert!(reject(&|m| m["baseline"]["cut"] = "r5".into()));
        assert!(reject(&|m| m["cut"] = "r6".into()));
        for key in ["legacy", "bindingSummary", "resolutionSummary"] {
            assert!(reject(&|m| m[key] = serde_json::json!({})), "{key}");
        }
    }

    #[test]
    fn measured_r6_uses_source_identity_and_the_pending_entry_cannot_authorize_rows() {
        let legacy = accepted_archives()
            .unwrap()
            .iter()
            .find(|entry| entry.cut == ArchiveCut::R5)
            .unwrap();
        let mut r6 = accepted_archives()
            .unwrap()
            .iter()
            .find(|entry| entry.cut == ArchiveCut::R6)
            .unwrap()
            .clone();
        if r6.pending {
            assert!(!accepted_provenance(
                &r6.manifest_sha256,
                &r6.parser_source_sha256
            ));
        }
        let digest = "1".repeat(64);
        r6.pending = false;
        r6.parser_revision = "2".repeat(40);
        r6.parser_source_sha256 = digest.clone();
        r6.r6 = Some(R6Pins {
            file_bytes: 1,
            max_line_bytes: 1,
            input_records: 1,
            canonical_records_sha256: digest.clone(),
            printed_schema_sha256: digest.clone(),
            printed_vocabulary_sha256: digest.clone(),
            printed_generator_sha256: digest.clone(),
            printed_records_sha256: digest.clone(),
            name_catalog_sha256: digest.clone(),
            name_catalog_names: 1,
        });
        let mut header = serde_json::json!({
            "recordType": "manifest", "artifactKind": "oracle-ast-archive", "cut": "r6",
            "schemaVersion": 5, "executable": false, "inputRecords": 1,
            "corpus": {"sha256": legacy.corpus_sha256, "canonicalRecordsSha256": digest},
            "parser": {"sourceSha256": digest},
            "rules": {"edition": crate::RULES_EDITION, "sha256": crate::RULES_SHA256},
            "printed": {"schemaVersion": 1, "schemaSha256": digest, "vocabularySha256": digest,
                "generatorSha256": digest, "recordsSha256": digest},
            "nameCatalog": {"sha256": digest, "names": 1}, "printedSummary": {},
            "legacy": {"manifestSha256": legacy.manifest_sha256, "fileSha256": legacy.file_sha256},
        });
        assert!(validate_header(&header, &r6, accepted_archives().unwrap()).is_ok());
        assert!(accepted_manifest(&header.to_string()).is_err());
        header["parser"]["revision"] = r6.parser_revision.clone().into();
        assert!(validate_header(&header, &r6, accepted_archives().unwrap()).is_err());
        header["schemaVersion"] = 4.into();
        assert!(validate_header(&header, &r6, accepted_archives().unwrap()).is_err());
    }
}
