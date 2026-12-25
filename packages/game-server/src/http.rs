//! Local authenticated seat API. All core execution stays in match processes.
//! Axum0.8.9 routing/extractors; Tokio bounded connection/queue ownership.
use crate::{
    auth::CredentialHashes,
    broker::{Broker, BrokerError},
    delivery::{CSP, Delivery, OriginPolicy},
    ipc::{WorkerCommand, WorkerErrorCode, WorkerReply},
    printed::PrintedCards,
    protocol::{
        self, CommandDecoder, CommandExecutionStatus, PaymentAdviceRequest, PaymentAdviceResponse,
        RejectionReason, SubmissionResult,
    },
    seat_desk::{SeatDesk, SeatRequest},
};
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::{Semaphore, watch};

const REQUEST_LIMIT: usize = 64;
const ADVICE_REQUEST_LIMIT: usize = 8;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
/// A poll woken while automated seats act waits this long for them to finish.
const POLL_LINGER: Duration = Duration::from_millis(50);
pub struct HostedMatch {
    match_id: String,
    pub desk: Arc<SeatDesk>,
    pub catalog: mtg_contracts::Catalog,
    pub broker: Broker,
    printed: PrintedCards,
    /// Per-seat long-poll owner: a new poll takes the seat and the held one
    /// returns 429, so a dropped browser poll never locks the seat out.
    polls: Vec<watch::Sender<u64>>,
    resumes: Vec<Arc<Semaphore>>,
}
impl HostedMatch {
    pub fn new(
        credentials: CredentialHashes,
        catalog: mtg_contracts::Catalog,
        broker: Broker,
    ) -> Result<Self, String> {
        Self::with_desk(Arc::new(SeatDesk::fixed(credentials)), catalog, broker)
    }
    /// A match whose seats `desk` may hand over.
    pub fn with_desk(
        desk: Arc<SeatDesk>,
        catalog: mtg_contracts::Catalog,
        broker: Broker,
    ) -> Result<Self, String> {
        let (match_id, seating) = {
            let access = desk.current();
            let credentials = &access.credentials;
            (credentials.match_id.clone(), credentials.seats.seating())
        };
        if !valid_match_id(&match_id) {
            return Err("match identity mismatch".into());
        }
        Ok(Self {
            match_id,
            printed: PrintedCards::new(&catalog)?,
            desk,
            catalog,
            broker,
            polls: seating.all().map(|_| watch::Sender::new(0)).collect(),
            resumes: seating.all().map(|_| Arc::new(Semaphore::new(1))).collect(),
        })
    }
}
struct App {
    matches: BTreeMap<String, Arc<HostedMatch>>,
    decoder: CommandDecoder,
    requests: Arc<Semaphore>,
    advice_requests: Arc<Semaphore>,
    delivery: Delivery,
}
#[derive(Clone)]
pub struct Host(Arc<App>);
impl Host {
    pub fn new(matches: Vec<HostedMatch>) -> Result<Self, String> {
        Self::with_delivery(matches, Delivery::default())
    }
    pub fn with_delivery(matches: Vec<HostedMatch>, delivery: Delivery) -> Result<Self, String> {
        if matches.is_empty() || matches.len() > 2 {
            return Err("hosting admission requires one or two matches".into());
        }
        let mut map = BTreeMap::new();
        for item in matches {
            if map.insert(item.match_id.clone(), Arc::new(item)).is_some() {
                return Err("duplicate match identity".into());
            }
        }
        Ok(Self(Arc::new(App {
            matches: map,
            delivery,
            decoder: CommandDecoder::new()?,
            requests: Arc::new(Semaphore::new(REQUEST_LIMIT)),
            advice_requests: Arc::new(Semaphore::new(ADVICE_REQUEST_LIMIT)),
        })))
    }
    pub fn router(self) -> Router {
        Router::new()
            .route(protocol::COMMAND_ROUTE, post(submit))
            .route(protocol::EVENTS_ROUTE, get(events))
            .route(protocol::COMMAND_STATUS_ROUTE, get(execution))
            .route(protocol::COMMAND_CANCEL_ROUTE, post(cancel))
            .route(protocol::AUTOPILOT_ROUTE, post(autopilot))
            .route(protocol::RESUME_ROUTE, get(resume))
            .route(protocol::BOARD_ROUTE, get(board))
            .route(protocol::SEAT_ROUTE, post(seat))
            .fallback(public_asset)
            .layer(middleware::from_fn_with_state(
                self.0.requests.clone(),
                bound_request,
            ))
            .merge(
                Router::new()
                    .route(protocol::DRAFT_CHECK_ROUTE, post(draft_check))
                    .route(protocol::PAYMENT_ADVICE_ROUTE, post(payment_advice))
                    .route(protocol::CARD_NAMES_ROUTE, post(card_names))
                    .layer(middleware::from_fn_with_state(
                        self.0.advice_requests.clone(),
                        bound_request,
                    )),
            )
            .with_state(self)
    }
    /// All externally served routers use the configured origin policy, including
    /// API-only operator mode. The unwrapped router is for in-process tests.
    pub fn router_at(self, address: std::net::SocketAddr) -> Result<Router, String> {
        let policy = OriginPolicy::new(address)?;
        let config = serde_json::to_string(&policy.config).map_err(|_| "invalid client config")?;
        Ok(self
            .router()
            .route(
                protocol::CLIENT_CONFIG_ROUTE,
                get(move |request: Request| {
                    let config = config.clone();
                    async move {
                        if !matches!(read_body(request.into_body(), 0).await, Ok(bytes) if bytes.is_empty()) { return failure(StatusCode::BAD_REQUEST); }
                        response(StatusCode::OK, config)
                    }
                }),
            )
            .layer(middleware::from_fn_with_state(policy, browser_boundary)))
    }
    pub fn stop(&self) {
        for item in self.0.matches.values() {
            item.broker.stop();
        }
    }
    fn authenticate(
        &self,
        id: &str,
        headers: &HeaderMap,
    ) -> Result<(Arc<HostedMatch>, u8), StatusCode> {
        let (item, seat, _) = self.commander(id, headers)?;
        Ok((item, seat))
    }
    /// The seat a command is sent for, and which of its bearers sent it.
    fn commander(
        &self,
        id: &str,
        headers: &HeaderMap,
    ) -> Result<(Arc<HostedMatch>, u8, u32), StatusCode> {
        match self.authorize(id, headers)? {
            (item, Principal::Seat(seat, grant)) => Ok((item, seat, grant)),
            (_, Principal::Operator) => Err(StatusCode::UNAUTHORIZED),
        }
    }
    fn authorize(
        &self,
        id: &str,
        headers: &HeaderMap,
    ) -> Result<(Arc<HostedMatch>, Principal), StatusCode> {
        if !valid_match_id(id) {
            return Err(StatusCode::NOT_FOUND);
        }
        let item = self.0.matches.get(id).ok_or(StatusCode::NOT_FOUND)?.clone();
        let mut values = headers.get_all(header::AUTHORIZATION).iter();
        let value = values
            .next()
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(StatusCode::UNAUTHORIZED)?;
        if values.next().is_some() {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let access = item.desk.current();
        let principal = match access.seat(value) {
            Some((seat, grant)) => Principal::Seat(seat, grant),
            // Supervision reads seat 0, so a revoked seat 0 revokes it too.
            None if access.credentials.seats[0].is_some()
                && access.credentials.authenticate_operator(value) =>
            {
                Principal::Operator
            }
            None => return Err(StatusCode::UNAUTHORIZED),
        };
        drop(access);
        Ok((item, principal))
    }
}
enum Principal {
    Seat(u8, u32),
    /// The host-only operator capability; the relay forwards only the human
    /// seat's bearer, so browsers never hold or present it.
    Operator,
}
fn valid_match_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn valid_command_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
#[doc(hidden)]
pub fn response(status: StatusCode, body: String) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
}
#[doc(hidden)]
pub fn failure(status: StatusCode) -> Response {
    response(status, "{\"error\":\"request_failed\"}".into())
}
fn json<T: Serialize>(value: &T) -> Response {
    match serde_json::to_string(value) {
        Ok(body) => response(StatusCode::OK, body),
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE),
    }
}
fn broker_failure(error: BrokerError) -> Response {
    failure(match error {
        BrokerError::Busy => StatusCode::TOO_MANY_REQUESTS,
        BrokerError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    })
}
fn worker_failure(code: WorkerErrorCode) -> Response {
    failure(match code {
        WorkerErrorCode::Conflict => StatusCode::CONFLICT,
        WorkerErrorCode::InvalidRequest => StatusCode::BAD_REQUEST,
        WorkerErrorCode::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    })
}
async fn bound_request(
    State(admission): State<Arc<Semaphore>>,
    request: Request,
    next: Next,
) -> Response {
    let Ok(_permit) = admission.try_acquire_owned() else {
        return failure(StatusCode::TOO_MANY_REQUESTS);
    };
    tokio::time::timeout(REQUEST_TIMEOUT, next.run(request))
        .await
        .unwrap_or_else(|_| failure(StatusCode::SERVICE_UNAVAILABLE))
}
async fn read_body(body: Body, limit: usize) -> Result<axum::body::Bytes, StatusCode> {
    tokio::time::timeout(Duration::from_secs(5), to_bytes(body, limit))
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
        .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)
}
async fn submit(State(host): State<Host>, Path(id): Path<String>, request: Request) -> Response {
    let (item, seat, grant) = match host.commander(&id, request.headers()) {
        Ok(value) => value,
        Err(status) => return failure(status),
    };
    if request.uri().query().is_some()
        || request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_none_or(|v| v.split(';').next() != Some("application/json"))
    {
        return failure(StatusCode::BAD_REQUEST);
    }
    let body = match read_body(request.into_body(), protocol::MAX_COMMAND_BYTES).await {
        Ok(value) => value,
        Err(status) => return failure(status),
    };
    let command = match std::str::from_utf8(&body)
        .ok()
        .and_then(|text| host.0.decoder.decode(text).ok())
    {
        Some(command) => command,
        None => return failure(StatusCode::BAD_REQUEST),
    };
    match item
        .broker
        .call(WorkerCommand::Submit {
            seat,
            grant,
            request: command,
        })
        .await
    {
        Ok(WorkerReply::Submission { result, .. }) => json(&result),
        Ok(WorkerReply::Error { code }) => worker_failure(code),
        Err(error) => broker_failure(error),
        _ => failure(StatusCode::SERVICE_UNAVAILABLE),
    }
}
async fn autopilot(State(host): State<Host>, Path(id): Path<String>, request: Request) -> Response {
    let (item, seat, grant) = match host.commander(&id, request.headers()) {
        Ok(value) => value,
        Err(status) => return failure(status),
    };
    if request.uri().query().is_some()
        || request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_none_or(|v| v.split(';').next() != Some("application/json"))
    {
        return failure(StatusCode::BAD_REQUEST);
    }
    let body = match read_body(
        request.into_body(),
        protocol::MAX_PAYMENT_ADVICE_REQUEST_BYTES,
    )
    .await
    {
        Ok(value) => value,
        Err(status) => return failure(status),
    };
    let Ok(request) = protocol::AutopilotRequest::decode(&body) else {
        return failure(StatusCode::BAD_REQUEST);
    };
    match item
        .broker
        .call(WorkerCommand::Autopilot {
            seat,
            grant,
            request,
        })
        .await
    {
        Ok(WorkerReply::Autopilot { result, .. }) => match serde_json::to_string(&result) {
            Ok(body) => shown(&item, body),
            Err(_) => failure(StatusCode::INTERNAL_SERVER_ERROR),
        },
        Ok(WorkerReply::Error { code }) => worker_failure(code),
        Err(error) => broker_failure(error),
        _ => failure(StatusCode::SERVICE_UNAVAILABLE),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EventQuery {
    after: String,
    limit: Option<u32>,
    wait_ms: Option<u32>,
}
async fn events(
    State(host): State<Host>,
    Path(id): Path<String>,
    Query(query): Query<EventQuery>,
    headers: HeaderMap,
) -> Response {
    let (item, seat) = match host.authenticate(&id, &headers) {
        Ok(value) => value,
        Err(status) => return failure(status),
    };
    let (after, limit, wait) = match (
        protocol::Counter::try_from(query.after),
        query.limit.unwrap_or(32),
        query.wait_ms.unwrap_or(0),
    ) {
        (Ok(after), limit, wait)
            if (1..=crate::recent::PAGE_ENTRIES).contains(&limit) && wait <= 20_000 =>
        {
            (after.get(), limit, wait)
        }
        _ => return failure(StatusCode::BAD_REQUEST),
    };
    replaceable(
        &item.polls[usize::from(seat)],
        poll(&item, seat, after, limit, wait),
    )
    .await
}
/// Run `work` as the owner's only poll: a later call replaces it (429).
#[doc(hidden)]
pub async fn replaceable(
    owner: &watch::Sender<u64>,
    work: impl std::future::Future<Output = Response>,
) -> Response {
    let mut turn = 0;
    owner.send_modify(|current| {
        *current += 1;
        turn = *current;
    });
    let mut replaced = owner.subscribe();
    tokio::select! {
        response = work => response,
        _ = replaced.wait_for(|current| *current != turn) => failure(StatusCode::TOO_MANY_REQUESTS),
    }
}
async fn poll(item: &HostedMatch, seat: u8, after: u64, limit: u32, wait: u32) -> Response {
    let end = tokio::time::Instant::now() + Duration::from_millis(u64::from(wait));
    loop {
        item.broker
            .settle(end.min(tokio::time::Instant::now() + POLL_LINGER))
            .await;
        let page = match item
            .broker
            .call(WorkerCommand::Page { seat, after, limit })
            .await
        {
            Ok(WorkerReply::Page { entries, page }) => (entries, page),
            Ok(WorkerReply::Error { code }) => return worker_failure(code),
            Err(error) => return broker_failure(error),
            _ => return failure(StatusCode::SERVICE_UNAVAILABLE),
        };
        // The broker publishes heads before releasing this Page reply, so an
        // empty page can wait for the next commit without a lost wakeup.
        if page.0 > 0 {
            return shown(item, page.1.get().to_owned());
        }
        match item.broker.wait_beyond(seat, after, end).await {
            Ok(true) => {}
            Ok(false) => return shown(item, page.1.get().to_owned()),
            Err(error) => return broker_failure(error),
        }
    }
}
async fn execution(
    State(host): State<Host>,
    Path((id, command_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let (item, seat) = match host.authenticate(&id, &headers) {
        Ok(value) => value,
        Err(status) => return failure(status),
    };
    if !valid_command_id(&command_id) {
        return failure(StatusCode::BAD_REQUEST);
    }
    match item
        .broker
        .call(WorkerCommand::Execution { seat, command_id })
        .await
    {
        Ok(WorkerReply::Execution {
            execution: Some(execution),
        }) => json(&execution),
        Ok(WorkerReply::Execution { execution: None }) => failure(StatusCode::NOT_FOUND),
        Ok(WorkerReply::Error { code }) => worker_failure(code),
        Err(error) => broker_failure(error),
        _ => failure(StatusCode::SERVICE_UNAVAILABLE),
    }
}
/// Every hidden card is in the answer, so a seat's bearer gets nothing.
async fn board(State(host): State<Host>, Path(id): Path<String>, headers: HeaderMap) -> Response {
    let item = match host.authorize(&id, &headers) {
        Ok((item, Principal::Operator)) => item,
        Ok((_, Principal::Seat(..))) => return failure(StatusCode::UNAUTHORIZED),
        Err(status) => return failure(status),
    };
    match item.broker.call(WorkerCommand::Board).await {
        Ok(WorkerReply::Board { answer }) => json(&answer),
        Ok(WorkerReply::Error { code }) => worker_failure(code),
        Err(error) => broker_failure(error),
        _ => failure(StatusCode::SERVICE_UNAVAILABLE),
    }
}
/// Says who plays a person's seat from now on. The answer names no choice.
async fn seat(State(host): State<Host>, Path(id): Path<String>, request: Request) -> Response {
    let item = match host.authorize(&id, request.headers()) {
        Ok((item, Principal::Operator)) => item,
        Ok((_, Principal::Seat(..))) => return failure(StatusCode::UNAUTHORIZED),
        Err(status) => return failure(status),
    };
    let body = match read_body(request.into_body(), 512).await {
        Ok(value) => value,
        Err(status) => return failure(status),
    };
    let Some(change) = (std::str::from_utf8(&body).ok())
        .and_then(|text| mtg_contracts::strict_read::<SeatRequest>(text).ok())
    else {
        return failure(StatusCode::BAD_REQUEST);
    };
    // On its own task: a caller who gives up must not leave a change half told.
    let changed = tokio::spawn(async move { item.desk.change(&item.broker, change).await });
    match changed.await {
        Ok(Ok(answer)) => json(&answer),
        Ok(Err(code)) => worker_failure(code),
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE),
    }
}
async fn cancel(
    State(host): State<Host>,
    Path((id, command_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (item, seat, grant) = match host.commander(&id, request.headers()) {
        Ok(value) => value,
        Err(status) => return failure(status),
    };
    if !valid_command_id(&command_id) || request.uri().query().is_some() {
        return failure(StatusCode::BAD_REQUEST);
    }
    match read_body(request.into_body(), 0).await {
        Ok(body) if body.is_empty() => {}
        _ => return failure(StatusCode::BAD_REQUEST),
    }
    match item.broker.cancel(seat, grant, &command_id).await {
        Ok(Some(WorkerReply::Submission { result, .. })) => return json(&result),
        Ok(Some(WorkerReply::Error { code })) => return worker_failure(code),
        Ok(None) => {}
        Err(error) => return broker_failure(error),
        _ => return failure(StatusCode::SERVICE_UNAVAILABLE),
    }
    // Already-sent commands keep their immutable submission result. This route
    // never infers an undo from a later execution status.
    match item
        .broker
        .call(WorkerCommand::Execution {
            seat,
            command_id: command_id.clone(),
        })
        .await
    {
        Ok(WorkerReply::Execution {
            execution: Some(execution),
        }) => {
            let result = match execution.status {
                CommandExecutionStatus::Pending
                | CommandExecutionStatus::ConsumedByRules
                | CommandExecutionStatus::DiscardedByDeparture => {
                    SubmissionResult::Accepted { command_id }
                }
                CommandExecutionStatus::Cancelled => SubmissionResult::Rejected {
                    command_id,
                    reason: RejectionReason::Cancelled,
                },
                CommandExecutionStatus::Rejected { reason } => {
                    SubmissionResult::Rejected { command_id, reason }
                }
            };
            json(&result)
        }
        Ok(WorkerReply::Execution { execution: None }) => failure(StatusCode::NOT_FOUND),
        Ok(WorkerReply::Error { code }) => worker_failure(code),
        Err(error) => broker_failure(error),
        _ => failure(StatusCode::SERVICE_UNAVAILABLE),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResumeQuery {
    after: Option<String>,
    wait_ms: Option<u32>,
}
/// With `after`, waits up to `wait_ms` for this seat's stream to pass it, then
/// answers with the current committed resume either way.
async fn resume(
    State(host): State<Host>,
    Path(id): Path<String>,
    Query(query): Query<ResumeQuery>,
    request: Request,
) -> Response {
    let (item, principal) = match host.authorize(&id, request.headers()) {
        Ok(value) => value,
        Err(status) => return failure(status),
    };
    let seat = match principal {
        Principal::Seat(seat, _) => seat,
        // Supervision reads the lifecycle's human seat once, on its own permit.
        Principal::Operator if query.after.is_none() && query.wait_ms.is_none() => {
            return match read_body(request.into_body(), 0).await {
                Ok(body) if body.is_empty() => checked(&item, item.broker.supervise_json(0).await),
                _ => failure(StatusCode::BAD_REQUEST),
            };
        }
        Principal::Operator => return failure(StatusCode::BAD_REQUEST),
    };
    let wait = match (query.after, query.wait_ms) {
        (None, None) => None,
        (Some(after), wait) => match (protocol::Counter::try_from(after), wait.unwrap_or(0)) {
            (Ok(after), wait) if wait <= 20_000 => Some((after.get(), wait)),
            _ => return failure(StatusCode::BAD_REQUEST),
        },
        (None, Some(_)) => return failure(StatusCode::BAD_REQUEST),
    };
    match read_body(request.into_body(), 0).await {
        Ok(body) if body.is_empty() => {}
        _ => return failure(StatusCode::BAD_REQUEST),
    }
    if let Some((after, wait)) = wait {
        let Ok(_poll) = item.resumes[usize::from(seat)].clone().try_acquire_owned() else {
            return failure(StatusCode::TOO_MANY_REQUESTS);
        };
        let end = tokio::time::Instant::now() + Duration::from_millis(u64::from(wait));
        if let Err(error) = item.broker.wait_beyond(seat, after, end).await {
            return broker_failure(error);
        }
    }
    checked(&item, item.broker.resume_json(seat).await)
}
/// A seat's answer with the cards it names.
fn shown(item: &HostedMatch, answer: String) -> Response {
    match item.printed.attach(answer) {
        Ok(body) => response(StatusCode::OK, body),
        Err(_) => failure(StatusCode::INTERNAL_SERVER_ERROR),
    }
}
fn checked(item: &HostedMatch, resume: Result<String, BrokerError>) -> Response {
    match resume {
        Ok(body) => shown(item, body),
        Err(error) => broker_failure(error),
    }
}

async fn payment_advice(
    State(host): State<Host>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    advice_read(
        host,
        id,
        request,
        protocol::MAX_PAYMENT_ADVICE_REQUEST_BYTES,
        |r: &PaymentAdviceRequest| r.protocol_version,
        |item, request, resume| {
            PaymentAdviceResponse::for_publication(&item.catalog, request, resume)
        },
    )
    .await
}

async fn draft_check(
    State(host): State<Host>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let read = advice_request(
        &host,
        &id,
        request,
        protocol::MAX_COMMAND_BYTES,
        |r: &protocol::DraftCheckRequest| r.protocol_version,
    );
    let (item, seat, request) = match read.await {
        Ok(read) => read,
        Err(status) => return failure(status),
    };
    let checked = (item.broker).advise(seat, move |resume| request.check(resume));
    match checked.await {
        Ok(Some((mut verdict, combat))) => {
            if let Some(draft) = combat {
                verdict.forecast = item.broker.combat_draft(draft).await;
            }
            json(&verdict)
        }
        Ok(None) => failure(StatusCode::CONFLICT),
        Err(error) => broker_failure(error),
    }
}

async fn card_names(
    State(host): State<Host>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let read = advice_request(
        &host,
        &id,
        request,
        protocol::MAX_COMMAND_BYTES,
        |r: &protocol::CardNamesRequest| r.protocol_version,
    );
    let request = match read.await {
        Ok((_, _, request)) if request.text.len() <= 256 => request,
        Ok(_) => return failure(StatusCode::BAD_REQUEST),
        Err(status) => return failure(status),
    };
    let find = move || crate::bulk::card_names().map(|names| request.find(names));
    let found = tokio::task::spawn_blocking(find);
    match found.await {
        Ok(Ok(found)) => json(&found),
        _ => failure(StatusCode::SERVICE_UNAVAILABLE),
    }
}

async fn advice_read<T, R>(
    host: Host,
    id: String,
    request: Request,
    limit: usize,
    version: fn(&T) -> u32,
    read: fn(&HostedMatch, T, protocol::SeatResume) -> Option<R>,
) -> Response
where
    T: serde::de::DeserializeOwned + Send + 'static,
    R: Serialize + Send + 'static,
{
    let (item, seat, request) = match advice_request(&host, &id, request, limit, version).await {
        Ok(read) => read,
        Err(status) => return failure(status),
    };
    let match_data = Arc::clone(&item);
    match item
        .broker
        .advise(seat, move |resume| read(&match_data, request, resume))
        .await
    {
        Ok(Some(advice)) => json(&advice),
        Ok(None) => failure(StatusCode::CONFLICT),
        Err(error) => broker_failure(error),
    }
}

/// The hosted match, the seat asking and its parsed question, or the refusal.
async fn advice_request<T: serde::de::DeserializeOwned>(
    host: &Host,
    id: &str,
    request: Request,
    limit: usize,
    version: fn(&T) -> u32,
) -> Result<(Arc<HostedMatch>, u8, T), StatusCode> {
    let (item, seat) = host.authenticate(id, request.headers())?;
    if request.uri().query().is_some()
        || request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_none_or(|v| v.split(';').next() != Some("application/json"))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let body = read_body(request.into_body(), limit).await?;
    std::str::from_utf8(&body)
        .ok()
        .and_then(|text| mtg_contracts::strict_read(text).ok())
        .filter(|request| version(request) == protocol::PROTOCOL_VERSION)
        .map(|request| (item, seat, request))
        .ok_or(StatusCode::BAD_REQUEST)
}

async fn public_asset(State(host): State<Host>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return failure(StatusCode::BAD_REQUEST);
    }
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return failure(StatusCode::METHOD_NOT_ALLOWED);
    }
    let path = request.uri().path().to_owned();
    let method = request.method().clone();
    if !matches!(read_body(request.into_body(), 0).await, Ok(bytes) if bytes.is_empty()) {
        return failure(StatusCode::BAD_REQUEST);
    }
    host.0
        .delivery
        .response(&path, &method)
        .unwrap_or_else(|| failure(StatusCode::NOT_FOUND))
}
#[doc(hidden)]
pub async fn browser_boundary(
    State(policy): State<OriginPolicy>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let rejected = if !policy.permits(request.headers()) {
        Some(StatusCode::FORBIDDEN)
    } else if request.uri().authority().is_some()
        || path.len() > 512
        || path.contains('%')
        || path.contains('\\')
        || path.contains("//")
        || path.split('/').any(|p| p == "." || p == "..")
    {
        Some(StatusCode::BAD_REQUEST)
    } else if path.starts_with("/v1/") && request.method() == Method::HEAD {
        Some(StatusCode::METHOD_NOT_ALLOWED)
    } else if path == protocol::CLIENT_CONFIG_ROUTE
        && (request.uri().query().is_some() || request.method() != Method::GET)
    {
        Some(StatusCode::BAD_REQUEST)
    } else {
        None
    };
    let mut result = if let Some(status) = rejected {
        failure(status)
    } else {
        next.run(request).await
    };
    // Axum extractor/method errors also get bounded generic JSON, never echoed
    // input, cacheability, or a missing browser security policy.
    if !result.status().is_success() {
        result = failure(result.status());
    }
    let headers = result.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        CSP.parse().expect("static CSP"),
    );
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    headers.insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
    headers.insert(
        "cross-origin-resource-policy",
        "same-origin".parse().unwrap(),
    );
    headers.insert("x-frame-options", "DENY".parse().unwrap());
    result
}
