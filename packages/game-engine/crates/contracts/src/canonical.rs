//! Shared type-erased JSON serialization sink plus arena-backed canonical and
//! compact JSON encoders.
//!
//! Routing canonical JSON, compact JSON, and byte-length charging through a
//! single concrete `ErasedSer` (`&mut dyn JsonSink`) means every `#[derive(Serialize)]`
//! type monomorphizes once instead of once per serializer backend.
use serde::ser::{self, Serialize};
use std::cell::RefCell;
use std::fmt;
use std::io::Write;

#[derive(Debug)]
pub struct SerError(pub String);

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

/// Opaque per-compound stack frame passed between `ErasedSer` and `JsonSink`.
#[derive(Clone, Copy, Default)]
pub struct SinkFrame {
    pub a: usize,
    pub b: usize,
    pub c: usize,
    pub d: usize,
    pub e: usize,
    pub order: u32,
    pub flags: u32,
}

/// Non-generic JSON serialization sink backing `ErasedSer`.
pub trait JsonSink {
    fn serialize_bool(&mut self, v: bool) -> Result<(), SerError>;
    fn serialize_i64(&mut self, v: i64) -> Result<(), SerError>;
    fn serialize_i128(&mut self, v: i128) -> Result<(), SerError>;
    fn serialize_u64(&mut self, v: u64) -> Result<(), SerError>;
    fn serialize_u128(&mut self, v: u128) -> Result<(), SerError>;
    fn serialize_f32(&mut self, v: f32) -> Result<(), SerError>;
    fn serialize_f64(&mut self, v: f64) -> Result<(), SerError>;
    fn serialize_char(&mut self, v: char) -> Result<(), SerError> {
        let mut buf = [0u8; 4];
        self.serialize_str(v.encode_utf8(&mut buf))
    }
    fn serialize_str(&mut self, v: &str) -> Result<(), SerError>;
    fn serialize_bytes(&mut self, v: &[u8]) -> Result<(), SerError>;
    fn serialize_none(&mut self) -> Result<(), SerError>;
    fn begin_some(&mut self) -> Result<(), SerError>;
    fn serialize_unit(&mut self) -> Result<(), SerError>;
    fn serialize_unit_struct(&mut self, name: &'static str) -> Result<(), SerError>;
    fn serialize_unit_variant(&mut self, variant: &'static str) -> Result<(), SerError>;
    fn begin_newtype_struct(&mut self, name: &'static str) -> Result<(), SerError>;
    fn begin_newtype_variant(&mut self, variant: &'static str) -> Result<(), SerError>;
    fn end_newtype_variant(&mut self) -> Result<(), SerError>;
    fn begin_seq(&mut self, tuple_variant: Option<&'static str>) -> Result<SinkFrame, SerError>;
    fn before_seq_element(&mut self, frame: &mut SinkFrame) -> Result<(), SerError>;
    fn end_seq(&mut self, frame: SinkFrame) -> Result<(), SerError>;
    fn begin_map(&mut self) -> Result<SinkFrame, SerError>;
    fn before_map_key(&mut self, frame: &mut SinkFrame) -> Result<(), SerError>;
    fn after_map_key(
        &mut self,
        frame: &mut SinkFrame,
        res: Result<(), SerError>,
    ) -> Result<(), SerError>;
    fn before_map_value(&mut self, frame: &mut SinkFrame) -> Result<(), SerError>;
    fn after_map_value(
        &mut self,
        frame: &mut SinkFrame,
        res: Result<(), SerError>,
    ) -> Result<(), SerError>;
    fn begin_struct(&mut self, name: &'static str) -> Result<SinkFrame, SerError>;
    fn begin_struct_variant(&mut self, variant: &'static str) -> Result<SinkFrame, SerError>;
    fn before_struct_field(
        &mut self,
        frame: &mut SinkFrame,
        key: &'static str,
    ) -> Result<(), SerError>;
    fn after_struct_field(
        &mut self,
        frame: &mut SinkFrame,
        res: Result<(), SerError>,
    ) -> Result<(), SerError>;
    fn end_map(&mut self, frame: SinkFrame) -> Result<(), SerError>;
    fn collect_str(&mut self, args: fmt::Arguments<'_>) -> Result<(), SerError>;
}

/// Single concrete `serde::Serializer` shared across canonical, compact, and
/// byte-length serializers.
pub struct ErasedSer<'a>(pub &'a mut dyn JsonSink);

pub struct ErasedSeq<'a> {
    sink: &'a mut dyn JsonSink,
    frame: SinkFrame,
}

pub struct ErasedMap<'a> {
    sink: &'a mut dyn JsonSink,
    frame: SinkFrame,
}

/// Serialize `value` into `sink` through the shared `ErasedSer` monomorphization.
pub fn serialize_erased<T: Serialize + ?Sized>(
    value: &T,
    sink: &mut dyn JsonSink,
) -> Result<(), SerError> {
    value.serialize(ErasedSer(sink))
}

impl<'a> ser::Serializer for ErasedSer<'a> {
    type Ok = ();
    type Error = SerError;
    type SerializeSeq = ErasedSeq<'a>;
    type SerializeTuple = ErasedSeq<'a>;
    type SerializeTupleStruct = ErasedSeq<'a>;
    type SerializeTupleVariant = ErasedSeq<'a>;
    type SerializeMap = ErasedMap<'a>;
    type SerializeStruct = ErasedMap<'a>;
    type SerializeStructVariant = ErasedMap<'a>;

    fn serialize_bool(self, v: bool) -> Result<(), SerError> {
        self.0.serialize_bool(v)
    }
    fn serialize_i8(self, v: i8) -> Result<(), SerError> {
        self.0.serialize_i64(i64::from(v))
    }
    fn serialize_i16(self, v: i16) -> Result<(), SerError> {
        self.0.serialize_i64(i64::from(v))
    }
    fn serialize_i32(self, v: i32) -> Result<(), SerError> {
        self.0.serialize_i64(i64::from(v))
    }
    fn serialize_i64(self, v: i64) -> Result<(), SerError> {
        self.0.serialize_i64(v)
    }
    fn serialize_i128(self, v: i128) -> Result<(), SerError> {
        self.0.serialize_i128(v)
    }
    fn serialize_u8(self, v: u8) -> Result<(), SerError> {
        self.0.serialize_u64(u64::from(v))
    }
    fn serialize_u16(self, v: u16) -> Result<(), SerError> {
        self.0.serialize_u64(u64::from(v))
    }
    fn serialize_u32(self, v: u32) -> Result<(), SerError> {
        self.0.serialize_u64(u64::from(v))
    }
    fn serialize_u64(self, v: u64) -> Result<(), SerError> {
        self.0.serialize_u64(v)
    }
    fn serialize_u128(self, v: u128) -> Result<(), SerError> {
        self.0.serialize_u128(v)
    }
    fn serialize_f32(self, v: f32) -> Result<(), SerError> {
        self.0.serialize_f32(v)
    }
    fn serialize_f64(self, v: f64) -> Result<(), SerError> {
        self.0.serialize_f64(v)
    }
    fn serialize_char(self, v: char) -> Result<(), SerError> {
        self.0.serialize_char(v)
    }
    fn serialize_str(self, v: &str) -> Result<(), SerError> {
        self.0.serialize_str(v)
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<(), SerError> {
        self.0.serialize_bytes(v)
    }
    fn serialize_none(self) -> Result<(), SerError> {
        self.0.serialize_none()
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), SerError> {
        self.0.begin_some()?;
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), SerError> {
        self.0.serialize_unit()
    }
    fn serialize_unit_struct(self, name: &'static str) -> Result<(), SerError> {
        self.0.serialize_unit_struct(name)
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<(), SerError> {
        self.0.serialize_unit_variant(variant)
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        self.0.begin_newtype_struct(name)?;
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        self.0.begin_newtype_variant(variant)?;
        value.serialize(ErasedSer(self.0))?;
        self.0.end_newtype_variant()
    }
    fn serialize_seq(self, _len: Option<usize>) -> Result<ErasedSeq<'a>, SerError> {
        let frame = self.0.begin_seq(None)?;
        Ok(ErasedSeq {
            sink: self.0,
            frame,
        })
    }
    fn serialize_tuple(self, _len: usize) -> Result<ErasedSeq<'a>, SerError> {
        let frame = self.0.begin_seq(None)?;
        Ok(ErasedSeq {
            sink: self.0,
            frame,
        })
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<ErasedSeq<'a>, SerError> {
        let frame = self.0.begin_seq(None)?;
        Ok(ErasedSeq {
            sink: self.0,
            frame,
        })
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<ErasedSeq<'a>, SerError> {
        let frame = self.0.begin_seq(Some(variant))?;
        Ok(ErasedSeq {
            sink: self.0,
            frame,
        })
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<ErasedMap<'a>, SerError> {
        let frame = self.0.begin_map()?;
        Ok(ErasedMap {
            sink: self.0,
            frame,
        })
    }
    fn serialize_struct(
        self,
        name: &'static str,
        _len: usize,
    ) -> Result<ErasedMap<'a>, SerError> {
        let frame = self.0.begin_struct(name)?;
        Ok(ErasedMap {
            sink: self.0,
            frame,
        })
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<ErasedMap<'a>, SerError> {
        let frame = self.0.begin_struct_variant(variant)?;
        Ok(ErasedMap {
            sink: self.0,
            frame,
        })
    }
    fn collect_str<T: ?Sized + fmt::Display>(self, value: &T) -> Result<(), SerError> {
        self.0.collect_str(format_args!("{value}"))
    }
}

impl ser::SerializeSeq for ErasedSeq<'_> {
    type Ok = ();
    type Error = SerError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        self.sink.before_seq_element(&mut self.frame)?;
        value.serialize(ErasedSer(self.sink))
    }
    fn end(self) -> Result<(), SerError> {
        self.sink.end_seq(self.frame)
    }
}

impl ser::SerializeTuple for ErasedSeq<'_> {
    type Ok = ();
    type Error = SerError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        ser::SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<(), SerError> {
        ser::SerializeSeq::end(self)
    }
}

impl ser::SerializeTupleStruct for ErasedSeq<'_> {
    type Ok = ();
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        ser::SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<(), SerError> {
        ser::SerializeSeq::end(self)
    }
}

