//! Rust DTOs are the wire authority; core projections are embedded directly.
use mtg_core::{Answer, DecisionToken, Observation, Reason, Staging};
use schemars::{JsonSchema, Schema, generate::SchemaSettings};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const PROTOCOL_VERSION: u32 = 2;
pub const MAX_COMMAND_BYTES: usize = 65_536;
/// A resume carries one full view (`store::MAX_VIEW_BYTES`) plus metadata.
pub const MAX_RESUME_BYTES: usize = 7 * 1024 * 1024;
pub const MAX_BOOTSTRAP_BYTES: usize = 4096;
/// 32 staged activations and 32 reserve picks of up to 200 bytes each, plus
/// the envelope.
pub const MAX_PAYMENT_ADVICE_REQUEST_BYTES: usize = 16_384;
/// Most staged activations one advice read judges.
pub(crate) const MAX_STAGED: usize = 32;
pub const JS_MAX_SAFE_INTEGER: u64 = (1_u64 << 53) - 1;

/// Shared endpoint authority for the Rust router and generated client adapter.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct RouteSpec {
    pub operation: &'static str,
    pub method: &'static str,
    pub path: &'static str,
    pub response_schema: &'static str,
}
pub const COMMAND_ROUTE: &str = "/v1/matches/{match_id}/commands";
pub const EVENTS_ROUTE: &str = "/v1/matches/{match_id}/events";
pub const COMMAND_STATUS_ROUTE: &str = "/v1/matches/{match_id}/commands/{command_id}";
pub const COMMAND_CANCEL_ROUTE: &str = "/v1/matches/{match_id}/commands/{command_id}/cancel";
pub const MANIFEST_ROUTE: &str = "/v1/matches/{match_id}/manifest";
pub const RESUME_ROUTE: &str = "/v1/matches/{match_id}/resume";
pub const DRAFT_CHECK_ROUTE: &str = "/v1/matches/{match_id}/draft-check";
pub const PAYMENT_ADVICE_ROUTE: &str = "/v1/matches/{match_id}/payment-advice";
pub const AUTOPILOT_ROUTE: &str = "/v1/matches/{match_id}/autopilot";
pub const PRESENTATION_ROUTE: &str = "/v1/matches/{match_id}/presentation";
/// The operator's alone, so it is not in `ROUTES`: no seat client calls it.
pub const BOARD_ROUTE: &str = "/v1/matches/{match_id}/board";
pub const CLIENT_CONFIG_ROUTE: &str = "/client-config.json";
pub const ROUTES: [RouteSpec; 11] = [
    RouteSpec {
        operation: "get_client_config",
        method: "GET",
        path: CLIENT_CONFIG_ROUTE,
        response_schema: "client_config",
    },
    RouteSpec {
        operation: "get_presentation",
        method: "GET",
        path: PRESENTATION_ROUTE,
        response_schema: "presentation_descriptor",
    },
    RouteSpec {
        operation: "get_resume",
        method: "GET",
        path: RESUME_ROUTE,
        response_schema: "resume",
    },
    RouteSpec {
        operation: "check_draft",
        method: "POST",
        path: DRAFT_CHECK_ROUTE,
        response_schema: "draft_check",
    },
    RouteSpec {
        operation: "get_payment_advice",
        method: "POST",
        path: PAYMENT_ADVICE_ROUTE,
        response_schema: "payment_advice",
    },
    RouteSpec {
        operation: "set_autopilot",
        method: "POST",
        path: AUTOPILOT_ROUTE,
        response_schema: "autopilot",
    },
    RouteSpec {
        operation: "get_manifest",
        method: "GET",
        path: MANIFEST_ROUTE,
        response_schema: "manifest",
    },
    RouteSpec {
        operation: "submit_command",
        method: "POST",
        path: COMMAND_ROUTE,
        response_schema: "submission",
    },
    RouteSpec {
        operation: "poll_events",
        method: "GET",
        path: EVENTS_ROUTE,
        response_schema: "stream",
    },
    RouteSpec {
        operation: "command_execution",
        method: "GET",
        path: COMMAND_STATUS_ROUTE,
        response_schema: "execution",
    },
    RouteSpec {
        operation: "cancel_command",
        method: "POST",
        path: COMMAND_CANCEL_ROUTE,
        response_schema: "submission",
    },
];

