//! Match lifecycle fences, worker process bridge, fail-closed recovery hashes, committed resume reader and registry tests.
pub(crate) mod lifecycle {
    use mtg_core::match_profile;
    use mtg_server::lifecycle::*;
    use mtg_server::policy::SeatMode;
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        sync::atomic::{AtomicBool, Ordering},
    };

    pub(crate) fn binding() -> Binding {
        let p = match_profile("commander-foundations-v1").unwrap();
        Binding {
            version: 1,
            generation: 0,
            id: "a".repeat(32),
            profile: p.name.clone(),
            engine_build_id: mtg_server::ENGINE_BUILD.id.into(),
            server_build_id: mtg_server::SERVER_BUILD_ID.clone(),
            catalog_sha256: p.catalog_sha256.clone(),
            deck_sha256: "b".repeat(64),
            start: BindingStart::Decks {
                format: mtg_contracts::format::FormatId::of_fixed_profiles(),
                decks: p.decks.clone(),
                modes: [vec![SeatMode::Person], vec![SeatMode::Bot; 3]].concat(),
                looks: Default::default(),
                starting_player: None,
            },
            human_origin: "http://127.0.0.1:8787".into(),
        }
    }
    #[test]
    fn lifecycle_exact_identity_and_whole_pod_admission() {
        assert!(check(&binding()).is_ok());
        let mut b = binding();
        b.engine_build_id.push('0');
        assert!(check(&b).is_err());
        let mut b = binding();
        b.server_build_id.push('0');
        assert!(check(&b).is_err());
        let mut b = binding();
        b.catalog_sha256.push('0');
        assert!(check(&b).is_err());
        let mut b = binding();
        let BindingStart::Decks { decks, .. } = &mut b.start else {
            unreachable!()
        };
        decks[3].cards[0].count = 0;
        assert!(check(&b).is_err());
        let mut b = binding();
        b.id = "../bad".into();
        assert!(check(&b).is_err());
    }
    #[test]
    fn lifecycle_draws_who_goes_first_and_a_restart_accepts_it() {
        let first = check(&binding()).unwrap();
        let mut starters = std::collections::BTreeSet::from([first.starting_player()]);
        for _ in 0..64 {
            let next = check(&binding()).unwrap();
            assert!(first.same_but_seed(&next, true));
            starters.insert(next.starting_player());
        }
        assert_eq!(starters.len(), first.decks().len());
        // A start that names the player keeps to it; a retry naming another isn't the same match.
        let named = |seat| {
            let mut b = binding();
            let BindingStart::Decks {
                starting_player, ..
            } = &mut b.start
            else {
                unreachable!()
            };
            *starting_player = Some(mtg_core::PlayerId(seat));
            check(&b)
        };
        let second = named(2).unwrap();
        assert_eq!(second.starting_player(), mtg_core::PlayerId(2));
        assert!(second.same_but_seed(&named(2).unwrap(), false));
        assert!(!second.same_but_seed(&named(1).unwrap(), false));
        assert!(named(4).is_err());
    }
    #[test]
    fn lifecycle_stop_generations_fence_old_ensure_but_allow_explicit_recovery() {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).unwrap();
        let path = std::env::temp_dir().join(format!(
            "mtg-lifecycle-fence-{}",
            bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
        ));
        private_dir(&path).unwrap();
        let alive = AtomicBool::new(true);
        assert!(!fenced(&path, &alive, 0));
        stop(&path).unwrap();
        assert!(fenced(&path, &alive, 0));
        assert!(!fenced(&path, &alive, 1));
        stop(&path).unwrap();
        assert!(fenced(&path, &alive, 1));
        assert!(!fenced(&path, &alive, 2));
        alive.store(false, Ordering::SeqCst);
        assert!(fenced(&path, &alive, 2));
        assert_eq!(
            fs::metadata(path.join("generation.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

mod process {
    use mtg_server::process::*;
    use mtg_server::{
        ipc::{self, WorkerReady},
        protocol::ExecutionStatus,
    };
    use std::time::Duration;

    #[test]
    fn timeouts_and_property_mismatches_fail_closed() {
        assert_eq!(duration(Duration::ZERO), Err(BridgeError::InvalidTimeout));
        assert_eq!(
            duration(Duration::from_secs(121)),
            Err(BridgeError::InvalidTimeout)
        );
        assert!(duration(MAX_TIMEOUT).is_ok());
        let ready = WorkerReady {
            identity: ipc::WorkerIdentity {
                match_id: "a1".into(),
                engine_build_id: "a".repeat(64),
                server_build_id: "b".repeat(64),
                catalog_sha256: "b".repeat(64),
                profile_sha256: "c".repeat(64),
            },
            pid: 123,
            limits: ipc::KernelLimits {
                cgroup: "/not-a-real-worker".into(),
                memory_max: ipc::MEMORY_MAX,
                memory_swap_max: 0,
                tasks_max: 32,
            },
            status: ExecutionStatus::Running,
            heads: [0; 4].into(),
            handed: vec![],
            read: mtg_server::store::ReadDescriptor {
                generation: 1,
                bootstrap_sha256: "a".repeat(64),
            },
        };
        for properties in [
            "MemoryMax=4294967296\n",
            "MemoryMax=1\nMemorySwapMax=0\nTasksMax=32\nMainPID=123\nControlGroup=/not-a-real-worker\n",
            "MemoryMax=1\nMemoryMax=1\n",
        ] {
            assert_eq!(
                verify_properties(properties, &ready),
                Err(BridgeError::Isolation)
            );
        }
    }
    #[test]
    fn owner_drop_revokes_reader_even_after_process_cleanup() {
        let f = crate::lifecycle_and_reader::resume_reader::Fixture::new();
        let reader = f.reader();
        assert!(reader.read(0).is_ok());
        // Already-cleaned handles take the real Drop path without launching or
        // controlling any unit. A separately cloned reader must still revoke.
        let process = WorkerProcess {
            child: None,
            input: None,
            output: None,
            unit: String::new(),
            ready: WorkerReady {
                identity: f.worker.identity().clone(),
                pid: std::process::id(),
                limits: ipc::KernelLimits {
                    cgroup: "/not-a-real-worker".into(),
                    memory_max: ipc::MEMORY_MAX,
                    memory_swap_max: 0,
                    tasks_max: ipc::TASKS_MAX,
                },
                status: ExecutionStatus::Running,
                heads: [0; 4].into(),
                handed: vec![],
                read: f.worker.read_descriptor().unwrap(),
            },
            status: ExecutionStatus::Running,
            next_id: 1,
            usable: false,
            cleaned: true,
            resume_reader: reader.clone(),
        };
        drop(process);
        assert!(reader.read(0).is_err());
    }
}

mod recovery_hashes {
    use mtg_core::Game;
    use mtg_server::recovery_hashes::*;
    use mtg_server::store::Head;
    use std::{
        sync::Arc,
        thread::{self},
    };

    use mtg_core::Prepared;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn game() -> Game {
        Game::new(
            Prepared::admit_pod(
                crate::support::fixture_catalog(),
                crate::support::pod_config(),
            )
            .unwrap(),
        )
    }
    fn job(game: &Game, sequence: u64) -> AfterHashJob {
        AfterHashJob {
            expected: Head {
                sequence,
                boundary: game.rule_boundary(),
                state_sha256: Some(game.state_digest().unwrap()),
            },
            game: game.fork(),
        }
    }
    fn pool(process: Processor) -> AfterHashPool {
        AfterHashPool::start(process, |_, task| {
            thread::Builder::new()
                .spawn(task)
                .map_err(|e| e.to_string())
        })
        .unwrap()
    }
    #[test]
    fn failed_hash_identity_digest_panic_and_disconnect_all_fail_closed_and_join() {
        let game = game();
        for variant in 0..6 {
            let count = Arc::new(AtomicUsize::new(0));
            let process: Processor = {
                let count = count.clone();
                Arc::new(move |job| {
                    count.fetch_add(1, Ordering::SeqCst);
                    if job.expected.sequence != 2 {
                        return actual_hash(job);
                    }
                    if variant == 4 {
                        panic!("injected hash panic");
                    }
                    if variant == 5 {
                        return Processed::Disconnected;
                    }
                    let Processed::Complete(mut result) = actual_hash(job) else {
                        unreachable!()
                    };
                    match variant {
                        0 => result.sequence += 1,
                        1 => result.boundary += 1,
                        2 => result.digest = Ok("0".repeat(64)),
                        3 => result.digest = Err("injected serialization failure".into()),
                        _ => unreachable!(),
                    }
                    Processed::Complete(result)
                })
            };
            let mut pool = pool(process);
            for sequence in 1..=3 {
                pool.enqueue(job(&game, sequence)).unwrap();
            }
            assert!(pool.barrier().is_err());
            assert!(pool.stopped);
            assert!(
                pool.lanes
                    .iter()
                    .all(|lane| lane.input.is_none() && lane.thread.is_none())
            );
            assert_eq!(count.load(Ordering::SeqCst), 3);
            assert!(pool.enqueue(job(&game, 4)).is_err());
            assert!(pool.finish().is_err());
        }
    }
}

pub(crate) mod resume_reader {

    use mtg_server::resume_reader::*;
    use mtg_server::{
        protocol::PROTOCOL_VERSION,
        store::{self},
    };
    use rusqlite::Connection;
    use std::{
        fs::{self},
        os::unix::fs::PermissionsExt,
        path::PathBuf,
        sync::{Arc, atomic::Ordering},
    };

    use mtg_server::{
        protocol::{ExecutionStatus, ResumeState},
        worker::{Worker, WorkerPhase},
    };
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    pub(crate) struct Fixture {
        pub root: PathBuf,
        pub directory: PathBuf,
        pub worker: Worker,
        _cleanup: FixtureRoot,
    }
    impl Fixture {
        pub(crate) fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "mtg-resume-reader-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let directory = root.join("matches/a1/worker");
            for path in [&root, &root.join("matches"), &root.join("matches/a1")] {
                fs::create_dir(path).unwrap();
                fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
            }
            let worker = Worker::create(
                &directory,
                catalog(),
                crate::support::pod_config(),
                "a1",
                std::time::Instant::now(),
            )
            .unwrap();
            Self {
                _cleanup: FixtureRoot(root.clone()),
                root,
                directory,
                worker,
            }
        }
        pub(crate) fn settle(&mut self) {
            for _ in 0..1000 {
                if !matches!(self.worker.host_state().phase, WorkerPhase::Running) {
                    return;
                }
                self.worker.advance(self.worker.test_clock()).unwrap();
            }
            panic!("bounded worker settle");
        }
        pub(crate) fn reader(&self) -> Arc<ResumeReader> {
            Arc::new(
                ResumeReader::open(
                    &self.directory,
                    &self.root,
                    self.worker.identity().clone(),
                    self.worker.read_descriptor().unwrap(),
                    Liveness::open(std::process::id()).unwrap(),
                )
                .unwrap(),
            )
        }
        pub(crate) fn begin_first_cast(&mut self) {
            use mtg_core::{Action, Candidate, Flag, Reason};
            for id in 1..=32 {
                self.settle();
                let (seat, commitment, observation) = (0..4)
                    .find_map(|seat| {
                        let resume = self.worker.resume(seat).unwrap();
                        let ResumeState::Available { observation } = resume.state else {
                            return None;
                        };
                        observation.decision.as_ref()?;
                        Some((seat, resume.next, observation))
                    })
                    .expect("acting seat");
                let decision = observation.decision.as_ref().unwrap();
                if matches!(decision.reason, Reason::Mana { source: None }) {
                    assert_eq!(seat, 0);
                    return;
                }
                let candidate = match decision.reason {
                    Reason::OpeningHand { .. } => Some(Candidate::Flag { flag: Flag::Keep }),
                    // CR 103.6: take no opening-hand action.
                    Reason::OpeningHandAction => None,
                    Reason::Priority => decision
                        .candidates
                        .iter()
                        .find(|row| matches!(row, Candidate::Action { action: Action::PlayLand { .. } }))
                        .or_else(|| decision.candidates.iter().find(|row|
                            matches!(row, Candidate::Action { action: Action::Cast { card } }
                                if observation.view.objects.iter().any(|object|
                                    &object.handle == card && matches!(object.zone, mtg_core::Zone::Command { .. })
                                )
                            )
                        ))
                        .cloned()
                        .or(Some(Candidate::Action { action: Action::Pass })),
                    _ => panic!("unexpected opening decision"),
                };
                let answer = candidate.map_or(
                    mtg_core::Answer::Pick {
                        picks: vec![vec![]],
                    },
                    |candidate| decision.pick_one(&candidate).unwrap(),
                );
                self.worker
                    .submit(
                        seat,
                        mtg_server::protocol::CommandEnvelope {
                            protocol_version: PROTOCOL_VERSION,
                            command_id: format!("{id:032x}"),
                            expected_revision: commitment,
                            command: mtg_server::protocol::CommandBody::Decision {
                                token: decision.id.clone(),
                                answer,
                            },
                        },
                        self.worker.test_clock(),
                    )
                    .unwrap();
            }
            panic!("opening spell payment not offered");
        }
        fn sql(&self) -> Connection {
            Connection::open(self.directory.join("match.sqlite3")).unwrap()
        }
    }
    struct FixtureRoot(PathBuf);
    impl Drop for FixtureRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn catalog() -> mtg_contracts::Catalog {
        crate::support::fixture_catalog()
    }
    fn append_lifecycle(sql: &Connection, status: ExecutionStatus) {
        for seat in 0..4 {
            let cursor: i64 = sql
                .query_row(
                    "SELECT cursor FROM viewer_heads WHERE seat=?1",
                    [seat],
                    |r| r.get(0),
                )
                .unwrap();
            let cursor = u64::try_from(cursor + 1).unwrap();
            let page = mtg_server::protocol::StreamPage {
                protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
                entries: vec![mtg_server::protocol::StreamEntry {
                    cursor: mtg_server::protocol::Counter::new(cursor),
                    publication: mtg_server::protocol::Publication::Lifecycle {
                        status: status.clone(),
                        stop: None,
                    },
                }],
                next: mtg_server::protocol::Counter::new(cursor),
                has_more: false,
                cards: vec![],
            };
            sql.execute(
                "INSERT INTO latest VALUES(?1,'lifecycle',?2,?3) ON CONFLICT(seat,kind) DO UPDATE SET cursor=excluded.cursor,body=excluded.body",
                rusqlite::params![
                    seat,
                    i64::try_from(cursor).unwrap(),
                    mtg_contracts::canonical(&page.entries[0].publication).unwrap()
                ],
            )
            .unwrap();
            sql.execute(
                "UPDATE viewer_heads SET cursor=?2 WHERE seat=?1",
                rusqlite::params![seat, i64::try_from(cursor).unwrap()],
            )
            .unwrap();
        }
    }
    #[test]
    fn fresh_snapshot_never_publishes_uncommitted_transition_or_rollback() {
        let mut f = Fixture::new();
        f.settle();
        let reader = f.reader();
        let prior = reader.read(0).unwrap();
        let mut sql = f.sql();
        let tx = sql.transaction().unwrap();
        append_lifecycle(&tx, ExecutionStatus::ResourcePaused);
        assert_eq!(reader.read(0).unwrap(), prior);
        tx.rollback().unwrap();
        assert_eq!(reader.read(0).unwrap(), prior);
        let tx = sql.transaction().unwrap();
        append_lifecycle(&tx, ExecutionStatus::Finished);
        // Add the actual typed outcome in the same transaction as the cursor
        // and lifecycle. Neither it nor a new token may escape before commit.
        for seat in 0..4 {
            let cursor: i64 = tx
                .query_row(
                    "SELECT cursor FROM viewer_heads WHERE seat=?1",
                    [seat],
                    |r| r.get(0),
                )
                .unwrap();
            let page = mtg_server::protocol::StreamPage {
                protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
                next: mtg_server::protocol::Counter::new((cursor + 1) as u64),
                has_more: false,
                cards: vec![],
                entries: vec![mtg_server::protocol::StreamEntry {
                    cursor: mtg_server::protocol::Counter::new((cursor + 1) as u64),
                    publication: mtg_server::protocol::Publication::Outcome {
                        result: mtg_server::protocol::RulesResult::Draw,
                    },
                }],
            };
            tx.execute(
                "INSERT INTO latest VALUES(?1,'outcome',?2,?3) ON CONFLICT(seat,kind) DO UPDATE SET cursor=excluded.cursor,body=excluded.body",
                rusqlite::params![
                    seat,
                    cursor + 1,
                    mtg_contracts::canonical(&page.entries[0].publication).unwrap()
                ],
            )
            .unwrap();
            tx.execute(
                "UPDATE viewer_heads SET cursor=?2 WHERE seat=?1",
                rusqlite::params![seat, cursor + 1],
            )
            .unwrap();
        }
        for seat in 0..4 {
            let mut next = f.worker.resume(seat).unwrap();
            let ResumeState::Available { observation } = &mut next.state else {
                panic!("committed view");
            };
            observation.view.turn.number += 1;
            let cursor: i64 = tx
                .query_row(
                    "SELECT cursor FROM viewer_heads WHERE seat=?1",
                    [seat],
                    |r| r.get(0),
                )
                .unwrap();
            let page = mtg_server::protocol::StreamPage {
                protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
                next: mtg_server::protocol::Counter::new((cursor + 1) as u64),
                has_more: false,
                cards: vec![],
                entries: vec![mtg_server::protocol::StreamEntry {
                    cursor: mtg_server::protocol::Counter::new((cursor + 1) as u64),
                    publication: mtg_server::protocol::Publication::ViewReplaced {
                        observation: observation.clone(),
                        events: None,
                    },
                }],
            };
            tx.execute(
                "INSERT INTO latest VALUES(?1,'view_replaced',?2,?3) ON CONFLICT(seat,kind) DO UPDATE SET cursor=excluded.cursor,body=excluded.body",
                rusqlite::params![
                    seat,
                    cursor + 1,
                    mtg_contracts::canonical(&page.entries[0].publication).unwrap()
                ],
            )
            .unwrap();
            tx.execute(
                "UPDATE viewer_heads SET cursor=?2 WHERE seat=?1",
                rusqlite::params![seat, cursor + 1],
            )
            .unwrap();
        }
        assert_eq!(reader.read(0).unwrap(), prior);
        // Commit exactly between the production snapshot's pin verification
        // and its publication queries. Removing that transaction exposes new
        // rows here and fails this prior-snapshot oracle.
        let pinned = reader
            .reader
            .lock()
            .unwrap()
            .read_snapshot(0, || tx.commit().unwrap())
            .unwrap();
        assert_eq!(
            assemble_resume(f.worker.identity(), f.worker.profile(), 0, pinned).unwrap(),
            prior
        );
        let new = reader.read(0).unwrap();
        assert_eq!(new, f.worker.resume(0).unwrap());
        let ResumeState::Available {
            observation: new_view,
        } = &new.state
        else {
            panic!("new view");
        };
        let ResumeState::Available {
            observation: prior_view,
        } = &prior.state
        else {
            panic!("prior view");
        };
        assert_eq!(new_view.view.turn.number, prior_view.view.turn.number + 1);
        assert_eq!(new.next.get(), prior.next.get() + 3);
        assert_eq!(new.lifecycle, Some(ExecutionStatus::Finished));
        assert_eq!(new.outcome, Some(mtg_server::protocol::RulesResult::Draw));
    }
    #[test]
    fn wrong_viewer_unknown_fields_and_oversized_private_publications_reject() {
        for mutation in 0..3 {
            let mut f = Fixture::new();
            f.settle();
            let reader = f.reader();
            let sql = f.sql();
            let (cursor, body): (i64, String) = sql
                .query_row(
                    "SELECT cursor,body FROM latest WHERE seat=0 AND kind='view_replaced'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            let mut body: serde_json::Value = serde_json::from_str(&body).unwrap();
            match mutation {
                0 => body["observation"]["view"]["viewer"] = 1.into(),
                1 => body["private_override"] = true.into(),
                _ => body["oversized"] = "x".repeat(store::MAX_VIEW_BYTES).into(),
            }
            sql.execute(
                "UPDATE latest SET body=?1 WHERE seat=0 AND cursor=?2",
                rusqlite::params![body.to_string(), cursor],
            )
            .unwrap();
            assert!(reader.read(0).is_err(), "mutation {mutation}");
            assert!(f.worker.resume(0).is_err());
            assert!(reader.read(1).is_ok());
        }
    }
    #[test]
    fn a_seats_answers_carry_the_cards_they_show_and_no_other() {
        use mtg_server::{
            printed::PrintedCards,
            protocol::{AutopilotResult, SeatResume},
        };
        let (catalog, mut f) = (catalog(), Fixture::new());
        f.begin_first_cast();
        let printed = PrintedCards::new(&catalog).unwrap();
        for seat in 0..4 {
            let resume = f.worker.resume(seat).unwrap();
            let ResumeState::Available { observation } = &resume.state else {
                panic!("a committed view");
            };
            let shown: Vec<_> = (observation.view.objects.iter())
                .map(|object| object.oracle_id.as_str())
                .collect();
            let body = printed.attach(serde_json::to_string(&resume).unwrap());
            let body = body.unwrap();
            let answer: SeatResume = serde_json::from_str(&body).unwrap();
            let mut hidden = 0;
            for card in catalog.definitions.iter().map(|d| d.oracle_id.as_str()) {
                let sent = answer.cards.iter().any(|sent| sent.oracle_id == card);
                assert_eq!(sent, shown.contains(&card));
                assert_eq!(sent, body.contains(card));
                hidden += u32::from(!sent);
                for reveal in [
                    serde_json::json!({"events": [{"kind": "revealed", "cards": [card]}]}),
                    serde_json::json!({"view": {"known_searched_hand": [[1, card]]}}),
                ] {
                    let reveal = printed.attach(reveal.to_string()).unwrap();
                    let reveal: serde_json::Value = serde_json::from_str(&reveal).unwrap();
                    assert_eq!(reveal["cards"][0]["oracle_id"], card);
                }
                // An ID the player sent, echoed in a yield, is no question.
                let guess = serde_json::json!({
                    "protocol_version": 2, "paying": false,
                    "status": {"yields": [{"until": {"kind": "turn", "turn": 1}, "at": card}], "stack": [], "passed": []}
                });
                let guess = printed.attach(guess.to_string()).unwrap();
                let guess: AutopilotResult = serde_json::from_str(&guess).unwrap();
                assert!(guess.cards.is_empty());
            }
            assert!(hidden > 0, "other seats' cards are in this match");
        }
    }
    #[test]
    fn reader_never_creates_missing_files_or_accepts_replaced_or_nonprivate_files() {
        for mutation in 0..7 {
            let f = Fixture::new();
            let reader = f.reader();
            let db = f.directory.join("match.sqlite3");
            let target = f.directory.join(match mutation {
                0 => "match.sqlite3",
                1 => "match.sqlite3-wal",
                2 => "match.sqlite3-shm",
                _ => "match.sqlite3",
            });
            match mutation {
                0..=2 => fs::remove_file(&target).unwrap(),
                3 => fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap(),
                4 => {
                    fs::rename(&db, f.directory.join("saved-db")).unwrap();
                    std::os::unix::fs::symlink("saved-db", &db).unwrap();
                }
                5 => fs::hard_link(&db, f.directory.join("hardlink-db")).unwrap(),
                _ => {
                    fs::rename(&db, f.directory.join("saved-db")).unwrap();
                    fs::copy(f.directory.join("saved-db"), &db).unwrap();
                }
            }
            assert!(reader.read(0).is_err(), "mutation {mutation}");
            if mutation <= 2 {
                assert!(
                    CommittedReader::open(
                        &f.directory,
                        &f.root,
                        f.worker.read_descriptor().unwrap()
                    )
                    .is_err()
                );
                assert!(!target.exists(), "read must never recreate missing file");
            }
        }
        let f = Fixture::new();
        fs::set_permissions(f.root.join("matches"), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            CommittedReader::open(&f.directory, &f.root, f.worker.read_descriptor().unwrap())
                .is_err()
        );
    }
}

#[path = "."]
mod registry {
    use mtg_contracts::{Catalog, canonical, digest};
    use mtg_core::MatchConfig;
    use mtg_server::{registry::*, start::MatchStart};
    use std::{
        fs::{self, OpenOptions},
        path::{Path, PathBuf},
    };
    #[path = "../../src/registry_tests.rs"]
    mod tests;
}