impl ser::SerializeTupleVariant for ErasedSeq<'_> {
    type Ok = ();
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        ser::SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<(), SerError> {
        ser::SerializeSeq::end(self)
    }
}

impl ser::SerializeMap for ErasedMap<'_> {
    type Ok = ();
    type Error = SerError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), SerError> {
        self.sink.before_map_key(&mut self.frame)?;
        let res = key.serialize(ErasedSer(self.sink));
        self.sink.after_map_key(&mut self.frame, res)
    }
    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        self.sink.before_map_value(&mut self.frame)?;
        let res = value.serialize(ErasedSer(self.sink));
        self.sink.after_map_value(&mut self.frame, res)
    }
    fn end(self) -> Result<(), SerError> {
        self.sink.end_map(self.frame)
    }
}

impl ser::SerializeStruct for ErasedMap<'_> {
    type Ok = ();
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        self.sink.before_struct_field(&mut self.frame, key)?;
        let res = value.serialize(ErasedSer(self.sink));
        self.sink.after_struct_field(&mut self.frame, res)
    }
    fn end(self) -> Result<(), SerError> {
        self.sink.end_map(self.frame)
    }
}

impl ser::SerializeStructVariant for ErasedMap<'_> {
    type Ok = ();
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        ser::SerializeStruct::serialize_field(self, key, value)
    }
    fn end(self) -> Result<(), SerError> {
        ser::SerializeStruct::end(self)
    }
}

