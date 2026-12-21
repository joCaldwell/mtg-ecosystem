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

#[cfg(feature = "schema")]
pub(super) fn true_only_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "boolean", "const": true})
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct ObjectHandle(pub String);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct StackHandle(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct TriggerHandle(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct DecisionToken(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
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
