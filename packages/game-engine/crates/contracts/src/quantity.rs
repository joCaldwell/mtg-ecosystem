use num_bigint::{BigInt, Sign};
use num_traits::ToPrimitive;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize, de};
use std::{
    borrow::Cow,
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
    str::FromStr,
};

use QuantityRepr::{Big, Small};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Quantity(QuantityRepr);

#[derive(Eq)]
enum QuantityRepr {
    Small(i64),
    // Always outside the i64 range, so each quantity has one representation.
    Big(Box<BigInt>),
}

impl Hash for QuantityRepr {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Small(value) => {
                0u8.hash(state);
                value.hash(state);
            }
            Big(value) => {
                1u8.hash(state);
                value.hash(state);
            }
        }
    }
}

#[cold]
#[inline(never)]
fn clone_big(value: &BigInt) -> QuantityRepr {
    Big(Box::new(value.clone()))
}

#[cold]
#[inline(never)]
fn eq_big(left: &BigInt, right: &BigInt) -> bool {
    left == right
}

#[cold]
#[inline(never)]
fn cmp_big(left: &BigInt, right: &BigInt) -> Ordering {
    left.cmp(right)
}

#[cold]
#[inline(never)]
fn format_big(value: &BigInt) -> String {
    value.to_string()
}

fn format_small(value: i64, buf: &mut [u8; 24]) -> &str {
    let mut n = value.unsigned_abs();
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    if value < 0 {
        i -= 1;
        buf[i] = b'-';
    }
    std::str::from_utf8(&buf[i..]).expect("ascii quantity")
}

impl Clone for QuantityRepr {
    #[inline]
    fn clone(&self) -> Self {
        match self {
            Small(value) => Small(*value),
            Big(value) => clone_big(value),
        }
    }
}

impl PartialEq for QuantityRepr {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Small(left), Small(right)) => left == right,
            (Big(left), Big(right)) => eq_big(left, right),
            _ => false,
        }
    }
}

impl Quantity {
    #[inline]
    pub fn zero() -> Self {
        Self(Small(0))
    }

    #[inline]
    pub fn is_zero(&self) -> bool {
        matches!(self.0, Small(0))
    }

    #[inline]
    pub fn is_positive(&self) -> bool {
        match &self.0 {
            Small(value) => *value > 0,
            Big(value) => value.sign() == Sign::Plus,
        }
    }

    pub fn from_u64(value: u64) -> Self {
        i64::try_from(value).map_or_else(|_| Self::from_big(BigInt::from(value)), Self::from)
    }

    /// The value as a `u32`, when it is one.
    pub fn to_u32(&self) -> Option<u32> {
        match &self.0 {
            Small(value) => u32::try_from(*value).ok(),
            Big(_) => None,
        }
    }

    /// The value as a `usize`, when it is one.
    pub fn to_usize(&self) -> Option<usize> {
        match &self.0 {
            Small(value) => usize::try_from(*value).ok(),
            Big(value) => value.to_usize(),
        }
    }

    #[inline]
    pub fn is_negative(&self) -> bool {
        match &self.0 {
            Small(value) => *value < 0,
            Big(value) => value.sign() == Sign::Minus,
        }
    }

    #[doc(hidden)]
    pub fn is_big(&self) -> bool {
        matches!(self.0, Big(_))
    }

    pub fn add(&mut self, other: &Self) {
        self.apply(other, i64::checked_add, |left, right| *left += right);
    }

    pub fn multiply(&mut self, other: &Self) {
        self.apply(other, i64::checked_mul, |left, right| *left *= right);
    }

    pub fn subtract(&mut self, other: &Self) {
        self.apply(other, i64::checked_sub, |left, right| *left -= right);
    }

    /// The exact quotient by a positive `divisor`, rounded toward positive
    /// infinity when `round_up` and toward negative infinity otherwise
    /// (CR 107.1a).
    pub fn divided(&self, divisor: u8, round_up: bool) -> Self {
        match &self.0 {
            Small(value) => {
                let (value, divisor) = (i128::from(*value), i128::from(divisor));
                let quotient = if round_up {
                    -((-value).div_euclid(divisor))
                } else {
                    value.div_euclid(divisor)
                };
                Self::from_big(BigInt::from(quotient))
            }
            Big(value) => {
                let divisor = BigInt::from(divisor);
                let (mut quotient, rest) = (value.as_ref() / &divisor, value.as_ref() % &divisor);
                if round_up && rest.sign() == Sign::Plus {
                    quotient += 1;
                } else if !round_up && rest.sign() == Sign::Minus {
                    quotient -= 1;
                }
                Self::from_big(quotient)
            }
        }
    }