// ---------------------------------------------------------------------------
// Arena-backed canonical JSON sink
// ---------------------------------------------------------------------------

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
    with_arena(|arena| {
        let mut sink = CanonicalSink {
            arena,
            key_mode: false,
        };
        serialize_erased(value, &mut sink).map_err(|e| e.0)?;
        dest.extend_from_slice(&sink.arena.out);
        Ok::<(), String>(())
    })
}

/// Streams canonical compact lexical-key JSON for `value` into `writer`.
pub fn canonical_write<W: Write, T: Serialize + ?Sized>(
    value: &T,
    writer: &mut W,
) -> Result<(), String> {
    with_arena(|arena| {
        let mut sink = CanonicalSink {
            arena,
            key_mode: false,
        };
        serialize_erased(value, &mut sink).map_err(|e| e.0)?;
        writer
            .write_all(&sink.arena.out)
            .map_err(|e| e.to_string())
    })
}

/// Canonical compact lexical-key JSON string for `value`.
pub fn canonical_string<T: Serialize + ?Sized>(value: &T) -> Result<String, String> {
    let mut bytes = Vec::with_capacity(256);
    canonical_into(value, &mut bytes)?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

/// Appends compact `serde_json`-identical JSON for `value` into `dest`.
pub fn compact_json_into<T: Serialize + ?Sized>(
    value: &T,
    dest: &mut Vec<u8>,
) -> Result<(), String> {
    let mut sink = CompactJsonSink {
        out: dest,
        mode: CompactMode::Value,
    };
    serialize_erased(value, &mut sink).map_err(|e| e.0)
}

/// Returns compact `serde_json`-identical JSON bytes for `value`.
pub fn compact_json_vec<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(128);
    compact_json_into(value, &mut bytes)?;
    Ok(bytes)
}

/// Streams compact `serde_json`-identical JSON for `value` into `writer`.
pub fn compact_json_write<W: Write + ?Sized, T: Serialize + ?Sized>(
    value: &T,
    writer: &mut W,
) -> Result<(), String> {
    let mut bytes = Vec::with_capacity(128);
    compact_json_into(value, &mut bytes)?;
    writer.write_all(&bytes).map_err(|e| e.to_string())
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

fn key_must_be_string() -> SerError {
    SerError("key must be a string".into())
}

const CANON_SEQ_FIRST: u32 = 1;
const CANON_SEQ_TUPLE_VARIANT: u32 = 2;

const CANON_MAP_KIND_MASK: u32 = 0x7;
const CANON_MAP_OBJECT: u32 = 0;
const CANON_MAP_STRUCT_VARIANT: u32 = 1;
const CANON_MAP_RAW_VALUE: u32 = 2;
const CANON_MAP_NUMBER: u32 = 3;
const CANON_MAP_HAS_KEY: u32 = 1 << 4;

struct CanonicalSink<'a> {
    arena: &'a mut Arena,
    key_mode: bool,
}

