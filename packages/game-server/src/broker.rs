//! Bounded match-local serialization. A queued cancellation removes the exact
//! unsent submission before sending a durable tombstone to the one worker.
use crate::{
    ipc::{WorkerCommand, WorkerReply},
    process::{SpawnConfig, WorkerProcess},
    protocol::{ExecutionStatus, SeatResume},
    worker::ClockControl,
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Notify, Semaphore, oneshot};

pub(crate) const READER_LIMIT: usize = 4;
const ADVICE_LIMIT: usize = 2;
type Reader = Arc<crate::resume_reader::ResumeReader>;

// The production await seam also permits a deterministic held-reply regression.
async fn await_worker_reply(
    request: impl std::future::Future<Output = Result<WorkerReply, crate::process::BridgeError>>,
) -> Result<WorkerReply, crate::process::BridgeError> {
    request.await
}

pub const QUEUE_LIMIT: usize = 16;
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrokerError {
    Busy,
    Unavailable,
}
type Reply = Result<WorkerReply, BrokerError>;
struct Queued {
    command: WorkerCommand,
    replies: Vec<oneshot::Sender<Reply>>,
}
#[derive(Default)]
struct Queue {
    requests: VecDeque<Queued>,
    stopping: bool,
    dead: bool,
}
impl Queue {
    fn next_request(
        &mut self,
        status: &ExecutionStatus,
        served: usize,
        last_clock: tokio::time::Instant,
        now: tokio::time::Instant,
    ) -> Option<Queued> {
        let progress_due = matches!(status, ExecutionStatus::Running) && served >= 4;
        let clock_due = matches!(status, ExecutionStatus::Waiting)
            && now.duration_since(last_clock) >= Duration::from_secs(1);
        if progress_due || clock_due {
            None
        } else {
            self.requests.pop_front()
        }
    }
}
async fn complete_scheduled<T>(
    request: impl std::future::Future<Output = T>,
    last_clock: &mut tokio::time::Instant,
) -> T {
    let result = request.await;
    // Worker busy time is excluded from its action clock. Also exclude it from
    // the broker's next sampling interval: a Tick taking >=1s must not make
    // another Tick immediately due ahead of every queued request.
    *last_clock = tokio::time::Instant::now();
    result
}
#[derive(Clone)]
pub struct Broker {
    queue: Arc<Mutex<Queue>>,
    notify: Arc<Notify>,
    reader: Arc<Mutex<Option<Reader>>>,
    reader_admission: Arc<Semaphore>,
    advice_admission: Arc<Semaphore>,
}
impl Broker {
    pub fn start(process: WorkerProcess) -> (Self, tokio::task::JoinHandle<()>) {
        Self::start_inner(process, None)
    }
    pub fn start_recovering(
        process: WorkerProcess,
        config: SpawnConfig,
    ) -> (Self, tokio::task::JoinHandle<()>) {
        Self::start_inner(process, Some(config))
    }
    fn start_inner(
        process: WorkerProcess,
        config: Option<SpawnConfig>,
    ) -> (Self, tokio::task::JoinHandle<()>) {
        let broker = Self {
            queue: Arc::new(Mutex::new(Queue::default())),
            notify: Arc::new(Notify::new()),
            reader: Arc::new(Mutex::new(Some(process.resume_reader()))),
            reader_admission: Arc::new(Semaphore::new(READER_LIMIT)),
            advice_admission: Arc::new(Semaphore::new(ADVICE_LIMIT)),
        };
        let actor = broker.clone();
        let task = tokio::spawn(async move { actor.run(process, config).await });
        (broker, task)
    }
    fn enqueue(&self, command: WorkerCommand) -> Result<oneshot::Receiver<Reply>, BrokerError> {
        let (sender, receiver) = oneshot::channel();
        {
            let mut queue = self.queue.lock().map_err(|_| BrokerError::Unavailable)?;
            if queue.dead || queue.stopping {
                return Err(BrokerError::Unavailable);
            }
            if queue.requests.len() >= QUEUE_LIMIT {
                return Err(BrokerError::Busy);
            }
            queue.requests.push_back(Queued {
                command,
                replies: vec![sender],
            });
        }
        self.notify.notify_one();
        Ok(receiver)
    }
    pub async fn call(&self, command: WorkerCommand) -> Reply {
        self.enqueue(command)?
            .await
            .unwrap_or(Err(BrokerError::Unavailable))
    }
    pub(crate) async fn resume(&self, seat: u8) -> Result<SeatResume, BrokerError> {
        self.read_committed(&self.reader_admission, move |reader| reader.read(seat))
            .await
    }

