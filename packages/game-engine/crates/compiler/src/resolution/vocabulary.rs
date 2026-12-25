//! The vocabulary of the account Rust proves from the printed card
//! ([`block_account`](crate::compose::block_account)): every reference in a
//! closed set of referents, every printed step as an event or a structural
//! scope, and every printed token in the block's span certificate. Rust owns
//! these shapes; no archive field carries them. Each union decodes by an
//! explicit discriminant and every struct rejects unknown fields, so a
//! malformed account names the exact shape it violates.
//!
//! - `effects`: archived AST effect tag enum (`StepEntryEventAstEffect`).
//! - `refs`: resolved referents, controller/player relations, and `RefEntry`.
//! - `steps`: `InstructionStep`, `StructuralScope`, and `StepEntry`.

mod effects;
mod refs;
mod steps;

pub use effects::StepEntryEventAstEffect;
pub use refs::{
    ControllerRole, LitSelection, Past, PlayerRelation, RefEntry, RefEntryDerived,
    RefEntryDerivedDerived, RefEntryEvaluated, RefEntryRef, ResolvedRef, ResolvedRefAnnouncedX,
    ResolvedRefAttachedTo, ResolvedRefBoundVar, ResolvedRefController, ResolvedRefEventObject,
    ResolvedRefEventPlayer, ResolvedRefEventStackObject, ResolvedRefSource, ResolvedRefSpellTarget,
    ResolvedRefTarget, ResolvedRefTogether,
};
pub use steps::{InstructionStep, StepEntry, StepEntryEvent, StepEntryScope, StructuralScope};

use mtg_oracle_ast::Int;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// Decode one already-dispatched union member.
fn strict<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub enum LitOracleResolution {
    #[serde(rename = "oracle-resolution")]
    OracleResolution,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub enum LitBullet {
    #[serde(rename = "bullet")]
    Bullet,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpanSegmentTrivia {
    pub start: i64,
    pub end: i64,
    pub trivia: LitBullet,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpanSegmentFields {
    pub start: i64,
    pub end: i64,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpanSegment {
    Trivia(Box<SpanSegmentTrivia>),
    Fields(Box<SpanSegmentFields>),
}
impl Serialize for SpanSegment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            SpanSegment::Trivia(member) => member.serialize(serializer),
            SpanSegment::Fields(member) => member.serialize(serializer),
        }
    }
}
impl<'de> Deserialize<'de> for SpanSegment {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[allow(unused_mut)]
        match Value::deserialize(deserializer)? {
            Value::Object(mut object) => {
                if object.contains_key("fields") {
                    strict(Value::Object(object))
                        .map(SpanSegment::Fields)
                        .map_err(|e| format!("SpanSegment::Fields: {e}"))
                } else {
                    strict(Value::Object(object))
                        .map(SpanSegment::Trivia)
                        .map_err(|e| format!("SpanSegment::Trivia: {e}"))
                }
            }
            other => Err(format!("SpanSegment: unexpected {other}")),
        }
        .map_err(D::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpanCertificate {
    pub bytes: i64,
    pub segments: Vec<SpanSegment>,
}

/// The block's span certificate (the only spans shape the account proves).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlockResolutionSpans {
    pub certificate: Box<SpanCertificate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BlockResolution {
    pub refs: Vec<RefEntry>,
    pub steps: Vec<StepEntry>,
    pub spans: Box<BlockResolutionSpans>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FaceResolution {
    #[serde(rename = "sourceFaceIndex")]
    pub source_face_index: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocks: Option<Vec<BlockResolution>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CardResolution {
    #[serde(rename = "artifactKind")]
    pub artifact_kind: LitOracleResolution,
    #[serde(rename = "schemaVersion")]
    pub schema_version: Int<1>,
    pub faces: Vec<FaceResolution>,
}