impl CanonicalSink<'_> {
    #[cold]
    #[inline(never)]
    fn finish_raw_value(&mut self, start: usize) -> Result<(), SerError> {
        let raw: String = serde_json::from_slice(&self.arena.out[start..])
            .map_err(|e| SerError(e.to_string()))?;
        self.arena.out.truncate(start);
        let parsed: serde_json::Value =
            serde_json::from_str(&raw).map_err(|e| SerError(e.to_string()))?;
        serialize_erased(&parsed, self)
    }

    #[cold]
    #[inline(never)]
    fn finish_number(&mut self, start: usize) -> Result<(), SerError> {
        let end = self.arena.out.len();
        if end < start + 2 || self.arena.out[start] != b'"' || self.arena.out[end - 1] != b'"' {
            return Err(SerError("expected raw number string".into()));
        }
        if self.arena.out[start + 1..end - 1].contains(&b'\\') {
            let raw: String = serde_json::from_slice(&self.arena.out[start..end])
                .map_err(|e| SerError(e.to_string()))?;
            self.arena.out.truncate(start);
            self.arena.out.extend_from_slice(raw.as_bytes());
        } else {
            self.arena.out.copy_within(start + 1..end - 1, start);
            self.arena.out.truncate(end - 2);
        }
        Ok(())
    }
}

