//! The vocabulary of the account Rust proves from the printed card
//! ([`block_account`](crate::compose::block_account)): every reference in a
//! closed set of referents, every printed step as an event or a structural
//! scope, and every printed token in the block's span certificate. Rust owns
//! these shapes; no archive field carries them. Each union decodes by an
//! explicit discriminant and every struct rejects unknown fields, so a
//! malformed account names the exact shape it violates.
use mtg_oracle_ast::Int;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// Decode one already-dispatched union member.
fn strict<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| e.to_string())
}

/// The JSON text of a discriminant property, for matching literal tags.
fn tag(object: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).map(Value::to_string)
}

/// Encode one dispatched union member with the literal tags its dispatch
/// removed (`tags` holds each tag's JSON text).
fn tagged<T: Serialize, S: Serializer>(
    member: &T,
    tags: &[(&str, &str)],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::Error as _;
    let mut value = serde_json::to_value(member).map_err(S::Error::custom)?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| S::Error::custom("tagged member is not an object"))?;
    for (key, json) in tags {
        let tag = serde_json::from_str(json).map_err(S::Error::custom)?;
        object.insert((*key).to_owned(), tag);
    }
    value.serialize(serializer)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub enum LitOracleResolution {
    #[serde(rename = "oracle-resolution")]
    OracleResolution,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub enum StepEntryEventAstEffect {
    #[serde(rename = "skip-time")]
    SkipTime,
    #[serde(rename = "cost-modification")]
    CostModification,
    #[serde(rename = "pay-cost")]
    PayCost,
    #[serde(rename = "prevent-damage")]
    PreventDamage,
    #[serde(rename = "redirect-damage")]
    RedirectDamage,
    #[serde(rename = "prohibit")]
    Prohibit,
    #[serde(rename = "cast-limit")]
    CastLimit,
    #[serde(rename = "player-rule")]
    PlayerRule,
    #[serde(rename = "legend-rule-exemption")]
    LegendRuleExemption,
    #[serde(rename = "additional-land-plays")]
    AdditionalLandPlays,
    #[serde(rename = "loyalty-activation-limit")]
    LoyaltyActivationLimit,
    #[serde(rename = "targeting-as-though")]
    TargetingAsThough,
    #[serde(rename = "untap-step-suppression")]
    UntapStepSuppression,
    #[serde(rename = "cant")]
    Cant,
    #[serde(rename = "combat-rule")]
    CombatRule,
    #[serde(rename = "player-combat-rule")]
    PlayerCombatRule,
    #[serde(rename = "reveal")]
    Reveal,
    #[serde(rename = "untap")]
    Untap,
    #[serde(rename = "phase-in")]
    PhaseIn,
    #[serde(rename = "phase-out")]
    PhaseOut,
    #[serde(rename = "transform")]
    Transform,
    #[serde(rename = "choice")]
    Choice,
    #[serde(rename = "collect-evidence")]
    CollectEvidence,
    #[serde(rename = "sacrifice")]
    Sacrifice,
    #[serde(rename = "discard")]
    Discard,
    #[serde(rename = "exile")]
    Exile,
    #[serde(rename = "unattach")]
    Unattach,
    #[serde(rename = "mill")]
    Mill,
    #[serde(rename = "remove-counters")]
    RemoveCounters,
    #[serde(rename = "put-counters")]
    PutCounters,
    #[serde(rename = "move-zone")]
    MoveZone,
    #[serde(rename = "forage")]
    Forage,
    #[serde(rename = "behold")]
    Behold,
    #[serde(rename = "blight")]
    Blight,
    #[serde(rename = "get-counters")]
    GetCounters,
    #[serde(rename = "create-token")]
    CreateToken,
    #[serde(rename = "draw")]
    Draw,
    #[serde(rename = "scry")]
    Scry,
    #[serde(rename = "surveil")]
    Surveil,
    #[serde(rename = "damage")]
    Damage,
    #[serde(rename = "destroy")]
    Destroy,
    #[serde(rename = "tap")]
    Tap,
    #[serde(rename = "counter")]
    Counter,
    #[serde(rename = "roll-dice")]
    RollDice,
    #[serde(rename = "ring-tempts")]
    RingTempts,
    #[serde(rename = "add-turns")]
    AddTurns,
    #[serde(rename = "add-steps")]
    AddSteps,
    #[serde(rename = "add-phases")]
    AddPhases,
    #[serde(rename = "end-turn")]
    EndTurn,
    #[serde(rename = "end-combat")]
    EndCombat,
    #[serde(rename = "for-each")]
    ForEach,
    #[serde(rename = "roll-again")]
    RollAgain,
    #[serde(rename = "flip-coin")]
    FlipCoin,
    #[serde(rename = "choose-random")]
    ChooseRandom,
    #[serde(rename = "lose-counters")]
    LoseCounters,
    #[serde(rename = "get-emblem")]
    GetEmblem,
    #[serde(rename = "declare-target")]
    DeclareTarget,
    #[serde(rename = "choose-object")]
    ChooseObject,
    #[serde(rename = "choose-friend-or-foe")]
    ChooseFriendOrFoe,
    #[serde(rename = "choose-value")]
    ChooseValue,
    #[serde(rename = "convert")]
    Convert,
    #[serde(rename = "flip")]
    Flip,
    #[serde(rename = "manifest")]
    Manifest,
    #[serde(rename = "cloak")]
    Cloak,
    #[serde(rename = "manifest-dread")]
    ManifestDread,
    #[serde(rename = "turn-face")]
    TurnFace,
    #[serde(rename = "detain")]
    Detain,
    #[serde(rename = "suspect")]
    Suspect,
    #[serde(rename = "unsuspect")]
    Unsuspect,
    #[serde(rename = "prepare")]
    Prepare,
    #[serde(rename = "unprepare")]
    Unprepare,
    #[serde(rename = "become-status")]
    BecomeStatus,
    #[serde(rename = "set-day-night")]
    SetDayNight,
    #[serde(rename = "attach")]
    Attach,
    #[serde(rename = "create-delayed-trigger")]
    CreateDelayedTrigger,
    #[serde(rename = "create-reflexive-trigger")]
    CreateReflexiveTrigger,
    #[serde(rename = "create-replacement")]
    CreateReplacement,
    #[serde(rename = "self-replacement")]
    SelfReplacement,
    #[serde(rename = "optional-group")]
    OptionalGroup,
    #[serde(rename = "repeat-process")]
    RepeatProcess,
    #[serde(rename = "villainous-choice")]
    VillainousChoice,
    #[serde(rename = "simultaneous")]
    Simultaneous,
    #[serde(rename = "play-card")]
    PlayCard,
    #[serde(rename = "grant-play-permission")]
    GrantPlayPermission,
    #[serde(rename = "grant-look-permission")]
    GrantLookPermission,
    #[serde(rename = "keyword-action")]
    KeywordAction,
    #[serde(rename = "become-monarch")]
    BecomeMonarch,
    #[serde(rename = "take-initiative")]
    TakeInitiative,
    #[serde(rename = "learn")]
    Learn,
    #[serde(rename = "open-attraction")]
    OpenAttraction,
    #[serde(rename = "planeswalk")]
    Planeswalk,
    #[serde(rename = "time-travel")]
    TimeTravel,
    #[serde(rename = "assemble-contraption")]
    AssembleContraption,
    #[serde(rename = "chaos-ensues")]
    ChaosEnsues,
    #[serde(rename = "venture")]
    Venture,
    #[serde(rename = "incubate")]
    Incubate,
    #[serde(rename = "earthbend")]
    Earthbend,
    #[serde(rename = "airbend")]
    Airbend,
    #[serde(rename = "goad")]
    Goad,
    #[serde(rename = "unlock-door")]
    UnlockDoor,
    #[serde(rename = "lock-or-unlock-door")]
    LockOrUnlockDoor,
    #[serde(rename = "endure")]
    Endure,
    #[serde(rename = "empower-jace")]
    EmpowerJace,
    #[serde(rename = "clash")]
    Clash,
    #[serde(rename = "vote")]
    Vote,
    #[serde(rename = "secret-choice-damage")]
    SecretChoiceDamage,
    #[serde(rename = "create-role")]
    CreateRole,
    #[serde(rename = "discover")]
    Discover,
    #[serde(rename = "amass")]
    Amass,
    #[serde(rename = "adapt")]
    Adapt,
    #[serde(rename = "monstrosity")]
    Monstrosity,
    #[serde(rename = "bolster")]
    Bolster,
    #[serde(rename = "support")]
    Support,
    #[serde(rename = "explore")]
    Explore,
    #[serde(rename = "connive")]
    Connive,
    #[serde(rename = "shuffle-pile")]
    ShufflePile,
    #[serde(rename = "separate-piles")]
    SeparatePiles,
    #[serde(rename = "choose-pile")]
    ChoosePile,
    #[serde(rename = "exile-until")]
    ExileUntil,
    #[serde(rename = "return-to-hand")]
    ReturnToHand,
    #[serde(rename = "pump")]
    Pump,
    #[serde(rename = "multiply-pt")]
    MultiplyPt,
    #[serde(rename = "switch-pt")]
    SwitchPt,
    #[serde(rename = "set-pt")]
    SetPt,
    #[serde(rename = "lose-abilities")]
    LoseAbilities,
    #[serde(rename = "cant-have-abilities")]
    CantHaveAbilities,
    #[serde(rename = "gain-abilities")]
    GainAbilities,
    #[serde(rename = "grant-cast-keyword")]
    GrantCastKeyword,
    #[serde(rename = "player-gain-abilities")]
    PlayerGainAbilities,
    #[serde(rename = "gain-life")]
    GainLife,
    #[serde(rename = "lose-life")]
    LoseLife,
    #[serde(rename = "lose-unspent-mana")]
    LoseUnspentMana,
    #[serde(rename = "set-life-total")]
    SetLifeTotal,
    #[serde(rename = "double-life-total")]
    DoubleLifeTotal,
    #[serde(rename = "double-mana-pool")]
    DoubleManaPool,
    #[serde(rename = "win-game")]
    WinGame,
    #[serde(rename = "lose-game")]
    LoseGame,
    #[serde(rename = "remove-from-combat")]
    RemoveFromCombat,
    #[serde(rename = "fateseal")]
    Fateseal,
    #[serde(rename = "put-sticker")]
    PutSticker,
    #[serde(rename = "double-counters")]
    DoubleCounters,
    #[serde(rename = "put-counters-of")]
    PutCountersOf,
    #[serde(rename = "move-counters")]
    MoveCounters,
    #[serde(rename = "distribute-counters")]
    DistributeCounters,
    #[serde(rename = "add-mana")]
    AddMana,
    #[serde(rename = "search")]
    Search,
    #[serde(rename = "shuffle")]
    Shuffle,
    #[serde(rename = "shuffle-into-library")]
    ShuffleIntoLibrary,
    #[serde(rename = "gain-control")]
    GainControl,
    #[serde(rename = "exchange-control")]
    ExchangeControl,
    #[serde(rename = "exchange-life-totals")]
    ExchangeLifeTotals,
    #[serde(rename = "exchange-values")]
    ExchangeValues,
    #[serde(rename = "exchange-zones")]
    ExchangeZones,
    #[serde(rename = "scan-library")]
    ScanLibrary,
    #[serde(rename = "look-at")]
    LookAt,
    #[serde(rename = "look-top-may-reveal-for-mana")]
    LookTopMayRevealForMana,
    #[serde(rename = "fight")]
    Fight,
    #[serde(rename = "fight-each-other")]
    FightEachOther,
    #[serde(rename = "modal")]
    Modal,
    #[serde(rename = "copy-stack-object")]
    CopyStackObject,
    #[serde(rename = "copy-card")]
    CopyCard,
    #[serde(rename = "choose-new-targets")]
    ChooseNewTargets,
    #[serde(rename = "change-targets")]
    ChangeTargets,
    #[serde(rename = "change-text")]
    ChangeText,
    #[serde(rename = "regenerate")]
    Regenerate,
    #[serde(rename = "end-effect-action")]
    EndEffectAction,
    #[serde(rename = "control-player")]
    ControlPlayer,
    #[serde(rename = "modify-spells-cast")]
    ModifySpellsCast,
    #[serde(rename = "become")]
    Become,
    #[serde(rename = "modify-characteristics")]
    ModifyCharacteristics,
    #[serde(rename = "become-blocked")]
    BecomeBlocked,
    #[serde(rename = "choose-option")]
    ChooseOption,
}
impl StepEntryEventAstEffect {
    /// The archived spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            StepEntryEventAstEffect::SkipTime => "skip-time",
            StepEntryEventAstEffect::CostModification => "cost-modification",
            StepEntryEventAstEffect::PayCost => "pay-cost",
            StepEntryEventAstEffect::PreventDamage => "prevent-damage",
            StepEntryEventAstEffect::RedirectDamage => "redirect-damage",
            StepEntryEventAstEffect::Prohibit => "prohibit",
            StepEntryEventAstEffect::CastLimit => "cast-limit",
            StepEntryEventAstEffect::PlayerRule => "player-rule",
            StepEntryEventAstEffect::LegendRuleExemption => "legend-rule-exemption",
            StepEntryEventAstEffect::AdditionalLandPlays => "additional-land-plays",
            StepEntryEventAstEffect::LoyaltyActivationLimit => "loyalty-activation-limit",
            StepEntryEventAstEffect::TargetingAsThough => "targeting-as-though",
            StepEntryEventAstEffect::UntapStepSuppression => "untap-step-suppression",
            StepEntryEventAstEffect::Cant => "cant",
            StepEntryEventAstEffect::CombatRule => "combat-rule",
            StepEntryEventAstEffect::PlayerCombatRule => "player-combat-rule",
            StepEntryEventAstEffect::Reveal => "reveal",
            StepEntryEventAstEffect::Untap => "untap",
            StepEntryEventAstEffect::PhaseIn => "phase-in",
            StepEntryEventAstEffect::PhaseOut => "phase-out",
            StepEntryEventAstEffect::Transform => "transform",
            StepEntryEventAstEffect::Choice => "choice",
            StepEntryEventAstEffect::CollectEvidence => "collect-evidence",
            StepEntryEventAstEffect::Sacrifice => "sacrifice",
            StepEntryEventAstEffect::Discard => "discard",
            StepEntryEventAstEffect::Exile => "exile",
            StepEntryEventAstEffect::Unattach => "unattach",
            StepEntryEventAstEffect::Mill => "mill",
            StepEntryEventAstEffect::RemoveCounters => "remove-counters",
            StepEntryEventAstEffect::PutCounters => "put-counters",
            StepEntryEventAstEffect::MoveZone => "move-zone",
            StepEntryEventAstEffect::Forage => "forage",
            StepEntryEventAstEffect::Behold => "behold",
            StepEntryEventAstEffect::Blight => "blight",
            StepEntryEventAstEffect::GetCounters => "get-counters",
            StepEntryEventAstEffect::CreateToken => "create-token",
            StepEntryEventAstEffect::Draw => "draw",
            StepEntryEventAstEffect::Scry => "scry",
            StepEntryEventAstEffect::Surveil => "surveil",
            StepEntryEventAstEffect::Damage => "damage",
            StepEntryEventAstEffect::Destroy => "destroy",
            StepEntryEventAstEffect::Tap => "tap",
            StepEntryEventAstEffect::Counter => "counter",
            StepEntryEventAstEffect::RollDice => "roll-dice",
            StepEntryEventAstEffect::RingTempts => "ring-tempts",
            StepEntryEventAstEffect::AddTurns => "add-turns",
            StepEntryEventAstEffect::AddSteps => "add-steps",
            StepEntryEventAstEffect::AddPhases => "add-phases",
            StepEntryEventAstEffect::EndTurn => "end-turn",
            StepEntryEventAstEffect::EndCombat => "end-combat",
            StepEntryEventAstEffect::ForEach => "for-each",
            StepEntryEventAstEffect::RollAgain => "roll-again",
            StepEntryEventAstEffect::FlipCoin => "flip-coin",
            StepEntryEventAstEffect::ChooseRandom => "choose-random",
            StepEntryEventAstEffect::LoseCounters => "lose-counters",
            StepEntryEventAstEffect::GetEmblem => "get-emblem",
            StepEntryEventAstEffect::DeclareTarget => "declare-target",
            StepEntryEventAstEffect::ChooseObject => "choose-object",
            StepEntryEventAstEffect::ChooseFriendOrFoe => "choose-friend-or-foe",
            StepEntryEventAstEffect::ChooseValue => "choose-value",
            StepEntryEventAstEffect::Convert => "convert",
            StepEntryEventAstEffect::Flip => "flip",
            StepEntryEventAstEffect::Manifest => "manifest",
            StepEntryEventAstEffect::Cloak => "cloak",
            StepEntryEventAstEffect::ManifestDread => "manifest-dread",
            StepEntryEventAstEffect::TurnFace => "turn-face",
            StepEntryEventAstEffect::Detain => "detain",
            StepEntryEventAstEffect::Suspect => "suspect",
            StepEntryEventAstEffect::Unsuspect => "unsuspect",
            StepEntryEventAstEffect::Prepare => "prepare",
            StepEntryEventAstEffect::Unprepare => "unprepare",
            StepEntryEventAstEffect::BecomeStatus => "become-status",
            StepEntryEventAstEffect::SetDayNight => "set-day-night",
            StepEntryEventAstEffect::Attach => "attach",
            StepEntryEventAstEffect::CreateDelayedTrigger => "create-delayed-trigger",
            StepEntryEventAstEffect::CreateReflexiveTrigger => "create-reflexive-trigger",
            StepEntryEventAstEffect::CreateReplacement => "create-replacement",
            StepEntryEventAstEffect::SelfReplacement => "self-replacement",
            StepEntryEventAstEffect::OptionalGroup => "optional-group",
            StepEntryEventAstEffect::RepeatProcess => "repeat-process",
            StepEntryEventAstEffect::VillainousChoice => "villainous-choice",
            StepEntryEventAstEffect::Simultaneous => "simultaneous",
            StepEntryEventAstEffect::PlayCard => "play-card",
            StepEntryEventAstEffect::GrantPlayPermission => "grant-play-permission",
            StepEntryEventAstEffect::GrantLookPermission => "grant-look-permission",
            StepEntryEventAstEffect::KeywordAction => "keyword-action",
            StepEntryEventAstEffect::BecomeMonarch => "become-monarch",
            StepEntryEventAstEffect::TakeInitiative => "take-initiative",
            StepEntryEventAstEffect::Learn => "learn",
            StepEntryEventAstEffect::OpenAttraction => "open-attraction",
            StepEntryEventAstEffect::Planeswalk => "planeswalk",
            StepEntryEventAstEffect::TimeTravel => "time-travel",
            StepEntryEventAstEffect::AssembleContraption => "assemble-contraption",
            StepEntryEventAstEffect::ChaosEnsues => "chaos-ensues",
            StepEntryEventAstEffect::Venture => "venture",
            StepEntryEventAstEffect::Incubate => "incubate",
            StepEntryEventAstEffect::Earthbend => "earthbend",
            StepEntryEventAstEffect::Airbend => "airbend",
            StepEntryEventAstEffect::Goad => "goad",
            StepEntryEventAstEffect::UnlockDoor => "unlock-door",
            StepEntryEventAstEffect::LockOrUnlockDoor => "lock-or-unlock-door",
            StepEntryEventAstEffect::Endure => "endure",
            StepEntryEventAstEffect::EmpowerJace => "empower-jace",
            StepEntryEventAstEffect::Clash => "clash",
            StepEntryEventAstEffect::Vote => "vote",
            StepEntryEventAstEffect::SecretChoiceDamage => "secret-choice-damage",
            StepEntryEventAstEffect::CreateRole => "create-role",
            StepEntryEventAstEffect::Discover => "discover",
            StepEntryEventAstEffect::Amass => "amass",
            StepEntryEventAstEffect::Adapt => "adapt",
            StepEntryEventAstEffect::Monstrosity => "monstrosity",
            StepEntryEventAstEffect::Bolster => "bolster",
            StepEntryEventAstEffect::Support => "support",
            StepEntryEventAstEffect::Explore => "explore",
            StepEntryEventAstEffect::Connive => "connive",
            StepEntryEventAstEffect::ShufflePile => "shuffle-pile",
            StepEntryEventAstEffect::SeparatePiles => "separate-piles",
            StepEntryEventAstEffect::ChoosePile => "choose-pile",
            StepEntryEventAstEffect::ExileUntil => "exile-until",
            StepEntryEventAstEffect::ReturnToHand => "return-to-hand",
            StepEntryEventAstEffect::Pump => "pump",
            StepEntryEventAstEffect::MultiplyPt => "multiply-pt",
            StepEntryEventAstEffect::SwitchPt => "switch-pt",
            StepEntryEventAstEffect::SetPt => "set-pt",
            StepEntryEventAstEffect::LoseAbilities => "lose-abilities",
            StepEntryEventAstEffect::CantHaveAbilities => "cant-have-abilities",
            StepEntryEventAstEffect::GainAbilities => "gain-abilities",
            StepEntryEventAstEffect::GrantCastKeyword => "grant-cast-keyword",
            StepEntryEventAstEffect::PlayerGainAbilities => "player-gain-abilities",
            StepEntryEventAstEffect::GainLife => "gain-life",
            StepEntryEventAstEffect::LoseLife => "lose-life",
            StepEntryEventAstEffect::LoseUnspentMana => "lose-unspent-mana",
            StepEntryEventAstEffect::SetLifeTotal => "set-life-total",
            StepEntryEventAstEffect::DoubleLifeTotal => "double-life-total",
            StepEntryEventAstEffect::DoubleManaPool => "double-mana-pool",
            StepEntryEventAstEffect::WinGame => "win-game",
            StepEntryEventAstEffect::LoseGame => "lose-game",
            StepEntryEventAstEffect::RemoveFromCombat => "remove-from-combat",
            StepEntryEventAstEffect::Fateseal => "fateseal",
            StepEntryEventAstEffect::PutSticker => "put-sticker",
            StepEntryEventAstEffect::DoubleCounters => "double-counters",
            StepEntryEventAstEffect::PutCountersOf => "put-counters-of",
            StepEntryEventAstEffect::MoveCounters => "move-counters",
            StepEntryEventAstEffect::DistributeCounters => "distribute-counters",
            StepEntryEventAstEffect::AddMana => "add-mana",
            StepEntryEventAstEffect::Search => "search",
            StepEntryEventAstEffect::Shuffle => "shuffle",
            StepEntryEventAstEffect::ShuffleIntoLibrary => "shuffle-into-library",
            StepEntryEventAstEffect::GainControl => "gain-control",
            StepEntryEventAstEffect::ExchangeControl => "exchange-control",
            StepEntryEventAstEffect::ExchangeLifeTotals => "exchange-life-totals",
            StepEntryEventAstEffect::ExchangeValues => "exchange-values",
            StepEntryEventAstEffect::ExchangeZones => "exchange-zones",
            StepEntryEventAstEffect::ScanLibrary => "scan-library",
            StepEntryEventAstEffect::LookAt => "look-at",
            StepEntryEventAstEffect::LookTopMayRevealForMana => "look-top-may-reveal-for-mana",
            StepEntryEventAstEffect::Fight => "fight",
            StepEntryEventAstEffect::FightEachOther => "fight-each-other",
            StepEntryEventAstEffect::Modal => "modal",
            StepEntryEventAstEffect::CopyStackObject => "copy-stack-object",
            StepEntryEventAstEffect::CopyCard => "copy-card",
            StepEntryEventAstEffect::ChooseNewTargets => "choose-new-targets",
            StepEntryEventAstEffect::ChangeTargets => "change-targets",
            StepEntryEventAstEffect::ChangeText => "change-text",
            StepEntryEventAstEffect::Regenerate => "regenerate",
            StepEntryEventAstEffect::EndEffectAction => "end-effect-action",
            StepEntryEventAstEffect::ControlPlayer => "control-player",
            StepEntryEventAstEffect::ModifySpellsCast => "modify-spells-cast",
            StepEntryEventAstEffect::Become => "become",
            StepEntryEventAstEffect::ModifyCharacteristics => "modify-characteristics",
            StepEntryEventAstEffect::BecomeBlocked => "become-blocked",
            StepEntryEventAstEffect::ChooseOption => "choose-option",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub enum InstructionStep {
    #[serde(rename = "skip-time")]
    SkipTime,
    #[serde(rename = "cost-modification")]
    CostModification,
    #[serde(rename = "pay-cost")]
    PayCost,
    #[serde(rename = "prevent-damage")]
    PreventDamage,
    #[serde(rename = "redirect-damage")]
    RedirectDamage,
    #[serde(rename = "prohibit")]
    Prohibit,
    #[serde(rename = "cast-limit")]
    CastLimit,
    #[serde(rename = "player-rule")]
    PlayerRule,
    #[serde(rename = "legend-rule-exemption")]
    LegendRuleExemption,
    #[serde(rename = "additional-land-plays")]
    AdditionalLandPlays,
    #[serde(rename = "loyalty-activation-limit")]
    LoyaltyActivationLimit,
    #[serde(rename = "targeting-as-though")]
    TargetingAsThough,
    #[serde(rename = "untap-step-suppression")]
    UntapStepSuppression,
    #[serde(rename = "cant")]
    Cant,
    #[serde(rename = "combat-rule")]
    CombatRule,
    #[serde(rename = "player-combat-rule")]
    PlayerCombatRule,
    #[serde(rename = "reveal")]
    Reveal,
    #[serde(rename = "untap")]
    Untap,
    #[serde(rename = "phase-in")]
    PhaseIn,
    #[serde(rename = "phase-out")]
    PhaseOut,
    #[serde(rename = "transform")]
    Transform,
    #[serde(rename = "choice")]
    Choice,
    #[serde(rename = "collect-evidence")]
    CollectEvidence,
    #[serde(rename = "sacrifice")]
    Sacrifice,
    #[serde(rename = "discard")]
    Discard,
    #[serde(rename = "exile")]
    Exile,
    #[serde(rename = "unattach")]
    Unattach,
    #[serde(rename = "mill")]
    Mill,
    #[serde(rename = "remove-counters")]
    RemoveCounters,
    #[serde(rename = "put-counters")]
    PutCounters,
    #[serde(rename = "move-zone")]
    MoveZone,
    #[serde(rename = "forage")]
    Forage,
    #[serde(rename = "behold")]
    Behold,
    #[serde(rename = "blight")]
    Blight,
    #[serde(rename = "get-counters")]
    GetCounters,
    #[serde(rename = "create-token")]
    CreateToken,
    #[serde(rename = "draw")]
    Draw,
    #[serde(rename = "scry")]
    Scry,
    #[serde(rename = "surveil")]
    Surveil,
    #[serde(rename = "damage")]
    Damage,
    #[serde(rename = "destroy")]
    Destroy,
    #[serde(rename = "tap")]
    Tap,
    #[serde(rename = "counter")]
    Counter,
    #[serde(rename = "roll-dice")]
    RollDice,
    #[serde(rename = "ring-tempts")]
    RingTempts,
    #[serde(rename = "add-turns")]
    AddTurns,
    #[serde(rename = "add-steps")]
    AddSteps,
    #[serde(rename = "add-phases")]
    AddPhases,
    #[serde(rename = "end-turn")]
    EndTurn,
    #[serde(rename = "end-combat")]
    EndCombat,
    #[serde(rename = "roll-again")]
    RollAgain,
    #[serde(rename = "flip-coin")]
    FlipCoin,
    #[serde(rename = "choose-random")]
    ChooseRandom,
    #[serde(rename = "lose-counters")]
    LoseCounters,
    #[serde(rename = "get-emblem")]
    GetEmblem,
    #[serde(rename = "declare-target")]
    DeclareTarget,
    #[serde(rename = "choose-object")]
    ChooseObject,
    #[serde(rename = "choose-friend-or-foe")]
    ChooseFriendOrFoe,
    #[serde(rename = "choose-value")]
    ChooseValue,
    #[serde(rename = "convert")]
    Convert,
    #[serde(rename = "flip")]
    Flip,
    #[serde(rename = "manifest")]
    Manifest,
    #[serde(rename = "cloak")]
    Cloak,
    #[serde(rename = "manifest-dread")]
    ManifestDread,
    #[serde(rename = "turn-face")]
    TurnFace,
    #[serde(rename = "detain")]
    Detain,
    #[serde(rename = "suspect")]
    Suspect,
    #[serde(rename = "unsuspect")]
    Unsuspect,
    #[serde(rename = "prepare")]
    Prepare,
    #[serde(rename = "unprepare")]
    Unprepare,
    #[serde(rename = "become-status")]
    BecomeStatus,
    #[serde(rename = "set-day-night")]
    SetDayNight,
    #[serde(rename = "attach")]
    Attach,
    #[serde(rename = "repeat-process")]
    RepeatProcess,
    #[serde(rename = "villainous-choice")]
    VillainousChoice,
    #[serde(rename = "play-card")]
    PlayCard,
    #[serde(rename = "grant-play-permission")]
    GrantPlayPermission,
    #[serde(rename = "grant-look-permission")]
    GrantLookPermission,
    #[serde(rename = "keyword-action")]
    KeywordAction,
    #[serde(rename = "become-monarch")]
    BecomeMonarch,
    #[serde(rename = "take-initiative")]
    TakeInitiative,
    #[serde(rename = "learn")]
    Learn,
    #[serde(rename = "open-attraction")]
    OpenAttraction,
    #[serde(rename = "planeswalk")]
    Planeswalk,
    #[serde(rename = "time-travel")]
    TimeTravel,
    #[serde(rename = "assemble-contraption")]
    AssembleContraption,
    #[serde(rename = "chaos-ensues")]
    ChaosEnsues,
    #[serde(rename = "venture")]
    Venture,
    #[serde(rename = "incubate")]
    Incubate,
    #[serde(rename = "earthbend")]
    Earthbend,
    #[serde(rename = "airbend")]
    Airbend,
    #[serde(rename = "goad")]
    Goad,
    #[serde(rename = "unlock-door")]
    UnlockDoor,
    #[serde(rename = "lock-or-unlock-door")]
    LockOrUnlockDoor,
    #[serde(rename = "endure")]
    Endure,
    #[serde(rename = "empower-jace")]
    EmpowerJace,
    #[serde(rename = "clash")]
    Clash,
    #[serde(rename = "vote")]
    Vote,
    #[serde(rename = "secret-choice-damage")]
    SecretChoiceDamage,
    #[serde(rename = "create-role")]
    CreateRole,
    #[serde(rename = "discover")]
    Discover,
    #[serde(rename = "amass")]
    Amass,
    #[serde(rename = "adapt")]
    Adapt,
    #[serde(rename = "monstrosity")]
    Monstrosity,
    #[serde(rename = "bolster")]
    Bolster,
    #[serde(rename = "support")]
    Support,
    #[serde(rename = "explore")]
    Explore,
    #[serde(rename = "connive")]
    Connive,
    #[serde(rename = "shuffle-pile")]
    ShufflePile,
    #[serde(rename = "separate-piles")]
    SeparatePiles,
    #[serde(rename = "choose-pile")]
    ChoosePile,
    #[serde(rename = "exile-until")]
    ExileUntil,
    #[serde(rename = "return-to-hand")]
    ReturnToHand,
    #[serde(rename = "pump")]
    Pump,
    #[serde(rename = "multiply-pt")]
    MultiplyPt,
    #[serde(rename = "switch-pt")]
    SwitchPt,
    #[serde(rename = "set-pt")]
    SetPt,
    #[serde(rename = "lose-abilities")]
    LoseAbilities,
    #[serde(rename = "cant-have-abilities")]
    CantHaveAbilities,
    #[serde(rename = "gain-abilities")]
    GainAbilities,
    #[serde(rename = "grant-cast-keyword")]
    GrantCastKeyword,
    #[serde(rename = "player-gain-abilities")]
    PlayerGainAbilities,
    #[serde(rename = "gain-life")]
    GainLife,
    #[serde(rename = "lose-life")]
    LoseLife,
    #[serde(rename = "lose-unspent-mana")]
    LoseUnspentMana,
    #[serde(rename = "set-life-total")]
    SetLifeTotal,
    #[serde(rename = "double-life-total")]
    DoubleLifeTotal,
    #[serde(rename = "double-mana-pool")]
    DoubleManaPool,
    #[serde(rename = "win-game")]
    WinGame,
    #[serde(rename = "lose-game")]
    LoseGame,
    #[serde(rename = "remove-from-combat")]
    RemoveFromCombat,
    #[serde(rename = "fateseal")]
    Fateseal,
    #[serde(rename = "put-sticker")]
    PutSticker,
    #[serde(rename = "double-counters")]
    DoubleCounters,
    #[serde(rename = "put-counters-of")]
    PutCountersOf,
    #[serde(rename = "move-counters")]
    MoveCounters,
    #[serde(rename = "distribute-counters")]
    DistributeCounters,
    #[serde(rename = "add-mana")]
    AddMana,
    #[serde(rename = "search")]
    Search,
    #[serde(rename = "shuffle")]
    Shuffle,
    #[serde(rename = "shuffle-into-library")]
    ShuffleIntoLibrary,
    #[serde(rename = "gain-control")]
    GainControl,
    #[serde(rename = "exchange-control")]
    ExchangeControl,
    #[serde(rename = "exchange-life-totals")]
    ExchangeLifeTotals,
    #[serde(rename = "exchange-values")]
    ExchangeValues,
    #[serde(rename = "exchange-zones")]
    ExchangeZones,
    #[serde(rename = "scan-library")]
    ScanLibrary,
    #[serde(rename = "look-at")]
    LookAt,
    #[serde(rename = "look-top-may-reveal-for-mana")]
    LookTopMayRevealForMana,
    #[serde(rename = "fight")]
    Fight,
    #[serde(rename = "fight-each-other")]
    FightEachOther,
    #[serde(rename = "copy-stack-object")]
    CopyStackObject,
    #[serde(rename = "copy-card")]
    CopyCard,
    #[serde(rename = "choose-new-targets")]
    ChooseNewTargets,
    #[serde(rename = "change-targets")]
    ChangeTargets,
    #[serde(rename = "change-text")]
    ChangeText,
    #[serde(rename = "regenerate")]
    Regenerate,
    #[serde(rename = "end-effect-action")]
    EndEffectAction,
    #[serde(rename = "control-player")]
    ControlPlayer,
    #[serde(rename = "modify-spells-cast")]
    ModifySpellsCast,
    #[serde(rename = "become")]
    Become,
    #[serde(rename = "become-blocked")]
    BecomeBlocked,
    #[serde(rename = "choose-option")]
    ChooseOption,
}
impl InstructionStep {
    /// The archived spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            InstructionStep::SkipTime => "skip-time",
            InstructionStep::CostModification => "cost-modification",
            InstructionStep::PayCost => "pay-cost",
            InstructionStep::PreventDamage => "prevent-damage",
            InstructionStep::RedirectDamage => "redirect-damage",
            InstructionStep::Prohibit => "prohibit",
            InstructionStep::CastLimit => "cast-limit",
            InstructionStep::PlayerRule => "player-rule",
            InstructionStep::LegendRuleExemption => "legend-rule-exemption",
            InstructionStep::AdditionalLandPlays => "additional-land-plays",
            InstructionStep::LoyaltyActivationLimit => "loyalty-activation-limit",
            InstructionStep::TargetingAsThough => "targeting-as-though",
            InstructionStep::UntapStepSuppression => "untap-step-suppression",
            InstructionStep::Cant => "cant",
            InstructionStep::CombatRule => "combat-rule",
            InstructionStep::PlayerCombatRule => "player-combat-rule",
            InstructionStep::Reveal => "reveal",
            InstructionStep::Untap => "untap",
            InstructionStep::PhaseIn => "phase-in",
            InstructionStep::PhaseOut => "phase-out",
            InstructionStep::Transform => "transform",
            InstructionStep::Choice => "choice",
            InstructionStep::CollectEvidence => "collect-evidence",
            InstructionStep::Sacrifice => "sacrifice",
            InstructionStep::Discard => "discard",
            InstructionStep::Exile => "exile",
            InstructionStep::Unattach => "unattach",
            InstructionStep::Mill => "mill",
            InstructionStep::RemoveCounters => "remove-counters",
            InstructionStep::PutCounters => "put-counters",
            InstructionStep::MoveZone => "move-zone",
            InstructionStep::Forage => "forage",
            InstructionStep::Behold => "behold",
            InstructionStep::Blight => "blight",
            InstructionStep::GetCounters => "get-counters",
            InstructionStep::CreateToken => "create-token",
            InstructionStep::Draw => "draw",
            InstructionStep::Scry => "scry",
            InstructionStep::Surveil => "surveil",
            InstructionStep::Damage => "damage",
            InstructionStep::Destroy => "destroy",
            InstructionStep::Tap => "tap",
            InstructionStep::Counter => "counter",
            InstructionStep::RollDice => "roll-dice",
            InstructionStep::RingTempts => "ring-tempts",
            InstructionStep::AddTurns => "add-turns",
            InstructionStep::AddSteps => "add-steps",
            InstructionStep::AddPhases => "add-phases",
            InstructionStep::EndTurn => "end-turn",
            InstructionStep::EndCombat => "end-combat",
            InstructionStep::RollAgain => "roll-again",
            InstructionStep::FlipCoin => "flip-coin",
            InstructionStep::ChooseRandom => "choose-random",
            InstructionStep::LoseCounters => "lose-counters",
            InstructionStep::GetEmblem => "get-emblem",
            InstructionStep::DeclareTarget => "declare-target",
            InstructionStep::ChooseObject => "choose-object",
            InstructionStep::ChooseFriendOrFoe => "choose-friend-or-foe",
            InstructionStep::ChooseValue => "choose-value",
            InstructionStep::Convert => "convert",
            InstructionStep::Flip => "flip",
            InstructionStep::Manifest => "manifest",
            InstructionStep::Cloak => "cloak",
            InstructionStep::ManifestDread => "manifest-dread",
            InstructionStep::TurnFace => "turn-face",
            InstructionStep::Detain => "detain",
            InstructionStep::Suspect => "suspect",
            InstructionStep::Unsuspect => "unsuspect",
            InstructionStep::Prepare => "prepare",
            InstructionStep::Unprepare => "unprepare",
            InstructionStep::BecomeStatus => "become-status",
            InstructionStep::SetDayNight => "set-day-night",
            InstructionStep::Attach => "attach",
            InstructionStep::RepeatProcess => "repeat-process",
            InstructionStep::VillainousChoice => "villainous-choice",
            InstructionStep::PlayCard => "play-card",
            InstructionStep::GrantPlayPermission => "grant-play-permission",
            InstructionStep::GrantLookPermission => "grant-look-permission",
            InstructionStep::KeywordAction => "keyword-action",
            InstructionStep::BecomeMonarch => "become-monarch",
            InstructionStep::TakeInitiative => "take-initiative",
            InstructionStep::Learn => "learn",
            InstructionStep::OpenAttraction => "open-attraction",
            InstructionStep::Planeswalk => "planeswalk",
            InstructionStep::TimeTravel => "time-travel",
            InstructionStep::AssembleContraption => "assemble-contraption",
            InstructionStep::ChaosEnsues => "chaos-ensues",
            InstructionStep::Venture => "venture",
            InstructionStep::Incubate => "incubate",
            InstructionStep::Earthbend => "earthbend",
            InstructionStep::Airbend => "airbend",
            InstructionStep::Goad => "goad",
            InstructionStep::UnlockDoor => "unlock-door",
            InstructionStep::LockOrUnlockDoor => "lock-or-unlock-door",
            InstructionStep::Endure => "endure",
            InstructionStep::EmpowerJace => "empower-jace",
            InstructionStep::Clash => "clash",
            InstructionStep::Vote => "vote",
            InstructionStep::SecretChoiceDamage => "secret-choice-damage",
            InstructionStep::CreateRole => "create-role",
            InstructionStep::Discover => "discover",
            InstructionStep::Amass => "amass",
            InstructionStep::Adapt => "adapt",
            InstructionStep::Monstrosity => "monstrosity",
            InstructionStep::Bolster => "bolster",
            InstructionStep::Support => "support",
            InstructionStep::Explore => "explore",
            InstructionStep::Connive => "connive",
            InstructionStep::ShufflePile => "shuffle-pile",
            InstructionStep::SeparatePiles => "separate-piles",
            InstructionStep::ChoosePile => "choose-pile",
            InstructionStep::ExileUntil => "exile-until",
            InstructionStep::ReturnToHand => "return-to-hand",
            InstructionStep::Pump => "pump",
            InstructionStep::MultiplyPt => "multiply-pt",
            InstructionStep::SwitchPt => "switch-pt",
            InstructionStep::SetPt => "set-pt",
            InstructionStep::LoseAbilities => "lose-abilities",
            InstructionStep::CantHaveAbilities => "cant-have-abilities",
            InstructionStep::GainAbilities => "gain-abilities",
            InstructionStep::GrantCastKeyword => "grant-cast-keyword",
            InstructionStep::PlayerGainAbilities => "player-gain-abilities",
            InstructionStep::GainLife => "gain-life",
            InstructionStep::LoseLife => "lose-life",
            InstructionStep::LoseUnspentMana => "lose-unspent-mana",
            InstructionStep::SetLifeTotal => "set-life-total",
            InstructionStep::DoubleLifeTotal => "double-life-total",
            InstructionStep::DoubleManaPool => "double-mana-pool",
            InstructionStep::WinGame => "win-game",
            InstructionStep::LoseGame => "lose-game",
            InstructionStep::RemoveFromCombat => "remove-from-combat",
            InstructionStep::Fateseal => "fateseal",
            InstructionStep::PutSticker => "put-sticker",
            InstructionStep::DoubleCounters => "double-counters",
            InstructionStep::PutCountersOf => "put-counters-of",
            InstructionStep::MoveCounters => "move-counters",
            InstructionStep::DistributeCounters => "distribute-counters",
            InstructionStep::AddMana => "add-mana",
            InstructionStep::Search => "search",
            InstructionStep::Shuffle => "shuffle",
            InstructionStep::ShuffleIntoLibrary => "shuffle-into-library",
            InstructionStep::GainControl => "gain-control",
            InstructionStep::ExchangeControl => "exchange-control",
            InstructionStep::ExchangeLifeTotals => "exchange-life-totals",
            InstructionStep::ExchangeValues => "exchange-values",
            InstructionStep::ExchangeZones => "exchange-zones",
            InstructionStep::ScanLibrary => "scan-library",
            InstructionStep::LookAt => "look-at",
            InstructionStep::LookTopMayRevealForMana => "look-top-may-reveal-for-mana",
            InstructionStep::Fight => "fight",
            InstructionStep::FightEachOther => "fight-each-other",
            InstructionStep::CopyStackObject => "copy-stack-object",
            InstructionStep::CopyCard => "copy-card",
            InstructionStep::ChooseNewTargets => "choose-new-targets",
            InstructionStep::ChangeTargets => "change-targets",
            InstructionStep::ChangeText => "change-text",
            InstructionStep::Regenerate => "regenerate",
            InstructionStep::EndEffectAction => "end-effect-action",
            InstructionStep::ControlPlayer => "control-player",
            InstructionStep::ModifySpellsCast => "modify-spells-cast",
            InstructionStep::Become => "become",
            InstructionStep::BecomeBlocked => "become-blocked",
            InstructionStep::ChooseOption => "choose-option",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StepEntryEvent {
    pub path: String,
    #[serde(rename = "astEffect")]
    pub ast_effect: StepEntryEventAstEffect,
    pub event: InstructionStep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub enum StructuralScope {
    #[serde(rename = "replacement")]
    Replacement,
    #[serde(rename = "member-steps")]
    MemberSteps,
    #[serde(rename = "nested-ability")]
    NestedAbility,
    #[serde(rename = "iteration")]
    Iteration,
    #[serde(rename = "continuous-effect")]
    ContinuousEffect,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StepEntryScope {
    pub path: String,
    #[serde(rename = "astEffect")]
    pub ast_effect: StepEntryEventAstEffect,
    pub scope: StructuralScope,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepEntry {
    Event(Box<StepEntryEvent>),
    Scope(Box<StepEntryScope>),
}
impl Serialize for StepEntry {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            StepEntry::Event(member) => member.serialize(serializer),
            StepEntry::Scope(member) => member.serialize(serializer),
        }
    }
}
impl<'de> Deserialize<'de> for StepEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[allow(unused_mut)]
        match Value::deserialize(deserializer)? {
            Value::Object(mut object) => {
                if object.contains_key("event") {
                    strict(Value::Object(object))
                        .map(StepEntry::Event)
                        .map_err(|e| format!("StepEntry::Event: {e}"))
                } else {
                    if object.contains_key("scope") {
                        strict(Value::Object(object))
                            .map(StepEntry::Scope)
                            .map_err(|e| format!("StepEntry::Scope: {e}"))
                    } else {
                        Err("StepEntry: expected an event or a scope".to_owned())
                    }
                }
            }
            other => Err(format!("StepEntry: unexpected {other}")),
        }
        .map_err(D::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub enum LitBullet {
    #[serde(rename = "bullet")]
    Bullet,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpanSegmentTrivia {
    pub start: i64,
    pub end: i64,
    pub trivia: LitBullet,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpanSegmentFields {
    pub start: i64,
    pub end: i64,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpanSegment {
    Trivia(Box<SpanSegmentTrivia>),
    Fields(Box<SpanSegmentFields>),
}
impl Serialize for SpanSegment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            SpanSegment::Trivia(member) => member.serialize(serializer),
            SpanSegment::Fields(member) => member.serialize(serializer),
        }
    }
}
impl<'de> Deserialize<'de> for SpanSegment {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[allow(unused_mut)]
        match Value::deserialize(deserializer)? {
            Value::Object(mut object) => {
                if object.contains_key("fields") {
                    strict(Value::Object(object))
                        .map(SpanSegment::Fields)
                        .map_err(|e| format!("SpanSegment::Fields: {e}"))
                } else {
                    strict(Value::Object(object))
                        .map(SpanSegment::Trivia)
                        .map_err(|e| format!("SpanSegment::Trivia: {e}"))
                }
            }
            other => Err(format!("SpanSegment: unexpected {other}")),
        }
        .map_err(D::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpanCertificate {
    pub bytes: i64,
    pub segments: Vec<SpanSegment>,
}

/// The block's span certificate (the only spans shape the account proves).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlockResolutionSpans {
    pub certificate: Box<SpanCertificate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlockResolution {
    pub refs: Vec<RefEntry>,
    pub steps: Vec<StepEntry>,
    pub spans: Box<BlockResolutionSpans>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FaceResolution {
    #[serde(rename = "sourceFaceIndex")]
    pub source_face_index: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocks: Option<Vec<BlockResolution>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CardResolution {
    #[serde(rename = "artifactKind")]
    pub artifact_kind: LitOracleResolution,
    #[serde(rename = "schemaVersion")]
    pub schema_version: Int<1>,
    pub faces: Vec<FaceResolution>,
}
