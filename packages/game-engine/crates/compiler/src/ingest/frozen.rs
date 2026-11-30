//! Legacy wire envelopes used by frozen archive and fixture tooling.
use super::{
    CardInput, CardRecord, FaceRecord, Failure, RawValue, RecordSource, VerifiedRow, decode,
    r6::{Schema5Face, Schema5Record, Status, present},
};
use serde::Deserialize;

impl<'a> CardInput<'a> {
    pub(crate) fn frozen_fixture(raw: &'a str, verified: Option<&'a VerifiedRow>) -> Self {
        verified.map_or(
            Self::R5 {
                raw,
                checked_source: None,
            },
            VerifiedRow::card_input,
        )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    record_type: String,
    source_index: u32,
    oracle_identity: String,
    source_sha256: String,
    source: Box<RawValue>,
    status: String,
    faces: Vec<Face>,
    ast_sha256: Option<String>,
    /// R5 carries binder outputs whose contents are ignored.
    #[serde(default, rename = "binding")]
    _binding: serde::de::IgnoredAny,
    #[serde(default, rename = "bindingSha256")]
    _binding_sha256: serde::de::IgnoredAny,
    #[serde(default, rename = "resolution")]
    _resolution: serde::de::IgnoredAny,
    #[serde(default, rename = "resolutionSha256")]
    _resolution_sha256: serde::de::IgnoredAny,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Face {
    source_face_index: u32,
    status: String,
    result: Box<RawValue>,
}

pub(super) fn read_r5(raw: &str) -> Result<CardRecord, Failure> {
    let row: Record = decode(raw, "record")?;
    Ok(CardRecord {
        record_type: row.record_type,
        origin: RecordSource {
            source_index: row.source_index,
            oracle_identity: row.oracle_identity,
            source_sha256: row.source_sha256,
            source: row.source,
        },
        parsed: row.status == "parsed",
        faces: row
            .faces
            .into_iter()
            .map(|face| FaceRecord {
                source_face_index: face.source_face_index,
                attempted: face.status == "attempted",
                result: face.result,
            })
            .collect(),
        ast_sha256: row.ast_sha256,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct R6Record {
    record_type: String,
    source_index: u32,
    oracle_identity: String,
    source_sha256: String,
    source: Box<RawValue>,
    status: Status,
    faces: Vec<Schema5Face>,
    #[serde(default, deserialize_with = "present")]
    ast_sha256: Option<String>,
    printed: Box<RawValue>,
    printed_sha256: String,
    #[serde(default, rename = "binding")]
    _binding: serde::de::IgnoredAny,
    #[serde(default, rename = "bindingSha256")]
    _binding_sha256: serde::de::IgnoredAny,
    #[serde(default, rename = "resolution")]
    _resolution: serde::de::IgnoredAny,
    #[serde(default, rename = "resolutionSha256")]
    _resolution_sha256: serde::de::IgnoredAny,
}

pub(super) fn read_r6(raw: &str) -> Result<Schema5Record, Failure> {
    let row: R6Record = decode(raw, "printed.P1")?;
    Ok(Schema5Record {
        record_type: row.record_type,
        source_index: row.source_index,
        oracle_identity: row.oracle_identity,
        source_sha256: row.source_sha256,
        source: row.source,
        status: row.status,
        faces: row.faces,
        ast_sha256: row.ast_sha256,
        printed: row.printed,
        printed_sha256: row.printed_sha256,
    })
}