/// Artifact location/integrity only; the offline producer owns its JSON shape.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PresentationDescriptor {
    #[schemars(range(min = 1, max = 1))]
    pub presentation_version: u32,
    #[schemars(length(min = 64, max = 64), regex(pattern = "^[0-9a-f]{64}$"))]
    pub catalog_sha256: String,
    #[schemars(length(min = 64, max = 64), regex(pattern = "^[0-9a-f]{64}$"))]
    pub presentation_sha256: String,
    #[schemars(length(min = 64, max = 64), regex(pattern = "^[0-9a-f]{64}$"))]
    pub presentation_schema_sha256: String,
    #[schemars(length(min = 64, max = 64), regex(pattern = "^[0-9a-f]{64}$"))]
    pub producer_sha256: String,
    #[schemars(
        length(min = 83, max = 83),
        regex(pattern = "^/presentation/[0-9a-f]{64}\\.json$")
    )]
    pub path: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClientConfig {
    #[schemars(range(min = 1, max = 1))]
    pub client_config_version: u32,
    #[schemars(
        length(max = 64),
        regex(pattern = "^http://(127\\.0\\.0\\.1|\\[::1\\]):[1-9][0-9]{0,4}$")
    )]
    pub server_origin: String,
}
pub fn client_config_schema() -> Schema {
    schema::<ClientConfig>(true)
}

/// Only public open-decklist facts. No seed, private profile digest or state ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PublicManifest {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub match_id: String,
    pub engine_build_id: String,
    pub server_build_id: String,
    pub catalog_sha256: String,
    pub profile: String,
    pub decks: [mtg_core::Decklist; 4],
    pub starting_player: mtg_core::PlayerId,
}
impl PublicManifest {
    pub fn new(
        match_id: String,
        catalog: &mtg_contracts::Catalog,
        config: &crate::start::MatchStart,
    ) -> Result<Self, String> {
        let catalog_sha256 = mtg_contracts::digest(catalog)?;
        Self::with_catalog_sha256(match_id, catalog_sha256, config)
    }
    /// Build a manifest when the caller already verified `catalog_sha256`
    /// against the canonical digest of `catalog` (e.g. `MatchRegistry::open`).
    pub(crate) fn with_catalog_sha256(
        match_id: String,
        catalog_sha256: String,
        config: &crate::start::MatchStart,
    ) -> Result<Self, String> {
        if !crate::delivery::is_hash(&catalog_sha256) {
            return Err("manifest catalog digest invalid".into());
        }
        Ok(Self {
            protocol_version: PROTOCOL_VERSION,
            match_id,
            engine_build_id: crate::ENGINE_BUILD.id.into(),
            server_build_id: crate::SERVER_BUILD_ID.to_string(),
            catalog_sha256,
            profile: config.profile().into(),
            decks: config.decks(),
            starting_player: config.starting_player(),
        })
    }
}

/// Transport counters serialize as decimal strings, separate from core counters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Counter(u64);
impl JsonSchema for Counter {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "DecimalU64Counter".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> Schema {
        // All canonical widths below20, or a20-digit value lexically <=u64::MAX.
        // Each alternative first differs from the maximum at exactly one digit.
        let maximum = u64::MAX.to_string();
        let mut alternatives = vec!["0".to_owned(), "[1-9][0-9]{0,18}".to_owned()];
        for (index, byte) in maximum.bytes().enumerate() {
            let lower = if index == 0 { b'1' } else { b'0' };
            if byte > lower {
                alternatives.push(format!(
                    "{}[{}-{}][0-9]{{{}}}",
                    &maximum[..index],
                    char::from(lower),
                    char::from(byte - 1),
                    maximum.len() - index - 1
                ));
            }
        }
        alternatives.push(maximum);
        let pattern = format!("^({})$", alternatives.join("|"));
        schemars::json_schema!({"type":"string", "pattern":pattern, "maxLength":20})
    }
}

