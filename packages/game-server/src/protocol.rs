//! Rust DTOs are the wire authority; core projections are embedded directly.
//!
//! - `advice`: draft-check and payment-advice wire DTOs and observation helpers.
//! - `autopilot`: seat autopilot stops, yields, verdicts, and pass-history DTOs.
//! - `card_names`: the search of every card name a player may choose.
//! - `schema`: Draft-07 schema assembly, JS safe-integer bounds, and command validation.
mod advice;
mod autopilot;
mod card_names;
mod schema;

pub use advice::{
    CombatDraft, Draft, DraftCheckRequest, DraftCheckResponse, PaymentActivation, PaymentAdvice,
    PaymentAdviceRequest, PaymentAdviceResponse,
};
pub use autopilot::{
    AbilityKey, AutoPay, AutopilotRequest, AutopilotResult, DeclareWhy, PassRule, PassStops,
    PassYield, PilotAbility, PilotNamed, PilotPass, PilotStackEntry, PilotStatus, PilotVerdict,
    PilotWhy, RuleWhose, StackRule, StopWhy, TriggerKey, Verdict, YieldUntil,
};
pub use card_names::{CardNamesRequest, CardNamesResponse};
pub use mtg_core::{PlannedMana, ReservePick};
pub use schema::{
    CommandDecoder, bootstrap_schema, check_safe_integers, checked_resume, client_config_schema,
    command_schema, protocol_schema, resume_schema, schema, stream_schema, submission_schema,
};

use mtg_core::{Answer, DecisionToken, Observation};
use schemars::{JsonSchema, Schema};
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
pub const CARD_NAMES_ROUTE: &str = "/v1/matches/{match_id}/card-names";
pub const AUTOPILOT_ROUTE: &str = "/v1/matches/{match_id}/autopilot";
pub const PRESENTATION_ROUTE: &str = "/v1/matches/{match_id}/presentation";
/// The operator's alone, so it is not in `ROUTES`: no seat client calls it.
pub const BOARD_ROUTE: &str = "/v1/matches/{match_id}/board";
pub const CLIENT_CONFIG_ROUTE: &str = "/client-config.json";
pub const ROUTES: [RouteSpec; 12] = [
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
        operation: "find_card_names",
        method: "POST",
        path: CARD_NAMES_ROUTE,
        response_schema: "card_names",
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
    #[schemars(length(min = 2, max = 6))]
    pub decks: mtg_core::Seats<mtg_core::Decklist>,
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
    #[schemars(range(min = 0, max = 5))]
    pub viewer: mtg_core::PlayerId,
    #[schemars(length(min = 64, max = 64), regex(pattern = "^[0-9a-f]{64}$"))]
    pub capability: String,
    pub engine_build_id: String,
    pub server_build_id: String,
    pub catalog_sha256: String,
}

/// A running board match as a board (`BOARD_ROUTE`), or why not now.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum BoardAnswer {
    Ready { export: mtg_core::BoardExport },
    NotNow { reason: mtg_core::NotNow },
}
