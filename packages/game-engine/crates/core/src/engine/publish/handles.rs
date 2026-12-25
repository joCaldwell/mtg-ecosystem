//! The counter and seat of an issued handle, including its permission namespace.
//! Public requests may carry arbitrary strings. Keep those bytes on decoding and
//! never normalize them into a valid permission.
use mtg_view::PlayerCount;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{cmp::Ordering, fmt, sync::Arc};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandleId<const KIND: u8>(Representation);

#[derive(Clone, Debug, Eq, PartialEq)]
enum Representation {
    Issued(u64),
    Text(Arc<String>),
}

pub const HYPOTHESIS: &str = "hypothesis-v1";

/// An issued handle is its serial above these bits: the seat, then the scope.
const SEAT: u64 = 7;
const SCOPE: u64 = 8;
const SERIAL: u32 = 4;
const LAST_SEAT: u8 = b'0' + PlayerCount::MAX as u8 - 1;

impl<const KIND: u8> HandleId<KIND> {
    pub fn new(viewer: u8, serial: u64, namespace: Option<&str>) -> Self {
        if usize::from(viewer) < PlayerCount::MAX && serial <= u64::MAX >> SERIAL {
            let scope = match namespace {
                None => Some(0),
                Some(HYPOTHESIS) => Some(SCOPE),
                _ => None,
            };
            if let Some(scope) = scope {
                return Self(Representation::Issued(
                    serial << SERIAL | scope | u64::from(viewer),
                ));
            }
        }
        let kind = char::from(KIND);
        Self(Representation::Text(match namespace {
            Some(n) => format!("{n}:v{viewer}-{kind}{serial}").into(),
            None => format!("v{viewer}-{kind}{serial}").into(),
        }))
    }

    pub(in crate::engine) fn issued_to(&self, viewer: u8) -> bool {
        matches!(self.0, Representation::Issued(bits) if bits & SEAT == u64::from(viewer))
    }

    pub(super) fn issued_before(&self, viewer: u8, next: u64, namespace: Option<&str>) -> bool {
        matches!(self.0, Representation::Issued(bits)
            if bits >> SERIAL < next && *self == Self::new(viewer, bits >> SERIAL, namespace))
    }

    fn parse_issued(text: &str) -> Option<Self> {
        let (text, scope) = text
            .strip_prefix("hypothesis-v1:")
            .map_or((text, 0), |s| (s, SCOPE));
        let [b'v', seat @ b'0'..=LAST_SEAT, b'-', kind, serial @ ..] = text.as_bytes() else {
            return None;
        };
        if *kind != KIND
            || !serial.first()?.is_ascii_digit()
            || serial.len() > 1 && serial[0] == b'0'
        {
            return None;
        }
        let serial: u64 = std::str::from_utf8(serial).ok()?.parse().ok()?;
        (serial <= u64::MAX >> SERIAL).then(|| {
            Self(Representation::Issued(
                serial << SERIAL | scope | u64::from(*seat - b'0'),
            ))
        })
    }

    pub fn parse(text: &str) -> Self {
        Self::parse_issued(text)
            .unwrap_or_else(|| Self(Representation::Text(Arc::new(text.to_owned()))))
    }
    #[inline]
    fn format_issued(bits: u64, buf: &mut [u8; 40]) -> &str {
        let mut len = 0usize;
        if bits & SCOPE != 0 {
            let prefix = b"hypothesis-v1:";
            buf[..prefix.len()].copy_from_slice(prefix);
            len = prefix.len();
        }
        buf[len] = b'v';
        buf[len + 1] = b'0' + (bits & SEAT) as u8;
        buf[len + 2] = b'-';
        buf[len + 3] = KIND;
        len += 4;
        let mut serial = bits >> SERIAL;
        let mut digits = [0u8; 20];
        let mut d = 0usize;
        loop {
            digits[d] = b'0' + (serial % 10) as u8;
            d += 1;
            serial /= 10;
            if serial == 0 {
                break;
            }
        }
        while d > 0 {
            d -= 1;
            buf[len] = digits[d];
            len += 1;
        }
        std::str::from_utf8(&buf[..len]).expect("ascii handle")
    }

    #[inline]
    pub(crate) fn to_public_string(&self) -> String {
        match &self.0 {
            Representation::Text(text) => text.as_ref().clone(),
            Representation::Issued(bits) => {
                let mut buf = [0u8; 40];
                Self::format_issued(*bits, &mut buf).to_owned()
            }
        }
    }
}

impl<const KIND: u8> fmt::Display for HandleId<KIND> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Representation::Text(text) => f.write_str(text),
            Representation::Issued(bits) => {
                if bits & SCOPE != 0 {
                    f.write_str("hypothesis-v1:")?;
                }
                write!(f, "v{}-{}{}", bits & SEAT, char::from(KIND), bits >> SERIAL)
            }
        }
    }
}

impl<const KIND: u8> Ord for HandleId<KIND> {
    fn cmp(&self, other: &Self) -> Ordering {
        match (&self.0, &other.0) {
            // One seat and namespace: the serials' order is the handles' order.
            (Representation::Issued(a), Representation::Issued(b))
                if a & (SEAT | SCOPE) == b & (SEAT | SCOPE) =>
            {
                a.cmp(b)
            }
            _ => mtg_view::handle_order(&self.to_public_string(), &other.to_public_string()),
        }
    }
}
impl<const KIND: u8> PartialOrd for HandleId<KIND> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<const KIND: u8> Serialize for HandleId<KIND> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Representation::Text(text) => serializer.serialize_str(text),
            Representation::Issued(bits) => {
                let mut buf = [0u8; 40];
                serializer.serialize_str(Self::format_issued(*bits, &mut buf))
            }
        }
    }
}
impl<'de, const KIND: u8> Deserialize<'de> for HandleId<KIND> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(|s| Self::parse(&s))
    }
}
impl<const KIND: u8> From<&str> for HandleId<KIND> {
    fn from(s: &str) -> Self {
        Self::parse(s)
    }
}

macro_rules! boundary_handle {
    ($kind:literal, $public:ty) => {
        impl From<&HandleId<$kind>> for $public {
            #[inline]
            fn from(id: &HandleId<$kind>) -> Self {
                Self(id.to_public_string())
            }
        }
        impl From<&$public> for HandleId<$kind> {
            fn from(handle: &$public) -> Self {
                Self::parse(&handle.0)
            }
        }
        #[cfg(feature = "testkit")]
        impl PartialEq<HandleId<$kind>> for $public {
            fn eq(&self, id: &HandleId<$kind>) -> bool {
                let own: HandleId<$kind> = self.into();
                own == *id
            }
        }
    };
}
boundary_handle!(b'o', mtg_view::ObjectHandle);
boundary_handle!(b's', mtg_view::StackHandle);
boundary_handle!(b'e', crate::engine::EffectHandle);

impl<const KIND: u8> From<&HandleId<KIND>> for HandleId<KIND> {
    fn from(id: &Self) -> Self {
        id.clone()
    }
}