impl Counter {
    pub fn new(value: u64) -> Self {
        Self(value)
    }
    pub fn get(&self) -> u64 {
        self.0
    }
    pub fn checked_next(&self) -> Result<Self, String> {
        self.0
            .checked_add(1)
            .map(Self)
            .ok_or("transport counter exhausted".into())
    }
}
impl TryFrom<String> for Counter {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        let value: u64 = text.parse().map_err(|_| "invalid decimal counter")?;
        if value.to_string() != text {
            return Err("noncanonical decimal counter".into());
        }
        Ok(Self(value))
    }
}
impl From<Counter> for String {
    fn from(value: Counter) -> Self {
        value.0.to_string()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaymentAdviceRequest {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub expected_revision: Counter,
    pub token: DecisionToken,
    /// The seat's staged activations, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 32))] // MAX_STAGED
    pub staged: Vec<PlannedMana>,
    /// The reserve mana the seat picked. When present, even empty, the seat
    /// pays by hand and no other reserve mana is spent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 32))] // MAX_STAGED
    pub reserve: Option<Vec<ReservePick>>,
}

/// Bind a read to the acting seat's committed public decision, without stepping it.
fn current_observation(
    resume: SeatResume,
    revision: &Counter,
    token: &DecisionToken,
) -> Option<Box<Observation>> {
    let ResumeState::Available { observation } = resume.state else {
        return None;
    };
    (resume.next == *revision && observation.decision.as_ref()?.id == *token).then_some(observation)
}

#[mtg_de::via_value]
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "answer", rename_all = "snake_case", deny_unknown_fields)]
pub enum Draft {
    Pick {
        picks: Vec<Vec<u32>>,
    },
    Distribute {
        amounts: Vec<mtg_contracts::Quantity>,
    },
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DraftCheckRequest {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub expected_revision: Counter,
    pub token: DecisionToken,
    pub draft: Draft,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DraftCheckResponse {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub revision: Counter,
    pub token: DecisionToken,
    pub admissible: bool,
    pub gates_met: Vec<bool>,
    /// CR 508.1c-d, 509.1b-c: why an attack or block draft is refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// `Observation.combat_forecast` as if this attack or block were declared.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub forecast: Vec<mtg_core::CombatForecast>,
}

/// An attack or block being picked, for the worker to forecast.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CombatDraft {
    pub seat: u8,
    pub expected_revision: Counter,
    pub token: DecisionToken,
    pub picks: Vec<Vec<u32>>,
}

impl DraftCheckRequest {
    /// The verdict without its forecast, and the draft to forecast.
    #[doc(hidden)]
    pub fn check(self, resume: SeatResume) -> Option<(DraftCheckResponse, Option<CombatDraft>)> {
        let seat = resume.viewer.0;
        let revision = self.expected_revision;
        let token = self.token;
        let observation = current_observation(resume, &revision, &token)?;
        let decision = observation.decision?;
        let answer = match self.draft {
            Draft::Pick { picks } => Answer::Pick { picks },
            Draft::Distribute { amounts } => Answer::Distribute { amounts },
        };
        let combat = match (&decision.reason, &answer) {
            (Reason::Attackers | Reason::Blockers, Answer::Pick { picks }) => Some(CombatDraft {
                seat,
                expected_revision: revision.clone(),
                token: token.clone(),
                picks: picks.clone(),
            }),
            _ => None,
        };
        let verdict = DraftCheckResponse {
            protocol_version: PROTOCOL_VERSION,
            revision,
            token,
            admissible: decision.check(&answer).is_ok(),
            gates_met: decision.shape.gates_met(&answer),
            reason: (observation.decision_context.as_ref())
                .and_then(|context| mtg_core::refusal_reason(context, &decision.shape, &answer)),
            forecast: vec![],
        };
        Some((verdict, combat))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaymentActivation {
    pub source: mtg_core::ObjectHandle,
    /// `PlannedMana.option` and `.output` for this activation.
    pub option: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<mtg_contracts::Color>,
    /// `PlannedMana.hybrid`: the announced half of each hybrid symbol.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid: Vec<mtg_contracts::HybridPayment>,
}

/// Core's whole-payment advice for the payment its anchor names.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PaymentAdvice {
    None,
    Plan {
        anchor: mtg_core::PaymentAnchor,
        #[schemars(length(max = 32))]
        activations: Vec<PaymentActivation>,
        /// Explicit replacement reservations, at most one per cost symbol.
        /// At least one activation or tap is required for a plan.
        taps: Vec<mtg_core::TapPick>,
    },
    Answer {
        anchor: mtg_core::PaymentAnchor,
        answer: Answer,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaymentAdviceResponse {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub revision: Counter,
    pub token: DecisionToken,
    pub advice: PaymentAdvice,
    /// The request's staged activations judged, for the viewer's own
    /// producing step whatever `advice` is. Absent when a pick can't pay the
    /// part it was picked for, or when they surely leave too few untapped
    /// permanents for a cost that taps ones the seat chooses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged: Option<mtg_core::StagedPayment>,
}
impl PaymentAdviceResponse {
    #[doc(hidden)]
    pub fn for_publication(
        catalog: &mtg_contracts::Catalog,
        request: PaymentAdviceRequest,
        resume: SeatResume,
    ) -> Option<Self> {
        use mtg_core::mana_advice::{
            PaymentAdvice as Core, advice_around, payment_advice, starves_taps, surely_made,
        };
        let revision = request.expected_revision;
        let observation = current_observation(resume, &revision, &request.token)?;
        let decision = observation.decision.as_ref()?;
        let reserved = request.reserve.as_ref().map_or(0, Vec::len);
        if request.staged.len() > MAX_STAGED || reserved > MAX_STAGED {
            return None;
        }
        let whole = payment_advice(catalog, &observation);
        let advice = match whole.clone() {
            None => PaymentAdvice::None,
            Some(Core::Answer { anchor, answer }) => PaymentAdvice::Answer { anchor, answer },
            Some(Core::Plan {
                anchor,
                activations,
                taps,
                ..
            }) => PaymentAdvice::Plan {
                taps,
                anchor,
                activations: activations
                    .into_iter()
                    .map(|row| PaymentActivation {
                        source: row.source,
                        option: row.option,
                        output: row.output,
                        color: row.color,
                        hybrid: row.hybrid,
                    })
                    .collect(),
            },
        };
        let judge = || {
            let made = surely_made(catalog, &observation);
            let reserve = request.reserve.as_deref();
            let staging = Staging::new(decision, &request.staged, &[], reserve, &made)?;
            // Around the seat's picks the rest is planned anew.
            let suggested = if staging.picked() {
                advice_around(catalog, &observation, &staging)
            } else {
                // Steps that name no part aren't counted against a chosen tap.
                whole.filter(|advice| {
                    request.staged.is_empty()
                        || !matches!(
                            advice,
                            Core::Plan {
                                seat_taps: true,
                                ..
                            }
                        )
                })
            };
            let (fill, taps) = match suggested {
                Some(Core::Plan {
                    activations, taps, ..
                }) => (activations.into_iter().map(Into::into).collect(), taps),
                _ => (vec![], vec![]),
            };
            staging.judge(&fill, &taps)
        };
        let own = decision.player == observation.view.viewer;
        let staged = own.then(judge).flatten().filter(|judged| {
            let mut used = request.staged.clone();
            used.retain(|step| !judged.paid.idle.contains(&step.source));
            starves_taps(catalog, &observation, &used) != Some(true)
        });
        Some(Self {
            protocol_version: PROTOCOL_VERSION,
            revision,
            token: request.token,
            advice,
            staged,
        })
    }
}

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
pub use mtg_core::{PlannedMana, ReservePick};
/// The seat's priority stops: the steps it keeps priority at with an empty
/// stack on its own and others' turns, the stack rule, whether others'
/// blocks and damage stop only when it is attacked, whether an idle stop
/// passes, and Full control (nothing passes but an empty declaration with
/// nothing to declare). With its yields, Always pass rules and this game's
/// muted abilities (an idle stop treats their activations as nothing to play).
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PilotVerdict {
    pub token: DecisionToken,
    pub verdict: Verdict,
}
/// `pass`: the host answers it (`why`), or held back because the decision
/// was open when the stops arrived or mana is `floating` in the seat's pool.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "verdict", rename_all = "snake_case", deny_unknown_fields)]
pub enum Verdict {
    Pass { why: PilotWhy, floating: bool },
    Stop { why: StopWhy },
}
/// Why the host answers: a yield, a rule, the seat's own object under the
/// Others stack rule, no stop at the step, the stop's condition unmet,
/// nothing but mana offered, an empty declaration, or the one cost
/// outcome core leaves payable (`ManaHint::CostOutcomes.only`).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PilotWhy {
    Yield { until: YieldUntil },
    Rule { key: TriggerKey, whose: RuleWhose },
    Own,
    Step,
    Condition,
    Idle,
    Declare { why: DeclareWhy, attack: bool },
    Announce,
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
    /// A rule trigger's label, or an anonymous trigger's line (CR 708.2).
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

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommandEnvelope {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    #[schemars(length(min = 32, max = 32), regex(pattern = "^[0-9a-f]{32}$"))]
    pub command_id: String,
    pub expected_revision: Counter,
    pub command: CommandBody,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CommandBody {
    Decision {
        token: DecisionToken,
        answer: Answer,
    },
    Concede,
    /// Raises the game's room to `to` and goes on (`GoOnOffer`).
    GoOn {
        to: u32,
    },
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum SubmissionResult {
    Accepted {
        command_id: String,
    },
    Rejected {
        command_id: String,
        reason: RejectionReason,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RejectionReason {
    StaleRevision,
    InvalidResponse,
    AlreadyFinished,
    ResourcePaused,
    Cancelled,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum ExecutionStatus {
    Queued,
    Running,
    Waiting,
    Applied,
    Cancelled,
    Rejected,
    ResourcePaused,
    Finished,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum CommandExecutionStatus {
    Pending,
    ConsumedByRules,
    DiscardedByDeparture,
    Cancelled,
    Rejected { reason: RejectionReason },
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommandExecution {
    pub command_id: String,
    pub status: CommandExecutionStatus,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Publication {
    Outcome {
        result: RulesResult,
    },
    /// The seat's full view: its first, the first of each turn, a change no
    /// smaller than it, or a resume read. Live, it carries the advance's
    /// events like `ViewChanged`; a resume read carries none.
    ViewReplaced {
        observation: Box<Observation>,
        /// Best-effort animation facts. Never part of the view or its digest.
        /// Present (`[]` included) on a live view; absent where they are
        /// unknown: a resume, an older cursor, an entry replayed by recovery, or
        /// a view too large for them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(with = "Vec<mtg_core::VisibleTableEvent>")]
        events: Option<Vec<mtg_core::VisibleTableEvent>>,
    },
    /// What changed since the seat's previous view (`views.rs`), and the
    /// SHA-256 of the canonical JSON of the full view after the change. A
    /// client whose applied view hashes otherwise reads a resume instead.
    ViewChanged {
        changes: Box<ViewChanges>,
        /// Best-effort animation facts, as on `ViewReplaced`. Never part of
        /// the base or its digest.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(with = "Vec<mtg_core::VisibleTableEvent>")]
        events: Option<Vec<mtg_core::VisibleTableEvent>>,
        #[schemars(length(min = 64, max = 64), regex(pattern = "^[0-9a-f]{64}$"))]
        digest: String,
    },
    Lifecycle {
        status: ExecutionStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stop: Option<LimitStop>,
    },
}
/// The limit play stopped at, as one seat may know it. With a `running` status
/// the game is going on past it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LimitStop {
    pub limit: LimitKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    /// What would have passed the limit, only as the seat's own view shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<PilotNamed>,
    /// Absent at a last stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub go_on: Option<GoOnOffer>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LimitKind {
    Tokens,
    ThingsAtOnce,
    Damage,
    View,
    TokensMade,
    Effects,
    Stack,
    History,
    Repeats,
    Other,
}
/// `player` may send `CommandBody::GoOn { to }`; this limit is then `next`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GoOnOffer {
    pub to: u32,
    pub next: u32,
    pub player: mtg_core::PlayerId,
}
/// Applied in this order to the previous observation: drop `remove`, write
/// `set`; the same for its `view` with `view_remove` and `view_set`; then
/// `view.objects` by handle: drop `removed_objects`, replace or append each
/// row of `objects`, and reorder to `object_order` when it is given.
/// `T`'s fields, each optional: the fields a change sets.
fn partial<T: JsonSchema>(generator: &mut schemars::SchemaGenerator) -> Schema {
    let mut schema = T::json_schema(generator);
    schema.remove("required");
    schema
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewChanges {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(schema_with = "partial::<Observation>")]
    pub set: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(schema_with = "partial::<mtg_core::PermittedView>")]
    pub view_set: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub view_remove: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(with = "Vec<mtg_core::VisibleObject>")]
    pub objects: Vec<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(with = "Vec<mtg_core::ObjectHandle>")]
    pub removed_objects: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Vec<mtg_core::ObjectHandle>>")]
    pub object_order: Option<Vec<String>>,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum RulesResult {
    Win { player: mtg_core::PlayerId },
    Draw,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StreamEntry {
    pub cursor: Counter,
    pub publication: Publication,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StreamPage {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub entries: Vec<StreamEntry>,
    pub next: Counter,
    pub has_more: bool,
}

/// One coherent committed own-stream boundary. No query is run to refresh it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SeatResume {
    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    pub match_id: String,
    pub viewer: mtg_core::PlayerId,
    pub engine_build_id: String,
    pub server_build_id: String,
    pub catalog_sha256: String,
    pub profile: String,
    /// Last included own publication cursor; poll strictly after this value.
    pub next: Counter,
    pub state: ResumeState,
    /// Last published lifecycle, not the worker's private scheduling phase.
    pub lifecycle: Option<ExecutionStatus>,
    /// That lifecycle's `stop`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<LimitStop>,
    pub outcome: Option<RulesResult>,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResumeState {
    Pending,
    Available { observation: Box<Observation> },
}
/// Operator file; never log or derive Debug for capability-bearing data.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SeatBootstrap {
    #[schemars(range(min = 1, max = 1))]
    pub bootstrap_version: u32,

    #[schemars(range(min = 2, max = 2))]
    pub protocol_version: u32,
    #[schemars(
        length(max = 64),
        regex(pattern = "^http://(127\\.0\\.0\\.1|\\[::1\\]):[1-9][0-9]{0,4}$")
    )]
    pub server_origin: String,
    #[schemars(length(min = 1, max = 64), regex(pattern = "^[0-9a-f]+$"))]
    pub match_id: String,
    #[schemars(range(min = 0, max = 3))]
    pub viewer: mtg_core::PlayerId,
    #[schemars(length(min = 64, max = 64), regex(pattern = "^[0-9a-f]{64}$"))]
    pub capability: String,
    pub engine_build_id: String,
    pub server_build_id: String,
    pub catalog_sha256: String,
}
pub fn bootstrap_schema() -> Schema {
    schema::<SeatBootstrap>(false)
}
pub fn resume_schema() -> Schema {
    safe_numeric_schema(schema::<SeatResume>(true))
}

/// A running board match as a board (`BOARD_ROUTE`), or why not now.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum BoardAnswer {
    Ready { export: mtg_core::BoardExport },
    NotNow { reason: mtg_core::NotNow },
}

/// Exported as types, not as roots with a validator: they travel between the
/// site and Rust, never on a route a seat client calls.
const TYPES_ONLY: [&str; 3] = ["board_answer", "board_start", "board_refusal"];

/// Inbound (deserialized) wire roots, compiled with `for_deserialize()`.
#[derive(JsonSchema)]
#[allow(dead_code)]
struct InboundRoots {
    autopilot_request: AutopilotRequest,
    board_start: mtg_core::BoardStart,
    command: CommandEnvelope,
    draft_check_request: DraftCheckRequest,
    payment_advice_request: PaymentAdviceRequest,
}

/// Outbound (serialized) wire roots, compiled with `for_serialize()`.
#[derive(JsonSchema)]
#[allow(dead_code)]
struct OutboundRoots {
    autopilot: AutopilotResult,
    board_answer: BoardAnswer,
    board_refusal: mtg_core::BoardRefusal,
    client_config: ClientConfig,
    draft_check: DraftCheckResponse,
    execution: CommandExecution,
    manifest: PublicManifest,
    payment_advice: PaymentAdviceResponse,
    presentation_descriptor: PresentationDescriptor,
    resume: SeatResume,
    stream: StreamPage,
    submission: SubmissionResult,
}

fn draft07_settings(outbound: bool) -> SchemaSettings {
    // Draft7 has tuple items supported by our generated TypeScript consumer.
    // https://docs.rs/schemars/1.2.3/schemars/generate/struct.SchemaSettings.html
    let settings = SchemaSettings::draft07().with(|s| {
        s.definitions_path = "#/$defs/".into();
    });
    if outbound {
        settings.for_serialize()
    } else {
        settings.for_deserialize()
    }
}

fn rewrite_def_refs(value: &Value, map_ref: &impl Fn(&str) -> String) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(k, v)| {
                    if k == "$ref"
                        && let Some(target) = v.as_str().and_then(|s| s.strip_prefix("#/$defs/"))
                    {
                        (k.clone(), Value::String(map_ref(target)))
                    } else {
                        (k.clone(), rewrite_def_refs(v, map_ref))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| rewrite_def_refs(item, map_ref))
                .collect(),
        ),
        _ => value.clone(),
    }
}

fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
            let sorted: BTreeMap<&str, &Value> =
                fields.iter().map(|(k, v)| (k.as_str(), v)).collect();
            let mut out = String::from("{");
            for (i, (k, v)) in sorted.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).expect("key"));
                out.push(':');
                out.push_str(&canonical_json(v));
            }
            out.push('}');
            out
        }
        Value::Array(items) => {
            let mut out = String::from("[");
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&canonical_json(item));
            }
            out.push(']');
            out
        }
        _ => serde_json::to_string(value).expect("primitive"),
    }
}

