//! Arena-backed streaming canonical JSON serializer matching
//! `serde_json::to_value(value).and_then(|v| serde_json::to_string(&v))`
//! byte-for-byte without allocating intermediate `serde_json::Value` or `BTreeMap` trees.
use serde::ser::{self, Serialize};
use std::cell::RefCell;
use std::fmt;
use std::io::Write;

#[derive(Debug)]
struct SerError(String);

impl fmt::Display for SerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SerError {}

impl ser::Error for SerError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

#[derive(Clone, Copy)]
struct Entry {
    key_start: usize,
    key_end: usize,
    val_start: usize,
    val_end: usize,
    order: u32,
}

struct Arena {
    out: Vec<u8>,
    keys: Vec<u8>,
    entries: Vec<Entry>,
    scratch: Vec<u8>,
}

impl Arena {
    fn new() -> Self {
        Self {
            out: Vec::with_capacity(4096),
            keys: Vec::with_capacity(1024),
            entries: Vec::with_capacity(128),
            scratch: Vec::with_capacity(4096),
        }
    }

    fn clear_and_trim(&mut self) {
        self.out.clear();
        self.keys.clear();
        self.entries.clear();
        self.scratch.clear();
        // Avoid retaining unusually large allocations (e.g. full-catalog canonicalization).
        if self.out.capacity() > 256 * 1024 {
            self.out.shrink_to(16 * 1024);
        }
        if self.scratch.capacity() > 256 * 1024 {
            self.scratch.shrink_to(16 * 1024);
        }
        if self.keys.capacity() > 64 * 1024 {
            self.keys.shrink_to(4 * 1024);
        }
        if self.entries.capacity() > 4096 {
            self.entries.shrink_to(256);
        }
    }
}

thread_local! {
    static ARENA: RefCell<Arena> = RefCell::new(Arena::new());
}

fn with_arena<R>(f: impl FnOnce(&mut Arena) -> R) -> R {
    ARENA.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            guard.clear_and_trim();
            let result = f(&mut guard);
            guard.clear_and_trim();
            result
        } else {
            let mut fallback = Arena::new();
            f(&mut fallback)
        }
    })
}

/// Appends canonical compact lexical-key JSON for `value` into `dest`.
pub fn canonical_into<T: Serialize + ?Sized>(value: &T, dest: &mut Vec<u8>) -> Result<(), String> {
    let start = dest.len();
    with_arena(|arena| {
        value.serialize(CanonicalSer { arena }).map_err(|e| e.0)?;
        dest.extend_from_slice(&arena.out);
        Ok::<(), String>(())
    })?;
    #[cfg(debug_assertions)]
    {
        let reference = serde_json::to_value(value)
            .and_then(|v| serde_json::to_string(&v))
            .map_err(|e| e.to_string())?;
        debug_assert_eq!(
            &dest[start..],
            reference.as_bytes(),
            "streaming canonical JSON differs from serde_json::to_value"
        );
    }
    let _ = start;
    Ok(())
}

/// Streams canonical compact lexical-key JSON for `value` into `writer`.
pub fn canonical_write<W: Write, T: Serialize + ?Sized>(
    value: &T,
    writer: &mut W,
) -> Result<(), String> {
    with_arena(|arena| {
        value.serialize(CanonicalSer { arena }).map_err(|e| e.0)?;
        #[cfg(debug_assertions)]
        {
            let reference = serde_json::to_value(value)
                .and_then(|v| serde_json::to_string(&v))
                .map_err(|e| e.to_string())?;
            debug_assert_eq!(
                arena.out.as_slice(),
                reference.as_bytes(),
                "streaming canonical JSON differs from serde_json::to_value"
            );
        }
        writer.write_all(&arena.out).map_err(|e| e.to_string())
    })
}

