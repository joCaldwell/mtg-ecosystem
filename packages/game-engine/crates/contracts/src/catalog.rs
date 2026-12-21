use crate::{AcceptedArchive, Definition};
#[cfg(feature = "schema")]
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize, de};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fmt};

/// The sole active Card IR schema accepted and emitted by the engine.
pub const CURRENT_IR_VERSION: u32 = 1;

#[cfg(feature = "schema")]
fn current_ir_version_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":"integer", "const":CURRENT_IR_VERSION})
}

pub const RULES_EDITION: &str = "2026-11-06";
pub const RULES_SHA256: &str = "524f5195a1e5f54bb13c735edf399ac717a4458e2713f398d1a3e6877186b829";
pub const SCENARIO_PROFILE: &str = "land-return-departure-scenario-v2";

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    #[cfg_attr(
        feature = "schema",
        schemars(schema_with = "current_ir_version_schema")
    )]
    pub schema_version: u32,
    pub rules_edition: String,
    pub rules_sha256: String,
    pub definitions: Vec<Definition>,
}

impl Catalog {
    /// Look up a definition in a validated, canonically ordered catalog.
    ///
    /// `read` and `validate` establish unique, increasing Oracle identities.
    /// Callers that mutate the public definition table must validate it again
    /// before lookup. The sorted table is its own index: lookup allocates no
    /// cache and retains no references that can become stale after replacement.
    pub fn definition_by_oracle_id(&self, oracle_id: &str) -> Option<&Definition> {
        self.definitions
            .binary_search_by(|definition| definition.oracle_id.as_str().cmp(oracle_id))
            .ok()
            .map(|index| &self.definitions[index])
    }

    pub fn validate(&self) -> Result<(), String> {
        self.validate_definitions(Definition::validate)
    }

    /// Validate a bulk catalog without its sidecar (`Definition::validate_detached`).
    pub fn validate_detached(&self) -> Result<(), String> {
        self.validate_definitions(Definition::validate_detached)
    }

    /// Validate a catalog generated from a single verified archive.
    pub fn validate_for_archive(&self, archive: &AcceptedArchive) -> Result<(), String> {
        self.validate_definitions(|definition| definition.validate_for_archive(archive))
    }

    fn validate_definitions(
        &self,
        mut validate: impl FnMut(&Definition) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.schema_version != CURRENT_IR_VERSION
            || self.rules_edition != RULES_EDITION
            || self.rules_sha256 != RULES_SHA256
        {
            return Err("unsupported IR version or rules snapshot".into());
        }
        for d in &self.definitions {
            validate(d)?;
        }
        if !self
            .definitions
            .windows(2)
            .all(|w| w[0].oracle_id < w[1].oracle_id)
        {
            return Err("catalog is not canonically ordered".into());
        }
        Ok(())
    }

    pub fn read(json: &str) -> Result<Self, String> {
        let c: Self = strict_read(json)?;
        c.validate()?;
        Ok(c)
    }
}

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Incremental byte hashing without retaining the input or performing OS I/O.
/// This sink does not canonicalize JSON: callers must emit the same ordered
/// bytes as `canonical` when they need an equivalent semantic digest.
pub struct Sha256Sink(Sha256);

impl Sha256Sink {
    pub fn new() -> Self {
        Self(Sha256::new())
    }
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }
    pub fn finalize_hex(self) -> String {
        format!("{:x}", self.0.finalize())
    }
}

impl Default for Sha256Sink {
    fn default() -> Self {
        Self::new()
    }
}

impl std::io::Write for Sha256Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Card IR canonicalization: UTF-8 compact serde_json Value (sorted object keys),
/// ordered arrays, exact quantities as strings. Separate from JS archive hashes.
pub fn canonical<T: Serialize>(value: &T) -> Result<String, String> {
    crate::canonical::canonical_string(value)
}

pub fn digest<T: Serialize>(value: &T) -> Result<String, String> {
    Ok(sha256(canonical(value)?.as_bytes()))
}

/// Structural schema of the executable wire types. Semantic validation uses the KIR checker.
#[cfg(feature = "schema")]
pub fn catalog_schema() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(Catalog)).expect("schema is JSON")
}

