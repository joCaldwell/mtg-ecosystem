//! Public Worker recovery must prove every prefix, including unchanged States,
//! private publications and an accepted input not yet consumed by the rules.
use mtg_contracts::{Catalog, digest};
use mtg_core::{Answer, Decision, MatchConfig, Observation, PlayerId, Reason};
use mtg_server::{
    protocol::{
        CommandBody, CommandEnvelope, CommandExecutionStatus, Counter, Publication, ResumeState,
        StreamEntry, SubmissionResult,
    },
    worker::{ClockControl, Worker, WorkerPhase},
};
use rusqlite::{Connection, types::ValueRef};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "mtg-recovery-public-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        assert!(!path.exists());
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        if self.0.exists() {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
}
fn catalog() -> Catalog {
    Catalog::read(include_str!(
        "../../../game-engine/tests/fixtures/expected-match-ir.json"
    ))
    .unwrap()
}
fn settle(worker: &mut Worker) {
    for _ in 0..2_000 {
        match worker.host_state().phase {
            WorkerPhase::Running => {
                worker.advance(Instant::now()).unwrap();
            }
            WorkerPhase::Waiting => return,
            ref other => panic!("unexpected finite-prefix phase: {other:?}"),
        }
    }
    panic!("automatic setup bound")
}
fn stream(worker: &Worker, seat: u8) -> Vec<StreamEntry> {
    let mut entries = vec![];
    let mut cursor = 0;
    loop {
        let page = worker
            .stream_page(seat, cursor, 32)
            .unwrap()
            .decode()
            .unwrap();
        cursor = page.next.get();
        entries.extend(page.entries);
        if !page.has_more {
            return entries;
        }
    }
}
fn offered(worker: &Worker) -> Observation {
    for seat in 0..4 {
        let latest = match worker.resume(seat).unwrap().state {
            ResumeState::Available { observation } => Some(*observation),
            _ => None,
        };
        if let Some(observation) = latest
            && observation.decision.is_some()
        {
            return observation;
        }
    }
    panic!("no actual offered decision")
}
/// Commits clock controls until the head ends a six-record proof batch
/// (a no-op tick commits nothing).
fn batch_boundary(worker: &mut Worker) {
    worker.clock(ClockControl::Pause, Instant::now()).unwrap();
    while worker.head().sequence % 6 != 5 {
        worker.clock(ClockControl::Pause, Instant::now()).unwrap();
    }
    worker.clock(ClockControl::Resume, Instant::now()).unwrap();
}
fn submit(worker: &mut Worker, ordinal: u64, answer: Answer) -> (u8, String) {
    let observation = offered(worker);
    let seat = observation.view.viewer.0;
    let request = observation.decision.unwrap();
    let command_id = format!("{ordinal:032x}");
    let envelope = CommandEnvelope {
        protocol_version: 2,
        command_id: command_id.clone(),
        expected_revision: Counter::new(worker.host_state().viewer_cursors[usize::from(seat)]),
        command: CommandBody::Decision {
            token: request.id.clone(),
            answer,
        },
    };
    assert_eq!(
        worker.submit(seat, envelope, Instant::now()).unwrap(),
        SubmissionResult::Accepted {
            command_id: command_id.clone()
        }
    );
    (seat, command_id)
}
fn prefix() -> (Directory, Worker, u8, String) {
    let directory = Directory::new();
    let mut worker = Worker::create(
        &directory.0,
        catalog(),
        MatchConfig::for_profile("commander-foundations-v1", [77; 32], PlayerId(1)).unwrap(),
        "a1",
        Instant::now(),
    )
    .unwrap();
    settle(&mut worker);
    for ordinal in 1..=4 {
        assert!(matches!(
            offered(&worker).decision,
            Some(Decision {
                reason: Reason::OpeningHand { .. },
                ..
            })
        ));
        submit(
            &mut worker,
            ordinal,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
        settle(&mut worker);
    }
    // CR 103.6: every live seat is asked once; none acts here.
    for ordinal in 5..=8 {
        assert!(matches!(
            offered(&worker).decision,
            Some(Decision {
                reason: Reason::OpeningHandAction,
                ..
            })
        ));
        submit(
            &mut worker,
            ordinal,
            Answer::Pick {
                picks: vec![vec![]],
            },
        );
        settle(&mut worker);
    }
    assert!(matches!(
        offered(&worker).decision,
        Some(Decision {
            reason: Reason::Priority,
            ..
        })
    ));
    let state = worker.state_sha256().unwrap();
    for _ in 0..7 {
        worker.clock(ClockControl::Pause, Instant::now()).unwrap();
        worker.clock(ClockControl::Resume, Instant::now()).unwrap();
        assert_eq!(worker.state_sha256().unwrap(), state);
    }
    batch_boundary(&mut worker);
    let (seat, id) = submit(
        &mut worker,
        9,
        Answer::Pick {
            picks: vec![vec![0]],
        },
    );
    assert!(worker.head().sequence > 12);
    assert_eq!(worker.head().sequence % 6, 1, "partial final proof batch");
    assert_eq!(
        worker.command_execution(seat, &id).unwrap().unwrap().status,
        CommandExecutionStatus::Pending
    );
    assert_eq!(worker.host_state().outstanding.len(), 1);
    (directory, worker, seat, id)
}
fn fingerprint(directory: &Path) -> BTreeMap<String, String> {
    let connection = Connection::open(directory.join("match.sqlite3")).unwrap();
    let queries = [
        ("head", "SELECT * FROM head ORDER BY singleton"),
        ("records", "SELECT * FROM records ORDER BY sequence"),
        (
            "commands",
            "SELECT * FROM commands ORDER BY seat,command_id",
        ),
        (
            "execution",
            "SELECT * FROM execution ORDER BY seat,command_id",
        ),
        ("viewer_heads", "SELECT * FROM viewer_heads ORDER BY seat"),
        ("latest", "SELECT * FROM latest ORDER BY seat,kind"),
        (
            "metadata",
            "SELECT * FROM metadata WHERE key!='generation' ORDER BY key",
        ),
    ];
    queries
        .into_iter()
        .map(|(name, sql)| {
            let mut statement = connection.prepare(sql).unwrap();
            let rows = statement
                .query_map([], |row| {
                    (0..row.as_ref().column_count())
                        .map(|index| {
                            Ok(match row.get_ref(index)? {
                                ValueRef::Null => Value::Null,
                                ValueRef::Integer(value) => value.into(),
                                ValueRef::Text(value) => std::str::from_utf8(value).unwrap().into(),
                                other => panic!("unexpected fixture SQL type: {other:?}"),
                            })
                        })
                        .collect::<rusqlite::Result<Vec<Value>>>()
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            (name.into(), digest(&rows).unwrap())
        })
        .collect()
}
fn generation(directory: &Path) -> u64 {
    Connection::open(directory.join("match.sqlite3"))
        .unwrap()
        .query_row(
            "SELECT value FROM metadata WHERE key='generation'",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn full_and_partial_batches_restore_pending_input_and_exact_private_streams() {
    let (directory, worker, seat, id) = prefix();
    let head = worker.head().clone();
    let host = worker.host_state().clone();
    let identity = worker.identity().clone();
    let state = worker.state_sha256().unwrap();
    // A replayed entry knows no animation facts: its events are unknown.
    let streams: [_; 4] = std::array::from_fn(|seat| {
        let mut entries = stream(&worker, seat as u8);
        for entry in &mut entries {
            if let Publication::ViewReplaced { events, .. }
            | Publication::ViewChanged { events, .. } = &mut entry.publication
            {
                *events = None;
            }
        }
        entries
    });
    drop(worker);
    let before = fingerprint(&directory.0);
    let previous_generation = generation(&directory.0);
    let mut recovered = Worker::recover(&directory.0, catalog(), "a1", Instant::now()).unwrap();
    assert_eq!(generation(&directory.0), previous_generation + 1);
    assert_eq!(recovered.head(), &head);
    assert_eq!(recovered.host_state(), &host);
    assert_eq!(recovered.identity(), &identity);
    assert_eq!(recovered.state_sha256().unwrap(), state);
    assert_eq!(fingerprint(&directory.0), before);
    for seat in 0..4 {
        assert_eq!(stream(&recovered, seat), streams[usize::from(seat)]);
    }
    assert_eq!(
        recovered
            .command_execution(seat, &id)
            .unwrap()
            .unwrap()
            .status,
        CommandExecutionStatus::Pending
    );
    settle(&mut recovered);
    assert!(recovered.host_state().outstanding.is_empty());
    assert_eq!(
        recovered
            .command_execution(seat, &id)
            .unwrap()
            .unwrap()
            .status,
        CommandExecutionStatus::ConsumedByRules
    );
    batch_boundary(&mut recovered);
    let head = recovered.head().clone();
    let host = recovered.host_state().clone();
    let state = recovered.state_sha256().unwrap();
    drop(recovered);
    let before = fingerprint(&directory.0);
    let previous_generation = generation(&directory.0);
    let recovered = Worker::recover(&directory.0, catalog(), "a1", Instant::now()).unwrap();
    assert_eq!(generation(&directory.0), previous_generation + 1);
    assert_eq!(recovered.head(), &head);
    assert_eq!(recovered.host_state(), &host);
    assert_eq!(recovered.state_sha256().unwrap(), state);
    assert_eq!(fingerprint(&directory.0), before);
}