    /// Whether this is an exact integer multiple of a positive `of`.
    pub fn is_multiple_of(&self, of: &Self) -> bool {
        let big = |q: &Self| match &q.0 {
            Small(value) => BigInt::from(*value),
            Big(value) => value.as_ref().clone(),
        };
        let of = big(of);
        of.sign() == Sign::Plus && (big(self) % of).sign() == Sign::NoSign
    }

    fn from_big(value: BigInt) -> Self {
        match value.to_i64() {
            Some(value) => Self(Small(value)),
            None => Self(Big(Box::new(value))),
        }
    }

    fn apply(
        &mut self,
        other: &Self,
        checked: impl FnOnce(i64, i64) -> Option<i64>,
        exact: impl FnOnce(&mut BigInt, &BigInt),
    ) {
        if let (Small(left), Small(right)) = (&mut self.0, &other.0)
            && let Some(result) = checked(*left, *right)
        {
            *left = result;
            return;
        }

        let right = match &other.0 {
            Small(value) => Cow::Owned(BigInt::from(*value)),
            Big(value) => Cow::Borrowed(value.as_ref()),
        };
        match &mut self.0 {
            Small(left) => {
                let mut value = BigInt::from(*left);
                exact(&mut value, &right);
                *self = Self::from_big(value);
            }
            Big(left) => {
                exact(left, &right);
                if let Some(value) = left.to_i64() {
                    self.0 = Small(value);
                }
            }
        }
    }
}

impl Quantity {
    /// CR 107.1: not divisible by two; zero is even.
    pub fn is_odd(&self) -> bool {
        match &self.0 {
            Small(value) => value % 2 != 0,
            Big(value) => value.bit(0),
        }
    }
}

impl Default for Quantity {
    fn default() -> Self {
        Self::zero()
    }
}

impl Ord for Quantity {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        match (&self.0, &other.0) {
            (Small(left), Small(right)) => left.cmp(right),
            (Big(left), Big(right)) => cmp_big(left, right),
            // All negative Big values precede the Small range, and positive ones follow it.
            (Small(_), Big(right)) => Sign::NoSign.cmp(&right.sign()),
            (Big(left), Small(_)) => left.sign().cmp(&Sign::NoSign),
        }
    }
}

impl PartialOrd for Quantity {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl From<i64> for Quantity {
    fn from(value: i64) -> Self {
        Self(Small(value))
    }
}

impl FromStr for Quantity {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let value = match s.parse::<i64>() {
            Ok(value) => Self::from(value),
            Err(_) => Self::from_big(
                BigInt::from_str(s).map_err(|_| "invalid exact quantity".to_string())?,
            ),
        };
        if value.to_string() != s {
            return Err("quantity must use canonical decimal spelling".into());
        }
        Ok(value)
    }
}

impl fmt::Display for Quantity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl fmt::Display for QuantityRepr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Small(value) => fmt::Display::fmt(value, f),
            Big(value) => fmt::Display::fmt(value, f),
        }
    }
}

impl fmt::Debug for QuantityRepr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // BigInt delegates Debug to Display, including under hexadecimal debug flags.
        fmt::Display::fmt(self, f)
    }
}

impl Serialize for Quantity {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Small(value) => {
                let mut buf = [0u8; 24];
                s.serialize_str(format_small(*value, &mut buf))
            }
            Big(value) => s.serialize_str(&format_big(value)),
        }
    }
}

impl<'de> Deserialize<'de> for Quantity {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(de::Error::custom)
    }
}

impl JsonSchema for Quantity {
    fn schema_name() -> Cow<'static, str> {
        "ExactQuantity".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type":"string","pattern":"^(0|[1-9][0-9]*|-[1-9][0-9]*)$"})
    }
}