/// Canonical compact lexical-key JSON string for `value`.
pub fn canonical_string<T: Serialize + ?Sized>(value: &T) -> Result<String, String> {
    let mut bytes = Vec::with_capacity(256);
    canonical_into(value, &mut bytes)?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

#[inline]
fn write_json_str(out: &mut Vec<u8>, s: &str) -> Result<(), SerError> {
    if s.bytes().all(|b| b >= 0x20 && b != b'"' && b != b'\\') {
        out.push(b'"');
        out.extend_from_slice(s.as_bytes());
        out.push(b'"');
        Ok(())
    } else {
        serde_json::to_writer(out, s).map_err(|e| SerError(e.to_string()))
    }
}

#[inline]
fn write_u64(out: &mut Vec<u8>, mut v: u64) {
    let mut buf = [0u8; 20];
    let mut pos = buf.len();
    loop {
        pos -= 1;
        buf[pos] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.extend_from_slice(&buf[pos..]);
}

#[inline]
fn write_i64(out: &mut Vec<u8>, v: i64) {
    if v < 0 {
        out.push(b'-');
        write_u64(out, v.unsigned_abs());
    } else {
        write_u64(out, v as u64);
    }
}

struct CanonicalSer<'a> {
    arena: &'a mut Arena,
}

impl<'a> ser::Serializer for CanonicalSer<'a> {
    type Ok = ();
    type Error = SerError;
    type SerializeSeq = SeqSer<'a>;
    type SerializeTuple = SeqSer<'a>;
    type SerializeTupleStruct = SeqSer<'a>;
    type SerializeTupleVariant = TupleVariantSer<'a>;
    type SerializeMap = MapSer<'a>;
    type SerializeStruct = StructSer<'a>;
    type SerializeStructVariant = StructVariantSer<'a>;

    fn serialize_bool(self, v: bool) -> Result<(), SerError> {
        self.arena
            .out
            .extend_from_slice(if v { b"true" } else { b"false" });
        Ok(())
    }

    fn serialize_i8(self, v: i8) -> Result<(), SerError> {
        write_i64(&mut self.arena.out, i64::from(v));
        Ok(())
    }

    fn serialize_i16(self, v: i16) -> Result<(), SerError> {
        write_i64(&mut self.arena.out, i64::from(v));
        Ok(())
    }

    fn serialize_i32(self, v: i32) -> Result<(), SerError> {
        write_i64(&mut self.arena.out, i64::from(v));
        Ok(())
    }

    fn serialize_i64(self, v: i64) -> Result<(), SerError> {
        write_i64(&mut self.arena.out, v);
        Ok(())
    }

    fn serialize_i128(self, v: i128) -> Result<(), SerError> {
        write!(&mut self.arena.out, "{v}").map_err(|e| SerError(e.to_string()))
    }

    fn serialize_u8(self, v: u8) -> Result<(), SerError> {
        write_u64(&mut self.arena.out, u64::from(v));
        Ok(())
    }

    fn serialize_u16(self, v: u16) -> Result<(), SerError> {
        write_u64(&mut self.arena.out, u64::from(v));
        Ok(())
    }

    fn serialize_u32(self, v: u32) -> Result<(), SerError> {
        write_u64(&mut self.arena.out, u64::from(v));
        Ok(())
    }

    fn serialize_u64(self, v: u64) -> Result<(), SerError> {
        write_u64(&mut self.arena.out, v);
        Ok(())
    }

    fn serialize_u128(self, v: u128) -> Result<(), SerError> {
        write!(&mut self.arena.out, "{v}").map_err(|e| SerError(e.to_string()))
    }

    fn serialize_f32(self, v: f32) -> Result<(), SerError> {
        if !v.is_finite() {
            self.arena.out.extend_from_slice(b"null");
            Ok(())
        } else {
            serde_json::to_writer(&mut self.arena.out, &v).map_err(|e| SerError(e.to_string()))
        }
    }

    fn serialize_f64(self, v: f64) -> Result<(), SerError> {
        if !v.is_finite() {
            self.arena.out.extend_from_slice(b"null");
            Ok(())
        } else {
            serde_json::to_writer(&mut self.arena.out, &v).map_err(|e| SerError(e.to_string()))
        }
    }

    fn serialize_char(self, v: char) -> Result<(), SerError> {
        let mut buf = [0u8; 4];
        write_json_str(&mut self.arena.out, v.encode_utf8(&mut buf))
    }

    fn serialize_str(self, v: &str) -> Result<(), SerError> {
        write_json_str(&mut self.arena.out, v)
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<(), SerError> {
        self.arena.out.push(b'[');
        for (i, &b) in v.iter().enumerate() {
            if i != 0 {
                self.arena.out.push(b',');
            }
            write_u64(&mut self.arena.out, u64::from(b));
        }
        self.arena.out.push(b']');
        Ok(())
    }

    fn serialize_none(self) -> Result<(), SerError> {
        self.arena.out.extend_from_slice(b"null");
        Ok(())
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), SerError> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), SerError> {
        self.arena.out.extend_from_slice(b"null");
        Ok(())
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<(), SerError> {
        self.arena.out.extend_from_slice(b"null");
        Ok(())
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<(), SerError> {
        write_json_str(&mut self.arena.out, variant)
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        self.arena.out.push(b'{');
        write_json_str(&mut self.arena.out, variant)?;
        self.arena.out.push(b':');
        value.serialize(CanonicalSer { arena: self.arena })?;
        self.arena.out.push(b'}');
        Ok(())
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<SeqSer<'a>, SerError> {
        self.arena.out.push(b'[');
        Ok(SeqSer {
            arena: self.arena,
            first: true,
        })
    }

    fn serialize_tuple(self, _len: usize) -> Result<SeqSer<'a>, SerError> {
        self.arena.out.push(b'[');
        Ok(SeqSer {
            arena: self.arena,
            first: true,
        })
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<SeqSer<'a>, SerError> {
        self.arena.out.push(b'[');
        Ok(SeqSer {
            arena: self.arena,
            first: true,
        })
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<TupleVariantSer<'a>, SerError> {
        self.arena.out.push(b'{');
        write_json_str(&mut self.arena.out, variant)?;
        self.arena.out.extend_from_slice(b":[");
        Ok(TupleVariantSer {
            arena: self.arena,
            first: true,
        })
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<MapSer<'a>, SerError> {
        let out_start = self.arena.out.len();
        let keys_start = self.arena.keys.len();
        let entries_start = self.arena.entries.len();
        Ok(MapSer {
            arena: self.arena,
            out_start,
            keys_start,
            entries_start,
            pending_key: None,
            order: 0,
        })
    }

    fn serialize_struct(self, name: &'static str, _len: usize) -> Result<StructSer<'a>, SerError> {
        if name == "$serde_json::private::RawValue" {
            return Ok(StructSer::RawValue { arena: self.arena });
        }
        if name == "$serde_json::private::Number" {
            return Ok(StructSer::Number { arena: self.arena });
        }
        let out_start = self.arena.out.len();
        let keys_start = self.arena.keys.len();
        let entries_start = self.arena.entries.len();
        Ok(StructSer::Object(ObjectCollector {
            arena: self.arena,
            out_start,
            keys_start,
            entries_start,
            order: 0,
        }))
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<StructVariantSer<'a>, SerError> {
        self.arena.out.push(b'{');
        write_json_str(&mut self.arena.out, variant)?;
        self.arena.out.push(b':');
        let out_start = self.arena.out.len();
        let keys_start = self.arena.keys.len();
        let entries_start = self.arena.entries.len();
        Ok(StructVariantSer {
            collector: ObjectCollector {
                arena: self.arena,
                out_start,
                keys_start,
                entries_start,
                order: 0,
            },
        })
    }
}

struct SeqSer<'a> {
    arena: &'a mut Arena,
    first: bool,
}

impl<'a> ser::SerializeSeq for SeqSer<'a> {
    type Ok = ();
    type Error = SerError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        if !self.first {
            self.arena.out.push(b',');
        }
        self.first = false;
        value.serialize(CanonicalSer { arena: self.arena })
    }

    fn end(self) -> Result<(), SerError> {
        self.arena.out.push(b']');
        Ok(())
    }
}

impl<'a> ser::SerializeTuple for SeqSer<'a> {
    type Ok = ();
    type Error = SerError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        ser::SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<(), SerError> {
        ser::SerializeSeq::end(self)
    }
}

impl<'a> ser::SerializeTupleStruct for SeqSer<'a> {
    type Ok = ();
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        ser::SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<(), SerError> {
        ser::SerializeSeq::end(self)
    }
}

struct TupleVariantSer<'a> {
    arena: &'a mut Arena,
    first: bool,
}