impl JsonSink for CanonicalSink<'_> {
    fn serialize_bool(&mut self, v: bool) -> Result<(), SerError> {
        if self.key_mode {
            return Err(key_must_be_string());
        }
        self.arena
            .out
            .extend_from_slice(if v { b"true" } else { b"false" });
        Ok(())
    }

    fn serialize_i64(&mut self, v: i64) -> Result<(), SerError> {
        if self.key_mode {
            write_i64(&mut self.arena.keys, v);
        } else {
            write_i64(&mut self.arena.out, v);
        }
        Ok(())
    }

    fn serialize_i128(&mut self, v: i128) -> Result<(), SerError> {
        if self.key_mode {
            return write!(self.arena.keys, "{v}").map_err(|e| SerError(e.to_string()));
        }
        if let Ok(u) = u64::try_from(v) {
            write_u64(&mut self.arena.out, u);
            Ok(())
        } else if let Ok(i) = i64::try_from(v) {
            write_i64(&mut self.arena.out, i);
            Ok(())
        } else {
            Err(SerError("number out of range".into()))
        }
    }

    fn serialize_u64(&mut self, v: u64) -> Result<(), SerError> {
        if self.key_mode {
            write_u64(&mut self.arena.keys, v);
        } else {
            write_u64(&mut self.arena.out, v);
        }
        Ok(())
    }

    fn serialize_u128(&mut self, v: u128) -> Result<(), SerError> {
        if self.key_mode {
            return write!(self.arena.keys, "{v}").map_err(|e| SerError(e.to_string()));
        }
        if let Ok(u) = u64::try_from(v) {
            write_u64(&mut self.arena.out, u);
            Ok(())
        } else {
            Err(SerError("number out of range".into()))
        }
    }

    fn serialize_f32(&mut self, v: f32) -> Result<(), SerError> {
        self.serialize_f64(f64::from(v))
    }

    fn serialize_f64(&mut self, v: f64) -> Result<(), SerError> {
        if self.key_mode {
            return Err(key_must_be_string());
        }
        if !v.is_finite() {
            self.arena.out.extend_from_slice(b"null");
            Ok(())
        } else {
            serde_json::to_writer(&mut self.arena.out, &v).map_err(|e| SerError(e.to_string()))
        }
    }

    fn serialize_str(&mut self, v: &str) -> Result<(), SerError> {
        if self.key_mode {
            self.arena.keys.extend_from_slice(v.as_bytes());
            Ok(())
        } else {
            write_json_str(&mut self.arena.out, v)
        }
    }

    fn serialize_bytes(&mut self, v: &[u8]) -> Result<(), SerError> {
        if self.key_mode {
            return Err(key_must_be_string());
        }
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

    fn serialize_none(&mut self) -> Result<(), SerError> {
        if self.key_mode {
            return Err(key_must_be_string());
        }
        self.arena.out.extend_from_slice(b"null");
        Ok(())
    }

    fn begin_some(&mut self) -> Result<(), SerError> {
        Ok(())
    }

    fn serialize_unit(&mut self) -> Result<(), SerError> {
        if self.key_mode {
            return Err(key_must_be_string());
        }
        self.arena.out.extend_from_slice(b"null");
        Ok(())
    }

    fn serialize_unit_struct(&mut self, _name: &'static str) -> Result<(), SerError> {
        if self.key_mode {
            return Err(key_must_be_string());
        }
        self.arena.out.extend_from_slice(b"null");
        Ok(())
    }

    fn serialize_unit_variant(&mut self, variant: &'static str) -> Result<(), SerError> {
        if self.key_mode {
            self.arena.keys.extend_from_slice(variant.as_bytes());
            Ok(())
        } else {
            write_json_str(&mut self.arena.out, variant)
        }
    }

    fn begin_newtype_struct(&mut self, _name: &'static str) -> Result<(), SerError> {
        Ok(())
    }

    fn begin_newtype_variant(&mut self, variant: &'static str) -> Result<(), SerError> {
        if self.key_mode {
            return Err(key_must_be_string());
        }
        self.arena.out.push(b'{');
        write_json_str(&mut self.arena.out, variant)?;
        self.arena.out.push(b':');
        Ok(())
    }

    fn end_newtype_variant(&mut self) -> Result<(), SerError> {
        self.arena.out.push(b'}');
        Ok(())
    }

    fn begin_seq(&mut self, tuple_variant: Option<&'static str>) -> Result<SinkFrame, SerError> {
        if self.key_mode {
            return Err(key_must_be_string());
        }
        let mut flags = CANON_SEQ_FIRST;
        if let Some(variant) = tuple_variant {
            self.arena.out.push(b'{');
            write_json_str(&mut self.arena.out, variant)?;
            self.arena.out.extend_from_slice(b":[");
            flags |= CANON_SEQ_TUPLE_VARIANT;
        } else {
            self.arena.out.push(b'[');
        }
        Ok(SinkFrame {
            flags,
            ..SinkFrame::default()
        })
    }

    fn before_seq_element(&mut self, frame: &mut SinkFrame) -> Result<(), SerError> {
        if (frame.flags & CANON_SEQ_FIRST) == 0 {
            self.arena.out.push(b',');
        }
        frame.flags &= !CANON_SEQ_FIRST;
        Ok(())
    }

    fn end_seq(&mut self, frame: SinkFrame) -> Result<(), SerError> {
        if (frame.flags & CANON_SEQ_TUPLE_VARIANT) != 0 {
            self.arena.out.extend_from_slice(b"]}");
        } else {
            self.arena.out.push(b']');
        }
        Ok(())
    }

    fn begin_map(&mut self) -> Result<SinkFrame, SerError> {
        if self.key_mode {
            return Err(key_must_be_string());
        }
        Ok(SinkFrame {
            a: self.arena.out.len(),
            b: self.arena.keys.len(),
            c: self.arena.entries.len(),
            d: 0,
            e: 0,
            order: 0,
            flags: CANON_MAP_OBJECT,
        })
    }

    fn before_map_key(&mut self, frame: &mut SinkFrame) -> Result<(), SerError> {
        frame.d = self.arena.keys.len();
        self.key_mode = true;
        Ok(())
    }

    fn after_map_key(
        &mut self,
        frame: &mut SinkFrame,
        res: Result<(), SerError>,
    ) -> Result<(), SerError> {
        self.key_mode = false;
        res?;
        frame.e = self.arena.keys.len();
        frame.flags |= CANON_MAP_HAS_KEY;
        Ok(())
    }

    fn before_map_value(&mut self, frame: &mut SinkFrame) -> Result<(), SerError> {
        if (frame.flags & CANON_MAP_HAS_KEY) == 0 {
            return Err(SerError("serialize_value called before serialize_key".into()));
        }
        frame.flags &= !CANON_MAP_HAS_KEY;
        let val_start = self.arena.out.len();
        let order = frame.order;
        frame.order = frame.order.wrapping_add(1);
        self.arena.entries.push(Entry {
            key_start: frame.d,
            key_end: frame.e,
            val_start,
            val_end: val_start,
            order,
        });
        Ok(())
    }

    fn after_map_value(
        &mut self,
        _frame: &mut SinkFrame,
        res: Result<(), SerError>,
    ) -> Result<(), SerError> {
        res?;
        if let Some(entry) = self.arena.entries.last_mut() {
            entry.val_end = self.arena.out.len();
        }
        Ok(())
    }

    fn begin_struct(&mut self, name: &'static str) -> Result<SinkFrame, SerError> {
        if self.key_mode {
            return Err(key_must_be_string());
        }
        if name == "$serde_json::private::RawValue" {
            return Ok(SinkFrame {
                flags: CANON_MAP_RAW_VALUE,
                ..SinkFrame::default()
            });
        }
        if name == "$serde_json::private::Number" {
            return Ok(SinkFrame {
                flags: CANON_MAP_NUMBER,
                ..SinkFrame::default()
            });
        }
        Ok(SinkFrame {
            a: self.arena.out.len(),
            b: self.arena.keys.len(),
            c: self.arena.entries.len(),
            d: 0,
            e: 0,
            order: 0,
            flags: CANON_MAP_OBJECT,
        })
    }

    fn begin_struct_variant(&mut self, variant: &'static str) -> Result<SinkFrame, SerError> {
        if self.key_mode {
            return Err(key_must_be_string());
        }
        self.arena.out.push(b'{');
        write_json_str(&mut self.arena.out, variant)?;
        self.arena.out.push(b':');
        Ok(SinkFrame {
            a: self.arena.out.len(),
            b: self.arena.keys.len(),
            c: self.arena.entries.len(),
            d: 0,
            e: 0,
            order: 0,
            flags: CANON_MAP_STRUCT_VARIANT,
        })
    }

    fn before_struct_field(
        &mut self,
        frame: &mut SinkFrame,
        key: &'static str,
    ) -> Result<(), SerError> {
        match frame.flags & CANON_MAP_KIND_MASK {
            CANON_MAP_RAW_VALUE | CANON_MAP_NUMBER => {
                frame.d = self.arena.out.len();
                Ok(())
            }
            _ => {
                let key_start = self.arena.keys.len();
                self.arena.keys.extend_from_slice(key.as_bytes());
                let key_end = self.arena.keys.len();
                let val_start = self.arena.out.len();
                let order = frame.order;
                frame.order = frame.order.wrapping_add(1);
                self.arena.entries.push(Entry {
                    key_start,
                    key_end,
                    val_start,
                    val_end: val_start,
                    order,
                });
                Ok(())
            }
        }
    }

    fn after_struct_field(
        &mut self,
        frame: &mut SinkFrame,
        res: Result<(), SerError>,
    ) -> Result<(), SerError> {
        res?;
        match frame.flags & CANON_MAP_KIND_MASK {
            CANON_MAP_RAW_VALUE => self.finish_raw_value(frame.d),
            CANON_MAP_NUMBER => self.finish_number(frame.d),
            _ => {
                if let Some(entry) = self.arena.entries.last_mut() {
                    entry.val_end = self.arena.out.len();
                }
                Ok(())
            }
        }
    }

    fn end_map(&mut self, frame: SinkFrame) -> Result<(), SerError> {
        match frame.flags & CANON_MAP_KIND_MASK {
            CANON_MAP_RAW_VALUE | CANON_MAP_NUMBER => Ok(()),
            CANON_MAP_STRUCT_VARIANT => {
                finish_object(self.arena, frame.a, frame.b, frame.c)?;
                self.arena.out.push(b'}');
                Ok(())
            }
            _ => finish_object(self.arena, frame.a, frame.b, frame.c),
        }
    }

    fn collect_str(&mut self, args: fmt::Arguments<'_>) -> Result<(), SerError> {
        if self.key_mode {
            struct BytesFmt<'a>(&'a mut Vec<u8>);
            impl fmt::Write for BytesFmt<'_> {
                fn write_str(&mut self, s: &str) -> fmt::Result {
                    self.0.extend_from_slice(s.as_bytes());
                    Ok(())
                }
            }
            fmt::write(&mut BytesFmt(&mut self.arena.keys), args)
                .map_err(|e| SerError(e.to_string()))
        } else {
            let s = fmt::format(args);
            write_json_str(&mut self.arena.out, &s)
        }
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

