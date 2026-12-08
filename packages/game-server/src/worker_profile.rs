//! Long-game per-phase profile of the hosted worker. Ignored by default; run:
//!
//! ```sh
//! MTG_PROFILE_OUT=DIR sh scripts/engine-env.sh cargo test --locked --release \
//!   -p mtg-server --lib worker::profile -- --ignored --nocapture
//! ```
//!
//! Env: `MTG_PROFILE_OPS` (default 8000 worker operations), `MTG_PROFILE_ATTACKS`
//! (default 0: every attack declaration is empty so the game runs long and
//! boards grow), `MTG_PROFILE_EVERY` (default 25: tick/poll/size sample period).
//! Writes `ops.csv` (one row per worker operation, phase ns columns),
//! `samples.csv` (sizes and poll/tick costs) and `fields-OP.json` (State byte
//! sizes by field) into `MTG_PROFILE_OUT`. Set `TMPDIR` to a disk-backed
//! directory: the store lives under it and tmpfs hides fsync cost.
use super::tests::{catalog, create, now, request};
use super::*;
use std::path::PathBuf;
use std::{collections::BTreeMap, io::BufWriter};

const PHASES: [&str; 11] = [
    "fork",
    "apply_input",
    "advance_rules",
    "observe",
    "view_digest",
    "pub_check",
    "pub_hash",
    "state_digest",
    "record_encode",
    "store_commit",
    "sql_tx_commit",
];

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

struct Counter(u64);
impl Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 += bytes.len() as u64;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn sizes(value: &serde_json::Value, prefix: &str, depth: usize, out: &mut BTreeMap<String, usize>) {
    // Objects by key; short arrays (per-seat rows) by index.
    let children: Vec<(String, &serde_json::Value)> = match value {
        serde_json::Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), v)).collect(),
        serde_json::Value::Array(rows) if rows.len() <= 4 => rows
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        _ => return,
    };
    for (key, child) in children {
        let path = format!("{prefix}{key}");
        out.insert(path.clone(), serde_json::to_vec(child).unwrap().len());
        if let Some(rows) = child.as_array() {
            out.insert(format!("{path}#len"), rows.len());
        }
        if depth > 0 {
            sizes(child, &format!("{path}."), depth - 1, out);
        }
    }
}

/// Bytes this process passed to write(2)/pwrite(2) so far (`wchar`, proc(5)).
fn written() -> u64 {
    fs::read_to_string("/proc/self/io")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("wchar: "))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

fn sql_u64(db: &rusqlite::Connection, sql: &str) -> u64 {
    db.query_row(sql, [], |row| row.get::<_, Option<i64>>(0))
        .unwrap()
        .unwrap_or(0) as u64
}

