//! Duplicate-rejecting `serde_json::Value` deserialization support for
//! `#[mtg_de::via_value]`.
//!
//! Keeping one concrete `VerifiedValue` deserializer across internally-tagged
//! enums and boundary structs avoids `serde::private::de::content` single-CGU
//! explosions and cross-crate `Deserialize` re-monomorphization. When an outer
//! `#[mtg_de::via_value]` item already decoded into `StrictValue`, nested
//! `#[mtg_de::via_value]` items receive their `JsonValue` in O(1) without
//! re-walking or reallocating the subtree.
use serde::de::{
    self, Deserialize, DeserializeSeed, Deserializer, EnumAccess, IntoDeserializer, MapAccess,
    SeqAccess, Unexpected, VariantAccess, Visitor,
};
pub use serde_json::{Error as JsonError, Map as JsonMap, Value as JsonValue};
use std::{cell::Cell, fmt};

const VERIFIED_VALUE_TOKEN: &str = "$mtg_contracts::strict_value::VerifiedValue";

thread_local! {
    static STASH: Cell<Option<JsonValue>> = const { Cell::new(None) };
}

struct ClearStashOnDrop;
impl Drop for ClearStashOnDrop {
    fn drop(&mut self) {
        STASH.with(|slot| slot.set(None));
    }
}

/// Deserializes any JSON value while rejecting duplicate object keys at every
/// depth, matching `UniqueJson` semantics even outside `strict_read`.
/// When fed by [`VerifiedValue`], moves the already-verified `JsonValue` in O(1).
pub struct StrictValue(pub JsonValue);

impl<'de> Deserialize<'de> for StrictValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer
            .deserialize_newtype_struct(VERIFIED_VALUE_TOKEN, StrictValueVisitor)
            .map(Self)
    }
}

struct StrictValueVisitor;

impl<'de> Visitor<'de> for StrictValueVisitor {
    type Value = JsonValue;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any JSON value without duplicate object keys")
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<JsonValue, D::Error> {
        deserializer.deserialize_any(self)
    }

    fn visit_bytes<E: de::Error>(self, _v: &[u8]) -> Result<JsonValue, E> {
        STASH.with(|slot| {
            slot.take()
                .ok_or_else(|| de::Error::invalid_type(Unexpected::Bytes(&[]), &self))
        })
    }

