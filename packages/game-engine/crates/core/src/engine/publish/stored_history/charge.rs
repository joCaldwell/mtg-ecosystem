//! Zero-allocation compact JSON byte-length sink used for retention charging.
//!
//! Uses `mtg_contracts::serialize_erased` so `payload_charge` shares the single
//! `ErasedSer` monomorphization with canonical and compact JSON encoders.

use std::{fmt, io::Write};

use mtg_contracts::{JsonSink, SerError, SinkFrame, serialize_erased};
use serde::Serialize;

#[inline]
fn len_err() -> SerError {
    SerError("payload charge error".into())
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

struct ByteCount(usize);

impl Write for ByteCount {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(bytes.len());
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cold]
#[inline(never)]
fn json_f32_len(v: f32) -> Result<usize, SerError> {
    let mut count = ByteCount(0);
    serde_json::to_writer(&mut count, &v).map_err(|_| len_err())?;
    Ok(count.0)
}

#[cold]
#[inline(never)]
fn json_f64_len(v: f64) -> Result<usize, SerError> {
    let mut count = ByteCount(0);
    serde_json::to_writer(&mut count, &v).map_err(|_| len_err())?;
    Ok(count.0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LenMode {
    Value,
    MapKey,
    RawStr,
}

const LEN_FIRST: u32 = 1;
const LEN_CLOSE_2: u32 = 2;
const LEN_RAW_TOKEN: u32 = 4;

struct JsonLenSink {
    len: usize,
    mode: LenMode,
}

impl JsonLenSink {
    #[inline]
    fn add(&mut self, n: usize) {
        self.len = self.len.saturating_add(n);
    }

    #[inline]
    fn require_value(&self) -> Result<(), SerError> {
        if self.mode == LenMode::Value {
            Ok(())
        } else {
            Err(len_err())
        }
    }
}

impl JsonSink for JsonLenSink {
    fn serialize_bool(&mut self, v: bool) -> Result<(), SerError> {
        match self.mode {
            LenMode::Value => self.add(if v { 4 } else { 5 }),
            LenMode::MapKey => self.add(if v { 6 } else { 7 }),
            LenMode::RawStr => return Err(len_err()),
        }
        Ok(())
    }

    fn serialize_i64(&mut self, v: i64) -> Result<(), SerError> {
        let n = usize::from(v < 0) + u64_dec_len(v.unsigned_abs());
        match self.mode {
            LenMode::Value => self.add(n),
            LenMode::MapKey => self.add(2 + n),
            LenMode::RawStr => return Err(len_err()),
        }
        Ok(())
    }

    fn serialize_i128(&mut self, v: i128) -> Result<(), SerError> {
        let n = usize::from(v < 0) + u128_dec_len(v.unsigned_abs());
        match self.mode {
            LenMode::Value => self.add(n),
            LenMode::MapKey => self.add(2 + n),
            LenMode::RawStr => return Err(len_err()),
        }
        Ok(())
    }

    fn serialize_u64(&mut self, v: u64) -> Result<(), SerError> {
        let n = u64_dec_len(v);
        match self.mode {
            LenMode::Value => self.add(n),
            LenMode::MapKey => self.add(2 + n),
            LenMode::RawStr => return Err(len_err()),
        }
        Ok(())
    }

    fn serialize_u128(&mut self, v: u128) -> Result<(), SerError> {
        let n = u128_dec_len(v);
        match self.mode {
            LenMode::Value => self.add(n),
            LenMode::MapKey => self.add(2 + n),
            LenMode::RawStr => return Err(len_err()),
        }
        Ok(())
    }

    fn serialize_f32(&mut self, v: f32) -> Result<(), SerError> {
        self.require_value()?;
        let n = json_f32_len(v)?;
        self.add(n);
        Ok(())
    }

    fn serialize_f64(&mut self, v: f64) -> Result<(), SerError> {
        self.require_value()?;
        let n = json_f64_len(v)?;
        self.add(n);
        Ok(())
    }

    fn serialize_str(&mut self, v: &str) -> Result<(), SerError> {
        if self.mode == LenMode::RawStr {
            self.add(v.len());
        } else {
            self.add(json_str_len(v));
        }
        Ok(())
    }

    fn serialize_bytes(&mut self, v: &[u8]) -> Result<(), SerError> {
        self.require_value()?;
        self.add(2);
        for (i, &b) in v.iter().enumerate() {
            if i != 0 {
                self.add(1);
            }
            self.add(u64_dec_len(u64::from(b)));
        }
        Ok(())
    }

    fn serialize_none(&mut self) -> Result<(), SerError> {
        self.require_value()?;
        self.add(4);
        Ok(())
    }

    fn begin_some(&mut self) -> Result<(), SerError> {
        if self.mode == LenMode::RawStr {
            return Err(len_err());
        }
        Ok(())
    }

    fn serialize_unit(&mut self) -> Result<(), SerError> {
        self.require_value()?;
        self.add(4);
        Ok(())
    }

    fn serialize_unit_struct(&mut self, _name: &'static str) -> Result<(), SerError> {
        self.require_value()?;
        self.add(4);
        Ok(())
    }

    fn serialize_unit_variant(&mut self, variant: &'static str) -> Result<(), SerError> {
        if self.mode == LenMode::RawStr {
            return Err(len_err());
        }
        self.add(json_str_len(variant));
        Ok(())
    }

    fn begin_newtype_struct(&mut self, _name: &'static str) -> Result<(), SerError> {
        if self.mode == LenMode::RawStr {
            return Err(len_err());
        }
        Ok(())
    }

    fn begin_newtype_variant(&mut self, variant: &'static str) -> Result<(), SerError> {
        self.require_value()?;
        self.add(1 + json_str_len(variant) + 1);
        Ok(())
    }

    fn end_newtype_variant(&mut self) -> Result<(), SerError> {
        self.add(1);
        Ok(())
    }

    fn begin_seq(&mut self, tuple_variant: Option<&'static str>) -> Result<SinkFrame, SerError> {
        self.require_value()?;
        let mut flags = LEN_FIRST;
        if let Some(variant) = tuple_variant {
            self.add(1 + json_str_len(variant) + 2);
            flags |= LEN_CLOSE_2;
        } else {
            self.add(1);
        }
        Ok(SinkFrame {
            flags,
            ..SinkFrame::default()
        })
    }

    fn before_seq_element(&mut self, frame: &mut SinkFrame) -> Result<(), SerError> {
        if (frame.flags & LEN_FIRST) == 0 {
            self.add(1);
        }
        frame.flags &= !LEN_FIRST;
        Ok(())
    }

    fn end_seq(&mut self, frame: SinkFrame) -> Result<(), SerError> {
        self.add(if (frame.flags & LEN_CLOSE_2) != 0 {
            2
        } else {
            1
        });
        Ok(())
    }

    fn begin_map(&mut self) -> Result<SinkFrame, SerError> {
        self.require_value()?;
        self.add(1);
        Ok(SinkFrame {
            flags: LEN_FIRST,
            ..SinkFrame::default()
        })
    }

    fn before_map_key(&mut self, frame: &mut SinkFrame) -> Result<(), SerError> {
        if (frame.flags & LEN_FIRST) == 0 {
            self.add(1);
        }
        frame.flags &= !LEN_FIRST;
        self.mode = LenMode::MapKey;
        Ok(())
    }

    fn after_map_key(
        &mut self,
        _frame: &mut SinkFrame,
        res: Result<(), SerError>,
    ) -> Result<(), SerError> {
        self.mode = LenMode::Value;
        res
    }

    fn before_map_value(&mut self, _frame: &mut SinkFrame) -> Result<(), SerError> {
        self.add(1);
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
        self.require_value()?;
        if name == "$serde_json::private::Number" || name == "$serde_json::private::RawValue" {
            return Ok(SinkFrame {
                flags: LEN_RAW_TOKEN,
                ..SinkFrame::default()
            });
        }
        self.add(1);
        Ok(SinkFrame {
            flags: LEN_FIRST,
            ..SinkFrame::default()
        })
    }

    fn begin_struct_variant(&mut self, variant: &'static str) -> Result<SinkFrame, SerError> {
        self.require_value()?;
        self.add(1 + json_str_len(variant) + 2);
        Ok(SinkFrame {
            flags: LEN_FIRST | LEN_CLOSE_2,
            ..SinkFrame::default()
        })
    }

    fn before_struct_field(
        &mut self,
        frame: &mut SinkFrame,
        key: &'static str,
    ) -> Result<(), SerError> {
        if (frame.flags & LEN_RAW_TOKEN) != 0 {
            self.mode = LenMode::RawStr;
            return Ok(());
        }
        if (frame.flags & LEN_FIRST) == 0 {
            self.add(1);
        }
        frame.flags &= !LEN_FIRST;
        self.add(json_str_len(key) + 1);
        Ok(())
    }

    fn after_struct_field(
        &mut self,
        frame: &mut SinkFrame,
        res: Result<(), SerError>,
    ) -> Result<(), SerError> {
        if (frame.flags & LEN_RAW_TOKEN) != 0 {
            self.mode = LenMode::Value;
        }
        res
    }

    fn end_map(&mut self, frame: SinkFrame) -> Result<(), SerError> {
        if (frame.flags & LEN_RAW_TOKEN) != 0 {
            return Ok(());
        }
        self.add(if (frame.flags & LEN_CLOSE_2) != 0 {
            2
        } else {
            1
        });
        Ok(())
    }

    fn collect_str(&mut self, args: fmt::Arguments<'_>) -> Result<(), SerError> {
        if self.mode == LenMode::RawStr {
            struct RawLen<'a>(&'a mut JsonLenSink);
            impl fmt::Write for RawLen<'_> {
                fn write_str(&mut self, s: &str) -> fmt::Result {
                    self.0.add(s.len());
                    Ok(())
                }
            }
            fmt::write(&mut RawLen(self), args).map_err(|_| len_err())
        } else {
            struct FmtLen<'a>(&'a mut JsonLenSink);
            impl fmt::Write for FmtLen<'_> {
                fn write_str(&mut self, s: &str) -> fmt::Result {
                    self.0.add(json_str_len(s) - 2);
                    Ok(())
                }
            }
            self.add(2);
            fmt::write(&mut FmtLen(self), args).map_err(|_| len_err())
        }
    }
}

// Canonical serialized length is a platform-independent policy unit, not RSS.
// Key sorting changes order but not encoded length; the direct length
// serializer counts the exact compact serde_json encoding without allocating.
// Charge new retained content only. Allocator/memo warmth never selects a fault.
pub fn payload_charge(value: &impl Serialize) -> usize {
    let mut sink = JsonLenSink {
        len: 0,
        mode: LenMode::Value,
    };
    if serialize_erased(value, &mut sink).is_err() {
        usize::MAX
    } else {
        sink.len
    }
}

pub fn is_zero_charge(n: &usize) -> bool {
    *n == 0
}
