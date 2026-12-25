use super::*;

pub(super) fn is_zero_quantity(value: &Quantity) -> bool {
    *value == Quantity::zero()
}

pub(super) fn is_zero(value: &u64) -> bool {
    *value == 0
}

pub(crate) fn quantity_is_zero(value: &Quantity) -> bool {
    *value == Quantity::zero()
}

pub(super) fn true_only_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "boolean", "const": true})
}

/// The one order of handles: the shorter first, then by text. One viewer's
/// handles share a prefix, so this is the order they were issued in.
pub fn handle_order(a: &str, b: &str) -> std::cmp::Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

macro_rules! ordered_handle {
    ($($handle:ty),*) => {$(
        impl Ord for $handle {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                handle_order(&self.0, &other.0)
            }
        }
        impl PartialOrd for $handle {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
    )*};
}
ordered_handle!(ObjectHandle, StackHandle, EffectHandle);

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct ObjectHandle(pub String);

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct StackHandle(pub String);

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TriggerHandle(pub String);

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct DecisionToken(pub String);

#[mtg_de::via_value]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct PlayerId(pub u8);

impl From<&ObjectHandle> for ObjectHandle {
    fn from(handle: &Self) -> Self {
        handle.clone()
    }
}

impl From<&StackHandle> for StackHandle {
    fn from(handle: &Self) -> Self {
        handle.clone()
    }
}

impl From<&EffectHandle> for EffectHandle {
    fn from(handle: &Self) -> Self {
        handle.clone()
    }
}
