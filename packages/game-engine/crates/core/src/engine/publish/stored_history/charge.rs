//! Zero-allocation compact JSON byte-length serializer used for retention charging.

use std::{fmt, io::Write};

use serde::{Serialize, Serializer};

#[derive(Debug)]
struct LenErr;

impl fmt::Display for LenErr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("payload charge error")
    }
}
impl std::error::Error for LenErr {}
impl serde::ser::Error for LenErr {
    fn custom<T: fmt::Display>(_msg: T) -> Self {
        Self
    }
}

#[inline]
fn json_str_len(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut len = bytes.len().saturating_add(2);
    for &b in bytes {
        if b < 0x20 {
            len = len.saturating_add(match b {
                b'\x08' | b'\x0c' | b'\n' | b'\r' | b'\t' => 1,
                _ => 5,
            });
        } else if b == b'"' || b == b'\\' {
            len = len.saturating_add(1);
        }
    }
    len
}

#[inline]
fn u64_dec_len(v: u64) -> usize {
    if v < 10 {
        1
    } else if v < 100 {
        2
    } else if v < 1_000 {
        3
    } else if v < 10_000 {
        4
    } else {
        (v.ilog10() + 1) as usize
    }
}

#[inline]
fn u128_dec_len(v: u128) -> usize {
    if v == 0 { 1 } else { (v.ilog10() + 1) as usize }
}

struct JsonLenSerializer {
    len: usize,
}

impl JsonLenSerializer {
    #[inline]
    fn add(&mut self, n: usize) {
        self.len = self.len.saturating_add(n);
    }
}

struct SeqLen<'a> {
    ser: &'a mut JsonLenSerializer,
    first: bool,
    closing: usize,
}

impl serde::ser::SerializeSeq for SeqLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), LenErr> {
        if !self.first {
            self.ser.add(1);
        }
        self.first = false;
        value.serialize(&mut *self.ser)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        self.ser.add(self.closing);
        Ok(())
    }
}

impl serde::ser::SerializeTuple for SeqLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl serde::ser::SerializeTupleStruct for SeqLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl serde::ser::SerializeTupleVariant for SeqLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::end(self)
    }
}

struct MapKeyLenSerializer<'a> {
    ser: &'a mut JsonLenSerializer,
}

impl Serializer for MapKeyLenSerializer<'_> {
    type Ok = ();
    type Error = LenErr;
    type SerializeSeq = serde::ser::Impossible<(), LenErr>;
    type SerializeTuple = serde::ser::Impossible<(), LenErr>;
    type SerializeTupleStruct = serde::ser::Impossible<(), LenErr>;
    type SerializeTupleVariant = serde::ser::Impossible<(), LenErr>;
    type SerializeMap = serde::ser::Impossible<(), LenErr>;
    type SerializeStruct = serde::ser::Impossible<(), LenErr>;
    type SerializeStructVariant = serde::ser::Impossible<(), LenErr>;

    fn serialize_bool(self, v: bool) -> Result<(), LenErr> {
        self.ser.add(if v { 6 } else { 7 });
        Ok(())
    }
    fn serialize_i8(self, v: i8) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    fn serialize_i16(self, v: i16) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    fn serialize_i32(self, v: i32) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    fn serialize_i64(self, v: i64) -> Result<(), LenErr> {
        self.ser
            .add(2 + usize::from(v < 0) + u64_dec_len(v.unsigned_abs()));
        Ok(())
    }
    fn serialize_i128(self, v: i128) -> Result<(), LenErr> {
        self.ser
            .add(2 + usize::from(v < 0) + u128_dec_len(v.unsigned_abs()));
        Ok(())
    }
    fn serialize_u8(self, v: u8) -> Result<(), LenErr> {
        self.ser.add(2 + u64_dec_len(u64::from(v)));
        Ok(())
    }
    fn serialize_u16(self, v: u16) -> Result<(), LenErr> {
        self.ser.add(2 + u64_dec_len(u64::from(v)));
        Ok(())
    }
    fn serialize_u32(self, v: u32) -> Result<(), LenErr> {
        self.ser.add(2 + u64_dec_len(u64::from(v)));
        Ok(())
    }
    fn serialize_u64(self, v: u64) -> Result<(), LenErr> {
        self.ser.add(2 + u64_dec_len(v));
        Ok(())
    }
    fn serialize_u128(self, v: u128) -> Result<(), LenErr> {
        self.ser.add(2 + u128_dec_len(v));
        Ok(())
    }
    fn serialize_f32(self, _v: f32) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_f64(self, _v: f64) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_char(self, v: char) -> Result<(), LenErr> {
        let mut buf = [0u8; 4];
        self.serialize_str(v.encode_utf8(&mut buf))
    }
    fn serialize_str(self, v: &str) -> Result<(), LenErr> {
        self.ser.add(json_str_len(v));
        Ok(())
    }
    fn serialize_bytes(self, _v: &[u8]) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_none(self) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), LenErr> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<(), LenErr> {
        self.ser.add(json_str_len(variant));
        Ok(())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<(), LenErr> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, LenErr> {
        Err(LenErr)
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, LenErr> {
        Err(LenErr)
    }
    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, LenErr> {
        Err(LenErr)
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, LenErr> {
        Err(LenErr)
    }
    fn collect_str<T: ?Sized + fmt::Display>(self, value: &T) -> Result<(), LenErr> {
        struct FmtLen<'a>(&'a mut JsonLenSerializer);
        impl fmt::Write for FmtLen<'_> {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                self.0.add(json_str_len(s) - 2);
                Ok(())
            }
        }
        self.ser.add(2);
        fmt::Write::write_fmt(&mut FmtLen(self.ser), format_args!("{value}")).map_err(|_| LenErr)
    }
}

