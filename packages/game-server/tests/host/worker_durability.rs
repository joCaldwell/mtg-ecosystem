//! Worker durability, resume, clock, event paging, snapshot/tail recovery, cancellation and branch tests.
#[allow(dead_code)]
#[path = "../../src/ipc/halt.rs"]
mod halt;
use crate::worker_support::{
    catalog, command_status, create, decision, keep, mutate_record, now, pause_and_resume, request,
    scripted_answer, settle,
};
use mtg_contracts::canonical;
use mtg_core::{Answer, Budget, CoreInputIdentity, PlayerId};
use mtg_server::ipc::{WorkerErrorCode, WorkerReply};
use mtg_server::protocol::{
    CommandBody, CommandExecutionStatus, Counter, ExecutionStatus, Publication, RejectionReason,
    RulesResult, SubmissionResult,
};
use mtg_server::start::MatchStart;
use mtg_server::worker::*;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::PermissionsExt,
    path::Path,
    time::{Duration, Instant},
};
#[test]
fn seat_resume_is_committed_pure_private_and_survives_recovery() {
    use mtg_server::protocol::{ResumeState, resume_schema};
    let (temp, mut worker) = create();
    assert!(matches!(
        worker.resume(0).unwrap().state,
        ResumeState::Pending
    ));
    assert!(worker.resume(4).is_err());
    settle(&mut worker);
    let head = worker.head.clone();
    let host = worker.host.clone();
    let snapshot = worker.game.snapshot().unwrap();
    let validator = jsonschema::draft7::options()
        .build(&serde_json::to_value(resume_schema()).unwrap())
        .unwrap();
    for seat in 0..4 {
        let resume = worker.resume(seat).unwrap();
        assert_eq!(resume.next.get(), host.viewer_cursors[usize::from(seat)]);
        assert_eq!(resume.viewer, PlayerId(seat));
        assert_eq!(resume.match_id, "a1");
        assert!(resume.lifecycle.is_none());
        assert!(resume.outcome.is_none());
        let ResumeState::Available { observation } = &resume.state else {
            panic!("expected committed view")
        };
        assert_eq!(**observation, observe(&worker.game, seat).unwrap());
        for object in &observation.view.objects {
            if matches!(object.zone, mtg_core::Zone::Hand { .. }) {
                assert_eq!(object.owner, PlayerId(seat));
            }
        }
        validator
            .validate(&serde_json::to_value(&resume).unwrap())
            .unwrap();
        assert_eq!(
            worker
                .stream_page(seat, resume.next.get(), 32)
                .unwrap()
                .entries,
            0
        );
    }
    assert_eq!(head, worker.head);
    assert_eq!(host, worker.host);
    assert_eq!(snapshot, worker.game.snapshot().unwrap());
    let (seat, _) = decision(&worker);
    let before = worker.resume(seat).unwrap();
    let ResumeState::Available { observation } = &before.state else {
        panic!("expected the pending decision");
    };
    assert!(observation.decision.is_some());
    assert!(
        !observation
            .decision_context
            .as_ref()
            .unwrap()
            .candidates
            .is_empty()
    );
    worker.clock(ClockControl::Pause, now(&worker)).unwrap();
    let paused = worker.resume(seat).unwrap();
    assert_eq!(before.state, paused.state);
    assert_eq!(paused.next.get(), before.next.get() + 1);
    assert_eq!(paused.lifecycle, Some(ExecutionStatus::ResourcePaused));
    assert!(paused.outcome.is_none());
    drop(worker);
    let worker = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
    assert_eq!(paused, worker.resume(seat).unwrap());
}
#[test]
fn clock_debits_only_offered_ready_seat_per_decision_and_expiry_is_not_a_magic_outcome() {
    let (temp, mut worker) = create();
    settle(&mut worker);
    // Every opening hand spends 10 s; the next decision starts a full budget.
    for id in 1..=4 {
        let (seat, input) = keep(&worker, id);
        worker
            .flush_clock(now(&worker) + Duration::from_secs(10))
            .unwrap();
        assert_eq!(
            worker.host.remaining_ns[usize::from(seat)],
            DECISION_CLOCK_NS - 10_000_000_000
        );
        worker.submit(seat, input, now(&worker)).unwrap();
        settle(&mut worker);
    }
    let (seat, _) = decision(&worker);
    let index = usize::from(seat);
    assert_eq!(worker.host.remaining_ns[index], DECISION_CLOCK_NS);
    let before_sha = worker.state_sha256().unwrap();
    let before_cursor = worker.host.viewer_cursors;
    let before_left = worker.host.remaining_ns;
    let head = worker.head.clone();
    // A tick that changes no phase writes nothing; the next committed
    // operation, or a planned stop, records its elapsed time.
    worker
        .clock(ClockControl::Tick, now(&worker) + Duration::from_secs(10))
        .unwrap();
    assert_eq!(worker.head, head);
    assert_eq!(worker.host.remaining_ns, before_left);
    worker
        .flush_clock(now(&worker) + Duration::from_secs(10))
        .unwrap();
    assert_eq!(worker.head.sequence, head.sequence + 1);
    for (other, (left, before)) in worker.host.remaining_ns.iter().zip(before_left).enumerate() {
        assert_eq!(
            *left,
            before - if other == index { 10_000_000_000 } else { 0 }
        );
    }
    assert_eq!(worker.host.viewer_cursors, before_cursor);
    assert_eq!(worker.state_sha256().unwrap(), before_sha);
    worker.clock(ClockControl::Pause, now(&worker)).unwrap();
    let left = worker.host.remaining_ns;
    worker
        .clock(ClockControl::Tick, now(&worker) + Duration::from_secs(3600))
        .unwrap();
    assert_eq!(worker.host.remaining_ns, left);
    worker.clock(ClockControl::Resume, now(&worker)).unwrap();
    worker
        .clock(ClockControl::Tick, now(&worker) + Duration::from_secs(1800))
        .unwrap();
    assert_eq!(worker.host.remaining_ns[index], 0);
    assert!(matches!(
        worker.host.phase,
        WorkerPhase::Paused {
            reason: PauseReason::ClockExpired
        }
    ));
    assert_eq!(worker.state_sha256().unwrap(), before_sha);
    // The lifecycle reads the expired seat from the committed head.
    let db = rusqlite::Connection::open(temp.pod().join("match.sqlite3")).unwrap();
    let record = mtg_server::store::head_record(&db).unwrap().unwrap();
    assert!(head_pause(&record, index).unwrap().clock_expired);
    assert!(!head_pause(&record, (index + 1) % 4).unwrap().clock_expired);
    drop(db);
    for seat in 0..4u8 {
        assert!(
            worker
                .stream_page(seat, 0, 32)
                .unwrap()
                .decode()
                .unwrap()
                .entries
                .iter()
                .all(|entry| !matches!(entry.publication, Publication::Outcome { .. }))
        );
    }
    let state = worker.host.clone();
    drop(worker);
    let mut recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
    assert_eq!(recovered.host, state);
    assert!(
        recovered
            .clock(ClockControl::Resume, now(&recovered))
            .is_err()
    );
}
#[test]
fn events_page_from_memory_and_an_old_cursor_gets_the_latest_publications() {
    let (temp, mut worker) = create();
    settle(&mut worker);
    // Each pause and resume publishes a lifecycle entry to every seat.
    let burst = |worker: &mut Worker, n| {
        for _ in 0..n {
            worker.clock(ClockControl::Pause, now(worker)).unwrap();
            worker.clock(ClockControl::Resume, now(worker)).unwrap();
        }
        worker.clock(ClockControl::Pause, now(worker)).unwrap();
    };
    // A reader far behind a burst (bots finishing a game) still pages
    // every entry from memory; replaying records after the last snapshot
    // (none here) rebuilds the same ring.
    burst(&mut worker, 20);
    let head = worker.host.viewer_cursors[0];
    let pages = |worker: &Worker| {
        [head - 38, head - 3]
            .map(|after| worker.stream_page(0, after, 32).unwrap().decode().unwrap())
    };
    let before = pages(&worker);
    assert_eq!(before[0].entries[0].cursor.get(), head - 37);
    assert_eq!(before[0].entries.len(), 32);
    assert!(before[0].has_more);
    assert_eq!(before[1].entries.len(), 3);
    drop(worker);
    let mut worker = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
    assert_eq!(pages(&worker), before);
    // Cursors older than the ring skip to the latest publication of each kind.
    worker.recent.budget = 0;
    worker.clock(ClockControl::Resume, now(&worker)).unwrap();
    burst(&mut worker, 2);
    let head = worker.host.viewer_cursors[0];
    let (_, stored) = worker.store.latest_entries(0).unwrap();
    assert!(matches!(
        stored.as_slice(),
        [
            mtg_server::protocol::StreamEntry {
                publication: Publication::ViewReplaced { .. },
                ..
            },
            mtg_server::protocol::StreamEntry {
                cursor,
                publication: Publication::Lifecycle { .. },
            },
        ] if cursor.get() == head
    ));
    for (after, latest) in [(0, &stored[..]), (head - 3, &stored[1..])] {
        let page = worker.stream_page(0, after, 32).unwrap().decode().unwrap();
        assert_eq!(page.entries, latest);
        assert_eq!(page.next.get(), head);
        assert!(!page.has_more);
    }
}
#[test]
fn snapshot_and_tail_recovery_matches_a_full_replay() {
    use mtg_core::PayAnswer::Finish;
    use mtg_server::policy::Scripted;
    let (temp, mut worker) = create();
    worker.set_automation(crate::support::seats("bot,bot,bot,bot"));
    while worker.snapshot_sequence == 0 {
        worker
            .step(now(&worker), |w, at| match w.host.phase {
                WorkerPhase::Running => w.advance(at),
                _ => Ok(ExecutionStatus::Waiting),
            })
            .unwrap();
    }
    // Snapshot at Pay::Finish, then replay an advance with unchanged views.
    worker.set_automation(crate::support::seats("person,person,person,person"));
    let (mut policy, mut id) = (Scripted::default(), 1u64);
    let (seat, body) = loop {
        let (seat, dec) = decision(&worker);
        let obs = observe(&worker.game, seat).unwrap();
        let answer = scripted_answer(seat, &obs, &mut policy, id);
        let finish = matches!(answer, Answer::Pay { pay: Finish { .. } });
        let body = CommandBody::Decision {
            token: dec.id,
            answer,
        };
        if worker.head.sequence >= worker.snapshot_sequence + 64 && finish {
            break (seat, body);
        }
        let req = request(&worker, seat, id, body);
        worker.submit(seat, req, now(&worker)).unwrap();
        worker.advance(now(&worker)).unwrap();
        id += 1;
    };
    worker.step(now(&worker), pause_and_resume).unwrap();
    let req = request(&worker, seat, id, body);
    worker.submit(seat, req, now(&worker)).unwrap();
    let before = worker.host.viewer_cursors;
    worker.advance(now(&worker)).unwrap();
    assert!((0..4).any(|s| worker.host.viewer_cursors[s] == before[s]));
    drop(worker);
    let state = |w: Worker| {
        let latest: Vec<_> = (0..4)
            .map(|s| w.recent.latest_entries(s).unwrap())
            .collect();
        (w.head, w.host, w.game.state_digest().unwrap(), latest)
    };
    let recover = || Worker::recover(&temp.pod(), catalog(), "a1", Instant::now());
    let snapshot = recover().unwrap();
    assert_eq!(snapshot.snapshot_sequence + 2, snapshot.head.sequence);
    let snapshot = state(snapshot);
    let db = rusqlite::Connection::open(temp.pod().join("match.sqlite3")).unwrap();
    db.execute("UPDATE snapshot SET sequence=sequence-1", [])
        .unwrap();
    assert!(recover().is_err());
    db.execute("DELETE FROM snapshot", []).unwrap();
    assert_eq!(state(recover().unwrap()), snapshot);
}
#[test]
fn exact_recovery_rejects_version_operation_hash_host_and_checkpoint_corruption() {
    for mutate in [
        (|v: &mut serde_json::Value| v["record"]["worker_record_version"] = (VERSION + 1).into())
            as fn(&mut serde_json::Value),
        |v| v["record"]["action"]["operation"]["budget"] = 65.into(),
        |v| v["before_state_sha256"] = "0".repeat(64).into(),
        |v| v["record"]["after_host"]["remaining_ns"][0] = 1.into(),
        |v| v["record"]["extra_private_override"] = true.into(),
    ] {
        let (temp, mut worker) = create();
        worker.advance(now(&worker)).unwrap();
        drop(worker);
        mutate_record(&temp.pod(), mutate);
        assert!(Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).is_err());
    }
    let (temp, worker) = create();
    drop(worker);
    let mut file = OpenOptions::new()
        .append(true)
        .open(temp.pod().join("checkpoint0.json"))
        .unwrap();
    file.write_all(b" ").unwrap();
    drop(file);
    assert!(Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).is_err());
}
#[test]
fn failed_transaction_never_publishes_candidate_or_acknowledges_input() {
    let (temp, mut worker) = create();
    settle(&mut worker);
    let (seat, input) = keep(&worker, 4);
    let head = worker.head.clone();
    let cursors = worker.host.viewer_cursors;
    let db = rusqlite::Connection::open(temp.pod().join("match.sqlite3")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_record BEFORE INSERT ON records BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    let reason = worker
        .submit(seat, input.clone(), now(&worker))
        .unwrap_err();
    assert!(worker.halted);
    assert_eq!(
        halt::failure(&temp.pod(), &reason),
        WorkerReply::Error {
            code: WorkerErrorCode::Unavailable
        }
    );
    let note = temp.pod().join(halt::FILE);
    assert!(fs::read_to_string(&note).unwrap().contains("injected"));
    let mode = fs::metadata(&note).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(worker.head, head);
    assert_eq!(worker.state_sha256().ok(), head.state_sha256);
    assert!(worker.game.journal().is_empty());
    assert_eq!(worker.host.viewer_cursors, cursors);
    db.execute_batch("DROP TRIGGER fail_record;").unwrap();
    drop(db);
    drop(worker);
    let mut recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
    assert!(matches!(
        recovered.submit(seat, input, now(&recovered)).unwrap(),
        SubmissionResult::Accepted { .. }
    ));
}
#[test]
fn actual_concession_terminal_result_publishes_once_to_every_seat() {
    let (_temp, mut worker) = create();
    settle(&mut worker);
    for seat in 1..4u8 {
        let input = request(&worker, seat, 10 + u64::from(seat), CommandBody::Concede);
        assert!(matches!(
            worker.submit(seat, input, now(&worker)).unwrap(),
            SubmissionResult::Accepted { .. }
        ));
    }
    settle(&mut worker);
    assert_eq!(
        worker.host.phase,
        WorkerPhase::Finished {
            result: RulesResult::Win {
                player: PlayerId(0)
            }
        }
    );
    for seat in 0..4u8 {
        let page = worker.stream_page(seat, 0, 32).unwrap().decode().unwrap();
        assert_eq!(
            page.entries
                .iter()
                .filter(|entry| matches!(
                    entry.publication,
                    Publication::Outcome {
                        result: RulesResult::Win {
                            player: PlayerId(0)
                        }
                    }
                ))
                .count(),
            1
        );
    }
    let head = worker.head.clone();
    assert_eq!(
        worker.advance(now(&worker)).unwrap(),
        ExecutionStatus::Finished
    );
    assert_eq!(worker.head, head);
}
#[test]
fn queued_cancel_is_durable_immutable_and_never_applies_core_input() {
    let (temp, mut worker) = create();
    settle(&mut worker);
    let (seat, mut input) = keep(&worker, 50);
    // Cancellation is host-only and precedes viewer freshness/core validation.
    input.expected_revision = Counter::new(0);
    let before = worker.head.clone();
    let journal = worker.game.journal().clone();
    let cursor = worker.host.viewer_cursors;
    let result = worker
        .cancel_queued(seat, input.clone(), now(&worker) + Duration::from_secs(7))
        .unwrap();
    assert_eq!(
        result,
        SubmissionResult::Rejected {
            command_id: input.command_id.clone(),
            reason: RejectionReason::Cancelled,
        }
    );
    assert_eq!(worker.head.boundary, before.boundary);
    assert_eq!(worker.head.state_sha256, before.state_sha256);
    assert_eq!(worker.game.journal(), &journal);
    assert_eq!(worker.host.viewer_cursors, cursor);
    for (other, remaining) in worker.host.remaining_ns.iter().enumerate() {
        assert_eq!(
            *remaining,
            DECISION_CLOCK_NS
                - if other == usize::from(seat) {
                    7_000_000_000
                } else {
                    0
                }
        );
    }
    let host = worker.host.clone();
    let head = worker.head.clone();
    drop(worker);
    let mut recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
    assert_eq!(recovered.host, host);
    assert_eq!(recovered.head, head);
    assert_eq!(
        recovered
            .submit(seat, input.clone(), now(&recovered))
            .unwrap(),
        result
    );
    assert_eq!(
        recovered
            .cancel_queued(seat, input.clone(), now(&recovered))
            .unwrap(),
        result
    );
    assert_eq!(recovered.head, head);
    assert_eq!(recovered.game.journal(), &journal);
    let mut conflicting = input;
    conflicting.command = CommandBody::Concede;
    assert!(
        recovered
            .cancel_queued(seat, conflicting.clone(), now(&recovered))
            .is_err()
    );
    assert!(
        recovered
            .submit(seat, conflicting, now(&recovered))
            .is_err()
    );
    assert_eq!(recovered.head, head);
}
#[test]
fn execution_stays_pending_until_exact_consumption_and_survives_recovery() {
    let (temp, mut worker) = create();
    settle(&mut worker);
    assert_eq!(
        worker.host.phase.execution_status(),
        ExecutionStatus::Waiting
    );
    let (seat, input) = keep(&worker, 60);
    worker.submit(seat, input.clone(), now(&worker)).unwrap();
    assert_eq!(
        command_status(&worker, seat, &input),
        CommandExecutionStatus::Pending
    );
    assert_eq!(worker.host.outstanding.len(), 1);
    let pending = worker.host.outstanding[0].clone();
    assert!(
        matches!(pending.identity, CoreInputIdentity::Decision {journal_ordinal:0,player,..} if player == PlayerId(seat))
    );
    drop(worker);
    let mut recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
    assert_eq!(
        command_status(&recovered, seat, &input),
        CommandExecutionStatus::Pending
    );
    assert_eq!(recovered.host.outstanding, [pending]);
    let mut reference = recovered.game.fork();
    reference.advance(Budget::new(QUANTUM));
    recovered.advance(now(&recovered)).unwrap();
    assert_eq!(
        recovered.state_sha256().unwrap(),
        reference.state_digest().unwrap()
    );
    assert_eq!(
        command_status(&recovered, seat, &input),
        CommandExecutionStatus::ConsumedByRules
    );
    assert!(recovered.host.outstanding.is_empty());
    let head = recovered.head.clone();
    assert!(matches!(
        recovered
            .submit(seat, input.clone(), now(&recovered))
            .unwrap(),
        SubmissionResult::Accepted { .. }
    ));
    assert_eq!(recovered.head, head);
    drop(recovered);
    let recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
    assert_eq!(
        command_status(&recovered, seat, &input),
        CommandExecutionStatus::ConsumedByRules
    );
    assert!(recovered.host.outstanding.is_empty());
    assert!(
        recovered
            .command_execution((seat + 1) % 4, &input.command_id)
            .unwrap()
            .is_none()
    );
}
#[test]
fn recovery_rejects_forged_consumption_facts_and_execution_dispositions() {
    for mutation in 0..4 {
        let (temp, mut worker) = create();
        settle(&mut worker);
        let (seat, input) = keep(&worker, 66);
        worker.submit(seat, input.clone(), now(&worker)).unwrap();
        worker.advance(now(&worker)).unwrap();
        drop(worker);
        let db = rusqlite::Connection::open(temp.pod().join("match.sqlite3")).unwrap();
        if mutation == 3 {
            db.execute(
                "UPDATE execution SET status=?1 WHERE seat=?2 AND command_id=?3",
                rusqlite::params![
                    canonical(&CommandExecutionStatus::Pending).unwrap(),
                    seat,
                    input.command_id
                ],
            )
            .unwrap();
        } else {
            let (seq, body): (i64, String) = db
                .query_row(
                    "SELECT sequence,body FROM records ORDER BY sequence DESC LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            let mut v: serde_json::Value = serde_json::from_str(&body).unwrap();
            match mutation {
                0 => v["record"]["action"]["operation"]["processed"] = serde_json::json!([]),
                1 => {
                    v["record"]["action"]["operation"]["processed"][0]["cause"] =
                        "departure_step".into()
                }
                2 => {
                    v["record"]["execution_updates"][0]["status"] =
                        serde_json::json!({"status":"discarded_by_departure"})
                }
                _ => unreachable!(),
            }
            db.execute(
                "UPDATE records SET body=?1 WHERE sequence=?2",
                rusqlite::params![canonical(&v).unwrap(), seq],
            )
            .unwrap();
        }
        drop(db);
        assert!(
            Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).is_err(),
            "mutation {mutation}"
        );
    }
}
#[test]
fn branch_forks_verified_decision_through_lifecycle_and_recovers() {
    use mtg_server::{
        lifecycle::{check, private_dir},
        protocol::{AutopilotRequest, PassStops, StackRule},
        registry::MatchRegistry,
        worker::{BranchRequest, branch},
    };
    let root = crate::support::TempDir::new("mtg-branch");
    let (src_id, dst_id, bad_id) = ("1".repeat(32), "2".repeat(32), "3".repeat(32));
    let (src_root, dst_root, bad_root) = (
        root.0.join(&src_id),
        root.0.join(&dst_id),
        root.0.join(&bad_id),
    );
    private_dir(&src_root).unwrap();
    let mut binding = crate::lifecycle_and_reader::lifecycle::binding();
    binding.id = src_id.clone();
    let profile = mtg_core::match_profile(&binding.profile).unwrap();
    let cat = profile.catalog();
    let cfg = MatchStart::from(
        mtg_core::MatchConfig::for_profile(&profile.name, [7u8; 32], PlayerId(0)).unwrap(),
    );
    for (name, body) in [
        ("binding.json", canonical(&binding).unwrap()),
        ("config.json", canonical(&cfg).unwrap()),
        ("owner.lock", String::new()),
    ] {
        fs::write(src_root.join(name), body).unwrap();
        fs::set_permissions(src_root.join(name), fs::Permissions::from_mode(0o600)).unwrap();
    }
    let mut reg = MatchRegistry::open(&src_root.join("registry")).unwrap();
    let item = reg
        .create(
            &src_id,
            cat,
            &cfg,
            &src_root.join("operator.json"),
            |d, c, g| Worker::create(d, c.clone(), g.clone(), &src_id, Instant::now()).map(|_| ()),
        )
        .unwrap();
    drop(reg);
    let open =
        |dir: &Path, id: &str| Worker::recover(dir, cat.clone(), id, Instant::now()).unwrap();
    let send =
        |w: &mut Worker, s: u8, n: u64, body| w.submit(s, request(w, s, n, body), now(w)).unwrap();
    let empty = PassStops {
        own: vec![],
        others: vec![],
        stack: StackRule::Others,
        attacked: false,
        idle: true,
        full: false,
        yields: vec![],
        rules: vec![],
        answers: vec![],
        mutes: vec![],
    };
    let pilot = |stops, answer| AutopilotRequest {
        protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
        stops,
        answer,
        pay: None,
    };
    let mk_req = |id: &str, c, tok| BranchRequest {
        version: 1,
        target_id: id.into(),
        human_origin: binding.human_origin.clone(),
        cursor: Counter::new(c),
        decision_token: tok,
    };
    let mut w = open(&item.worker_directory, &src_id);
    w.set_automation(crate::support::seats("person,bot,bot,bot"));
    while w.automate().unwrap() {}
    let (_, keep_cmd) = keep(&w, 1);
    w.submit(0, keep_cmd, now(&w)).unwrap();
    let (mut auto_loc, mut chosen) = (None, None);
    for step in 0..40u64 {
        while w.automate().unwrap() {}
        let Some(obs) = observe(&w.game, 0).ok().filter(|o| o.decision.is_some()) else {
            break;
        };
        let offer = obs.decision.unwrap();
        if auto_loc.is_none()
            && obs.view.setup.is_none()
            && matches!(offer.reason, mtg_core::Reason::Priority)
        {
            let c = w.host.viewer_cursors[0];
            w.set_autopilot(0, pilot(Some(empty.clone()), Some(offer.id.clone())))
                .unwrap();
            while w.automate().unwrap() {}
            if w.open_decision(0).as_ref() != Some(&offer.id) {
                auto_loc = Some((c, offer.id));
                w.set_autopilot(0, pilot(None, None)).unwrap();
                continue;
            }
        }
        let legal: Vec<_> = (0..offer.candidates.len())
            .map(|i| Answer::Pick {
                picks: vec![vec![i as u32]],
            })
            .filter(|a| offer.check(a).is_ok())
            .collect();
        if obs.view.setup.is_none() && legal.len() >= 2 {
            let view_c = w.host.viewer_cursors[0];
            w.clock(ClockControl::Pause, now(&w)).unwrap();
            w.clock(ClockControl::Resume, now(&w)).unwrap();
            let post_c = w.host.viewer_cursors[0];
            assert!(post_c > view_c);
            chosen = Some((view_c, post_c, offer.id.clone(), legal[1].clone()));
            send(
                &mut w,
                0,
                100 + step,
                CommandBody::Decision {
                    token: offer.id,
                    answer: legal[0].clone(),
                },
            );
            break;
        }
        let ans = mtg_server::policy::alternatives(&offer)
            .into_iter()
            .next()
            .unwrap();
        send(
            &mut w,
            0,
            200 + step,
            CommandBody::Decision {
                token: offer.id,
                answer: ans,
            },
        );
    }
    let (view_c, resume_c, tok, alt_ans) = chosen.expect("recorded human choice");
    for s in 1..=3u8 {
        send(&mut w, s, 500 + u64::from(s), CommandBody::Concede);
    }
    while w.automate().unwrap() {}
    assert!(matches!(w.host.phase, WorkerPhase::Finished { .. }));
    let (src_head, src_bind, src_op) = (
        w.head.clone(),
        fs::read(src_root.join("binding.json")).unwrap(),
        fs::read(src_root.join("operator.json")).unwrap(),
    );
    drop(w);
    for (c, t) in [
        (view_c, mtg_core::DecisionToken("v0-d999999".into())),
        (view_c + 999, tok.clone()),
    ]
    .into_iter()
    .chain(auto_loc)
    {
        assert!(
            mtg_server::worker::branch(&src_root, &bad_root, mk_req(&bad_id, c, t)).is_err()
                && !bad_root.exists()
        );
    }
    // Branch via post-lifecycle resume cursor, verify ordinary lifecycle binding/registry/seat export,
    // hold against auto-pass stops, diverge on alternate choice, recover, reject practice-of-practice, and keep source intact.
    let out = branch(&src_root, &dst_root, mk_req(&dst_id, resume_c, tok.clone())).unwrap();
    assert!(
        out.initial_boundary > 0
            && fs::metadata(&dst_root).unwrap().permissions().mode() & 0o777 == 0o700
    );
    assert_ne!(fs::read(dst_root.join("operator.json")).unwrap(), src_op);
    let mut dst_binding = binding.clone();
    dst_binding.id = dst_id.clone();
    assert!(cfg.same_but_seed(&check(&dst_binding).unwrap(), true));
    let dst_reg = MatchRegistry::open(&dst_root.join("registry")).unwrap();
    let [dst_item] = dst_reg.load_all_matches().unwrap().try_into().ok().unwrap();
    assert_eq!(
        (&dst_item.match_id, &dst_item.metadata.catalog_sha256),
        (&dst_id, &out.catalog_sha256)
    );
    dst_reg
        .export_seat(
            &dst_id,
            0,
            &dst_binding.human_origin,
            &dst_root.join("operator.json"),
            &dst_root.join("seat-0.json"),
        )
        .unwrap();
    assert_eq!(
        fs::metadata(dst_root.join("seat-0.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    drop(dst_reg);
    let mut p = Worker::open(
        &dst_item.worker_directory,
        cat.clone(),
        cfg.clone(),
        &dst_id,
        Instant::now(),
    )
    .unwrap();
    p.set_automation(crate::support::seats("person,bot,bot,bot"));
    while p.automate().unwrap() {}
    p.set_autopilot(0, pilot(Some(empty), None)).unwrap();
    assert!(p.autopilot_status(0).unwrap().open.is_none());
    while p.automate().unwrap() {}
    assert_eq!(p.open_decision(0).as_ref(), Some(&tok));
    send(
        &mut p,
        0,
        9001,
        CommandBody::Decision {
            token: tok.clone(),
            answer: alt_ans,
        },
    );
    while p.automate().unwrap() {}
    let diverged = p.head.clone();
    assert!(diverged.sequence > 1 && diverged.boundary >= out.initial_boundary);
    drop(p);
    assert_eq!(open(&dst_item.worker_directory, &dst_id).head, diverged);
    assert!(branch(&dst_root, &bad_root, mk_req(&bad_id, 1, tok)).is_err() && !bad_root.exists());
    assert_eq!(fs::read(src_root.join("binding.json")).unwrap(), src_bind);
    assert_eq!(open(&item.worker_directory, &src_id).head, src_head);
}
