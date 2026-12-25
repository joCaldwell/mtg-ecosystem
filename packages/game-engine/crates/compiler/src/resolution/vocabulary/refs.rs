//! Reference vocabulary: resolved referents, controller/player relations, and ref entries.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefSource {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefController {
    pub role: ControllerRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefTarget {
    pub slot: i64,
}

/// CR 601.2c, 608.2c: a target an earlier paragraph of the same spell
/// ability announced, by its face-unique selection id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefSpellTarget {
    pub selection: String,
    pub plural: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefAttachedTo {}

/// CR 702.21a: the spell or ability whose targeting the trigger saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefEventStackObject {}

/// CR 400.7f, 603.6e: the card an Aura became in its owner's graveyard
/// after its host left, as the Aura's host-departure trigger finds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefSourceSuccessor {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefEventObject {
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefEventMembers {
    pub role: String,
    pub antecedent: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefEventPlayer {
    pub role: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefStepResult {
    pub step: String,
    pub role: StepResultRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefBoundVar {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefLinkedResult {
    pub block: i64,
    pub step: String,
    pub role: StepResultRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefAnnouncedX {}

/// CR 608.2c: what several mentions of one sentence name together: "those
/// creatures" after three targets, "them" after two moves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRefTogether {
    pub parts: Vec<ResolvedRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "ref", rename_all = "kebab-case")]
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
    Together(Box<ResolvedRefTogether>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RefEntryRef {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub r#ref: Box<ResolvedRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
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
    /// CR 115.4: "that player or that permanent's controller".
    #[serde(rename = "itself-or-controller")]
    ItselfOrController,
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
            PlayerRelation::ItselfOrController => "itself-or-controller",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RefEntryDerivedDerived {
    pub relation: PlayerRelation,
    pub of: Box<ResolvedRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum LitSelection {
    #[serde(rename = "selection")]
    Selection,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RefEntryEvaluated {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub evaluated: LitSelection,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum RefEntry {
    Ref(Box<RefEntryRef>),
    Derived(Box<RefEntryDerived>),
    Evaluated(Box<RefEntryEvaluated>),
}