impl<'a> ser::SerializeTupleVariant for TupleVariantSer<'a> {
    type Ok = ();
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        if !self.first {
            self.arena.out.push(b',');
        }
        self.first = false;
        value.serialize(CanonicalSer { arena: self.arena })
    }

    fn end(self) -> Result<(), SerError> {
        self.arena.out.extend_from_slice(b"]}");
        Ok(())
    }
}

struct ObjectCollector<'a> {
    arena: &'a mut Arena,
    out_start: usize,
    keys_start: usize,
    entries_start: usize,
    order: u32,
}

impl<'a> ObjectCollector<'a> {
    fn push_field<T: ?Sized + Serialize>(&mut self, key: &str, value: &T) -> Result<(), SerError> {
        let key_start = self.arena.keys.len();
        self.arena.keys.extend_from_slice(key.as_bytes());
        let key_end = self.arena.keys.len();
        let val_start = self.arena.out.len();
        value.serialize(CanonicalSer { arena: self.arena })?;
        let val_end = self.arena.out.len();
        let order = self.order;
        self.order = self.order.wrapping_add(1);
        self.arena.entries.push(Entry {
            key_start,
            key_end,
            val_start,
            val_end,
            order,
        });
        Ok(())
    }

    fn finish(self) -> Result<(), SerError> {
        finish_object(
            self.arena,
            self.out_start,
            self.keys_start,
            self.entries_start,
        )
    }
}