    fn visit_bool<E>(self, v: bool) -> Result<JsonValue, E> {
        Ok(JsonValue::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<JsonValue, E> {
        Ok(JsonValue::from(v))
    }

    fn visit_u64<E>(self, v: u64) -> Result<JsonValue, E> {
        Ok(JsonValue::from(v))
    }

    fn visit_f64<E>(self, v: f64) -> Result<JsonValue, E> {
        Ok(serde_json::Number::from_f64(v)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null))
    }

    fn visit_str<E>(self, v: &str) -> Result<JsonValue, E> {
        Ok(JsonValue::String(v.to_owned()))
    }

    fn visit_string<E>(self, v: String) -> Result<JsonValue, E> {
        Ok(JsonValue::String(v))
    }

    fn visit_none<E>(self) -> Result<JsonValue, E> {
        Ok(JsonValue::Null)
    }

    fn visit_unit<E>(self) -> Result<JsonValue, E> {
        Ok(JsonValue::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<JsonValue, D::Error> {
        StrictValue::deserialize(deserializer).map(|v| v.0)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<JsonValue, A::Error> {
        let mut out = Vec::new();
        while let Some(StrictValue(item)) = seq.next_element()? {
            out.push(item);
        }
        Ok(JsonValue::Array(out))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<JsonValue, A::Error> {
        let mut out = JsonMap::new();
        while let Some((key, StrictValue(val))) = map.next_entry::<String, StrictValue>()? {
            if out.insert(key, val).is_some() {
                return Err(de::Error::custom("duplicate JSON key"));
            }
        }
        Ok(JsonValue::Object(out))
    }
}

/// Concrete deserializer over an already duplicate-checked [`JsonValue`].
/// Every `#[mtg_de::via_value]` body monomorphizes against this single type.
pub struct VerifiedValue(pub JsonValue);

#[inline(never)]
fn invalid_type(value: &JsonValue, expected: &'static str) -> JsonError {
    let unexpected = match value {
        JsonValue::Null => Unexpected::Unit,
        JsonValue::Bool(b) => Unexpected::Bool(*b),
        JsonValue::Number(n) => {
            if let Some(u) = n.as_u64() {
                Unexpected::Unsigned(u)
            } else if let Some(i) = n.as_i64() {
                Unexpected::Signed(i)
            } else if let Some(f) = n.as_f64() {
                Unexpected::Float(f)
            } else {
                Unexpected::Other("number")
            }
        }
        JsonValue::String(s) => Unexpected::Str(s),
        JsonValue::Array(_) => Unexpected::Seq,
        JsonValue::Object(_) => Unexpected::Map,
    };
    de::Error::invalid_type(unexpected, &expected)
}

#[inline]
fn visit_vec<'de, V: Visitor<'de>>(vec: Vec<JsonValue>, visitor: V) -> Result<V::Value, JsonError> {
    let mut seq = VerifiedSeqAccess {
        iter: vec.into_iter(),
    };
    let value = visitor.visit_seq(&mut seq)?;
    if seq.iter.len() == 0 {
        Ok(value)
    } else {
        Err(de::Error::invalid_length(
            seq.iter.len(),
            &"fewer elements in array",
        ))
    }
}

#[inline]
fn visit_object<'de, V: Visitor<'de>>(
    map: JsonMap<String, JsonValue>,
    visitor: V,
) -> Result<V::Value, JsonError> {
    let mut access = VerifiedMapAccess {
        iter: map.into_iter(),
        value: None,
    };
    visitor.visit_map(&mut access)
}

impl<'de> Deserializer<'de> for VerifiedValue {
    type Error = JsonError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        match self.0 {
            JsonValue::Null => visitor.visit_unit(),
            JsonValue::Bool(b) => visitor.visit_bool(b),
            JsonValue::Number(n) => JsonValue::Number(n).deserialize_any(visitor),
            JsonValue::String(s) => visitor.visit_string(s),
            JsonValue::Array(v) => visit_vec(v, visitor),
            JsonValue::Object(m) => visit_object(m, visitor),
        }
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_bool(visitor)
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_i8(visitor)
    }

    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_i16(visitor)
    }

    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_i32(visitor)
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_i64(visitor)
    }

    fn deserialize_i128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_i128(visitor)
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_u8(visitor)
    }

    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_u16(visitor)
    }

    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_u32(visitor)
    }

    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_u64(visitor)
    }

    fn deserialize_u128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_u128(visitor)
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_f32(visitor)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_f64(visitor)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_char(visitor)
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_str(visitor)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_string(visitor)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_bytes(visitor)
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_byte_buf(visitor)
    }

    #[inline]
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        match self.0 {
            JsonValue::Null => visitor.visit_none(),
            other => visitor.visit_some(VerifiedValue(other)),
        }
    }

    #[inline]
    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_unit(visitor)
    }

    #[inline]
    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        self.0.deserialize_unit_struct(name, visitor)
    }

    #[inline]
    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        if name == VERIFIED_VALUE_TOKEN {
            STASH.with(|slot| slot.set(Some(self.0)));
            let _guard = ClearStashOnDrop;
            visitor.visit_bytes(&[])
        } else {
            visitor.visit_newtype_struct(self)
        }
    }

    #[inline]
    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        match self.0 {
            JsonValue::Array(v) => visit_vec(v, visitor),
            other => Err(invalid_type(&other, "a sequence")),
        }
    }

    #[inline]
    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        self.deserialize_seq(visitor)
    }

    #[inline]
    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        self.deserialize_seq(visitor)
    }

    #[inline]
    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        match self.0 {
            JsonValue::Object(m) => visit_object(m, visitor),
            other => Err(invalid_type(&other, "a map")),
        }
    }

    #[inline]
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        match self.0 {
            JsonValue::Object(m) => visit_object(m, visitor),
            other => Err(invalid_type(&other, "a map")),
        }
    }

    #[inline]
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        match self.0 {
            JsonValue::String(variant) => visitor.visit_enum(VerifiedEnumAccess {
                variant,
                value: None,
            }),
            JsonValue::Object(map) if map.len() == 1 => {
                let (variant, value) = map.into_iter().next().unwrap();
                visitor.visit_enum(VerifiedEnumAccess {
                    variant,
                    value: Some(value),
                })
            }
            JsonValue::Object(map) => Err(de::Error::invalid_value(
                Unexpected::Map,
                &format!("map with 1 entry, found {}", map.len()).as_str(),
            )),
            other => Err(invalid_type(&other, "a string or externally-tagged map")),
        }
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        self.0.deserialize_identifier(visitor)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        drop(self.0);
        visitor.visit_unit()
    }
}

