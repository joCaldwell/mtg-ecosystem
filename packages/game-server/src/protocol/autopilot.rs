//! Seat autopilot stops, yields, verdicts, and pass-history wire DTOs.
use super::{Counter, PROTOCOL_VERSION, PlannedMana, ReservePick};
use mtg_core::DecisionToken;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The answers a seat asks the host to give for it (autopilot.rs): its
/// priority stops, replacing any earlier ones (absent: kept), auto-pay of
/// the payment decision `pay` names, and `answer`: answer that open decision
/// by the host's verdict now, mana floating or not, or by a yield chosen at
/// it (a stale token answers nothing). An empty request reads the status.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutopilotRequest {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stops: Option<PassStops>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pay: Option<AutoPay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<DecisionToken>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutoPay {
    pub expected_revision: Counter,
    pub token: DecisionToken,
    /// Activations the server runs in order; absent means the server plans.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Vec<PlannedMana>>,
    /// Explicit reservations for this plan. Empty keeps the current choices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taps: Vec<mtg_core::TapPick>,
    /// The reserve mana the seat picked. When present, even empty, the seat
    /// pays by hand and no other reserve mana is spent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 32))] // MAX_STAGED
    pub reserve: Option<Vec<ReservePick>>,
}
/// The seat's priority stops: the steps it keeps priority at with an empty
/// stack on its own and others' turns, the stack rule, whether others'
/// blocks and damage stop only when it is attacked, whether an idle stop
/// passes, and Full control (nothing passes but an empty declaration with
/// nothing to declare). With its yields, Always pass rules, the answers it
/// always gives and this game's muted abilities (an idle stop treats their
/// activations as nothing to play).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PassStops {
    pub own: Vec<mtg_core::TurnStep>,
    pub others: Vec<mtg_core::TurnStep>,
    pub stack: StackRule,
    pub attacked: bool,
    pub idle: bool,
    pub full: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub yields: Vec<PassYield>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<PassRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<AnswerRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mutes: Vec<AbilityKey>,
}
/// A yield: `at` is the decision it was chosen at, whose forced stop does
/// not end it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PassYield {
    pub until: YieldUntil,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<DecisionToken>,
}
/// `covers` and `id` are stack items as the seat's view names them: an
/// entry's handle, else its spell's handle (null for neither).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum YieldUntil {
    Turn {
        turn: u64,
    },
    Next {
        turn: u64,
    },
    Stack {
        covers: Vec<Option<String>>,
    },
    Object {
        id: String,
        covers: Vec<Option<String>>,
    },
    /// A run of identical triggers, the last `count` of `covers` (the
    /// stack): holds while one of them with `key` is on top.
    Run {
        key: TriggerKey,
        covers: Vec<Option<String>>,
        count: u32,
    },
}
/// Always pass a trigger with `key` on top of the stack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PassRule {
    pub key: TriggerKey,
    pub whose: RuleWhose,
    pub stop_if_targeted: bool,
}
/// Always answer a trigger's yes-or-no question the same way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnswerRule {
    pub question: TriggerQuestion,
    pub accept: bool,
}
/// A "you may" (CR 608.2d) a trigger asks as it resolves: the trigger, and the
/// question with both answers as core words them, which tell apart two
/// questions of one trigger.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TriggerQuestion {
    pub key: TriggerKey,
    pub prompt: String,
    pub yes: String,
    pub no: String,
}
/// What identifies one triggered ability across its appearances (CR 603):
/// an intrinsic ability by card and index, a static's grant by grantor card,
/// static ability and change, an effect's grant by installer card, step and
/// change, a rule trigger by label.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "origin", rename_all = "snake_case", deny_unknown_fields)]
pub enum TriggerKey {
    Intrinsic {
        oracle: String,
        index: u32,
    },
    Granted {
        oracle: String,
        #[serde(rename = "static")]
        static_ability: u32,
        change: u32,
    },
    Effect {
        oracle: String,
        step: u32,
        change: u32,
    },
    Rule {
        label: String,
    },
}
/// What identifies one activated ability across the game (CR 602.1), by
/// card rather than object (CR 400.7): a printed ability by card and index
/// (a copy's gained ability as the printed ability of the card it copies,
/// CR 707.9a), a static's grant by grantor card, static ability and change,
/// an effect's grant by installer card, step and change.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "origin", rename_all = "snake_case", deny_unknown_fields)]
pub enum AbilityKey {
    Printed {
        oracle: String,
        index: u32,
    },
    Granted {
        oracle: String,
        #[serde(rename = "static")]
        static_ability: u32,
        change: u32,
    },
    Effect {
        oracle: String,
        step: u32,
        change: u32,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RuleWhose {
    Anyone,
    Opponents,
    Mine,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StackRule {
    Always,
    Others,
}
impl AutopilotRequest {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "invalid autopilot request")?;
        let request: Self = mtg_contracts::strict_read(text)?;
        if request.protocol_version != PROTOCOL_VERSION {
            return Err("unsupported protocol version".into());
        }
        Ok(request)
    }
}
/// `paying`: the auto-pay started and the payment moved past the decision
/// it was asked from; false when it was not asked for, the decision,
/// revision or advice did not allow it, or its first answer was refused.
/// `status`: the seat's autopilot after the request; absent when the host
/// holds no stops for it (a restarted worker forgets them: send them again).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutopilotResult {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub paying: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<PilotStatus>,
    /// The cards this answer names (`printed.rs`), added as it leaves the host.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<super::PrintedCard>,
}
/// What the host's autopilot holds and decided for the seat, from the
/// seat's own view only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PilotStatus {
    /// The yields still in force.
    pub yields: Vec<PassYield>,
    /// Each stack entry, bottom first: its id and trigger key.
    pub stack: Vec<PilotStackEntry>,
    /// How many identical triggers (one controller, the top's key) are on
    /// top, when two or more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<u32>,
    /// The verdict on the seat's open priority or declaration decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<PilotVerdict>,
    /// The open priority decision's keyable activated abilities, by
    /// candidate index: what the seat may mute.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub abilities: Vec<PilotAbility>,
    /// The questions triggers asked the seat this game: from the second time,
    /// what it may always answer the same.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<PilotQuestion>,
    /// The host's answers for the seat this turn, oldest first, one per
    /// stack object or step.
    pub passed: Vec<PilotPass>,
}
/// A stack entry as the stops see it: the entry's handle, else its
/// spell's, so a client keys only the stack it shows; none: not keyable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PilotStackEntry {
    pub id: Option<String>,
    pub key: Option<TriggerKey>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PilotAbility {
    pub candidate: u32,
    pub key: AbilityKey,
}
/// `by`: the first stack entry that asked it; `again`: another has since.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PilotQuestion {
    pub question: TriggerQuestion,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub again: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PilotVerdict {
    pub token: DecisionToken,
    pub verdict: Verdict,
    /// The seat would lose mana as this step ends that something offered now
    /// could still use: a client asks before it passes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub floating: bool,
}
/// `pass`: the host answers it (`why`), or held back because the decision
/// was open when the stops arrived or mana is `PilotVerdict.floating`.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "verdict", rename_all = "snake_case", deny_unknown_fields)]
pub enum Verdict {
    Pass { why: PilotWhy },
    Stop { why: StopWhy },
}
/// Why the host answers: a yield, a rule, the seat's own object under the
/// Others stack rule, no stop at the step, the stop's condition unmet,
/// nothing but mana offered, an empty declaration, or the cost outcome core
/// names (`ManaHint::CostOutcomes.announce`): the `only` payable one, or one
/// of several that differ in nothing but color; the refusal of an optional
/// payment the seat has no mana for; or the seat's standing answer.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PilotWhy {
    Yield {
        until: YieldUntil,
    },
    Rule {
        key: TriggerKey,
        whose: RuleWhose,
    },
    Own,
    Step,
    Condition,
    Idle,
    Declare {
        why: DeclareWhy,
        attack: bool,
    },
    Announce {
        only: bool,
    },
    Unpaid,
    Answer {
        question: TriggerQuestion,
        accept: bool,
    },
}
/// Why a priority stops: Full control, a step that always stops, the safety
/// valve (another player's top object targets the seat or its objects;
/// `paused`: the yields it holds paused, oldest first, until the targeting
/// objects leave the stack), the stack rule, or a stop.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StopWhy {
    Full,
    Always,
    Valve {
        paused: Vec<YieldUntil>,
        player: bool,
        objects: Vec<String>,
    },
    Stack,
    Stop,
}
/// An empty declaration: nothing can attack or block, no combat stop on
/// the seat's turn, or a turn-long yield.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DeclareWhy {
    None,
    Stops,
    Yield,
}
/// What names a stack entry in the seat's view, kept by a pass as the entry
/// may have left since: a spell's `oracle_id`, or its ability's own fields
/// (`VisibleAbility`, `VisibleTriggered`). A visible token that copies no card
/// is named by its own name and creator, a face-down object by `face_down`
/// alone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PilotNamed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_oracle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator_oracle_id: Option<String>,
    /// CR 201.2: the visible object's names, which tell the faces it showed;
    /// none for a fully locked Room (CR 709.5), absent when no object is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub face_down: bool,
    /// A room or rule trigger's name, or an anonymous trigger's line (CR 708.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// An emblem trigger's label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emblem: Option<String>,
}
/// One host answer this turn: the stack object on top (its id and what
/// names it) or the step, and how many times. `until` names the object an
/// object yield waits on, which is not always the top.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PilotPass {
    pub turn: u64,
    pub step: mtg_core::TurnStep,
    pub own: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named: Option<PilotNamed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<PilotNamed>,
    pub why: PilotWhy,
    pub times: u32,
}