/// One self-contained Draft-07 schema document defining every shared protocol
/// type once under `$defs` and referencing it from `roots`. Inbound roots keep
/// deserialize semantics and outbound roots keep serialize semantics; types
/// whose shapes genuinely differ between the two stay distinct in `$defs`.
pub fn protocol_schema() -> Value {
    let inbound = serde_json::to_value(
        draft07_settings(false)
            .into_generator()
            .into_root_schema_for::<InboundRoots>(),
    )
    .expect("generated inbound protocol schema");
    let mut outbound = serde_json::to_value(
        draft07_settings(true)
            .into_generator()
            .into_root_schema_for::<OutboundRoots>(),
    )
    .expect("generated outbound protocol schema");
    constrain_safe_integers(&mut outbound["$defs"]);

    let mut entries: Vec<(u8, String, Value)> = Vec::new();
    for (side, doc) in [(0_u8, &inbound), (1_u8, &outbound)] {
        let defs = doc["$defs"].as_object().expect("generated $defs");
        let sorted: BTreeMap<&str, &Value> = defs.iter().map(|(k, v)| (k.as_str(), v)).collect();
        for (name, body) in sorted {
            entries.push((side, name.to_owned(), body.clone()));
        }
    }

    let mut classes: BTreeMap<(u8, String), usize> = entries
        .iter()
        .map(|(side, name, _)| ((*side, name.clone()), 0))
        .collect();
    let mut prev_count = 0;
    loop {
        let mut sig_to_class: BTreeMap<String, usize> = BTreeMap::new();
        let mut next_classes: BTreeMap<(u8, String), usize> = BTreeMap::new();
        for (side, name, body) in &entries {
            let sig = canonical_json(&rewrite_def_refs(body, &|target| {
                let cls = classes
                    .get(&(*side, target.to_owned()))
                    .unwrap_or_else(|| panic!("unknown $defs target {target}"));
                format!("cls:{cls}")
            }));
            let next_id = sig_to_class.len();
            let cls = *sig_to_class.entry(sig).or_insert(next_id);
            next_classes.insert((*side, name.clone()), cls);
        }
        classes = next_classes;
        if sig_to_class.len() == prev_count {
            break;
        }
        prev_count = sig_to_class.len();
    }

    let mut class_to_name: BTreeMap<usize, String> = BTreeMap::new();
    let mut used_names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (side, name, _) in &entries {
        let cls = classes[&(*side, name.clone())];
        if class_to_name.contains_key(&cls) {
            continue;
        }
        let mut candidate = if !used_names.contains(name) {
            name.clone()
        } else if *side == 1 {
            format!("{name}Outbound")
        } else {
            format!("{name}Inbound")
        };
        let mut suffix = 2_u32;
        while used_names.contains(&candidate) {
            candidate = format!("{name}_{suffix}");
            suffix += 1;
        }
        used_names.insert(candidate.clone());
        class_to_name.insert(cls, candidate);
    }

    let mut defs = serde_json::Map::new();
    let mut built_classes: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
    for (side, name, body) in &entries {
        let cls = classes[&(*side, name.clone())];
        if !built_classes.insert(cls) {
            continue;
        }
        let assigned = class_to_name[&cls].clone();
        let rewritten = rewrite_def_refs(body, &|target| {
            let target_cls = classes[&(*side, target.to_owned())];
            format!("#/$defs/{}", class_to_name[&target_cls])
        });
        defs.insert(assigned, rewritten);
    }

    let mut roots = serde_json::Map::new();
    for (side, doc) in [(0_u8, &inbound), (1_u8, &outbound)] {
        let props = doc["properties"].as_object().expect("generated roots");
        for (root_name, root_schema) in props {
            if TYPES_ONLY.contains(&root_name.as_str()) {
                continue;
            }
            let rewritten = rewrite_def_refs(root_schema, &|target| {
                let target_cls = classes[&(side, target.to_owned())];
                format!("#/$defs/{}", class_to_name[&target_cls])
            });
            roots.insert(root_name.clone(), rewritten);
        }
    }

    serde_json::json!({
        "$schema": outbound["$schema"],
        "$defs": Value::Object(defs),
        "protocol_version": PROTOCOL_VERSION,
        "roots": Value::Object(roots),
        "routes": ROUTES,
    })
}