struct RawStrLenSerializer<'a> {
    ser: &'a mut JsonLenSerializer,
}

impl Serializer for RawStrLenSerializer<'_> {
    type Ok = ();
    type Error = LenErr;
    type SerializeSeq = serde::ser::Impossible<(), LenErr>;
    type SerializeTuple = serde::ser::Impossible<(), LenErr>;
    type SerializeTupleStruct = serde::ser::Impossible<(), LenErr>;
    type SerializeTupleVariant = serde::ser::Impossible<(), LenErr>;
    type SerializeMap = serde::ser::Impossible<(), LenErr>;
    type SerializeStruct = serde::ser::Impossible<(), LenErr>;
    type SerializeStructVariant = serde::ser::Impossible<(), LenErr>;

    fn serialize_str(self, v: &str) -> Result<(), LenErr> {
        self.ser.add(v.len());
        Ok(())
    }
    fn serialize_bool(self, _: bool) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_i8(self, _: i8) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_i16(self, _: i16) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_i32(self, _: i32) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_i64(self, _: i64) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_u8(self, _: u8) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_u16(self, _: u16) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_u32(self, _: u32) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_u64(self, _: u64) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_f32(self, _: f32) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_f64(self, _: f64) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_char(self, _: char) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_none(self) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_unit(self) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: &T,
    ) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, LenErr> {
        Err(LenErr)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, LenErr> {
        Err(LenErr)
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeStruct, LenErr> {
        Err(LenErr)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, LenErr> {
        Err(LenErr)
    }
}

struct MapLen<'a> {
    ser: &'a mut JsonLenSerializer,
    first: bool,
    closing: usize,
    raw_token: bool,
}

impl serde::ser::SerializeMap for MapLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), LenErr> {
        if !self.first {
            self.ser.add(1);
        }
        self.first = false;
        key.serialize(MapKeyLenSerializer {
            ser: &mut *self.ser,
        })
    }
    #[inline]
    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), LenErr> {
        self.ser.add(1);
        value.serialize(&mut *self.ser)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        self.ser.add(self.closing);
        Ok(())
    }
}

impl serde::ser::SerializeStruct for MapLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), LenErr> {
        if self.raw_token {
            return value.serialize(RawStrLenSerializer {
                ser: &mut *self.ser,
            });
        }
        if !self.first {
            self.ser.add(1);
        }
        self.first = false;
        self.ser.add(json_str_len(key) + 1);
        value.serialize(&mut *self.ser)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        self.ser.add(self.closing);
        Ok(())
    }
}

impl serde::ser::SerializeStructVariant for MapLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), LenErr> {
        serde::ser::SerializeStruct::serialize_field(self, key, value)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        serde::ser::SerializeStruct::end(self)
    }
}

impl<'a> Serializer for &'a mut JsonLenSerializer {
    type Ok = ();
    type Error = LenErr;
    type SerializeSeq = SeqLen<'a>;
    type SerializeTuple = SeqLen<'a>;
    type SerializeTupleStruct = SeqLen<'a>;
    type SerializeTupleVariant = SeqLen<'a>;
    type SerializeMap = MapLen<'a>;
    type SerializeStruct = MapLen<'a>;
    type SerializeStructVariant = MapLen<'a>;

