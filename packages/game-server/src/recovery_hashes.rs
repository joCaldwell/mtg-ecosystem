//! Private bounded recovery proof workers. Only immutable AFTER Game snapshots
//! cross threads; SQLite, input decoding and speculative replay stay on main.
use crate::store::Head;
use mtg_core::Game;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
};

#[doc(hidden)]
pub const BATCH_SIZE: usize = 6;
const LANES: usize = 3;

#[doc(hidden)]
pub struct AfterHashJob {
    pub expected: Head,
    pub game: Game,
}
#[doc(hidden)]
pub struct ActualHash {
    pub sequence: u64,
    pub boundary: u64,
    pub digest: Result<String, String>,
}
#[doc(hidden)]
pub enum Processed {
    Complete(ActualHash),
    Disconnected,
}
#[doc(hidden)]
pub type Processor = Arc<dyn Fn(AfterHashJob) -> Processed + Send + Sync>;
#[doc(hidden)]
pub type Task = Box<dyn FnOnce() + Send + 'static>;
#[doc(hidden)]
pub struct Lane {
    #[doc(hidden)]
    pub input: Option<SyncSender<AfterHashJob>>,
    output: Receiver<ActualHash>,
    #[doc(hidden)]
    pub thread: Option<JoinHandle<()>>,
}
#[doc(hidden)]
pub struct AfterHashPool {
    #[doc(hidden)]
    pub lanes: Vec<Lane>,
    #[doc(hidden)]
    pub pending: Vec<Head>,
    #[doc(hidden)]
    pub stopped: bool,
}
#[doc(hidden)]
pub fn actual_hash(job: AfterHashJob) -> Processed {
    Processed::Complete(ActualHash {
        sequence: job.expected.sequence,
        boundary: job.game.rule_boundary(),
        digest: job.game.state_digest(),
    })
}
fn run_lane(input: Receiver<AfterHashJob>, output: SyncSender<ActualHash>, process: Processor) {
    while let Ok(job) = input.recv() {
        let sequence = job.expected.sequence;
        let boundary = job.expected.boundary;
        // Hashing reads an owned frozen snapshot. OnceLock installs a complete
        // canonical byte result atomically; an unwinding initializer installs
        // nothing. A panic is a failed proof, never a missing result or Ready.
        let result = catch_unwind(AssertUnwindSafe(|| process(job))).unwrap_or_else(|_| {
            Processed::Complete(ActualHash {
                sequence,
                boundary,
                digest: Err("recovery after-State hash worker panicked".into()),
            })
        });
        match result {
            Processed::Complete(result) => {
                if output.send(result).is_err() {
                    break;
                }
            }
            Processed::Disconnected => break,
        }
    }
}
impl AfterHashPool {
    #[doc(hidden)]
    pub fn new() -> Result<Self, String> {
        Self::start(Arc::new(actual_hash), |lane, task| {
            thread::Builder::new()
                .name(format!("mtg-recovery-sha-{lane}"))
                .spawn(task)
                .map_err(|_| "recovery hash worker startup failed".into())
        })
    }
    #[doc(hidden)]
    pub fn start(
        process: Processor,
        mut spawn: impl FnMut(usize, Task) -> Result<JoinHandle<()>, String>,
    ) -> Result<Self, String> {
        let mut pool = Self {
            lanes: vec![],
            pending: vec![],
            stopped: false,
        };
        for lane in 0..LANES {
            // At most two jobs per lane in a six-job batch. Results capacity
            // covers BOTH, so shutdown can join without draining or blocking
            // a worker on its result send after a main-thread staging error.
            let (input, receiver) = mpsc::sync_channel(1);
            let (sender, output) = mpsc::sync_channel(2);
            let process = process.clone();
            let task = Box::new(move || run_lane(receiver, sender, process));
            match spawn(lane, task) {
                Ok(thread) => pool.lanes.push(Lane {
                    input: Some(input),
                    output,
                    thread: Some(thread),
                }),
                Err(error) => {
                    drop(input);
                    let _ = pool.shutdown();
                    return Err(error);
                }
            }
        }
        Ok(pool)
    }
    #[doc(hidden)]
    pub fn enqueue(&mut self, job: AfterHashJob) -> Result<(), String> {
        if self.stopped {
            return Err("recovery hash pool already stopped".into());
        }
        if self.pending.len() >= BATCH_SIZE {
            let _ = self.shutdown();
            return Err("recovery hash batch exceeds six proofs".into());
        }
        let lane = self.pending.len() % LANES;
        let expected = job.expected.clone();
        let Some(input) = self.lanes[lane].input.as_ref() else {
            let _ = self.shutdown();
            return Err("recovery hash lane is unavailable".into());
        };
        if input.send(job).is_err() {
            let _ = self.shutdown();
            return Err("recovery hash lane disconnected".into());
        }
        self.pending.push(expected);
        Ok(())
    }
    #[doc(hidden)]
    pub fn barrier(&mut self) -> Result<(), String> {
        if self.stopped {
            return Err("recovery hash pool already stopped".into());
        }
        let result = self.verify_pending();
        if let Err(error) = result {
            let _ = self.shutdown();
            return Err(error);
        }
        self.pending.clear();
        Ok(())
    }
    fn verify_pending(&self) -> Result<(), String> {
        // Lane FIFO plus this ordered drain proves each original sequence,
        // including partial EOF batches. Different-lane completion order may
        // vary, but duplicate/foreign/missing/bad-boundary results cannot pass.
        for (index, expected) in self.pending.iter().enumerate() {
            let actual = self.lanes[index % LANES]
                .output
                .recv()
                .map_err(|_| "recovery hash result missing or disconnected")?;
            if actual.sequence != expected.sequence || actual.boundary != expected.boundary {
                return Err("recovery hash result identity mismatch".into());
            }
            if Some(actual.digest?) != expected.state_sha256 {
                return Err("operation after-State hash mismatch".into());
            }
        }
        Ok(())
    }
    fn shutdown(&mut self) -> Result<(), String> {
        self.stopped = true;
        // Drop ALL senders before the FIRST join. A lane can be idle waiting
        // for input or can own its second queued job. Drain queued work; no
        // error path detaches a thread or silently forgets a proof snapshot.
        for lane in &mut self.lanes {
            lane.input.take();
        }
        let mut panicked = false;
        for lane in &mut self.lanes {
            if let Some(thread) = lane.thread.take() {
                panicked |= thread.join().is_err();
            }
        }
        self.pending.clear();
        if panicked {
            Err("recovery hash worker join failed".into())
        } else {
            Ok(())
        }
    }
    #[doc(hidden)]
    pub fn finish(mut self) -> Result<(), String> {
        self.barrier()?;
        self.shutdown()
    }
}
impl Drop for AfterHashPool {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
