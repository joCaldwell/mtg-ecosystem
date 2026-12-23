//! Instruction step vocabulary, structural scopes, and step entries.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use super::effects::StepEntryEventAstEffect;
use super::strict;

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