struct VerifiedSeqAccess {
    iter: std::vec::IntoIter<JsonValue>,
}

impl<'de> SeqAccess<'de> for VerifiedSeqAccess {
    type Error = JsonError;

    #[inline]
    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, JsonError> {
        match self.iter.next() {
            Some(value) => seed.deserialize(VerifiedValue(value)).map(Some),
            None => Ok(None),
        }
    }

    fn size_hint(&self) -> Option<usize> {
        match self.iter.size_hint() {
            (lower, Some(upper)) if lower == upper => Some(upper),
            _ => None,
        }
    }
}

struct VerifiedMapAccess {
    iter: serde_json::map::IntoIter,
    value: Option<JsonValue>,
}

impl<'de> MapAccess<'de> for VerifiedMapAccess {
    type Error = JsonError;

    #[inline]
    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, JsonError> {
        match self.iter.next() {
            Some((key, value)) => {
                self.value = Some(value);
                seed.deserialize(MapKeyDeserializer(key)).map(Some)
            }
            None => Ok(None),
        }
    }

    #[inline]
    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, JsonError> {
        match self.value.take() {
            Some(value) => seed.deserialize(VerifiedValue(value)),
            None => Err(de::Error::custom("value is missing")),
        }
    }

    fn size_hint(&self) -> Option<usize> {
        match self.iter.size_hint() {
            (lower, Some(upper)) if lower == upper => Some(upper),
            _ => None,
        }
    }
}

struct VerifiedEnumAccess {
    variant: String,
    value: Option<JsonValue>,
}

impl<'de> EnumAccess<'de> for VerifiedEnumAccess {
    type Error = JsonError;
    type Variant = VerifiedVariantAccess;

    #[inline]
    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Self::Variant), JsonError> {
        let variant = seed.deserialize(self.variant.into_deserializer())?;
        Ok((variant, VerifiedVariantAccess { value: self.value }))
    }
}

struct VerifiedVariantAccess {
    value: Option<JsonValue>,
}

impl<'de> VariantAccess<'de> for VerifiedVariantAccess {
    type Error = JsonError;

    #[inline]
    fn unit_variant(self) -> Result<(), JsonError> {
        match self.value {
            Some(value) => Err(invalid_type(&value, "unit variant")),
            None => Ok(()),
        }
    }

    #[inline]
    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, JsonError> {
        match self.value {
            Some(value) => seed.deserialize(VerifiedValue(value)),
            None => Err(de::Error::invalid_type(
                Unexpected::UnitVariant,
                &"newtype variant",
            )),
        }
    }

