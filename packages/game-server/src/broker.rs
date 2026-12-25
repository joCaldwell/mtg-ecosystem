//! Bounded match-local serialization. A queued cancellation removes the exact
//! unsent submission before sending a durable tombstone to the one worker.
use crate::{
    ipc::{Heads, WorkerCommand, WorkerReply},
    process::{SpawnConfig, WorkerProcess},
    protocol::{CombatDraft, ExecutionStatus, SeatResume},
    worker::ClockControl,
};
use mtg_core::CombatForecast;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, oneshot, watch};

// Two per seat: one commit wakes every seat's resume long-poll at once, and a
// status or page-load read may overlap it.
#[doc(hidden)]
pub const READER_LIMIT: usize = 8;
#[doc(hidden)]
pub const ADVICE_LIMIT: usize = 2;
#[doc(hidden)]
pub type Reader = Arc<crate::resume_reader::ResumeReader>;

// The production await seam also permits a deterministic held-reply regression.
async fn await_worker_reply(
    request: impl std::future::Future<Output = Result<WorkerReply, crate::process::BridgeError>>,
) -> Result<WorkerReply, crate::process::BridgeError> {
    request.await
}

pub const QUEUE_LIMIT: usize = 16;
/// How long a draft's verdict waits for its forecast.
const DRAFT_TIMEOUT: Duration = Duration::from_millis(250);
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrokerError {
    Busy,
    Unavailable,
}
#[doc(hidden)]
pub type Reply = Result<WorkerReply, BrokerError>;
#[doc(hidden)]
pub struct Queued {
    #[doc(hidden)]
    pub command: WorkerCommand,
    #[doc(hidden)]
    pub replies: Vec<oneshot::Sender<Reply>>,
}
#[derive(Default)]
#[doc(hidden)]
pub struct Queue {
    #[doc(hidden)]
    pub requests: VecDeque<Queued>,
    #[doc(hidden)]
    pub stopping: bool,
    #[doc(hidden)]
    pub dead: bool,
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
    #[doc(hidden)]
    pub queue: Arc<Mutex<Queue>>,
    #[doc(hidden)]
    pub notify: Arc<Notify>,
    #[doc(hidden)]
    pub reader: Arc<Mutex<Option<Reader>>>,
    #[doc(hidden)]
    pub reader_admission: Arc<Semaphore>,
    #[doc(hidden)]
    pub host_admission: Arc<Semaphore>,
    #[doc(hidden)]
    pub supervisor_admission: Arc<Semaphore>,
    #[doc(hidden)]
    pub advice_admission: Arc<Semaphore>,
    #[doc(hidden)]
    pub draft_admission: Arc<Semaphore>,
    #[doc(hidden)]
    pub heads: Arc<watch::Sender<Option<Heads>>>,
    #[doc(hidden)]
    pub running: Arc<watch::Sender<bool>>,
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
            draft_admission: Arc::new(Semaphore::new(1)),
            heads: Arc::new(watch::Sender::new(Some(process.ready().heads))),
            running: Arc::new(watch::Sender::new(false)),
        };
        let actor = broker.clone();
        let task = tokio::spawn(async move { actor.run(process, config).await });
        (broker, task)
    }
    #[doc(hidden)]
    pub fn enqueue(&self, command: WorkerCommand) -> Result<oneshot::Receiver<Reply>, BrokerError> {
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
    #[doc(hidden)]
    pub async fn wait_beyond(
        &self,
        seat: u8,
        after: u64,
        deadline: tokio::time::Instant,
    ) -> Result<bool, BrokerError> {
        self.wait_beyond_any(&[(seat, after)], deadline).await
    }
    /// `wait_beyond` for the first of several seats' streams to move.
    pub(crate) async fn wait_beyond_any(
        &self,
        seen: &[(u8, u64)],
        deadline: tokio::time::Instant,
    ) -> Result<bool, BrokerError> {
        let mut heads = self.heads.subscribe();
        let passed = |value: &Option<Heads>| {
            value.is_none_or(|heads| {
                (seen.iter()).any(|&(seat, after)| heads[usize::from(seat)] > after)
            })
        };
        match tokio::time::timeout_at(deadline, heads.wait_for(passed)).await {
            Ok(Ok(value)) if value.is_some() => Ok(true),
            Ok(_) => Err(BrokerError::Unavailable),
            Err(_) => Ok(false),
        }
    }
    /// Wait until the worker stops acting on its own, or `deadline`.
    #[doc(hidden)]
    pub async fn settle(&self, deadline: tokio::time::Instant) {
        let mut running = self.running.subscribe();
        let _ = tokio::time::timeout_at(deadline, running.wait_for(|running| !running)).await;
    }
    /// Status is published before heads, so a woken poll sees the worker running.
    #[doc(hidden)]
    pub fn observe(&self, status: &mut ExecutionStatus, reply: &WorkerReply) {
        if let Some(next) = reply.status() {
            *status = next.clone();
        }
        let now = matches!(status, ExecutionStatus::Running);
        self.running
            .send_if_modified(|running| std::mem::replace(running, now) != now);
        self.publish_heads(reply);
    }
    #[doc(hidden)]
    pub fn publish_heads(&self, reply: &WorkerReply) {
        if let Some(next) = reply.heads() {
            self.heads.send_if_modified(|current| {
                let changed = *current != Some(next);
                *current = Some(next);
                changed
            });
        }
    }
    #[doc(hidden)]
    pub async fn resume(&self, seat: u8) -> Result<SeatResume, BrokerError> {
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
    #[doc(hidden)]
    pub async fn host_resume(&self, seat: u8) -> Result<SeatResume, BrokerError> {
        let permit = self.host_permit().await?;
        self.read_committed(permit, move |reader| reader.read(seat))
            .await
    }

    /// The operator's supervision read of `seat`: waits for its own reserved permit.
    #[doc(hidden)]
    pub async fn supervise(&self, seat: u8) -> Result<SeatResume, BrokerError> {
        let permit = Self::reserved(&self.supervisor_admission).await?;
        self.read_committed(permit, move |reader| reader.read(seat))
            .await
    }

    /// The operator's supervision read of `seat` as pre-serialized JSON.
    pub(crate) async fn supervise_json(&self, seat: u8) -> Result<String, BrokerError> {
        let permit = Self::reserved(&self.supervisor_admission).await?;
        self.read_committed(permit, move |reader| reader.read_json(seat))
            .await
    }

    /// The lifecycle's clock read, on the same reserved permit.
    pub(crate) async fn host_pause(
        &self,
        seat: u8,
    ) -> Result<crate::worker::HeadPause, BrokerError> {
        let permit = self.host_permit().await?;
        self.read_committed(permit, move |reader| reader.head_pause(seat))
            .await
    }

    #[doc(hidden)]
    pub async fn host_permit(&self) -> Result<OwnedSemaphorePermit, BrokerError> {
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

    #[doc(hidden)]
    pub async fn advise<T: Send + 'static>(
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

    /// What `draft` would do; empty when the worker is busy or has no answer.
    /// One is asked at a time: its permit lives until the worker replies, even
    /// past the wait, so drafts never fill the queue.
    pub(crate) async fn combat_draft(&self, draft: CombatDraft) -> Vec<CombatForecast> {
        let Ok(permit) = Self::admit(&self.draft_admission) else {
            return vec![];
        };
        let broker = self.clone();
        let reply = tokio::spawn(async move {
            let _permit = permit;
            broker.call(WorkerCommand::CombatDraft { draft }).await
        });
        match tokio::time::timeout(DRAFT_TIMEOUT, reply).await {
            Ok(Ok(Ok(WorkerReply::CombatDraft { forecast }))) => forecast,
            _ => vec![],
        }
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
    #[doc(hidden)]
    pub fn revoke_reader(&self) {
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
    pub async fn cancel(
        &self,
        seat: u8,
        grant: u32,
        id: &str,
    ) -> Result<Option<WorkerReply>, BrokerError> {
        let receiver = {
            let mut queue = self.queue.lock().map_err(|_| BrokerError::Unavailable)?;
            if queue.dead || queue.stopping {
                return Err(BrokerError::Unavailable);
            }
            let index = queue.requests.iter().position(|item| matches!(&item.command, WorkerCommand::Submit {seat: owner, grant: sent, request} if *owner==seat && *sent==grant && request.command_id==id));
            let Some(index) = index else {
                return Ok(None);
            };
            let mut item = queue
                .requests
                .remove(index)
                .expect("position exists under same lock");
            let WorkerCommand::Submit {
                seat,
                grant,
                request,
            } = item.command
            else {
                unreachable!()
            };
            item.command = WorkerCommand::CancelQueued {
                seat,
                grant,
                request,
            };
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
    #[doc(hidden)]
    pub fn finish(&self) {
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
    #[doc(hidden)]
    pub fn expose_reply(&self, result: Reply, replies: Vec<oneshot::Sender<Reply>>) -> bool {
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