fn field_report(worker: &Worker, directory: &Path, op: u64) {
    let snapshot: serde_json::Value =
        serde_json::from_str(&worker.game.snapshot().unwrap()).unwrap();
    let mut out = BTreeMap::new();
    sizes(&snapshot, "", 3, &mut out);
    let mut rows = out.into_iter().collect::<Vec<_>>();
    rows.sort_by_key(|row| std::cmp::Reverse(row.1));
    rows.retain(|(key, _)| {
        key.ends_with("#len") || key.starts_with("state.visibility") || key.matches('.').count() < 2
    });
    fs::write(
        directory.join(format!("fields-{op}.json")),
        serde_json::to_string_pretty(&rows).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "long-game profile; run with --release --ignored --nocapture"]
fn profile_long_game() {
    let directory = PathBuf::from(std::env::var("MTG_PROFILE_OUT").expect("MTG_PROFILE_OUT"));
    fs::create_dir_all(&directory).unwrap();
    let max_ops = env_u64("MTG_PROFILE_OPS", 8000);
    let attacks = env_u64("MTG_PROFILE_ATTACKS", 0) != 0;
    let every = env_u64("MTG_PROFILE_EVERY", 25).max(1);
    let catalog = catalog();
    let (temp, mut worker) = create();
    let db = rusqlite::Connection::open_with_flags(
        temp.pod().join("match.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let mut last_view_rowid = 0u64;
    let mut strategy =
        mtg_sim::policy::Strategy::new(&catalog, mtg_sim::policy::Policy::Develop, [0; 4]);
    let mut ops = BufWriter::new(File::create(directory.join("ops.csv")).unwrap());
    let mut samples = BufWriter::new(File::create(directory.join("samples.csv")).unwrap());
    writeln!(
        ops,
        "op,kind,seat,turn,total_ns,{},observe_calls,outbox_rows_added,wchar_bytes",
        PHASES.join(",")
    )
    .unwrap();
    writeln!(
        samples,
        "op,turn,records,outbox_rows,journal_len,trace_len,snapshot_bytes,obs_bytes_max,obs_objects_max,record_bytes,tick_ns,page_ns,resume_ns,execution_ns,empty_page_bytes,empty_page_frame_bytes,resume_bytes,db_bytes,wal_bytes,records_bytes,commands_bytes,execution_bytes,outbox_bytes,viewer_heads_bytes,outbox_view_rows,outbox_view_bytes,outbox_other_rows,outbox_other_bytes,window_view_avg_bytes"
    )
    .unwrap();
    let mut turn = 0u64;
    let mut id = 0u64;
    let mut checkpoints = [500u64, 2000, 4000, 6000].into_iter().peekable();
    crate::phase::take();
    let mut op = 0u64;
    while op < max_ops {
        let rows_before: u64 = worker.host.viewer_cursors.iter().sum();
        let written_before = written();
        let (kind, seat, total) = match worker.host.phase {
            WorkerPhase::Running => {
                let start = Instant::now();
                worker.advance(now(&worker)).unwrap();
                ("advance", 4u8, start.elapsed())
            }
            WorkerPhase::Waiting => {
                let mut found = None;
                for seat in 0..4u8 {
                    let observation = observe(&worker.game, seat).unwrap();
                    if observation.decision.is_some() {
                        found = Some((seat, observation));
                        break;
                    }
                }
                let (seat, observation) = found.expect("waiting worker has a decision");
                turn = observation.view.turn.number;
                let decision = observation.decision.as_ref().unwrap();
                let answer = match (&decision.reason, &decision.shape) {
                    (mtg_core::Reason::Attackers, mtg_core::Shape::Pick { slots, .. })
                        if !attacks =>
                    {
                        Answer::Pick {
                            picks: vec![vec![]; slots.len()],
                        }
                    }
                    _ => strategy.choose(&observation).unwrap(),
                };
                id += 1;
                let input = request(
                    &worker,
                    seat,
                    id,
                    CommandBody::Decision {
                        token: decision.id.clone(),
                        answer,
                    },
                );
                crate::phase::take();
                let start = Instant::now();
                let result = worker.submit(seat, input, now(&worker)).unwrap();
                assert!(
                    matches!(result, SubmissionResult::Accepted { .. }),
                    "policy answer rejected at op {op}: {result:?}"
                );
                ("submit", seat, start.elapsed())
            }
            WorkerPhase::Finished { .. } => break,
            ref phase => panic!("unexpected worker phase {phase:?} at op {op}"),
        };
        let wchar = written() - written_before;
        let rows_added = worker.host.viewer_cursors.iter().sum::<u64>() - rows_before;
        let mut sums = BTreeMap::<&str, u64>::new();
        let mut observe_calls = 0;
        for (name, ns) in crate::phase::take() {
            *sums.entry(name).or_default() += ns;
            observe_calls += u64::from(name == "observe");
        }
        let columns = PHASES
            .iter()
            .map(|name| sums.get(name).copied().unwrap_or(0).to_string())
            .collect::<Vec<_>>()
            .join(",");
        writeln!(
            ops,
            "{op},{kind},{seat},{turn},{},{columns},{observe_calls},{rows_added},{wchar}",
            total.as_nanos()
        )
        .unwrap();
        if op.is_multiple_of(every) {
            // Polling cost as the broker sees it: page (events long-poll),
            // execution lookup, resume (bots, every 100 ms) and the 1 s clock tick.
            let cursor = worker.host.viewer_cursors[0];
            let start = Instant::now();
            let page = worker.stream_page(0, cursor, 32).unwrap();
            let page_ns = start.elapsed().as_nanos();
            assert!(page.entries.is_empty());
            let empty_page_bytes = canonical(&page).unwrap().len();
            let empty_page_frame_bytes = crate::ipc::encode(&crate::ipc::WorkerReply::Page {
                page: Box::new(page),
            })
            .unwrap()
            .len();
            let start = Instant::now();
            worker
                .command_execution(0, &format!("{:032x}", id.max(1)))
                .unwrap();
            let execution_ns = start.elapsed().as_nanos();
            let start = Instant::now();
            let resume = worker.resume(1).unwrap();
            let resume_ns = start.elapsed().as_nanos();
            let resume_bytes = crate::protocol::checked_resume(&resume).unwrap().len();
            let tick_ns = if matches!(worker.host.phase, WorkerPhase::Waiting) {
                crate::phase::take();
                let start = Instant::now();
                worker.clock(ClockControl::Tick, now(&worker)).unwrap();
                let tick = start.elapsed().as_nanos();
                crate::phase::take();
                tick
            } else {
                0
            };
            let mut obs_bytes_max = 0;
            let mut obs_objects_max = 0;
            for seat in 0..4u8 {
                let Ok(observation) = observe(&worker.game, seat) else {
                    continue;
                };
                obs_bytes_max = obs_bytes_max.max(canonical(&observation).unwrap().len());
                obs_objects_max = obs_objects_max.max(observation.view.objects.len());
            }
            let mut snapshot = Counter(0);
            worker.game.write_snapshot(&mut snapshot).unwrap();
            let head = worker.head.sequence;
            let record_bytes = worker
                .store
                .records_after(head - 1, 1)
                .unwrap()
                .first()
                .map(|r| canonical(r).unwrap().len())
                .unwrap_or(0);
            let outbox_rows: u64 = worker.host.viewer_cursors.iter().sum();
            let db_bytes = sql_u64(
                &db,
                "SELECT page_count*page_size FROM pragma_page_count(),pragma_page_size()",
            );
            let wal_bytes = fs::metadata(temp.pod().join("match.sqlite3-wal"))
                .map(|m| m.len())
                .unwrap_or(0);
            let records_bytes = sql_u64(&db, "SELECT sum(length(body)) FROM records");
            let commands_bytes = sql_u64(
                &db,
                "SELECT sum(length(request)+length(result)+length(command_id)) FROM commands",
            );
            let execution_bytes = sql_u64(
                &db,
                "SELECT sum(length(status)+length(command_id)) FROM execution",
            );
            let outbox_bytes = sql_u64(&db, "SELECT sum(length(body)) FROM outbox");
            let viewer_heads_bytes = 4 * 16;
            let kind = "json_extract(body,'$.entries[0].publication.kind')";
            let outbox_view_rows = sql_u64(
                &db,
                &format!("SELECT count(*) FROM outbox WHERE {kind}='view_replaced'"),
            );
            let outbox_view_bytes = sql_u64(
                &db,
                &format!("SELECT sum(length(body)) FROM outbox WHERE {kind}='view_replaced'"),
            );
            let outbox_other_rows = sql_u64(
                &db,
                &format!("SELECT count(*) FROM outbox WHERE {kind}!='view_replaced'"),
            );
            let outbox_other_bytes = sql_u64(
                &db,
                &format!("SELECT sum(length(body)) FROM outbox WHERE {kind}!='view_replaced'"),
            );
            let window_view_avg_bytes = sql_u64(
                &db,
                &format!(
                    "SELECT CAST(avg(length(body)) AS INTEGER) FROM outbox WHERE rowid>{last_view_rowid} AND {kind}='view_replaced'"
                ),
            );
            last_view_rowid = sql_u64(&db, "SELECT max(rowid) FROM outbox");
            writeln!(
                samples,
                "{op},{turn},{head},{outbox_rows},{},{},{},{obs_bytes_max},{obs_objects_max},{record_bytes},{tick_ns},{page_ns},{resume_ns},{execution_ns},{empty_page_bytes},{empty_page_frame_bytes},{resume_bytes},{db_bytes},{wal_bytes},{records_bytes},{commands_bytes},{execution_bytes},{outbox_bytes},{viewer_heads_bytes},{outbox_view_rows},{outbox_view_bytes},{outbox_other_rows},{outbox_other_bytes},{window_view_avg_bytes}",
                worker.game.journal().len(),
                worker.game.trace().records.len(),
                snapshot.0,
            )
            .unwrap();
        }
        if checkpoints.peek().is_some_and(|c| *c == op) {
            checkpoints.next();
            field_report(&worker, &directory, op);
        }
        op += 1;
    }
    field_report(&worker, &directory, op);
    ops.flush().unwrap();
    samples.flush().unwrap();
    eprintln!(
        "profile: {op} ops, turn {turn}, phase {:?}, records {}",
        worker.host.phase, worker.head.sequence
    );
}