    #[inline]
    fn tuple_variant<V: Visitor<'de>>(
        self,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        match self.value {
            Some(JsonValue::Array(v)) => {
                if v.is_empty() {
                    visitor.visit_unit()
                } else {
                    visit_vec(v, visitor)
                }
            }
            Some(other) => Err(invalid_type(&other, "a sequence")),
            None => Err(de::Error::invalid_type(
                Unexpected::UnitVariant,
                &"tuple variant",
            )),
        }
    }

    #[inline]
    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        match self.value {
            Some(JsonValue::Object(m)) => visit_object(m, visitor),
            Some(other) => Err(invalid_type(&other, "a map")),
            None => Err(de::Error::invalid_type(
                Unexpected::UnitVariant,
                &"struct variant",
            )),
        }
    }
}

struct MapKeyDeserializer(String);

/// Parse a JSON object key as a numeric primitive using `serde_json`'s exact
/// RFC 8259 numeric grammar (no leading/trailing whitespace, no leading `+`,
/// no multi-digit leading zeroes, and matching `-0` / float / integer rules).
#[inline(never)]
fn parse_numeric_key<T: de::DeserializeOwned>(key: &str) -> Result<T, JsonError> {
    let bytes = key.as_bytes();
    if !matches!(bytes.first(), Some(b'0'..=b'9' | b'-'))
        || !matches!(bytes.last(), Some(b'0'..=b'9'))
    {
        return Err(de::Error::custom("expected numeric map key"));
    }
    let mut de = serde_json::Deserializer::from_str(key);
    let value = T::deserialize(&mut de)?;
    de.end()?;
    Ok(value)
}

macro_rules! parse_key_num {
    ($method:ident, $ty:ty, $visit:ident) => {
        fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
            visitor.$visit(parse_numeric_key::<$ty>(&self.0)?)
        }
    };
}

impl<'de> Deserializer<'de> for MapKeyDeserializer {
    type Error = JsonError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        visitor.visit_string(self.0)
    }

    parse_key_num!(deserialize_i8, i8, visit_i8);
    parse_key_num!(deserialize_i16, i16, visit_i16);
    parse_key_num!(deserialize_i32, i32, visit_i32);
    parse_key_num!(deserialize_i64, i64, visit_i64);
    parse_key_num!(deserialize_i128, i128, visit_i128);
    parse_key_num!(deserialize_u8, u8, visit_u8);
    parse_key_num!(deserialize_u16, u16, visit_u16);
    parse_key_num!(deserialize_u32, u32, visit_u32);
    parse_key_num!(deserialize_u64, u64, visit_u64);
    parse_key_num!(deserialize_u128, u128, visit_u128);
    parse_key_num!(deserialize_f32, f32, visit_f32);
    parse_key_num!(deserialize_f64, f64, visit_f64);

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        if self.0 == "true" {
            visitor.visit_bool(true)
        } else if self.0 == "false" {
            visitor.visit_bool(false)
        } else {
            Err(de::Error::invalid_type(Unexpected::Str(&self.0), &visitor))
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        self.0
            .into_deserializer()
            .deserialize_enum(name, variants, visitor)
    }

    serde::forward_to_deserialize_any! {
        char str string bytes byte_buf unit unit_struct seq tuple tuple_struct
        map struct identifier ignored_any
    }
}

/// Extract an internally-tagged enum's string tag from an object value,
/// removing the tag key from the returned map.
#[inline(never)]
pub fn extract_tag(
    value: JsonValue,
    tag_key: &'static str,
) -> Result<(String, JsonMap<String, JsonValue>), JsonError> {
    let mut map = match value {
        JsonValue::Object(map) => map,
        _ => return Err(de::Error::custom("expected a JSON object")),
    };
    let tag = match map.remove(tag_key) {
        Some(JsonValue::String(s)) => s,
        Some(_) => {
            return Err(de::Error::custom(format!(
                "expected string tag `{tag_key}`"
            )));
        }
        None => return Err(de::Error::missing_field(tag_key)),
    };
    Ok((tag, map))
}