// ---------------------------------------------------------------------------
// Compact serde_json-compatible JSON sink
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompactMode {
    Value,
    MapKey,
    RawStr,
}

const COMPACT_FIRST: u32 = 1;
const COMPACT_CLOSE_2: u32 = 2;
const COMPACT_RAW_TOKEN: u32 = 4;

struct CompactJsonSink<'a> {
    out: &'a mut Vec<u8>,
    mode: CompactMode,
}

impl CompactJsonSink<'_> {
    fn reject_non_value(&self) -> Result<(), SerError> {
        match self.mode {
            CompactMode::Value => Ok(()),
            CompactMode::MapKey => Err(key_must_be_string()),
            CompactMode::RawStr => Err(SerError("expected raw string".into())),
        }
    }
}

impl JsonSink for CompactJsonSink<'_> {
    fn serialize_bool(&mut self, v: bool) -> Result<(), SerError> {
        match self.mode {
            CompactMode::Value => self.out.extend_from_slice(if v { b"true" } else { b"false" }),
            CompactMode::MapKey => {
                self.out
                    .extend_from_slice(if v { b"\"true\"" } else { b"\"false\"" });
            }
            CompactMode::RawStr => return Err(SerError("expected raw string".into())),
        }
        Ok(())
    }

    fn serialize_i64(&mut self, v: i64) -> Result<(), SerError> {
        match self.mode {
            CompactMode::Value => write_i64(self.out, v),
            CompactMode::MapKey => {
                self.out.push(b'"');
                write_i64(self.out, v);
                self.out.push(b'"');
            }
            CompactMode::RawStr => return Err(SerError("expected raw string".into())),
        }
        Ok(())
    }

    fn serialize_i128(&mut self, v: i128) -> Result<(), SerError> {
        match self.mode {
            CompactMode::Value => write!(self.out, "{v}").map_err(|e| SerError(e.to_string())),
            CompactMode::MapKey => {
                write!(self.out, "\"{v}\"").map_err(|e| SerError(e.to_string()))
            }
            CompactMode::RawStr => Err(SerError("expected raw string".into())),
        }
    }

    fn serialize_u64(&mut self, v: u64) -> Result<(), SerError> {
        match self.mode {
            CompactMode::Value => write_u64(self.out, v),
            CompactMode::MapKey => {
                self.out.push(b'"');
                write_u64(self.out, v);
                self.out.push(b'"');
            }
            CompactMode::RawStr => return Err(SerError("expected raw string".into())),
        }
        Ok(())
    }

    fn serialize_u128(&mut self, v: u128) -> Result<(), SerError> {
        match self.mode {
            CompactMode::Value => write!(self.out, "{v}").map_err(|e| SerError(e.to_string())),
            CompactMode::MapKey => {
                write!(self.out, "\"{v}\"").map_err(|e| SerError(e.to_string()))
            }
            CompactMode::RawStr => Err(SerError("expected raw string".into())),
        }
    }

    fn serialize_f32(&mut self, v: f32) -> Result<(), SerError> {
        self.reject_non_value()?;
        serde_json::to_writer(&mut *self.out, &v).map_err(|e| SerError(e.to_string()))
    }

    fn serialize_f64(&mut self, v: f64) -> Result<(), SerError> {
        self.reject_non_value()?;
        serde_json::to_writer(&mut *self.out, &v).map_err(|e| SerError(e.to_string()))
    }

    fn serialize_str(&mut self, v: &str) -> Result<(), SerError> {
        if self.mode == CompactMode::RawStr {
            self.out.extend_from_slice(v.as_bytes());
            Ok(())
        } else {
            write_json_str(self.out, v)
        }
    }

    fn serialize_bytes(&mut self, v: &[u8]) -> Result<(), SerError> {
        self.reject_non_value()?;
        self.out.push(b'[');
        for (i, &b) in v.iter().enumerate() {
            if i != 0 {
                self.out.push(b',');
            }
            write_u64(self.out, u64::from(b));
        }
        self.out.push(b']');
        Ok(())
    }

    fn serialize_none(&mut self) -> Result<(), SerError> {
        self.reject_non_value()?;
        self.out.extend_from_slice(b"null");
        Ok(())
    }

    fn begin_some(&mut self) -> Result<(), SerError> {
        if self.mode == CompactMode::RawStr {
            return Err(SerError("expected raw string".into()));
        }
        Ok(())
    }

    fn serialize_unit(&mut self) -> Result<(), SerError> {
        self.reject_non_value()?;
        self.out.extend_from_slice(b"null");
        Ok(())
    }

    fn serialize_unit_struct(&mut self, _name: &'static str) -> Result<(), SerError> {
        self.reject_non_value()?;
        self.out.extend_from_slice(b"null");
        Ok(())
    }

    fn serialize_unit_variant(&mut self, variant: &'static str) -> Result<(), SerError> {
        if self.mode == CompactMode::RawStr {
            return Err(SerError("expected raw string".into()));
        }
        write_json_str(self.out, variant)
    }

    fn begin_newtype_struct(&mut self, _name: &'static str) -> Result<(), SerError> {
        if self.mode == CompactMode::RawStr {
            return Err(SerError("expected raw string".into()));
        }
        Ok(())
    }

    fn begin_newtype_variant(&mut self, variant: &'static str) -> Result<(), SerError> {
        self.reject_non_value()?;
        self.out.push(b'{');
        write_json_str(self.out, variant)?;
        self.out.push(b':');
        Ok(())
    }

    fn end_newtype_variant(&mut self) -> Result<(), SerError> {
        self.out.push(b'}');
        Ok(())
    }

    fn begin_seq(&mut self, tuple_variant: Option<&'static str>) -> Result<SinkFrame, SerError> {
        self.reject_non_value()?;
        let mut flags = COMPACT_FIRST;
        if let Some(variant) = tuple_variant {
            self.out.push(b'{');
            write_json_str(self.out, variant)?;
            self.out.extend_from_slice(b":[");
            flags |= COMPACT_CLOSE_2;
        } else {
            self.out.push(b'[');
        }
        Ok(SinkFrame {
            flags,
            ..SinkFrame::default()
        })
    }

    fn before_seq_element(&mut self, frame: &mut SinkFrame) -> Result<(), SerError> {
        if (frame.flags & COMPACT_FIRST) == 0 {
            self.out.push(b',');
        }
        frame.flags &= !COMPACT_FIRST;
        Ok(())
    }

    fn end_seq(&mut self, frame: SinkFrame) -> Result<(), SerError> {
        if (frame.flags & COMPACT_CLOSE_2) != 0 {
            self.out.extend_from_slice(b"]}");
        } else {
            self.out.push(b']');
        }
        Ok(())
    }

    fn begin_map(&mut self) -> Result<SinkFrame, SerError> {
        self.reject_non_value()?;
        self.out.push(b'{');
        Ok(SinkFrame {
            flags: COMPACT_FIRST,
            ..SinkFrame::default()
        })
    }

    fn before_map_key(&mut self, frame: &mut SinkFrame) -> Result<(), SerError> {
        if (frame.flags & COMPACT_FIRST) == 0 {
            self.out.push(b',');
        }
        frame.flags &= !COMPACT_FIRST;
        self.mode = CompactMode::MapKey;
        Ok(())
    }

    fn after_map_key(
        &mut self,
        _frame: &mut SinkFrame,
        res: Result<(), SerError>,
    ) -> Result<(), SerError> {
        self.mode = CompactMode::Value;
        res
    }

    fn before_map_value(&mut self, _frame: &mut SinkFrame) -> Result<(), SerError> {
        self.out.push(b':');
        Ok(())
    }

    fn after_map_value(
        &mut self,
        _frame: &mut SinkFrame,
        res: Result<(), SerError>,
    ) -> Result<(), SerError> {
        res
    }

    fn begin_struct(&mut self, name: &'static str) -> Result<SinkFrame, SerError> {
        self.reject_non_value()?;
        if name == "$serde_json::private::Number" || name == "$serde_json::private::RawValue" {
            return Ok(SinkFrame {
                flags: COMPACT_RAW_TOKEN,
                ..SinkFrame::default()
            });
        }
        self.out.push(b'{');
        Ok(SinkFrame {
            flags: COMPACT_FIRST,
            ..SinkFrame::default()
        })
    }

    fn begin_struct_variant(&mut self, variant: &'static str) -> Result<SinkFrame, SerError> {
        self.reject_non_value()?;
        self.out.push(b'{');
        write_json_str(self.out, variant)?;
        self.out.extend_from_slice(b":{");
        Ok(SinkFrame {
            flags: COMPACT_FIRST | COMPACT_CLOSE_2,
            ..SinkFrame::default()
        })
    }

    fn before_struct_field(
        &mut self,
        frame: &mut SinkFrame,
        key: &'static str,
    ) -> Result<(), SerError> {
        if (frame.flags & COMPACT_RAW_TOKEN) != 0 {
            self.mode = CompactMode::RawStr;
            return Ok(());
        }
        if (frame.flags & COMPACT_FIRST) == 0 {
            self.out.push(b',');
        }
        frame.flags &= !COMPACT_FIRST;
        write_json_str(self.out, key)?;
        self.out.push(b':');
        Ok(())
    }

    fn after_struct_field(
        &mut self,
        frame: &mut SinkFrame,
        res: Result<(), SerError>,
    ) -> Result<(), SerError> {
        if (frame.flags & COMPACT_RAW_TOKEN) != 0 {
            self.mode = CompactMode::Value;
        }
        res
    }

    fn end_map(&mut self, frame: SinkFrame) -> Result<(), SerError> {
        if (frame.flags & COMPACT_RAW_TOKEN) != 0 {
            return Ok(());
        }
        if (frame.flags & COMPACT_CLOSE_2) != 0 {
            self.out.extend_from_slice(b"}}");
        } else {
            self.out.push(b'}');
        }
        Ok(())
    }

    fn collect_str(&mut self, args: fmt::Arguments<'_>) -> Result<(), SerError> {
        if self.mode == CompactMode::RawStr {
            struct RawFmt<'a>(&'a mut Vec<u8>);
            impl fmt::Write for RawFmt<'_> {
                fn write_str(&mut self, s: &str) -> fmt::Result {
                    self.0.extend_from_slice(s.as_bytes());
                    Ok(())
                }
            }
            fmt::write(&mut RawFmt(self.out), args).map_err(|e| SerError(e.to_string()))
        } else {
            let s = fmt::format(args);
            write_json_str(self.out, &s)
        }
    }
}