pub fn check_unique_json(json: &str) -> Result<(), String> {
    let _: UniqueJson = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn strict_read<T: de::DeserializeOwned>(json: &str) -> Result<T, String> {
    check_unique_json(json)?;
    serde_json::from_str(json).map_err(|e| e.to_string())
}

/// Check the exact build at the root during the duplicate-key scan, before
/// the current build's types attempt to decode a private payload.
pub fn strict_read_for_build<T: de::DeserializeOwned>(
    json: &str,
    build: &str,
) -> Result<T, String> {
    let mut decoder = serde_json::Deserializer::from_str(json);
    de::DeserializeSeed::deserialize(UniqueJsonVisitor(Some(build)), &mut decoder)
        .map_err(|error| error.to_string())?;
    decoder.end().map_err(|error| error.to_string())?;
    serde_json::from_str(json).map_err(|error| error.to_string())
}

/// Reject duplicates before tagged enums or maps could discard a repeated field.
pub(crate) struct UniqueJson;

impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(UniqueJsonVisitor(None))
    }
}

pub(crate) struct UniqueJsonVisitor<'a>(pub(crate) Option<&'a str>);

impl<'de> de::DeserializeSeed<'de> for UniqueJsonVisitor<'_> {
    type Value = UniqueJson;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

/// Zero-copy JSON string key/value helper that borrows unescaped strings from
/// `&str` inputs and falls back to `String` only for escaped keys or readers.
struct BorrowedStr<'de>(std::borrow::Cow<'de, str>);

impl<'de> Deserialize<'de> for BorrowedStr<'de> {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> de::Visitor<'de> for Visitor {
            type Value = BorrowedStr<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a JSON string")
            }
            fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Self::Value, E> {
                Ok(BorrowedStr(std::borrow::Cow::Borrowed(v)))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(BorrowedStr(std::borrow::Cow::Owned(v.to_owned())))
            }
            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(BorrowedStr(std::borrow::Cow::Owned(v)))
            }
        }
        d.deserialize_str(Visitor)
    }
}

impl<'de> de::Visitor<'de> for UniqueJsonVisitor<'_> {
    type Value = UniqueJson;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON without duplicate object keys")
    }
    fn visit_map<M: de::MapAccess<'de>>(self, mut m: M) -> Result<UniqueJson, M::Error> {
        const INLINE_CAP: usize = 16;
        let mut small = Vec::<std::borrow::Cow<'de, str>>::new();
        let mut large: Option<BTreeSet<std::borrow::Cow<'de, str>>> = None;
        let mut expected_build = self.0;
        while let Some(BorrowedStr(k)) = m.next_key::<BorrowedStr<'de>>()? {
            let is_build = expected_build.is_some() && k.as_ref() == "build_id";
            let inserted = if let Some(set) = &mut large {
                set.insert(k)
            } else if small.iter().any(|existing| existing.as_ref() == k.as_ref()) {
                false
            } else if small.len() < INLINE_CAP {
                small.push(k);
                true
            } else {
                let mut set: BTreeSet<std::borrow::Cow<'de, str>> = small.drain(..).collect();
                let ok = set.insert(k);
                large = Some(set);
                ok
            };
            if !inserted {
                return Err(de::Error::custom("duplicate JSON key"));
            }
            if let Some(expected) = expected_build.filter(|_| is_build) {
                let BorrowedStr(actual) = m.next_value::<BorrowedStr<'de>>()?;
                if actual.as_ref() != expected {
                    return Err(de::Error::custom("snapshot build identity mismatch"));
                }
                expected_build = None;
            } else {
                m.next_value::<UniqueJson>()?;
            }
        }
        if expected_build.is_some() {
            return Err(de::Error::custom("missing snapshot build identity"));
        }
        Ok(UniqueJson)
    }
    fn visit_seq<A: de::SeqAccess<'de>>(self, mut a: A) -> Result<UniqueJson, A::Error> {
        while a.next_element::<UniqueJson>()?.is_some() {}
        Ok(UniqueJson)
    }
    fn visit_bool<E: de::Error>(self, _: bool) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
    fn visit_f64<E: de::Error>(self, _: f64) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
    fn visit_str<E: de::Error>(self, _: &str) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
    fn visit_unit<E: de::Error>(self) -> Result<UniqueJson, E> {
        Ok(UniqueJson)
    }
}