    pub(crate) async fn advise<T: Send + 'static>(
        &self,
        seat: u8,
        advice: impl FnOnce(SeatResume) -> T + Send + 'static,
    ) -> Result<T, BrokerError> {
        self.read_committed(&self.advice_admission, move |reader| {
            reader.read_for_advice(seat).map(advice)
        })
        .await
    }

    async fn read_committed<T: Send + 'static>(
        &self,
        admission: &Arc<Semaphore>,
        read: impl FnOnce(Reader) -> Result<T, String> + Send + 'static,
    ) -> Result<T, BrokerError> {
        let permit = admission
            .clone()
            .try_acquire_owned()
            .map_err(|_| BrokerError::Busy)?;
        let reader = self
            .reader
            .lock()
            .map_err(|_| BrokerError::Unavailable)?
            .clone()
            .ok_or(BrokerError::Unavailable)?;
        let epoch = reader.clone();
        let result = tokio::task::spawn_blocking(move || {
            // Admission follows the blocking job even if its caller is dropped.
            let _permit = permit;
            read(reader)
        })
        .await
        .map_err(|_| BrokerError::Unavailable)?;
        let gate = self.reader.lock().map_err(|_| BrokerError::Unavailable)?;
        if !gate
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &epoch) && epoch.check().is_ok())
        {
            return Err(BrokerError::Unavailable);
        }
        result.map_err(|_| BrokerError::Unavailable)
    }
    fn revoke_reader(&self) {
        if let Ok(mut gate) = self.reader.lock()
            && let Some(reader) = gate.take()
        {
            reader.revoke();
        }
    }
    fn install_reader(&self, process: &WorkerProcess) -> Option<()> {
        let queue = self.queue.lock().ok()?;
        if queue.stopping || queue.dead {
            return None;
        }
        *self.reader.lock().ok()? = Some(process.resume_reader());
        Some(())
    }
    /// None means the submission has already left this queue (or never existed).
    /// The caller may inspect its durable execution status, but cannot undo it.
    pub async fn cancel(&self, seat: u8, id: &str) -> Result<Option<WorkerReply>, BrokerError> {
        let receiver = {
            let mut queue = self.queue.lock().map_err(|_| BrokerError::Unavailable)?;
            if queue.dead || queue.stopping {
                return Err(BrokerError::Unavailable);
            }
            let index = queue.requests.iter().position(|item| matches!(&item.command, WorkerCommand::Submit {seat: owner, request} if *owner==seat && request.command_id==id));
            let Some(index) = index else {
                return Ok(None);
            };
            let mut item = queue
                .requests
                .remove(index)
                .expect("position exists under same lock");
            let WorkerCommand::Submit { seat, request } = item.command else {
                unreachable!()
            };
            item.command = WorkerCommand::CancelQueued { seat, request };
            let (sender, receiver) = oneshot::channel();
            item.replies.push(sender);
            // The tombstone precedes every later queued command. The original
            // caller and canceller receive one identical durable result.
            queue.requests.push_front(item);
            receiver
        };
        self.notify.notify_one();
        receiver
            .await
            .unwrap_or(Err(BrokerError::Unavailable))
            .map(Some)
    }
    pub fn stop(&self) {
        if let Ok(mut queue) = self.queue.lock() {
            queue.stopping = true;
        }
        self.revoke_reader();
        self.notify.notify_one();
    }
    fn finish(&self) {
        if let Ok(mut queue) = self.queue.lock() {
            queue.dead = true;
            self.revoke_reader();
            for item in queue.requests.drain(..) {
                for sender in item.replies {
                    let _ = sender.send(Err(BrokerError::Unavailable));
                }
            }
        }
        self.revoke_reader();
    }
    fn expose_reply(&self, result: Reply, replies: Vec<oneshot::Sender<Reply>>) -> bool {
        let failed = result.is_err()
            || matches!(
                &result,
                Ok(WorkerReply::Error {
                    code: crate::ipc::WorkerErrorCode::Unavailable
                })
            );
        if failed {
            self.revoke_reader();
        }
        for sender in replies {
            let _ = sender.send(result.clone());
        }
        failed
    }
    async fn recover(
        &self,
        old: WorkerProcess,
        config: &Option<SpawnConfig>,
        attempts: &mut usize,
    ) -> Option<WorkerProcess> {
        self.revoke_reader();
        // Never replace a writer whose resource group was not verified empty.
        if old.shutdown(Duration::from_secs(5)).await.is_err() {
            return None;
        }
        let mut config = config.clone()?;
        config.config = None;
        while *attempts < 3 {
            if self.queue.lock().ok()?.stopping {
                return None;
            }
            *attempts += 1;
            tokio::time::sleep(Duration::from_secs(1)).await;
            if let Ok(process) =
                WorkerProcess::spawn(config.clone(), Duration::from_secs(120)).await
            {
                return Some(process);
            }
        }
        None
    }
    async fn run(self, mut process: WorkerProcess, config: Option<SpawnConfig>) {
        let mut status = process.status().clone();
        let mut served = 0_usize;
        let mut recoveries = 0_usize;
        let mut last_clock = tokio::time::Instant::now();
        loop {
            // Register before inspecting the queue so enqueue cannot lose wakeup.
            let notified = self.notify.notified();
            let item = {
                let Ok(mut queue) = self.queue.lock() else {
                    break;
                };
                if queue.stopping {
                    break;
                }
                queue.next_request(&status, served, last_clock, tokio::time::Instant::now())
            };
            let command = if let Some(item) = item {
                let result = await_worker_reply(process.call(item.command, CALL_TIMEOUT))
                    .await
                    .map_err(|_| BrokerError::Unavailable);
                if let Ok(reply) = &result
                    && let Some(next) = reply.status()
                {
                    status = next.clone();
                }
                served = served.saturating_add(1);
                let failed = self.expose_reply(result, item.replies);
                if failed {
                    match self.recover(process, &config, &mut recoveries).await {
                        Some(recovered) => {
                            process = recovered;
                            if self.install_reader(&process).is_none() {
                                break;
                            }
                            status = process.status().clone();
                            served = 0;
                            last_clock = tokio::time::Instant::now();
                        }
                        None => {
                            self.finish();
                            return;
                        }
                    }
                }
                continue;
            } else if matches!(status, ExecutionStatus::Running) {
                WorkerCommand::Advance
            } else {
                if !matches!(status, ExecutionStatus::Waiting) {
                    notified.await;
                    continue;
                }
                if last_clock.elapsed() < Duration::from_secs(1) {
                    tokio::select! {
                        () = notified => continue,
                        () = tokio::time::sleep_until(last_clock + Duration::from_secs(1)) => {}
                    }
                }
                if !matches!(status, ExecutionStatus::Waiting) {
                    continue;
                }
                WorkerCommand::Clock {
                    control: ClockControl::Tick,
                }
            };
            served = 0;
            match complete_scheduled(
                await_worker_reply(process.call(command, CALL_TIMEOUT)),
                &mut last_clock,
            )
            .await
            {
                Ok(reply) if !matches!(reply, WorkerReply::Error { .. }) => {
                    if let Some(next) = reply.status() {
                        status = next.clone();
                    }
                }
                _ => match self.recover(process, &config, &mut recoveries).await {
                    Some(recovered) => {
                        process = recovered;
                        if self.install_reader(&process).is_none() {
                            break;
                        }
                        status = process.status().clone();
                        last_clock = tokio::time::Instant::now();
                    }
                    None => {
                        self.finish();
                        return;
                    }
                },
            }
        }
        self.finish();
        let _ = process.shutdown(Duration::from_secs(5)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{CommandBody, CommandEnvelope, Counter};
    fn submission(id: u64) -> WorkerCommand {
        WorkerCommand::Submit {
            seat: 0,
            request: CommandEnvelope {
                protocol_version: crate::protocol::PROTOCOL_VERSION,
                command_id: format!("{id:032x}"),
                expected_revision: Counter::new(0),
                command: CommandBody::Concede,
            },
        }
    }
    fn idle() -> Broker {
        Broker {
            queue: Arc::new(Mutex::new(Queue::default())),
            notify: Arc::new(Notify::new()),
            reader: Arc::new(Mutex::new(None)),
            reader_admission: Arc::new(Semaphore::new(READER_LIMIT)),
            advice_admission: Arc::new(Semaphore::new(ADVICE_LIMIT)),
        }
    }
    fn page_request() -> WorkerCommand {
        WorkerCommand::Page {
            seat: 0,
            after: 0,
            limit: 1,
        }
    }
    // The paused clock jumps over the slow call's sleep; every Instant below
    // reads that same virtual clock.
    #[tokio::test(start_paused = true)]
    async fn slow_clock_completion_services_queued_read_before_another_tick() {
        let broker = idle();
        let _receiver = broker.enqueue(page_request()).unwrap();
        let mut last_clock = tokio::time::Instant::now() - Duration::from_secs(2);
        assert!(
            broker
                .queue
                .lock()
                .unwrap()
                .next_request(
                    &ExecutionStatus::Waiting,
                    0,
                    last_clock,
                    tokio::time::Instant::now()
                )
                .is_none()
        );
        // Exercise the same completion path as the real automatic worker call.
        // Starting the interval before this slow call leaves the queue starved.
        complete_scheduled(
            async {
                tokio::time::sleep(Duration::from_millis(1_050)).await;
            },
            &mut last_clock,
        )
        .await;
        let finished = tokio::time::Instant::now();
        let item = broker
            .queue
            .lock()
            .unwrap()
            .next_request(&ExecutionStatus::Waiting, 0, last_clock, finished)
            .expect("slow clock must leave a service interval for the queued query");
        assert_eq!(item.command, page_request());
        assert_eq!(item.replies.len(), 1);
        assert!(!item.replies[0].is_closed());
        broker.enqueue(submission(8)).unwrap();
        assert!(
            broker
                .queue
                .lock()
                .unwrap()
                .next_request(
                    &ExecutionStatus::Waiting,
                    0,
                    last_clock,
                    finished + Duration::from_secs(1)
                )
                .is_none(),
            "clock sampling still becomes due after the service interval"
        );
        assert_eq!(broker.queue.lock().unwrap().requests.len(), 1);
    }
    #[test]
    fn running_quantum_keeps_its_existing_priority_over_queued_work() {
        let broker = idle();
        let _receiver = broker.enqueue(submission(9)).unwrap();
        let now = tokio::time::Instant::now();
        assert!(
            broker
                .queue
                .lock()
                .unwrap()
                .next_request(&ExecutionStatus::Running, 4, now, now)
                .is_none()
        );
        assert!(
            broker
                .queue
                .lock()
                .unwrap()
                .next_request(&ExecutionStatus::Running, 3, now, now)
                .is_some()
        );
    }
    #[tokio::test]
    async fn queue_bounds_are_reversible_and_shutdown_rejects_unacknowledged_work() {
        let broker = idle();
        let mut receivers = Vec::new();
        for id in 0..QUEUE_LIMIT {
            receivers.push(broker.enqueue(submission(id as u64)).unwrap());
        }
        assert!(matches!(
            broker.enqueue(submission(99)),
            Err(BrokerError::Busy)
        ));
        broker.finish();
        for receiver in receivers {
            assert_eq!(
                receiver.await.unwrap().unwrap_err(),
                BrokerError::Unavailable
            );
        }
        assert!(matches!(
            broker.enqueue(submission(100)),
            Err(BrokerError::Unavailable)
        ));
    }
    #[tokio::test]
    async fn cancellation_replaces_only_unsent_owner_command_and_shares_committed_result() {
        let broker = idle();
        let original = broker.enqueue(submission(7)).unwrap();
        assert!(
            broker
                .cancel(1, &format!("{:032x}", 7))
                .await
                .unwrap()
                .is_none()
        );
        let cancel = {
            let broker = broker.clone();
            tokio::spawn(async move { broker.cancel(0, &format!("{:032x}", 7)).await })
        };
        tokio::task::yield_now().await;
        let item = broker.queue.lock().unwrap().requests.pop_front().unwrap();
        assert!(matches!(
            item.command,
            WorkerCommand::CancelQueued { seat: 0, .. }
        ));
        assert!(
            broker
                .cancel(0, &format!("{:032x}", 7))
                .await
                .unwrap()
                .is_none()
        );
        let result = WorkerReply::Submission {
            result: crate::protocol::SubmissionResult::Rejected {
                command_id: format!("{:032x}", 7),
                reason: crate::protocol::RejectionReason::Cancelled,
            },
            status: ExecutionStatus::Waiting,
        };
        for sender in item.replies {
            sender.send(Ok(result.clone())).unwrap();
        }
        assert_eq!(original.await.unwrap().unwrap(), result);
        assert_eq!(cancel.await.unwrap().unwrap(), Some(result));
    }
    #[tokio::test]
    async fn committed_resume_bypasses_held_production_ipc_await_for_every_seat() {
        let mut fixture = crate::resume_reader::tests::Fixture::new();
        fixture.settle();
        fixture
            .worker
            .clock(ClockControl::Pause, std::time::Instant::now())
            .unwrap();
        let broker = idle();
        *broker.reader.lock().unwrap() = Some(fixture.reader());
        let (entered_tx, entered_rx) = oneshot::channel();
        let (release_tx, release_rx) = oneshot::channel();
        let actor = broker.clone();
        let held = tokio::spawn(async move {
            let result = await_worker_reply(async {
                entered_tx.send(()).unwrap();
                release_rx.await.unwrap();
                Ok(WorkerReply::Clocked {
                    status: ExecutionStatus::ResourcePaused,
                })
            })
            .await;
            // This is the production await path; no queue is drained while its
            // single IPC request is unresolved.
            result.unwrap()
        });
        entered_rx.await.unwrap();
        let mut baseline = actor.enqueue(page_request()).unwrap();
        assert!(matches!(
            baseline.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        for seat in 0..4 {
            let resume = tokio::time::timeout(Duration::from_secs(2), broker.resume(seat))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(resume, fixture.worker.resume(seat).unwrap());
            assert!(!held.is_finished());
        }
        assert!(matches!(
            baseline.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        assert_eq!(broker.queue.lock().unwrap().requests.len(), 1);
        release_tx.send(()).unwrap();
        held.await.unwrap();
        broker.finish();
        assert_eq!(baseline.await.unwrap(), Err(BrokerError::Unavailable));
    }
    #[tokio::test]
    async fn reader_admission_and_revocation_fail_closed_without_rules_queue_fallback() {
        let f = crate::resume_reader::tests::Fixture::new();
        let broker = idle();
        let reader = f.reader();
        *broker.reader.lock().unwrap() = Some(reader.clone());
        let permits = broker
            .reader_admission
            .clone()
            .acquire_many_owned(READER_LIMIT as u32)
            .await
            .unwrap();
        assert_eq!(broker.resume(0).await, Err(BrokerError::Busy));
        assert!(broker.queue.lock().unwrap().requests.is_empty());
        drop(permits);
        assert!(broker.resume(0).await.is_ok());
        // Fatal reply revokes before a caller can observe the reply; recovery
        // cannot borrow the previous Ready even though dead/stopping are false.
        let (sender, receiver) = oneshot::channel();
        assert!(broker.expose_reply(
            Ok(WorkerReply::Error {
                code: crate::ipc::WorkerErrorCode::Unavailable
            }),
            vec![sender]
        ));
        assert!(matches!(
            receiver.await.unwrap(),
            Ok(WorkerReply::Error { .. })
        ));
        assert!(!broker.queue.lock().unwrap().dead);
        assert!(reader.read(0).is_err());
        assert_eq!(broker.resume(0).await, Err(BrokerError::Unavailable));
        *broker.reader.lock().unwrap() = Some(f.reader());
        assert!(broker.resume(0).await.is_ok());
        broker.stop();
        assert_eq!(broker.resume(0).await, Err(BrokerError::Unavailable));
    }
    #[tokio::test]
    async fn payment_advice_http_is_seat_bound_read_only_and_survives_restore() {
        use crate::{
            auth::CredentialHashes,
            http::{Host, HostedMatch},
            protocol::{PaymentAdviceRequest, PaymentAdviceResponse, PublicManifest, ResumeState},
            resume_reader::ResumeReader,
            worker::Worker,
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let catalog = mtg_contracts::Catalog::read(include_str!(
            "../../game-engine/tests/fixtures/expected-match-ir.json"
        ))
        .unwrap();
        let config = mtg_core::MatchConfig::for_profile(
            "commander-foundations-v1",
            [3; 32],
            mtg_core::PlayerId(0),
        )
        .unwrap();
        let mut fixture = crate::resume_reader::tests::Fixture::new();
        fixture.settle();
        let request_at = |resume: SeatResume| {
            let ResumeState::Available { observation } = resume.state else {
                panic!("expected a committed offer");
            };
            PaymentAdviceRequest {
                protocol_version: crate::protocol::PROTOCOL_VERSION,
                expected_revision: resume.next,
                token: observation.decision.unwrap().id,
            }
        };
        let opening = request_at(fixture.worker.resume(0).unwrap());
        let (credentials, capabilities) = CredentialHashes::issue("a1").unwrap();
        let broker = idle();
        *broker.reader.lock().unwrap() = Some(fixture.reader());
        let host = Host::new(vec![
            HostedMatch::new(
                credentials,
                PublicManifest::new("a1".into(), catalog.clone(), &config).unwrap(),
                broker.clone(),
            )
            .unwrap(),
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = host.router_at(address).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let ask = |seat: Option<usize>, path: &'static str, body: String| {
            let authorization = seat
                .map(|seat| format!("Authorization: Bearer {}\r\n", capabilities.seats[seat]))
                .unwrap_or_default();
            async move {
                tokio::time::timeout(Duration::from_secs(5), async {
                    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
                    let request = format!(
                        "POST {path} HTTP/1.1\r\nHost: {address}\r\n{authorization}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len(),
                    );
                    stream.write_all(request.as_bytes()).await.unwrap();
                    let mut response = String::new();
                    stream.read_to_string(&mut response).await.unwrap();
                    let (head, body) = response.split_once("\r\n\r\n").unwrap();
                    let status = head.split_ascii_whitespace().nth(1).unwrap().parse::<u16>().unwrap();
                    (status, body.to_owned())
                }).await.unwrap()
            }
        };
        let path = "/v1/matches/a1/payment-advice";
        let (status, response) = ask(Some(0), path, serde_json::to_string(&opening).unwrap()).await;
        assert_eq!(status, 200);
        assert!(matches!(
            serde_json::from_str(&response).unwrap(),
            PaymentAdviceResponse::None { .. }
        ));
        fixture.begin_first_cast();
        let request = request_at(fixture.worker.resume(0).unwrap());
        let body = serde_json::to_string(&request).unwrap();
        assert_eq!(ask(None, path, body.clone()).await.0, 401);
        assert_eq!(ask(Some(1), path, body.clone()).await.0, 409);
        let wrong = PaymentAdviceRequest {
            expected_revision: Counter::new(request.expected_revision.get() - 1),
            ..request.clone()
        };
        assert_eq!(
            ask(Some(0), path, serde_json::to_string(&wrong).unwrap())
                .await
                .0,
            409
        );
        let wrong = PaymentAdviceRequest {
            token: opening.token,
            ..request.clone()
        };
        assert_eq!(
            ask(Some(0), path, serde_json::to_string(&wrong).unwrap())
                .await
                .0,
            409
        );
        assert_eq!(
            ask(
                Some(0),
                path,
                format!("{{\"protocol_version\":2,{}", &body[1..])
            )
            .await
            .0,
            400
        );
        assert_eq!(ask(Some(0), path, " ".repeat(4097)).await.0, 413);
        assert_eq!(
            ask(
                Some(0),
                "/v1/matches/a1/payment-advice?token=wrong",
                body.clone()
            )
            .await
            .0,
            400
        );
        let state = |worker: &Worker| {
            let views: Vec<_> = (0..4).map(|seat| worker.resume(seat).unwrap()).collect();
            let pages: Vec<_> = (0..4)
                .map(|seat| worker.stream_page(seat, 0, 32).unwrap())
                .collect();
            (
                worker.head().clone(),
                worker.state_sha256().unwrap(),
                serde_json::to_vec(&(views, pages)).unwrap(),
            )
        };
        let record_bytes = |directory: &std::path::Path| {
            rusqlite::Connection::open_with_flags(
                directory.join("match.sqlite3"),
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .unwrap()
            .prepare("SELECT body FROM records ORDER BY sequence")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
        };
        let before = state(&fixture.worker);
        let records = record_bytes(&fixture.directory);
        let (status, response) = ask(Some(0), path, body.clone()).await;
        assert_eq!(status, 200);
        let result: PaymentAdviceResponse = serde_json::from_str(&response).unwrap();
        let PaymentAdviceResponse::Plan {
            revision,
            token,
            activations,
            ..
        } = result
        else {
            panic!("the first Plains must fund this commander");
        };
        assert_eq!(revision, request.expected_revision);
        assert_eq!(token, request.token);
        assert_eq!(activations.len(), 1);
        assert_eq!(
            activations[0].ability,
            mtg_core::ManaAbilityIdentity::Intrinsic {
                color: mtg_contracts::Color::W
            }
        );

        // Stress the work bound at the committed-read boundary. Extend only
        // the callback's owned projection. The journal and publication stay real.
        let exhausted = broker
            .advise(0, {
                let catalog = catalog.clone();
                let request = request.clone();
                move |mut resume| {
                    let ResumeState::Available { observation } = &mut resume.state else {
                        panic!("expected a committed payment");
                    };
                    let offered = observation
                        .view
                        .objects
                        .iter()
                        .find(|row| row.zone == mtg_core::Zone::Battlefield)
                        .unwrap()
                        .clone();
                    for index in 0..10_000 {
                        let mut row = offered.clone();
                        row.handle = mtg_core::ObjectHandle(format!("test-public-{index}"));
                        observation.view.objects.push(row);
                    }
                    PaymentAdviceResponse::for_publication(&catalog, request, resume)
                }
            })
            .await
            .unwrap();
        assert_eq!(
            exhausted,
            Some(PaymentAdviceResponse::None {
                protocol_version: request.protocol_version,
                revision: request.expected_revision,
                token: request.token.clone(),
            })
        );
        assert_eq!(before, state(&fixture.worker));
        assert_eq!(records, record_bytes(&fixture.directory));

        // Reopen the same durable match and install a new committed reader.
        broker.revoke_reader();
        drop(fixture.worker);
        let recovered =
            Worker::recover(&fixture.directory, catalog, "a1", std::time::Instant::now()).unwrap();
        assert_eq!(before, state(&recovered));
        *broker.reader.lock().unwrap() = Some(Arc::new(
            ResumeReader::open(
                &fixture.directory,
                &fixture.root,
                recovered.identity().clone(),
                recovered.read_descriptor().unwrap(),
                crate::resume_reader::Liveness::open(std::process::id()).unwrap(),
            )
            .unwrap(),
        ));
        assert_eq!(ask(Some(0), path, body).await, (200, response));
        assert_eq!(records, record_bytes(&fixture.directory));
        server.abort();
    }

    #[tokio::test]
    async fn held_advice_is_independent_of_resume_and_cannot_escape_its_epoch() {
        let mut fixture = crate::resume_reader::tests::Fixture::new();
        fixture.settle();
        let broker = idle();
        let reader = fixture.reader();
        *broker.reader.lock().unwrap() = Some(reader.clone());

        // Advice can open a committed read even while the resume connection
        // is occupied. Then hold the advice calculations after their reads.
        let (locked_tx, locked_rx) = oneshot::channel();
        let (unlock_tx, unlock_rx) = std::sync::mpsc::channel();
        let locked = tokio::task::spawn_blocking(move || {
            let _connection = reader.hold_for_test();
            locked_tx.send(()).unwrap();
            unlock_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        });
        locked_rx.await.unwrap();
        let mut jobs = Vec::new();
        let mut releases = Vec::new();
        for _ in 0..ADVICE_LIMIT {
            let (entered_tx, entered_rx) = oneshot::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            let broker_for_job = broker.clone();
            jobs.push(tokio::spawn(async move {
                broker_for_job
                    .advise(0, move |publication| {
                        entered_tx.send(publication.next).unwrap();
                        release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                    })
                    .await
            }));
            releases.push(release_tx);
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(2), entered_rx)
                    .await
                    .unwrap()
                    .unwrap(),
                fixture.worker.resume(0).unwrap().next,
            );
        }
        unlock_tx.send(()).unwrap();
        locked.await.unwrap();
        let abandoned = jobs.pop().unwrap();
        abandoned.abort();
        assert!(abandoned.await.unwrap_err().is_cancelled());
        assert_eq!(broker.advise(0, |_| ()).await, Err(BrokerError::Busy));
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), broker.resume(0))
                .await
                .unwrap()
                .unwrap(),
            fixture.worker.resume(0).unwrap(),
        );
        assert!(broker.queue.lock().unwrap().requests.is_empty());
        broker.revoke_reader();
        for release in releases {
            release.send(()).unwrap();
        }
        for job in jobs {
            assert_eq!(job.await.unwrap(), Err(BrokerError::Unavailable));
        }
    }

    #[tokio::test]
    async fn dropped_read_retains_bounded_admission_and_revoked_epoch_cannot_escape() {
        use std::future::Future;
        let f = crate::resume_reader::tests::Fixture::new();
        let broker = idle();
        let reader = f.reader();
        *broker.reader.lock().unwrap() = Some(reader.clone());
        let (locked_tx, locked_rx) = oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let blocked_reader = reader.clone();
        let held = tokio::task::spawn_blocking(move || {
            let _lock = blocked_reader.hold_for_test();
            locked_tx.send(()).unwrap();
            release_rx.recv().unwrap();
        });
        locked_rx.await.unwrap();
        let mut abandoned = Box::pin(broker.resume(0));
        // Poll exactly once: production admission occurs synchronously, then
        // spawn_blocking waits on the held connection. No timing sleeps.
        std::future::poll_fn(|cx| {
            assert!(abandoned.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        assert_eq!(
            broker.reader_admission.available_permits(),
            READER_LIMIT - 1
        );
        drop(abandoned);
        assert_eq!(
            broker.reader_admission.available_permits(),
            READER_LIMIT - 1
        );
        let mut stale = Box::pin(broker.resume(1));
        std::future::poll_fn(|cx| {
            assert!(stale.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        broker.revoke_reader(); // recovery fence, before any new Ready
        assert_eq!(broker.resume(2).await, Err(BrokerError::Unavailable));
        release_tx.send(()).unwrap();
        held.await.unwrap();
        assert_eq!(stale.await, Err(BrokerError::Unavailable));
        // Acquire all permits to join even the abandoned blocking read.
        let all = tokio::time::timeout(
            Duration::from_secs(2),
            broker
                .reader_admission
                .clone()
                .acquire_many_owned(READER_LIMIT as u32),
        )
        .await
        .unwrap()
        .unwrap();
        drop(all);
        *broker.reader.lock().unwrap() = Some(f.reader());
        assert!(broker.resume(0).await.is_ok());
    }
    #[tokio::test(flavor = "current_thread")]
    async fn completed_resume_cannot_escape_after_pinned_worker_death() {
        use std::{future::Future, process::Stdio};
        struct Reap(std::process::Child);
        impl Drop for Reap {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        // A blocking stdin keeps the pinned process live without timing sleeps.
        // The fixture supplies actual committed views; this process supplies
        // the independently sampled kernel-liveness boundary.
        let mut process = Reap(
            std::process::Command::new("/usr/bin/cat")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let mut f = crate::resume_reader::tests::Fixture::new();
        f.settle();
        let reader = Arc::new(
            crate::resume_reader::ResumeReader::open(
                &f.directory,
                &f.root,
                f.worker.identity().clone(),
                f.worker.read_descriptor().unwrap(),
                crate::resume_reader::Liveness::open(process.0.id()).unwrap(),
            )
            .unwrap(),
        );
        let broker = idle();
        *broker.reader.lock().unwrap() = Some(reader.clone());
        let (locked_tx, locked_rx) = oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let held_reader = reader.clone();
        let held = tokio::task::spawn_blocking(move || {
            let _lock = held_reader.hold_for_test();
            locked_tx.send(()).unwrap();
            release_rx.recv().unwrap();
        });
        locked_rx.await.unwrap();
        let mut response = Box::pin(broker.resume(0));
        std::future::poll_fn(|cx| {
            assert!(response.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        assert_eq!(
            broker.reader_admission.available_permits(),
            READER_LIMIT - 1
        );
        release_tx.send(()).unwrap();
        held.await.unwrap();
        // Production admission is released only after read() has returned.
        // Acquire every permit to join that work WITHOUT polling the broker
        // future, so its successful result is suspended before exposure.
        let all = tokio::time::timeout(
            Duration::from_secs(2),
            broker
                .reader_admission
                .clone()
                .acquire_many_owned(READER_LIMIT as u32),
        )
        .await
        .unwrap()
        .unwrap();
        process.0.kill().unwrap();
        process.0.wait().unwrap();
        assert!(reader.is_active(), "death alone does not revoke the epoch");
        assert!(!broker.queue.lock().unwrap().dead);
        assert!(
            matches!(response.await, Err(BrokerError::Unavailable)),
            "completed resume must not outlive its pinned worker"
        );
        drop(all);
    }
}
