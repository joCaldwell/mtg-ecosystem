use num_bigint::{BigInt, Sign};
use num_traits::ToPrimitive;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize, de};
use std::{borrow::Cow, cmp::Ordering, fmt, str::FromStr};

use QuantityRepr::{Big, Small};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Quantity(QuantityRepr);

#[derive(Clone, PartialEq, Eq, Hash)]
enum QuantityRepr {
    Small(i64),
    // Always outside the i64 range, so each quantity has one representation.
    Big(Box<BigInt>),
}

impl Quantity {
    pub fn zero() -> Self {
        Self(Small(0))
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

    pub fn is_negative(&self) -> bool {
        match &self.0 {
            Small(value) => *value < 0,
            Big(value) => value.sign() == Sign::Minus,
        }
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

    /// Exact half, rounded toward positive infinity when `round_up` and
    /// toward negative infinity otherwise (CR 107.1a).
    pub fn halved(&self, round_up: bool) -> Self {
        match &self.0 {
            Small(value) => {
                let value = i128::from(*value);
                let half = if round_up {
                    -((-value).div_euclid(2))
                } else {
                    value.div_euclid(2)
                };
                Self::from_big(BigInt::from(half))
            }
            Big(value) => {
                let two = BigInt::from(2);
                let (mut half, rest) = (value.as_ref() / &two, value.as_ref() % &two);
                if round_up && rest.sign() == Sign::Plus {
                    half += 1;
                } else if !round_up && rest.sign() == Sign::Minus {
                    half -= 1;
                }
                Self::from_big(half)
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

impl Default for Quantity {
    fn default() -> Self {
        Self::zero()
    }
}

impl Ord for Quantity {
    fn cmp(&self, other: &Self) -> Ordering {
        match (&self.0, &other.0) {
            (Small(left), Small(right)) => left.cmp(right),
            (Big(left), Big(right)) => left.cmp(right),
            // All negative Big values precede the Small range, and positive ones follow it.
            (Small(_), Big(right)) => Sign::NoSign.cmp(&right.sign()),
            (Big(left), Small(_)) => left.sign().cmp(&Sign::NoSign),
        }
    }
}

impl PartialOrd for Quantity {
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
        s.serialize_str(&self.to_string())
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

#[cfg(test)]
mod tests {
    #[test]
    fn halving_is_exact_in_both_directions_and_representations() {
        let q = |s: &str| s.parse::<super::Quantity>().unwrap();
        for (value, down, up) in [
            ("0", "0", "0"),
            ("7", "3", "4"),
            ("-7", "-4", "-3"),
            ("4294967297", "2147483648", "2147483649"),
            (
                "9223372036854775807",
                "4611686018427387903",
                "4611686018427387904",
            ),
            (
                "-9223372036854775808",
                "-4611686018427387904",
                "-4611686018427387904",
            ),
            (
                "18446744073709551617",
                "9223372036854775808",
                "9223372036854775809",
            ),
            (
                "-18446744073709551617",
                "-9223372036854775809",
                "-9223372036854775808",
            ),
            (
                "36893488147419103232",
                "18446744073709551616",
                "18446744073709551616",
            ),
        ] {
            assert_eq!(q(value).halved(false), q(down), "{value} down");
            assert_eq!(q(value).halved(true), q(up), "{value} up");
        }
    }

    use super::*;

    #[test]
    fn arithmetic_promotes_on_i64_overflow() {
        let cases = [
            (Quantity::add as fn(&mut Quantity, &Quantity), i64::MAX, 1),
            (Quantity::subtract, i64::MIN, 1),
            (Quantity::multiply, i64::MIN, -1),
            (Quantity::multiply, i64::MAX, i64::MAX),
        ];
        let expected = [
            "9223372036854775808",
            "-9223372036854775809",
            "9223372036854775808",
            "85070591730234615847396907784232501249",
        ];

        for ((apply, left, right), decimal) in cases.into_iter().zip(expected) {
            let mut value = Quantity::from(left);
            apply(&mut value, &Quantity::from(right));
            assert!(matches!(&value.0, Big(_)));
            assert_eq!(value.to_string(), decimal);
        }
    }

    #[test]
    fn noncanonical_spellings_are_rejected_with_exact_errors() {
        for decimal in ["01", "-0", "+1", " 1", "1_0", "+9223372036854775808"] {
            let expected = match decimal.parse::<BigInt>() {
                Ok(_) => "quantity must use canonical decimal spelling",
                Err(_) => "invalid exact quantity",
            };
            assert_eq!(decimal.parse::<Quantity>().unwrap_err(), expected);
            let json = serde_json::to_string(decimal).unwrap();
            assert!(
                serde_json::from_str::<Quantity>(&json)
                    .unwrap_err()
                    .to_string()
                    .starts_with(expected)
            );
        }
    }
}
