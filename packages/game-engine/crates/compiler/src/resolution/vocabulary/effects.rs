//! Archived AST effect tag vocabulary for step entries.

use serde::{Deserialize, Serialize};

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