fn finish_object(
    arena: &mut Arena,
    out_start: usize,
    keys_start: usize,
    entries_start: usize,
) -> Result<(), SerError> {
    let entries = &mut arena.entries[entries_start..];
    if entries.is_empty() {
        arena.out.truncate(out_start);
        arena.out.extend_from_slice(b"{}");
        arena.keys.truncate(keys_start);
        arena.entries.truncate(entries_start);
        return Ok(());
    }
    let keys = &arena.keys;
    let already_strictly_sorted = entries.len() <= 1
        || entries
            .windows(2)
            .all(|w| keys[w[0].key_start..w[0].key_end] < keys[w[1].key_start..w[1].key_end]);
    if !already_strictly_sorted {
        entries.sort_unstable_by(|a, b| {
            keys[a.key_start..a.key_end]
                .cmp(&keys[b.key_start..b.key_end])
                .then(a.order.cmp(&b.order))
        });
    }
    arena.scratch.clear();
    arena.scratch.push(b'{');
    let mut wrote = false;
    let len = entries.len();
    for i in 0..len {
        let entry = entries[i];
        // Duplicate key matches `BTreeMap::insert` semantics: last value wins.
        if !already_strictly_sorted && i + 1 < len {
            let next = entries[i + 1];
            if arena.keys[entry.key_start..entry.key_end]
                == arena.keys[next.key_start..next.key_end]
            {
                continue;
            }
        }
        if wrote {
            arena.scratch.push(b',');
        }
        wrote = true;
        let key_str = std::str::from_utf8(&arena.keys[entry.key_start..entry.key_end])
            .map_err(|e| SerError(e.to_string()))?;
        write_json_str(&mut arena.scratch, key_str)?;
        arena.scratch.push(b':');
        arena
            .scratch
            .extend_from_slice(&arena.out[entry.val_start..entry.val_end]);
    }
    arena.scratch.push(b'}');
    arena.out.truncate(out_start);
    arena.out.extend_from_slice(&arena.scratch);
    arena.keys.truncate(keys_start);
    arena.entries.truncate(entries_start);
    Ok(())
}

