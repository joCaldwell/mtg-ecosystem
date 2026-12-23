//! Reference vocabulary: resolved referents, controller/player relations, and ref entries.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use super::{strict, tag, tagged};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefSource {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub enum ControllerRole {
    #[serde(rename = "entering-controller")]
    EnteringController,
    #[serde(rename = "spell-controller")]
    SpellController,
    #[serde(rename = "ability-controller")]
    AbilityController,
    #[serde(rename = "static-controller")]
    StaticController,
    #[serde(rename = "prospective-caster")]
    ProspectiveCaster,
    #[serde(rename = "special-action-player")]
    SpecialActionPlayer,
    #[serde(rename = "card-owner")]
    CardOwner,
    #[serde(rename = "ability-holder")]
    AbilityHolder,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefController {
    pub role: ControllerRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefTarget {
    pub slot: i64,
}

/// CR 601.2c, 608.2c: a target an earlier paragraph of the same spell
/// ability announced, by its face-unique selection id.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefSpellTarget {
    pub selection: String,
    pub plural: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefAttachedTo {}

/// CR 702.21a: the spell or ability whose targeting the trigger saw.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefEventStackObject {}

/// CR 400.7f, 603.6e: the card an Aura became in its owner's graveyard
/// after its host left, as the Aura's host-departure trigger finds it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefSourceSuccessor {}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefEventObject {
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefEventMembers {
    pub role: String,
    pub antecedent: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefEventPlayer {
    pub role: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub enum StepResultRole {
    /// The public set an instruction acted on or counted, by operand path.
    #[serde(rename = "group")]
    Group,
    #[serde(rename = "player")]
    Player,
    #[serde(rename = "choice")]
    Choice,
    #[serde(rename = "objects")]
    Objects,
    #[serde(rename = "selection")]
    Selection,
    #[serde(rename = "quantity")]
    Quantity,
    #[serde(rename = "remainder")]
    Remainder,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefStepResult {
    pub step: String,
    pub role: StepResultRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefBoundVar {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefLinkedResult {
    pub block: i64,
    pub step: String,
    pub role: StepResultRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRefAnnouncedX {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedRef {
    Source(Box<ResolvedRefSource>),
    Controller(Box<ResolvedRefController>),
    Target(Box<ResolvedRefTarget>),
    SpellTarget(Box<ResolvedRefSpellTarget>),
    AttachedTo(Box<ResolvedRefAttachedTo>),
    SourceSuccessor(Box<ResolvedRefSourceSuccessor>),
    EventObject(Box<ResolvedRefEventObject>),
    EventStackObject(Box<ResolvedRefEventStackObject>),
    EventMembers(Box<ResolvedRefEventMembers>),
    EventPlayer(Box<ResolvedRefEventPlayer>),
    StepResult(Box<ResolvedRefStepResult>),
    BoundVar(Box<ResolvedRefBoundVar>),
    LinkedResult(Box<ResolvedRefLinkedResult>),
    AnnouncedX(Box<ResolvedRefAnnouncedX>),
}
impl Serialize for ResolvedRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            ResolvedRef::Source(member) => tagged(member, &[("ref", "\"source\"")], serializer),
            ResolvedRef::Controller(member) => {
                tagged(member, &[("ref", "\"controller\"")], serializer)
            }
            ResolvedRef::Target(member) => tagged(member, &[("ref", "\"target\"")], serializer),
            ResolvedRef::SpellTarget(member) => {
                tagged(member, &[("ref", "\"spell-target\"")], serializer)
            }
            ResolvedRef::AttachedTo(member) => {
                tagged(member, &[("ref", "\"attached-to\"")], serializer)
            }
            ResolvedRef::SourceSuccessor(member) => {
                tagged(member, &[("ref", "\"source-successor\"")], serializer)
            }
            ResolvedRef::EventObject(member) => {
                tagged(member, &[("ref", "\"event-object\"")], serializer)
            }
            ResolvedRef::EventStackObject(member) => {
                tagged(member, &[("ref", "\"event-stack-object\"")], serializer)
            }
            ResolvedRef::EventMembers(member) => {
                tagged(member, &[("ref", "\"event-members\"")], serializer)
            }
            ResolvedRef::EventPlayer(member) => {
                tagged(member, &[("ref", "\"event-player\"")], serializer)
            }
            ResolvedRef::StepResult(member) => {
                tagged(member, &[("ref", "\"step-result\"")], serializer)
            }
            ResolvedRef::BoundVar(member) => {
                tagged(member, &[("ref", "\"bound-var\"")], serializer)
            }
            ResolvedRef::LinkedResult(member) => {
                tagged(member, &[("ref", "\"linked-result\"")], serializer)
            }
            ResolvedRef::AnnouncedX(member) => {
                tagged(member, &[("ref", "\"announced-x\"")], serializer)
            }
        }
    }
}
impl<'de> Deserialize<'de> for ResolvedRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[allow(unused_mut)]
        match Value::deserialize(deserializer)? {
            Value::Object(mut object) => match tag(&object, "ref").as_deref() {
                Some("\"source\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::Source)
                        .map_err(|e| format!("ResolvedRef::Source: {e}"))
                }
                Some("\"controller\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::Controller)
                        .map_err(|e| format!("ResolvedRef::Controller: {e}"))
                }
                Some("\"target\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::Target)
                        .map_err(|e| format!("ResolvedRef::Target: {e}"))
                }
                Some("\"spell-target\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::SpellTarget)
                        .map_err(|e| format!("ResolvedRef::SpellTarget: {e}"))
                }
                Some("\"attached-to\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::AttachedTo)
                        .map_err(|e| format!("ResolvedRef::AttachedTo: {e}"))
                }
                Some("\"source-successor\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::SourceSuccessor)
                        .map_err(|e| format!("ResolvedRef::SourceSuccessor: {e}"))
                }
                Some("\"event-object\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::EventObject)
                        .map_err(|e| format!("ResolvedRef::EventObject: {e}"))
                }
                Some("\"event-stack-object\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::EventStackObject)
                        .map_err(|e| format!("ResolvedRef::EventStackObject: {e}"))
                }
                Some("\"event-members\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::EventMembers)
                        .map_err(|e| format!("ResolvedRef::EventMembers: {e}"))
                }
                Some("\"event-player\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::EventPlayer)
                        .map_err(|e| format!("ResolvedRef::EventPlayer: {e}"))
                }
                Some("\"step-result\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::StepResult)
                        .map_err(|e| format!("ResolvedRef::StepResult: {e}"))
                }
                Some("\"bound-var\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::BoundVar)
                        .map_err(|e| format!("ResolvedRef::BoundVar: {e}"))
                }
                Some("\"linked-result\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::LinkedResult)
                        .map_err(|e| format!("ResolvedRef::LinkedResult: {e}"))
                }
                Some("\"announced-x\"") => {
                    object.remove("ref");
                    strict(Value::Object(object))
                        .map(ResolvedRef::AnnouncedX)
                        .map_err(|e| format!("ResolvedRef::AnnouncedX: {e}"))
                }
                other => Err(format!("ResolvedRef: unknown ref {other:?}")),
            },
            other => Err(format!("ResolvedRef: unexpected {other}")),
        }
        .map_err(D::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RefEntryRef {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub r#ref: Box<ResolvedRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub enum PlayerRelation {
    #[serde(rename = "controller")]
    Controller,
    #[serde(rename = "owner")]
    Owner,
    #[serde(rename = "opponents")]
    Opponents,
    #[serde(rename = "other-players")]
    OtherPlayers,
    #[serde(rename = "defending")]
    Defending,
}
impl PlayerRelation {
    /// The archived spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            PlayerRelation::Controller => "controller",
            PlayerRelation::Owner => "owner",
            PlayerRelation::Opponents => "opponents",
            PlayerRelation::OtherPlayers => "other-players",
            PlayerRelation::Defending => "defending",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RefEntryDerivedDerived {
    pub relation: PlayerRelation,
    pub of: Box<ResolvedRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RefEntryDerived {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub derived: Box<RefEntryDerivedDerived>,
}

impl RefEntryDerived {
    /// CR 108.3, 110.2a: the owner of the same object result the move names.
    pub(crate) fn owns_objects_result(&self, object: &RefEntry) -> bool {
        self.scope.is_none()
            && self.derived.relation == PlayerRelation::Owner
            && matches!(object, RefEntry::Ref(row)
                if row.scope.is_none() && row.r#ref == self.derived.of
                    && matches!(row.r#ref.as_ref(), ResolvedRef::StepResult(result)
                        if result.role == StepResultRole::Objects))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub enum LitSelection {
    #[serde(rename = "selection")]
    Selection,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RefEntryEvaluated {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub evaluated: LitSelection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefEntry {
    Ref(Box<RefEntryRef>),
    Derived(Box<RefEntryDerived>),
    Evaluated(Box<RefEntryEvaluated>),
}
impl Serialize for RefEntry {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            RefEntry::Ref(member) => member.serialize(serializer),
            RefEntry::Derived(member) => member.serialize(serializer),
            RefEntry::Evaluated(member) => member.serialize(serializer),
        }
    }
}
impl<'de> Deserialize<'de> for RefEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[allow(unused_mut)]
        match Value::deserialize(deserializer)? {
            Value::Object(mut object) => {
                if object.contains_key("derived") {
                    strict(Value::Object(object))
                        .map(RefEntry::Derived)
                        .map_err(|e| format!("RefEntry::Derived: {e}"))
                } else {
                    if object.contains_key("evaluated") {
                        strict(Value::Object(object))
                            .map(RefEntry::Evaluated)
                            .map_err(|e| format!("RefEntry::Evaluated: {e}"))
                    } else {
                        strict(Value::Object(object))
                            .map(RefEntry::Ref)
                            .map_err(|e| format!("RefEntry::Ref: {e}"))
                    }
                }
            }
            other => Err(format!("RefEntry: unexpected {other}")),
        }
        .map_err(D::Error::custom)
    }
}