#[doc(hidden)]
pub fn schema<T: JsonSchema>(outbound: bool) -> Schema {
    draft07_settings(outbound)
        .into_generator()
        .into_root_schema_for::<T>()
}
pub fn command_schema() -> Schema {
    schema::<CommandEnvelope>(false)
}
pub fn stream_schema() -> Schema {
    safe_numeric_schema(schema::<StreamPage>(true))
}
fn safe_numeric_schema(input: Schema) -> Schema {
    let mut value = serde_json::to_value(input).expect("generated schema");
    constrain_safe_integers(&mut value);
    Schema::try_from(value).expect("generated schema object")
}
fn constrain_safe_integers(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            let integer = fields.get("type").is_some_and(|t| {
                t == "integer"
                    || t.as_array()
                        .is_some_and(|a| a.iter().any(|t| t == "integer"))
            });
            if integer && !fields.contains_key("const") {
                if fields
                    .get("maximum")
                    .and_then(Value::as_f64)
                    .is_none_or(|n| n > JS_MAX_SAFE_INTEGER as f64)
                {
                    fields.insert("maximum".into(), JS_MAX_SAFE_INTEGER.into());
                }
                if fields
                    .get("minimum")
                    .and_then(Value::as_f64)
                    .is_none_or(|n| n < -(JS_MAX_SAFE_INTEGER as f64))
                {
                    fields.insert("minimum".into(), (-(JS_MAX_SAFE_INTEGER as i64)).into());
                }
            }
            for child in fields.values_mut() {
                constrain_safe_integers(child);
            }
        }
        Value::Array(values) => {
            for child in values {
                constrain_safe_integers(child);
            }
        }
        _ => {}
    }
}
pub fn submission_schema() -> Schema {
    schema::<SubmissionResult>(true)
}