enum StructSer<'a> {
    Object(ObjectCollector<'a>),
    RawValue { arena: &'a mut Arena },
    Number { arena: &'a mut Arena },
}

impl<'a> ser::SerializeStruct for StructSer<'a> {
    type Ok = ();
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        match self {
            Self::Object(collector) => collector.push_field(key, value),
            Self::RawValue { arena } => {
                let mut raw = Vec::new();
                value.serialize(RawStrExtractor(&mut raw))?;
                let parsed: serde_json::Value =
                    serde_json::from_slice(&raw).map_err(|e| SerError(e.to_string()))?;
                parsed.serialize(CanonicalSer { arena })
            }
            Self::Number { arena } => value.serialize(RawStrExtractor(&mut arena.out)),
        }
    }

    fn end(self) -> Result<(), SerError> {
        match self {
            Self::Object(collector) => collector.finish(),
            Self::RawValue { .. } | Self::Number { .. } => Ok(()),
        }
    }
}

struct StructVariantSer<'a> {
    collector: ObjectCollector<'a>,
}

impl<'a> ser::SerializeStructVariant for StructVariantSer<'a> {
    type Ok = ();
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        self.collector.push_field(key, value)
    }

    fn end(self) -> Result<(), SerError> {
        let arena_ptr_out = self.collector.arena;
        let out_start = self.collector.out_start;
        let keys_start = self.collector.keys_start;
        let entries_start = self.collector.entries_start;
        finish_object(arena_ptr_out, out_start, keys_start, entries_start)?;
        arena_ptr_out.out.push(b'}');
        Ok(())
    }
}

struct MapSer<'a> {
    arena: &'a mut Arena,
    out_start: usize,
    keys_start: usize,
    entries_start: usize,
    pending_key: Option<(usize, usize)>,
    order: u32,
}

impl<'a> ser::SerializeMap for MapSer<'a> {
    type Ok = ();
    type Error = SerError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), SerError> {
        let key_start = self.arena.keys.len();
        key.serialize(KeySer {
            out: &mut self.arena.keys,
        })?;
        let key_end = self.arena.keys.len();
        self.pending_key = Some((key_start, key_end));
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        let (key_start, key_end) = self
            .pending_key
            .take()
            .ok_or_else(|| SerError("serialize_value called before serialize_key".into()))?;
        let val_start = self.arena.out.len();
        value.serialize(CanonicalSer { arena: self.arena })?;
        let val_end = self.arena.out.len();
        let order = self.order;
        self.order = self.order.wrapping_add(1);
        self.arena.entries.push(Entry {
            key_start,
            key_end,
            val_start,
            val_end,
            order,
        });
        Ok(())
    }

    fn end(self) -> Result<(), SerError> {
        finish_object(
            self.arena,
            self.out_start,
            self.keys_start,
            self.entries_start,
        )
    }
}

/// Extracts raw string bytes from `serde_json::value::RawValue` / `Number` private fields.
struct RawStrExtractor<'a>(&'a mut Vec<u8>);

impl<'a> ser::Serializer for RawStrExtractor<'a> {
    type Ok = ();
    type Error = SerError;
    type SerializeSeq = ser::Impossible<(), SerError>;
    type SerializeTuple = ser::Impossible<(), SerError>;
    type SerializeTupleStruct = ser::Impossible<(), SerError>;
    type SerializeTupleVariant = ser::Impossible<(), SerError>;
    type SerializeMap = ser::Impossible<(), SerError>;
    type SerializeStruct = ser::Impossible<(), SerError>;
    type SerializeStructVariant = ser::Impossible<(), SerError>;

    fn serialize_str(self, v: &str) -> Result<(), SerError> {
        self.0.extend_from_slice(v.as_bytes());
        Ok(())
    }
    fn serialize_bool(self, _: bool) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_i8(self, _: i8) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_i16(self, _: i16) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_i32(self, _: i32) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_i64(self, _: i64) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_u8(self, _: u8) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_u16(self, _: u16) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_u32(self, _: u32) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_u64(self, _: u64) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_f32(self, _: f32) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_f64(self, _: f64) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_char(self, _: char) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_none(self) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_unit(self) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: &T,
    ) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<(), SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, SerError> {
        Err(SerError("expected raw string".into()))
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, SerError> {
        Err(SerError("expected raw string".into()))
    }
}