    #[inline]
    fn serialize_bool(self, v: bool) -> Result<(), LenErr> {
        self.add(if v { 4 } else { 5 });
        Ok(())
    }
    #[inline]
    fn serialize_i8(self, v: i8) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    #[inline]
    fn serialize_i16(self, v: i16) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    #[inline]
    fn serialize_i32(self, v: i32) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    #[inline]
    fn serialize_i64(self, v: i64) -> Result<(), LenErr> {
        self.add(usize::from(v < 0) + u64_dec_len(v.unsigned_abs()));
        Ok(())
    }
    #[inline]
    fn serialize_i128(self, v: i128) -> Result<(), LenErr> {
        self.add(usize::from(v < 0) + u128_dec_len(v.unsigned_abs()));
        Ok(())
    }
    #[inline]
    fn serialize_u8(self, v: u8) -> Result<(), LenErr> {
        self.add(u64_dec_len(u64::from(v)));
        Ok(())
    }
    #[inline]
    fn serialize_u16(self, v: u16) -> Result<(), LenErr> {
        self.add(u64_dec_len(u64::from(v)));
        Ok(())
    }
    #[inline]
    fn serialize_u32(self, v: u32) -> Result<(), LenErr> {
        self.add(u64_dec_len(u64::from(v)));
        Ok(())
    }
    #[inline]
    fn serialize_u64(self, v: u64) -> Result<(), LenErr> {
        self.add(u64_dec_len(v));
        Ok(())
    }
    #[inline]
    fn serialize_u128(self, v: u128) -> Result<(), LenErr> {
        self.add(u128_dec_len(v));
        Ok(())
    }
    fn serialize_f32(self, v: f32) -> Result<(), LenErr> {
        let len = payload_charge_serde_json(&v);
        if len == usize::MAX {
            return Err(LenErr);
        }
        self.add(len);
        Ok(())
    }
    fn serialize_f64(self, v: f64) -> Result<(), LenErr> {
        let len = payload_charge_serde_json(&v);
        if len == usize::MAX {
            return Err(LenErr);
        }
        self.add(len);
        Ok(())
    }
    #[inline]
    fn serialize_char(self, v: char) -> Result<(), LenErr> {
        let mut buf = [0u8; 4];
        self.serialize_str(v.encode_utf8(&mut buf))
    }
    #[inline]
    fn serialize_str(self, v: &str) -> Result<(), LenErr> {
        self.add(json_str_len(v));
        Ok(())
    }
    #[inline]
    fn serialize_bytes(self, v: &[u8]) -> Result<(), LenErr> {
        self.add(2);
        for (i, &b) in v.iter().enumerate() {
            if i != 0 {
                self.add(1);
            }
            self.add(u64_dec_len(u64::from(b)));
        }
        Ok(())
    }
    #[inline]
    fn serialize_none(self) -> Result<(), LenErr> {
        self.add(4);
        Ok(())
    }
    #[inline]
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), LenErr> {
        value.serialize(self)
    }
    #[inline]
    fn serialize_unit(self) -> Result<(), LenErr> {
        self.add(4);
        Ok(())
    }
    #[inline]
    fn serialize_unit_struct(self, _name: &'static str) -> Result<(), LenErr> {
        self.add(4);
        Ok(())
    }
    #[inline]
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<(), LenErr> {
        self.add(json_str_len(variant));
        Ok(())
    }
    #[inline]
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<(), LenErr> {
        value.serialize(self)
    }
    #[inline]
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), LenErr> {
        self.add(1 + json_str_len(variant) + 1);
        value.serialize(&mut *self)?;
        self.add(1);
        Ok(())
    }
    #[inline]
    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, LenErr> {
        self.add(1);
        Ok(SeqLen {
            ser: self,
            first: true,
            closing: 1,
        })
    }
    #[inline]
    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, LenErr> {
        self.serialize_seq(None)
    }
    #[inline]
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, LenErr> {
        self.serialize_seq(None)
    }
    #[inline]
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, LenErr> {
        self.add(1 + json_str_len(variant) + 2);
        Ok(SeqLen {
            ser: self,
            first: true,
            closing: 2,
        })
    }
    #[inline]
    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, LenErr> {
        self.add(1);
        Ok(MapLen {
            ser: self,
            first: true,
            closing: 1,
            raw_token: false,
        })
    }
    #[inline]
    fn serialize_struct(
        self,
        name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, LenErr> {
        if name == "$serde_json::private::Number" || name == "$serde_json::private::RawValue" {
            return Ok(MapLen {
                ser: self,
                first: true,
                closing: 0,
                raw_token: true,
            });
        }
        self.add(1);
        Ok(MapLen {
            ser: self,
            first: true,
            closing: 1,
            raw_token: false,
        })
    }
    #[inline]
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, LenErr> {
        self.add(1 + json_str_len(variant) + 2);
        Ok(MapLen {
            ser: self,
            first: true,
            closing: 2,
            raw_token: false,
        })
    }
    #[inline]
    fn collect_str<T: ?Sized + fmt::Display>(self, value: &T) -> Result<(), LenErr> {
        struct FmtLen<'a>(&'a mut JsonLenSerializer);
        impl fmt::Write for FmtLen<'_> {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                self.0.add(json_str_len(s) - 2);
                Ok(())
            }
        }
        self.add(2);
        fmt::Write::write_fmt(&mut FmtLen(self), format_args!("{value}")).map_err(|_| LenErr)
    }
}

fn payload_charge_serde_json(value: &impl Serialize) -> usize {
    struct Count(usize);
    impl Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(bytes.len());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    if serde_json::to_writer(&mut count, value).is_err() {
        return usize::MAX;
    }
    count.0
}

// Canonical serialized length is a platform-independent policy unit, not RSS.
// Key sorting changes order but not encoded length; the direct length
// serializer counts the exact compact serde_json encoding without formatting
// or virtual I/O dispatch.
// Charge new retained content only. Allocator/memo warmth never selects a fault.
pub fn payload_charge(value: &impl Serialize) -> usize {
    let mut ser = JsonLenSerializer { len: 0 };
    let len = if value.serialize(&mut ser).is_err() {
        usize::MAX
    } else {
        ser.len
    };
    #[cfg(debug_assertions)]
    debug_assert_eq!(len, payload_charge_serde_json(value));
    len
}

pub fn is_zero_charge(n: &usize) -> bool {
    *n == 0
}