/// Extract an adjacently-tagged (`tag` + `content`) enum's tag and optional
/// content value from a JSON object.
#[inline(never)]
pub fn extract_tag_content(
    value: JsonValue,
    tag_key: &'static str,
    content_key: &'static str,
    deny_unknown: bool,
) -> Result<(String, Option<JsonValue>), JsonError> {
    let mut map = match value {
        JsonValue::Object(map) => map,
        _ => return Err(de::Error::custom("expected a JSON object")),
    };
    let tag = match map.remove(tag_key) {
        Some(JsonValue::String(s)) => s,
        Some(_) => {
            return Err(de::Error::custom(format!(
                "expected string tag `{tag_key}`"
            )));
        }
        None => return Err(de::Error::missing_field(tag_key)),
    };
    let content = map.remove(content_key);
    if deny_unknown && let Some((extra, _)) = map.iter().next() {
        return Err(de::Error::custom(format!(
            "unknown field `{extra}`, expected `{tag_key}` or `{content_key}`"
        )));
    }
    Ok((tag, content))
}

/// Reject any unexpected keys remaining on a `deny_unknown_fields` unit variant.
#[inline(never)]
pub fn reject_extra_fields(map: &JsonMap<String, JsonValue>) -> Result<(), JsonError> {
    reject_unknown_fields(map, &[])
}

/// Reject any unexpected keys remaining after known fields have been removed.
#[inline(never)]
pub fn reject_unknown_fields(
    map: &JsonMap<String, JsonValue>,
    expected: &'static [&'static str],
) -> Result<(), JsonError> {
    if let Some((key, _)) = map.iter().next() {
        return Err(de::Error::unknown_field(key, expected));
    }
    Ok(())
}

/// Unwrap a JSON object for direct field extraction in `#[mtg_de::via_value]`.
#[inline(never)]
pub fn expect_object(value: JsonValue) -> Result<JsonMap<String, JsonValue>, JsonError> {
    match value {
        JsonValue::Object(map) => Ok(map),
        other => Err(invalid_type(&other, "a map")),
    }
}

/// Unwrap a fixed-length JSON array for tuple/tuple-variant deserialization.
#[inline(never)]
pub fn expect_array(
    value: JsonValue,
    expected: usize,
) -> Result<std::vec::IntoIter<JsonValue>, JsonError> {
    match value {
        JsonValue::Array(v) if v.len() == expected => Ok(v.into_iter()),
        JsonValue::Array(v) => Err(de::Error::invalid_length(
            v.len(),
            &format!("tuple of length {expected}").as_str(),
        )),
        other => Err(invalid_type(&other, "a sequence")),
    }
}

/// Extract an externally-tagged enum's variant name and optional payload.
#[inline(never)]
pub fn extract_external_enum(value: JsonValue) -> Result<(String, Option<JsonValue>), JsonError> {
    match value {
        JsonValue::String(variant) => Ok((variant, None)),
        JsonValue::Object(map) if map.len() == 1 => {
            let (variant, payload) = map.into_iter().next().unwrap();
            Ok((variant, Some(payload)))
        }
        JsonValue::Object(map) => Err(de::Error::invalid_value(
            Unexpected::Map,
            &format!("map with 1 entry, found {}", map.len()).as_str(),
        )),
        other => Err(invalid_type(&other, "a string or externally-tagged map")),
    }
}

/// Deserializer for an absent struct field, matching serde's `missing_field`:
/// yields `None` for `Option<T>` (and newtypes over it) and `missing_field`
/// for all other types.
pub struct MissingField(pub &'static str);

impl<'de> Deserializer<'de> for MissingField {
    type Error = JsonError;

    fn deserialize_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, JsonError> {
        Err(de::Error::missing_field(self.0))
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, JsonError> {
        visitor.visit_none()
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, JsonError> {
        self.deserialize_any(visitor)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct seq tuple tuple_struct map struct
        identifier ignored_any
    }
}
