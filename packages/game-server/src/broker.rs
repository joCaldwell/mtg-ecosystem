//! Bounded match-local serialization. A queued cancellation removes the exact
//! unsent submission before sending a durable tombstone to the one worker.
use crate::{
    ipc::{Heads, WorkerCommand, WorkerReply},
    process::{SpawnConfig, WorkerProcess},
    protocol::{ExecutionStatus, SeatResume},
    worker::ClockControl,
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, oneshot, watch};

// Two per seat: one commit wakes every seat's resume long-poll at once, and a
// status or page-load read may overlap it.
pub(crate) const READER_LIMIT: usize = 8;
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
    /// The lifecycle's own reads: a reserved permit that HTTP readers never
    /// take, so a full `reader_admission` cannot fail the host's seat-0 loop.
    host_admission: Arc<Semaphore>,
    /// The operator's supervision reads, reserved apart from both HTTP readers
    /// and the lifecycle loop so relayed reads never starve them.
    supervisor_admission: Arc<Semaphore>,
    advice_admission: Arc<Semaphore>,
    /// Committed per-seat stream heads from the worker's replies; None once the
    /// broker is finished. Long-polls wait here instead of re-querying.
    heads: Arc<watch::Sender<Option<Heads>>>,
    /// Whether the worker is acting on its own (automated seats); a woken
    /// long-poll lingers on this so one page carries a whole bot turn.
    running: Arc<watch::Sender<bool>>,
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
            host_admission: Arc::new(Semaphore::new(1)),
            supervisor_admission: Arc::new(Semaphore::new(1)),
            advice_admission: Arc::new(Semaphore::new(ADVICE_LIMIT)),
            heads: Arc::new(watch::Sender::new(Some(process.ready().heads))),
            running: Arc::new(watch::Sender::new(false)),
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
    /// Wait until `seat`'s committed stream passes `after`, or `deadline`.
    /// Returns false at the deadline; a finished broker wakes every waiter.
    pub(crate) async fn wait_beyond(
        &self,
        seat: u8,
        after: u64,
        deadline: tokio::time::Instant,
    ) -> Result<bool, BrokerError> {
        let mut heads = self.heads.subscribe();
        let passed =
            |value: &Option<Heads>| value.is_none_or(|heads| heads[usize::from(seat)] > after);
        match tokio::time::timeout_at(deadline, heads.wait_for(passed)).await {
            Ok(Ok(value)) if value.is_some() => Ok(true),
            Ok(_) => Err(BrokerError::Unavailable),
            Err(_) => Ok(false),
        }
    }
    /// Wait until the worker stops acting on its own, or `deadline`.
    pub(crate) async fn settle(&self, deadline: tokio::time::Instant) {
        let mut running = self.running.subscribe();
        let _ = tokio::time::timeout_at(deadline, running.wait_for(|running| !running)).await;
    }
    /// Status is published before heads, so a woken poll sees the worker running.
    fn observe(&self, status: &mut ExecutionStatus, reply: &WorkerReply) {
        if let Some(next) = reply.status() {
            *status = next.clone();
        }
        let now = matches!(status, ExecutionStatus::Running);
        self.running
            .send_if_modified(|running| std::mem::replace(running, now) != now);
        self.publish_heads(reply);
    }
    fn publish_heads(&self, reply: &WorkerReply) {
        if let Some(next) = reply.heads() {
            self.heads.send_if_modified(|current| {
                let changed = *current != Some(next);
                *current = Some(next);
                changed
            });
        }
    }
    #[cfg(test)]
    pub(crate) async fn resume(&self, seat: u8) -> Result<SeatResume, BrokerError> {
        let permit = Self::admit(&self.reader_admission)?;
        self.read_committed(permit, move |reader| reader.read(seat))
            .await
    }

    pub(crate) async fn resume_json(&self, seat: u8) -> Result<String, BrokerError> {
        let permit = Self::admit(&self.reader_admission)?;
        self.read_committed(permit, move |reader| reader.read_json(seat))
            .await
    }

    /// The lifecycle's resume: waits for its reserved permit, never Busy.
    pub(crate) async fn host_resume(&self, seat: u8) -> Result<SeatResume, BrokerError> {
        let permit = self.host_permit().await?;
        self.read_committed(permit, move |reader| reader.read(seat))
            .await
    }

    /// The operator's supervision read of `seat`: waits for its own reserved permit.
    pub(crate) async fn supervise_json(&self, seat: u8) -> Result<String, BrokerError> {
        let permit = Self::reserved(&self.supervisor_admission).await?;
        self.read_committed(permit, move |reader| reader.read_json(seat))
            .await
    }

    /// The lifecycle's clock read, on the same reserved permit.
    pub(crate) async fn host_clock_expired(&self, seat: u8) -> Result<bool, BrokerError> {
        let permit = self.host_permit().await?;
        self.read_committed(permit, move |reader| reader.clock_expired(seat))
            .await
    }

    async fn host_permit(&self) -> Result<OwnedSemaphorePermit, BrokerError> {
        Self::reserved(&self.host_admission).await
    }

    async fn reserved(admission: &Arc<Semaphore>) -> Result<OwnedSemaphorePermit, BrokerError> {
        admission
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| BrokerError::Unavailable)
    }

    fn admit(admission: &Arc<Semaphore>) -> Result<OwnedSemaphorePermit, BrokerError> {
        admission
            .clone()
            .try_acquire_owned()
            .map_err(|_| BrokerError::Busy)
    }

    pub(crate) async fn advise<T: Send + 'static>(
        &self,
        seat: u8,
        advice: impl FnOnce(SeatResume) -> T + Send + 'static,
    ) -> Result<T, BrokerError> {
        let permit = Self::admit(&self.advice_admission)?;
        self.read_committed(permit, move |reader| {
            reader.read_for_advice(seat).map(advice)
        })
        .await
    }

    async fn read_committed<T: Send + 'static>(
        &self,
        permit: OwnedSemaphorePermit,
        read: impl FnOnce(Reader) -> Result<T, String> + Send + 'static,
    ) -> Result<T, BrokerError> {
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
        self.heads.send_replace(Some(process.ready().heads));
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
        self.heads.send_replace(None);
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
                if let Ok(reply) = &result {
                    self.observe(&mut status, reply);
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
                    self.observe(&mut status, &reply);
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
            host_admission: Arc::new(Semaphore::new(1)),
            supervisor_admission: Arc::new(Semaphore::new(1)),
            advice_admission: Arc::new(Semaphore::new(ADVICE_LIMIT)),
            heads: Arc::new(watch::Sender::new(Some([0; 4]))),
            running: Arc::new(watch::Sender::new(false)),
        }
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
            heads: [0; 4],
        };
        for sender in item.replies {
            sender.send(Ok(result.clone())).unwrap();
        }
        assert_eq!(original.await.unwrap().unwrap(), result);
        assert_eq!(cancel.await.unwrap().unwrap(), Some(result));
    }
    #[tokio::test]
    async fn long_polls_wake_on_their_seats_commit_not_a_timer() {
        let broker = idle();
        let commit = |heads| {
            broker.publish_heads(&WorkerReply::Advanced {
                status: ExecutionStatus::Waiting,
                heads,
            })
        };
        let soon = || tokio::time::Instant::now() + Duration::from_millis(50);
        let far = tokio::time::Instant::now() + Duration::from_secs(60);
        let waiter = tokio::spawn({
            let broker = broker.clone();
            async move { broker.wait_beyond(1, 4, far).await }
        });
        // Another seat's commit, or this seat reaching (not passing) `after`.
        commit([9, 4, 0, 0]);
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        commit([9, 5, 0, 0]);
        assert_eq!(waiter.await.unwrap(), Ok(true));
        assert_eq!(broker.wait_beyond(1, 4, soon()).await, Ok(true));
        assert_eq!(broker.wait_beyond(1, 5, soon()).await, Ok(false));
        // A woken poll lingers while automated seats act, not past them.
        let mut status = ExecutionStatus::Waiting;
        let running = |status| WorkerReply::Advanced {
            status,
            heads: [9, 6, 0, 0],
        };
        broker.observe(&mut status, &running(ExecutionStatus::Running));
        let settling = tokio::spawn({
            let broker = broker.clone();
            async move { broker.settle(far).await }
        });
        tokio::task::yield_now().await;
        assert!(!settling.is_finished());
        broker.observe(&mut status, &running(ExecutionStatus::Waiting));
        settling.await.unwrap();
        broker.finish();
        assert_eq!(
            broker.wait_beyond(1, 5, far).await,
            Err(BrokerError::Unavailable)
        );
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
        // The lifecycle's reads keep their reserved permit under a full house,
        // and supervision keeps its own while the lifecycle holds that one.
        assert!(broker.host_resume(0).await.is_ok());
        let host = broker.host_permit().await.unwrap();
        assert!(broker.supervise_json(0).await.is_ok());
        drop(host);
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
            protocol::{
                PaymentAdvice, PaymentAdviceRequest, PaymentAdviceResponse, PlannedMana,
                PublicManifest, ResumeState,
            },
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
                staged: vec![],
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
        let opened: PaymentAdviceResponse = serde_json::from_str(&response).unwrap();
        assert_eq!(opened.advice, PaymentAdvice::None);
        let check = "/v1/matches/a1/draft-check";
        let draft = serde_json::json!({
            "protocol_version": opening.protocol_version, "expected_revision": opening.expected_revision,
            "token": opening.token, "draft": {"answer": "pick", "picks": [[0]]}
        }).to_string();
        assert_eq!(ask(Some(1), check, draft.clone()).await.0, 409);
        fixture.begin_first_cast();
        assert_eq!(ask(Some(0), check, draft).await.0, 409);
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
        assert_eq!(ask(Some(0), path, " ".repeat(8193)).await.0, 413);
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
                .map(|seat| worker.stream_page(seat, 0, 32).unwrap().json)
                .collect();
            (
                (
                    worker.head().clone(),
                    worker.state_sha256().unwrap(),
                    serde_json::to_vec(&views).unwrap(),
                ),
                pages,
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
        let PaymentAdvice::Plan { activations, .. } = result.advice else {
            panic!("the first Plains must fund this commander");
        };
        assert_eq!(result.revision, request.expected_revision);
        assert_eq!(result.token, request.token);
        assert_eq!(activations.len(), 1);
        // Core judges the staged plan: unstaged, the advice fills it; staged, it covers.
        let staged = result.staged.unwrap();
        assert!(!staged.paid.covered && staged.projected.is_some_and(|p| p.covered));
        let plains = PlannedMana {
            source: activations[0].source.clone(),
            option: activations[0].option,
            output: activations[0].output,
        };
        assert_eq!(staged.fill, std::slice::from_ref(&plains));
        let staging = PaymentAdviceRequest {
            staged: vec![plains],
            ..request.clone()
        };
        let (_, staged) = ask(Some(0), path, serde_json::to_string(&staging).unwrap()).await;
        let result: PaymentAdviceResponse = serde_json::from_str(&staged).unwrap();
        assert!(
            result
                .staged
                .is_some_and(|s| s.paid.covered && s.fill.is_empty())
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
        assert_eq!(exhausted.map(|r| r.advice), Some(PaymentAdvice::None));
        assert_eq!(before, state(&fixture.worker));
        assert_eq!(records, record_bytes(&fixture.directory));

        // Reopen the same durable match and install a new committed reader.
        broker.revoke_reader();
        drop(fixture.worker);
        let recovered =
            Worker::recover(&fixture.directory, catalog, "a1", std::time::Instant::now()).unwrap();
        // Recovery restores every seat's full view. Live animation events
        // on the earlier stream pages are deliberately absent after replay.
        assert_eq!(before.0, state(&recovered).0);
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
}