/// Reused validator with no remote-reference features or request-controlled schemas.
pub struct CommandDecoder {
    validator: jsonschema::Validator,
}
impl CommandDecoder {
    pub fn new() -> Result<Self, String> {
        let schema = serde_json::to_value(command_schema()).map_err(|e| e.to_string())?;
        let validator = jsonschema::draft7::options()
            .build(&schema)
            .map_err(|e| e.to_string())?;
        Ok(Self { validator })
    }
    pub fn decode(&self, json: &str) -> Result<CommandEnvelope, String> {
        if json.len() > MAX_COMMAND_BYTES {
            return Err("command body exceeds limit".into());
        }
        // UniqueJson checks nested duplicates BEFORE Value/tagged-enum decoding.
        let value: Value = mtg_contracts::strict_read(json)?;
        self.validator
            .validate(&value)
            .map_err(|_| "command schema mismatch")?;
        let command: CommandEnvelope = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if command.protocol_version != PROTOCOL_VERSION {
            return Err("unsupported protocol version".into());
        }
        Ok(command)
    }
}
pub fn checked_resume(value: &SeatResume) -> Result<String, String> {
    let encoded = checked_public_json(value)?;
    if encoded.len() > MAX_RESUME_BYTES {
        return Err("resume exceeds bound".into());
    }
    Ok(encoded)
}
fn checked_public_json(value: &impl Serialize) -> Result<String, String> {
    let encoded = mtg_contracts::canonical(value)?;
    if !mtg_core::json_integers_js_safe(encoded.as_bytes()) {
        return Err("core integer exceeds JavaScript safe range; resource pause required".into());
    }
    Ok(encoded)
}
/// Existing core u64 fields really serialize as JSON numbers. Pause publication
/// before exceeding JavaScript's exact range rather than falsifying their schema.
pub fn check_safe_integers(value: &Value) -> Result<(), String> {
    fn check(value: &Value) -> Result<(), String> {
        match value {
            Value::Number(n)
                if n.as_u64().is_some_and(|n| n > JS_MAX_SAFE_INTEGER)
                    || n.as_i64()
                        .is_some_and(|n| n < -(JS_MAX_SAFE_INTEGER as i64)) =>
            {
                Err("core integer exceeds JavaScript safe range; resource pause required".into())
            }
            Value::Array(values) => {
                for value in values {
                    check(value)?;
                }
                Ok(())
            }
            Value::Object(values) => {
                for value in values.values() {
                    check(value)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    check(value)
}
