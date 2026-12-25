//! The parser's archived AST as typed Rust, generated from
//! `packages/oracle-parser/src/ast.ts` by
//! `scripts/generate-rust-ast.ts` (never edited by hand; the engine checks
//! fail when it is stale). Every union decodes by an explicit discriminant and
//! every struct rejects unknown fields, so an archive row either decodes
//! completely or names the exact shape it violates. A leaf crate: compiler
//! edits never recompile the generated code.
//!
//! Printed evidence has separate path-aware decoders and a generated vocabulary.
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]
pub use generated::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
pub use steps::{
    AbilityNode, Offer, PrintedBlock, PrintedCarrier, PrintedClause, PrintedSymbol, ScalarPlace,
    SelfReference, StepList, StepModifiers, TreeEvent, TriggerModifiers,
};

// Generated layout is the generator's; rustfmt leaves it alone. `build.rs`
// wraps non-Copy items in `src/generated.rs` with `#[mtg_de::outline]` and
// outlines union `Serialize` bodies into `$OUT_DIR/generated.rs` so downstream
// crates (`mtg-compiler`) call one compiled body in this crate instead of
// copying derived `#[inline]` trait bodies across CGUs, while keeping the
// pinned `scripts/generate-rust-ast.ts` fingerprint intact.
#[rustfmt::skip]
mod field_inventory;
#[rustfmt::skip]
mod generated {
    #![allow(clippy::all, dead_code, non_camel_case_types)]
    include!(concat!(env!("OUT_DIR"), "/generated.rs"));
}
#[rustfmt::skip]
pub mod printed;
mod printed_decode;
#[rustfmt::skip]
mod steps;
#[rustfmt::skip]
pub mod vocab;

/// Decode one already-dispatched union member.
fn strict<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| e.to_string())
}

// Concrete non-generic serde entry points so downstream crates (mtg-compiler)
// never monomorphize the generated AST's Deserialize/Serialize graph. All
// `*_str` entry points decode into `Value` first so the AST's generated
// `Deserialize` impls monomorphize only once (for `Value`), never a second time
// for `StrRead`.
#[inline(never)]
pub fn decode_abilities_str(json: &str) -> Result<Vec<Ability>, serde_json::Error> {
    let value: Value = serde_json::from_str(json)?;
    decode_abilities_value(value)
}
#[inline(never)]
pub fn decode_abilities_value(value: Value) -> Result<Vec<Ability>, serde_json::Error> {
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_ability_str(json: &str) -> Result<Ability, serde_json::Error> {
    let value: Value = serde_json::from_str(json)?;
    decode_ability_value(value)
}
#[inline(never)]
pub fn decode_ability_value(value: Value) -> Result<Ability, serde_json::Error> {
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_sentence_value(value: Value) -> Result<Sentence, serde_json::Error> {
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_sentences_value(value: Value) -> Result<Vec<Sentence>, serde_json::Error> {
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_effect_value(value: Value) -> Result<Effect, serde_json::Error> {
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_condition_value(value: Value) -> Result<Condition, serde_json::Error> {
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_static_effect_value(value: Value) -> Result<StaticEffect, serde_json::Error> {
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_object_ref_value(value: Value) -> Result<ObjectRef, serde_json::Error> {
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_player_filter_value(value: Value) -> Result<PlayerFilter, serde_json::Error> {
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_amount_value(value: Value) -> Result<Amount, serde_json::Error> {
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_keyword_instance_str(json: &str) -> Result<KeywordInstance, serde_json::Error> {
    let value: Value = serde_json::from_str(json)?;
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_sentence_str(json: &str) -> Result<Sentence, serde_json::Error> {
    let value: Value = serde_json::from_str(json)?;
    decode_sentence_value(value)
}
#[inline(never)]
pub fn decode_activation_restriction_value(
    value: Value,
) -> Result<ActivationRestriction, serde_json::Error> {
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_object_filter_str(json: &str) -> Result<ObjectFilter, serde_json::Error> {
    let value: Value = serde_json::from_str(json)?;
    serde_json::from_value(value)
}
#[inline(never)]
pub fn decode_game_prohibition_str(json: &str) -> Result<GameProhibition, serde_json::Error> {
    let value: Value = serde_json::from_str(json)?;
    serde_json::from_value(value)
}
#[inline(never)]
pub fn encode_abilities_value(abilities: &[Ability]) -> Result<Value, serde_json::Error> {
    serde_json::to_value(abilities)
}
#[inline(never)]
pub fn encode_effect_value(effect: &Effect) -> Result<Value, serde_json::Error> {
    serde_json::to_value(effect)
}

/// The JSON text of a discriminant property, for matching literal tags.
fn tag(object: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).map(Value::to_string)
}

/// Insert literal tags removed by union dispatch into a serialized object
/// value (`tags` holds each tag's JSON text). Non-generic and non-inline so it
/// compiles once instead of once per union variant.
#[inline(never)]
fn insert_tags(mut value: Value, tags: &[(&str, &str)]) -> Result<Value, String> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| "tagged member is not an object".to_owned())?;
    for (key, json) in tags {
        let tag = serde_json::from_str(json).map_err(|e| e.to_string())?;
        object.insert((*key).to_owned(), tag);
    }
    Ok(value)
}

/// Encode one dispatched union member as a `Value` with its dispatch tags.
fn tagged_value<T: Serialize>(member: &T, tags: &[(&str, &str)]) -> Result<Value, String> {
    let value = serde_json::to_value(member).map_err(|e| e.to_string())?;
    insert_tags(value, tags)
}

/// A field whose only legal value is the integer `N`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Int<const N: i64>;
impl<'de, const N: i64> Deserialize<'de> for Int<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match i64::deserialize(deserializer)? {
            n if n == N => Ok(Int),
            n => Err(serde::de::Error::custom(format!("expected {N}, found {n}"))),
        }
    }
}

impl<const N: i64> Serialize for Int<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(N)
    }
}

/// A field whose only legal value is `true` (an optional flag that is either
/// printed or absent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct True;
impl<'de> Deserialize<'de> for True {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? {
            Ok(True)
        } else {
            Err(serde::de::Error::custom("expected true"))
        }
    }
}

impl Serialize for True {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(true)
    }
}

/// A field whose only legal value is `false`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct False;
impl<'de> Deserialize<'de> for False {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? {
            Err(serde::de::Error::custom("expected false"))
        } else {
            Ok(False)
        }
    }
}

impl Serialize for False {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(false)
    }
}
