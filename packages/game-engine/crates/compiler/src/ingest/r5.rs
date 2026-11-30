//! The pinned R5 wire envelope.
use super::{CardRecord, FaceRecord, Failure, RawValue, RecordSource, decode};
use serde::Deserialize;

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

pub(super) fn read(raw: &str) -> Result<CardRecord, Failure> {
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