/// Map key serializer matching `serde_json::value::ser::MapKeySerializer`.
struct KeySer<'a> {
    out: &'a mut Vec<u8>,
}

fn key_must_be_string() -> SerError {
    SerError("key must be a string".into())
}

impl<'a> ser::Serializer for KeySer<'a> {
    type Ok = ();
    type Error = SerError;
    type SerializeSeq = ser::Impossible<(), SerError>;
    type SerializeTuple = ser::Impossible<(), SerError>;
    type SerializeTupleStruct = ser::Impossible<(), SerError>;
    type SerializeTupleVariant = ser::Impossible<(), SerError>;
    type SerializeMap = ser::Impossible<(), SerError>;
    type SerializeStruct = ser::Impossible<(), SerError>;
    type SerializeStructVariant = ser::Impossible<(), SerError>;

    fn serialize_bool(self, _: bool) -> Result<(), SerError> {
        Err(key_must_be_string())
    }
    fn serialize_i8(self, v: i8) -> Result<(), SerError> {
        write_i64(self.out, i64::from(v));
        Ok(())
    }
    fn serialize_i16(self, v: i16) -> Result<(), SerError> {
        write_i64(self.out, i64::from(v));
        Ok(())
    }
    fn serialize_i32(self, v: i32) -> Result<(), SerError> {
        write_i64(self.out, i64::from(v));
        Ok(())
    }
    fn serialize_i64(self, v: i64) -> Result<(), SerError> {
        write_i64(self.out, v);
        Ok(())
    }
    fn serialize_i128(self, v: i128) -> Result<(), SerError> {
        write!(self.out, "{v}").map_err(|e| SerError(e.to_string()))
    }
    fn serialize_u8(self, v: u8) -> Result<(), SerError> {
        write_u64(self.out, u64::from(v));
        Ok(())
    }
    fn serialize_u16(self, v: u16) -> Result<(), SerError> {
        write_u64(self.out, u64::from(v));
        Ok(())
    }
    fn serialize_u32(self, v: u32) -> Result<(), SerError> {
        write_u64(self.out, u64::from(v));
        Ok(())
    }
    fn serialize_u64(self, v: u64) -> Result<(), SerError> {
        write_u64(self.out, v);
        Ok(())
    }
    fn serialize_u128(self, v: u128) -> Result<(), SerError> {
        write!(self.out, "{v}").map_err(|e| SerError(e.to_string()))
    }
    fn serialize_f32(self, _: f32) -> Result<(), SerError> {
        Err(key_must_be_string())
    }
    fn serialize_f64(self, _: f64) -> Result<(), SerError> {
        Err(key_must_be_string())
    }
    fn serialize_char(self, v: char) -> Result<(), SerError> {
        let mut buf = [0u8; 4];
        self.out
            .extend_from_slice(v.encode_utf8(&mut buf).as_bytes());
        Ok(())
    }
    fn serialize_str(self, v: &str) -> Result<(), SerError> {
        self.out.extend_from_slice(v.as_bytes());
        Ok(())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), SerError> {
        Err(key_must_be_string())
    }
    fn serialize_none(self) -> Result<(), SerError> {
        Err(key_must_be_string())
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), SerError> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), SerError> {
        Err(key_must_be_string())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), SerError> {
        Err(key_must_be_string())
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<(), SerError> {
        self.out.extend_from_slice(variant.as_bytes());
        Ok(())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<(), SerError> {
        Err(key_must_be_string())
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, SerError> {
        Err(key_must_be_string())
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, SerError> {
        Err(key_must_be_string())
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, SerError> {
        Err(key_must_be_string())
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, SerError> {
        Err(key_must_be_string())
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, SerError> {
        Err(key_must_be_string())
    }
    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, SerError> {
        Err(key_must_be_string())
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, SerError> {
        Err(key_must_be_string())
    }
}
