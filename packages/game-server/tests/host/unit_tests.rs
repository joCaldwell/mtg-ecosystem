//! Unit tests consolidated from `mtg-server` library modules so `cargo test`
//! compiles `mtg-server` once instead of building a second `--lib (test)` copy.

fn fixture_catalog() -> mtg_contracts::Catalog {
    static CATALOG: std::sync::OnceLock<mtg_contracts::Catalog> = std::sync::OnceLock::new();
    CATALOG
        .get_or_init(|| {
            mtg_contracts::Catalog::read(include_str!(
                "../../../game-engine/tests/fixtures/expected-match-ir.json"
            ))
            .unwrap()
        })
        .clone()
}

/// Seat 0's opening observation in the shared client fixture.
fn opening_observation() -> mtg_core::Observation {
    let opening = include_str!("../../../game/fixtures/foundations-opening/opening-seat0.json");
    let mut opening: serde_json::Value = serde_json::from_str(opening).unwrap();
    serde_json::from_value(opening["resume"]["state"]["observation"].take()).unwrap()
}

/// The standard four-deck match, seat 0 first.
fn pod_config() -> mtg_core::MatchConfig {
    let first = mtg_core::PlayerId(0);
    mtg_core::MatchConfig::for_profile("commander-foundations-v1", [3; 32], first).unwrap()
}

/// Seats played by `modes`, unpaced.
fn seats(modes: &str) -> mtg_server::policy::Seats {
    let automation = mtg_server::policy::Automation::parse(&format!("{modes}@0"));
    mtg_server::policy::Seats::scripted(automation.unwrap())
}

struct TempDir(std::path::PathBuf);
impl TempDir {
    fn new(prefix: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl std::ops::Deref for TempDir {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

mod admission {
    use mtg_core::match_profile;
    use mtg_server::admission::*;

    fn request(profile: &str) -> AdmissionRequest {
        let p = match_profile(profile).unwrap();
        AdmissionRequest {
            version: 1,
            operation: "admit".into(),
            profile: profile.into(),
            engine_build_id: mtg_server::ENGINE_BUILD.id.into(),
            server_build_id: mtg_server::SERVER_BUILD_ID.clone(),
            catalog_sha256: p.catalog_sha256.clone(),
            decks: p.decks.clone().map(|deck| SeatDeck {
                commanders: deck.commanders,
                cards: deck.cards,
                fill: false,
            }),
        }
    }
    fn verdicts(response: AdmissionResponse) -> Option<Vec<bool>> {
        match response {
            AdmissionResponse::Answered { seats, .. } => Some(
                seats
                    .iter()
                    .map(|seat| matches!(seat, SeatAnswer::Admitted { .. }))
                    .collect(),
            ),
            _ => None,
        }
    }
    #[test]
    fn exact_hosted_decks_and_identity_fences() {
        let profile = "commander-foundations-v1";
        assert_eq!(verdicts(admit(request(profile))), Some(vec![true; 4]));
        let mut changed = request(profile);
        changed.engine_build_id.push('0');
        assert_eq!(verdicts(admit(changed)), None);
        let mut changed = request(profile);
        changed.decks[1].cards[0].count = 0;
        changed.decks[2].commanders = vec!["unknown".into()];
        assert_eq!(
            verdicts(admit(changed)),
            Some(vec![true, false, false, true])
        );
    }
}

mod auth {

    use mtg_server::auth::*;

    #[test]
    fn random_capabilities_are_seat_match_and_operator_scoped() {
        let (mut hashes, secrets) =
            CredentialHashes::issue("a123", mtg_core::Seating::of(4).unwrap()).unwrap();
        for (seat, token) in secrets.seats.iter().enumerate() {
            assert_eq!(hashes.authenticate_seat(token), Some(seat as u8));
            assert!(!hashes.authenticate_operator(token));
        }
        assert!(hashes.authenticate_operator(&secrets.operator));
        assert!(hashes.authenticate_seat(&secrets.operator).is_none());
        let (other, _) =
            CredentialHashes::issue("b456", mtg_core::Seating::of(4).unwrap()).unwrap();
        for token in &secrets.seats {
            assert!(other.authenticate_seat(token).is_none());
        }
        let serialized = serde_json::to_string(&hashes).unwrap();
        for token in secrets
            .seats
            .iter()
            .chain(std::iter::once(&secrets.operator))
        {
            assert!(!serialized.contains(token));
        }
        let (rotated, new) = hashes.rotate(1).unwrap();
        assert!(rotated.authenticate_seat(&secrets.seats[1]).is_none());
        assert_eq!(rotated.authenticate_seat(&new), Some(1));
        assert_eq!(hashes.authenticate_seat(&secrets.seats[1]), Some(1));
        hashes.revoke(2).unwrap();
        assert!(hashes.authenticate_seat(&secrets.seats[2]).is_none());
        assert!(hashes.rotate(4).is_err());
        for token in [
            "",
            "secret",
            &"A".repeat(64),
            &"a".repeat(63),
            &"a".repeat(65),
        ] {
            assert!(hashes.authenticate_seat(token).is_none());
            assert!(!hashes.authenticate_operator(token));
        }
    }
}

mod autopilot {
    use mtg_contracts::Color;

    use mtg_core::{
        Action, ActivatedAbilityIdentity, Answer, Candidate, Flag, ManaHint, ObjectHandle,
        PlayerId, Reason, TurnStep,
    };
    use mtg_server::autopilot::*;
    use mtg_server::protocol::{PassStops, PilotWhy, Verdict};

    use serde_json::Value;

    /// The host's verdicts on the moments in tests/pass-moments.json: rules,
    /// the safety valve and a trigger-run yield; with mana in the pool it
    /// holds a pass back until the seat asks, and logs what it answered.
    #[test]
    fn host_verdicts_on_the_pass_moments() {
        let moments: Value = serde_json::from_str(include_str!("../pass-moments.json")).unwrap();
        let mut observation = super::opening_observation();
        observation.view.turn_owner = PlayerId(1);
        let opened = observation.decision.as_mut().unwrap();
        opened.reason = Reason::Priority;
        opened.candidates[0] = Candidate::Action {
            action: Action::ActivateMana {
                object: ObjectHandle("land".into()),
            },
        };
        opened.candidates[1] = Candidate::Action {
            action: Action::Pass,
        };
        let token = opened.id.clone();
        for case in moments["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            observation.view.turn.step =
                serde_json::from_value(case["step"].clone()).unwrap_or(TurnStep::End);
            observation.view.combat =
                serde_json::from_value(case["combat"].clone()).unwrap_or_default();
            observation.view.stack = serde_json::from_value(case["stack"].clone()).unwrap();
            if let Some(fields) = case.get("object") {
                let mut row = serde_json::to_value(&observation.view.objects[0]).unwrap();
                (row.as_object_mut().unwrap()).extend(fields.as_object().unwrap().clone());
                (observation.view.objects).push(serde_json::from_value(row).unwrap());
            }
            let mut stops: PassStops = serde_json::from_value(moments["stops"].clone()).unwrap();
            stops.idle = case["idle"] == true;
            stops.yields = serde_json::from_value(case["yields"].clone()).unwrap_or_default();
            stops.rules = serde_json::from_value(case["rules"].clone()).unwrap_or_default();
            stops.mutes = serde_json::from_value(case["mutes"].clone()).unwrap_or_default();
            let pass = case["pass"].as_bool().unwrap();
            // A cast in hand core marks short (CR 601.2g-h) is nothing to play.
            let opened = observation.decision.as_mut().unwrap();
            opened.mana_hint = (case["short_cast"] == true).then(|| ManaHint::ShortCasts {
                candidates: vec![2],
                none_short: false,
            });
            opened.candidates.truncate(2);
            if opened.mana_hint.is_some() {
                opened.candidates.push(Candidate::Action {
                    action: Action::Cast {
                        card: ObjectHandle("bolt".into()),
                    },
                });
            }
            if case["activation"] == true {
                opened.candidates.push(Candidate::Action {
                    action: Action::ActivateAbility {
                        object: ObjectHandle("v0-o1".into()),
                        ability: ActivatedAbilityIdentity::Printed { index: 0 },
                    },
                });
            }
            let mut pilot = Autopilot {
                stops: Some(stops),
                ..Autopilot::default()
            };
            let status = pilot.status(Some(&observation)).unwrap();
            // The host offers the key it matches mutes against.
            let mutes = &pilot.stops.as_ref().unwrap().mutes;
            let offered: Vec<_> = status.abilities.iter().map(|a| a.key.clone()).collect();
            assert_eq!(&offered, mutes, "{name}");
            let verdict = status.open.unwrap();
            assert_eq!(verdict.token, token, "{name}");
            let passes = matches!(verdict.verdict, Verdict::Pass { .. });
            assert_eq!((passes, verdict.floating), (pass, false), "{name}");
            if name.starts_with("Pass all") {
                assert_eq!(status.run, Some(2), "{name}");
            }
            // With mana in the seat's pool it could still use, the pass waits for the seat.
            let mut floating = observation.clone();
            let seat = floating.view.viewer;
            let player = floating.view.players.iter_mut().find(|p| p.player == seat);
            player.unwrap().mana.push(mtg_core::VisibleMana {
                emptying: true,
                ..mtg_core::VisibleMana::plain(Color::G, 1.into())
            });
            let wasted = pilot.status(Some(&floating)).unwrap().open.unwrap();
            assert!(!wasted.floating, "{name}");
            let answered = pilot.answer(&floating);
            assert_eq!(answered.is_some(), pass, "{name}");
            let candidates = &mut floating.decision.as_mut().unwrap().candidates;
            candidates.push(Candidate::Action {
                action: Action::Cast {
                    card: ObjectHandle("opt".into()),
                },
            });
            // A usable cast ends an idle pass, asked or not.
            let held = pilot.status(Some(&floating)).unwrap().open.unwrap();
            assert!(held.floating, "{name}");
            let pass = matches!(held.verdict, Verdict::Pass { .. });
            assert_eq!(pilot.answer(&floating), None, "{name}");
            pilot.asked = Some(token.clone());
            let answered = pilot.answer(&floating);
            assert_eq!(answered.is_some(), pass, "{name}");
            if let Some((_, Some(logged))) = answered {
                pilot.record(logged);
                let passed = pilot.status(Some(&observation)).unwrap().passed;
                assert_eq!(passed.len(), 1, "{name}");
                assert_eq!(passed[0].times, 1, "{name}");
                let kept = serde_json::to_value(&passed[0]).unwrap();
                for field in ["named", "until"] {
                    if let Some(expected) = case.get(field) {
                        assert_eq!(&kept[field], expected, "{name}");
                    }
                }
            }
            // The same pilot at a later view of the turn.
            if let Some(then) = case.get("then") {
                observation.view.stack = serde_json::from_value(then["stack"].clone()).unwrap();
                let open = pilot.status(Some(&observation)).unwrap().open.unwrap();
                let passes = matches!(open.verdict, Verdict::Pass { .. });
                assert_eq!(passes, then["pass"] == true, "{name}, then");
            }
        }
    }

    /// Outside Full control the host refuses an optional payment the seat
    /// has no mana for, and logs it as unpaid.
    #[test]
    fn host_refuses_a_payment_the_seat_cant_make() {
        let moments: Value = serde_json::from_str(include_str!("../pass-moments.json")).unwrap();
        let mut observation = super::opening_observation();
        let decision = observation.decision.as_mut().unwrap();
        decision.reason = Reason::OptionalEffect;
        decision.candidates = [Flag::Accept, Flag::Decline]
            .map(|flag| Candidate::Flag { flag })
            .into();
        let mut pilot = Autopilot {
            stops: serde_json::from_value(moments["stops"].clone()).unwrap(),
            ..Autopilot::default()
        };
        assert_eq!(pilot.answer(&observation), None);
        observation.decision.as_mut().unwrap().mana_hint = Some(ManaHint::Insufficient);
        let (answer, logged) = pilot.answer(&observation).unwrap();
        let picks = vec![vec![1]];
        assert_eq!(answer, Answer::Pick { picks });
        assert_eq!(logged.unwrap().why, PilotWhy::Unpaid);
        pilot.stops.as_mut().unwrap().full = true;
        assert_eq!(pilot.answer(&observation), None);
    }

    /// The host announces the one payable cost outcome outside Full control.
    #[test]
    fn host_announces_the_only_cost_outcome() {
        let moments: Value = serde_json::from_str(include_str!("../pass-moments.json")).unwrap();
        let mut observation = super::opening_observation();
        let decision = observation.decision.as_mut().unwrap();
        decision.reason = Reason::ManaCostChoices;
        decision.mana_hint = Some(ManaHint::CostOutcomes {
            short: vec![0],
            announce: Some(1),
        });
        let stops: PassStops = serde_json::from_value(moments["stops"].clone()).unwrap();
        let mut pilot = Autopilot {
            stops: Some(stops),
            ..Autopilot::default()
        };
        let (answer, logged) = pilot.answer(&observation).unwrap();
        assert_eq!(
            answer,
            Answer::Pick {
                picks: vec![vec![1]]
            }
        );
        assert_eq!(logged.unwrap().why, PilotWhy::Announce { only: true });
        // After the seat's Back, the seat announces again itself.
        pilot.backed = true;
        assert_eq!(pilot.answer(&observation), None);
        assert_eq!(pilot.answer(&observation), None);
        pilot.skip = None;
        pilot.stops.as_mut().unwrap().full = true;
        assert_eq!(pilot.answer(&observation), None);
    }
}

mod broker {
    use mtg_server::broker::*;
    use mtg_server::{
        ipc::{WorkerCommand, WorkerReply},
        protocol::{ExecutionStatus, SeatResume},
    };
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };
    use tokio::sync::{Notify, Semaphore, oneshot, watch};

    use mtg_server::protocol::{CommandBody, CommandEnvelope, Counter};
    fn submission(id: u64) -> WorkerCommand {
        WorkerCommand::Submit {
            seat: 0,
            request: CommandEnvelope {
                protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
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
            draft_admission: Arc::new(Semaphore::new(1)),
            heads: Arc::new(watch::Sender::new(Some([0; 4].into()))),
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
            result: mtg_server::protocol::SubmissionResult::Rejected {
                command_id: format!("{:032x}", 7),
                reason: mtg_server::protocol::RejectionReason::Cancelled,
            },
            status: ExecutionStatus::Waiting,
            heads: [0; 4].into(),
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
        let commit = |heads: [u64; 4]| {
            broker.publish_heads(&WorkerReply::Advanced {
                status: ExecutionStatus::Waiting,
                heads: heads.into(),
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
            heads: [9, 6, 0, 0].into(),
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
        let f = super::resume_reader::Fixture::new();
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
        assert!(broker.supervise(0).await.is_ok());
        drop(host);
        assert!(broker.queue.lock().unwrap().requests.is_empty());
        drop(permits);
        assert!(broker.resume(0).await.is_ok());
        // Fatal reply revokes before a caller can observe the reply; recovery
        // cannot borrow the previous Ready even though dead/stopping are false.
        let (sender, receiver) = oneshot::channel();
        assert!(broker.expose_reply(
            Ok(WorkerReply::Error {
                code: mtg_server::ipc::WorkerErrorCode::Unavailable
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
        use mtg_server::{
            auth::CredentialHashes,
            http::{Host, HostedMatch},
            protocol::{
                PaymentAdvice, PaymentAdviceRequest, PaymentAdviceResponse, PlannedMana,
                ResumeState,
            },
            resume_reader::ResumeReader,
            worker::Worker,
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let catalog = super::fixture_catalog();
        let mut fixture = super::resume_reader::Fixture::new();
        fixture.settle();
        let request_at = |resume: SeatResume| {
            let ResumeState::Available { observation } = resume.state else {
                panic!("expected a committed offer");
            };
            PaymentAdviceRequest {
                protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
                expected_revision: resume.next,
                token: observation.decision.unwrap().id,
                staged: vec![],
                reserve: None,
            }
        };
        let opening = request_at(fixture.worker.resume(0).unwrap());
        let (credentials, capabilities) =
            CredentialHashes::issue("a1", mtg_core::Seating::of(4).unwrap()).unwrap();
        let broker = idle();
        *broker.reader.lock().unwrap() = Some(fixture.reader());
        let host = Host::new(vec![
            HostedMatch::new(credentials, catalog.clone(), broker.clone()).unwrap(),
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = host.router_at(address).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let ask_with = |method: &'static str,
                        seat: Option<usize>,
                        path: &'static str,
                        body: String| {
            let authorization = seat
                .map(|seat| format!("Authorization: Bearer {}\r\n", capabilities.seats[seat]))
                .unwrap_or_default();
            async move {
                tokio::time::timeout(Duration::from_secs(5), async {
                    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
                    let request = format!(
                        "{method} {path} HTTP/1.1\r\nHost: {address}\r\n{authorization}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
        let ask = |seat, path, body| ask_with("POST", seat, path, body);
        let resume = ask_with("GET", Some(0), "/v1/matches/a1/resume", String::new()).await;
        let resume: SeatResume = serde_json::from_str(&resume.1).unwrap();
        assert!(!resume.cards.is_empty());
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
        // A seat never reads the board, which shows every hand.
        let board = ask_with("GET", Some(0), "/v1/matches/a1/board", String::new());
        assert_eq!(board.await.0, 401);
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
        let over = mtg_server::protocol::MAX_PAYMENT_ADVICE_REQUEST_BYTES + 1;
        assert_eq!(ask(Some(0), path, " ".repeat(over)).await.0, 413);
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
            hybrid: vec![],
            pays: None,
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
                mtg_server::resume_reader::Liveness::open(std::process::id()).unwrap(),
            )
            .unwrap(),
        ));
        assert_eq!(ask(Some(0), path, body).await, (200, response));
        assert_eq!(records, record_bytes(&fixture.directory));
        server.abort();
    }
}

mod bulk {
    use mtg_contracts::{
        Catalog,
        bulk_catalog::{BulkProvenance, write_provenance_canonical},
        sha256,
    };
    use mtg_server::bulk::*;
    use std::fs;

    #[test]
    fn streaming_provenance_index_matches_bulk_attach() {
        let full = super::fixture_catalog();
        let mut detached = full.clone();
        let sidecar = BulkProvenance::detach(&mut detached);
        let dir = std::env::temp_dir().join(format!("mtg-pidx-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let prov_path = dir.join("provenance.json");
        let mut prov_bytes = Vec::new();
        write_provenance_canonical(&full, &mut prov_bytes).unwrap();
        fs::write(&prov_path, &prov_bytes).unwrap();
        let prov_sha = sha256(&prov_bytes);

        let entries = scan_provenance_offsets(
            &prov_path,
            prov_bytes.len() as u64,
            &prov_sha,
            full.definitions.len(),
        )
        .unwrap();
        let index = ProvenanceIndex {
            provenance_bytes: prov_bytes.len() as u64,
            entries,
        };
        let mut subset = Catalog {
            definitions: detached.definitions.iter().step_by(2).cloned().collect(),
            ..detached.clone()
        };
        let mut expected = subset.clone();
        sidecar.attach_projection(&mut expected).unwrap();
        index
            .attach_projection(&dir, &mut subset, &detached)
            .unwrap();
        assert_eq!(subset, expected);

        let mut bad = prov_bytes.clone();
        bad[0] = b' ';
        fs::write(&prov_path, &bad).unwrap();
        assert!(
            scan_provenance_offsets(
                &prov_path,
                prov_bytes.len() as u64,
                &prov_sha,
                full.definitions.len()
            )
            .is_err()
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

mod codec {
    use mtg_server::codec::*;

    use mtg_server::protocol::CommandExecutionStatus;
    #[test]
    fn tagged_unit_rows_reject_fields_that_serde_otherwise_drops() {
        assert!(exact::<CommandExecutionStatus>(r#"{"status":"pending"}"#).is_ok());
        assert!(exact::<CommandExecutionStatus>(r#"{"status":"pending","ignored":true}"#).is_err());
        assert!(
            exact::<CommandExecutionStatus>(r#"{"status":"pending","status":"pending"}"#).is_err()
        );
    }
}

mod delivery {
    use axum::http::{HeaderMap, Method, header};
    use mtg_contracts::sha256;
    use mtg_server::delivery::*;
    use std::fs;
    struct Scratch(super::TempDir);
    impl Scratch {
        fn new() -> Self {
            Self(super::TempDir::new("mtg-delivery"))
        }
        fn put(&self, name: &str, bytes: &[u8]) {
            fs::write(self.0.join(name), bytes).unwrap();
        }
    }
    #[test]
    fn origin_requires_exact_host_and_same_origin_and_rejects_rebinding() {
        let policy = OriginPolicy::new("127.0.0.1:18741".parse().unwrap()).unwrap();
        let mut h = HeaderMap::new();
        assert!(!policy.permits(&h));
        h.insert("host", "127.0.0.1:18741".parse().unwrap());
        assert!(policy.permits(&h));
        for origin in [
            "null",
            "https://evil.example",
            "http://localhost:18741",
            "http://127.0.0.1:18742",
        ] {
            h.insert("origin", origin.parse().unwrap());
            assert!(!policy.permits(&h));
        }
        h.insert("origin", "http://127.0.0.1:18741".parse().unwrap());
        assert!(policy.permits(&h));
        h.append("origin", "http://127.0.0.1:18741".parse().unwrap());
        assert!(!policy.permits(&h));
        h.remove("origin");
        h.insert("sec-fetch-site", "cross-site".parse().unwrap());
        assert!(!policy.permits(&h));
        h.remove("sec-fetch-site");
        h.insert("host", "evil.example:18741".parse().unwrap());
        assert!(!policy.permits(&h));
        for addr in ["0.0.0.0:123", "127.0.0.2:123", "127.0.0.1:0"] {
            assert!(OriginPolicy::new(addr.parse().unwrap()).is_err());
        }
        let p = OriginPolicy::new("[::1]:80".parse().unwrap()).unwrap();
        h.insert("host", "[::1]".parse().unwrap());
        h.insert("origin", "http://[::1]".parse().unwrap());
        assert!(p.permits(&h));
    }
    #[test]
    fn public_bundle_is_allowlisted_pinned_bounded_and_snapshotted() {
        let dir = Scratch::new();
        let registry = Scratch::new();
        fs::create_dir(dir.0.join("assets")).unwrap();
        dir.put("index.html", b"<html>public</html>");
        dir.put("assets/app.js", b"export {};");
        dir.put("operator.json", b"secret");
        let manifest = serde_json::json!({"bundle_version":1,"files":[{"path":"index.html","sha256":sha256(b"<html>public</html>")},{"path":"assets/app.js","sha256":sha256(b"export {};")}]});
        let bytes = serde_json::to_vec(&manifest).unwrap();
        dir.put("client-assets.json", &bytes);
        let loaded = Delivery::load_bundle(&dir.0, &sha256(&bytes), &registry.0).unwrap();
        for path in SPA_PATHS {
            assert!(loaded.response(path, &Method::GET).is_some());
        }
        for path in [
            "/operator.json",
            "/client-assets.json",
            "/assets/app.js.map",
            "/../operator.json",
            "/%2e%2e/operator.json",
            "/unknown",
        ] {
            assert!(loaded.response(path, &Method::GET).is_none());
        }
        assert_eq!(
            loaded
                .response("/assets/app.js", &Method::HEAD)
                .unwrap()
                .headers()[header::CONTENT_TYPE],
            "text/javascript; charset=utf-8"
        );
        dir.put("index.html", b"changed");
        assert!(Delivery::load_bundle(&dir.0, &sha256(&bytes), &registry.0).is_err());
        assert_eq!(&*loaded.assets["/"].bytes, b"<html>public</html>");
        dir.put("index.html", b"<html>public</html>");
        fs::remove_file(dir.0.join("assets/app.js")).unwrap();
        std::os::unix::fs::symlink(dir.0.join("operator.json"), dir.0.join("assets/app.js"))
            .unwrap();
        assert!(Delivery::load_bundle(&dir.0, &sha256(&bytes), &registry.0).is_err());
        assert!(Delivery::load_bundle(&dir.0, &sha256(&bytes), &dir.0).is_err());
        assert!(pinned(&dir.0.join("operator.json"), &sha256(b"secret"), 2).is_err());
        for path in [
            "assets/../../secret.js",
            "assets/file.json",
            "assets/file.db",
            "assets/.env.js",
            "assets/file.js.map",
            "assets/file.svg",
            "catalog.json",
            "bootstrap.json",
        ] {
            assert!(media(path).is_none());
        }
    }
}

mod http {
    use axum::{
        Router,
        http::StatusCode,
        middleware::{self},
        routing::get,
    };
    use mtg_server::delivery::OriginPolicy;
    use mtg_server::http::*;

    use tokio::sync::watch;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    async fn a_new_poll_replaces_the_held_one() {
        let owner = watch::Sender::new(0);
        let held = replaceable(&owner, std::future::pending());
        let next = replaceable(&owner, async { response(StatusCode::OK, "{}".into()) });
        let (held, next) = tokio::join!(held, next);
        assert_eq!(held.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(next.status(), StatusCode::OK);
    }
    #[tokio::test]
    async fn delivery_boundary_enforces_security_and_bounded_errors_over_http() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = Router::new()
            .route("/", get(|| async { response(StatusCode::OK, "{}".into()) }))
            .route(
                "/v1/read",
                get(|| async { response(StatusCode::OK, "{}".into()) }),
            )
            .fallback(|| async { failure(StatusCode::NOT_FOUND) })
            .layer(middleware::from_fn_with_state(
                OriginPolicy::new(address).unwrap(),
                browser_boundary,
            ));
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        for (target, host, origin, status) in [
            ("/", address.to_string(), None, 200),
            ("/", "rebind.invalid".into(), None, 403),
            ("/", address.to_string(), Some("null"), 403),
            ("/", address.to_string(), Some("http://evil.example"), 403),
            ("/%2e%2e/operator.json", address.to_string(), None, 400),
            ("/operator.json", address.to_string(), None, 404),
            ("/assets/no.js", address.to_string(), None, 404),
        ] {
            let mut connection = tokio::net::TcpStream::connect(address).await.unwrap();
            let extra = origin
                .map(|v| format!("Origin: {v}\r\n"))
                .unwrap_or_default();
            connection
                .write_all(
                    format!(
                        "GET {target} HTTP/1.1\r\nHost: {host}\r\n{extra}Connection: close\r\n\r\n"
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            let mut raw = String::new();
            connection.read_to_string(&mut raw).await.unwrap();
            assert!(raw.starts_with(&format!("HTTP/1.1 {status}")), "{raw}");
            assert!(raw.contains("cache-control: no-store\r\n"));
            assert!(raw.contains("content-security-policy: default-src 'none'"));
            assert!(!raw.contains("access-control-allow-origin"));
            assert!(raw.contains("x-content-type-options: nosniff"));
            if status != 200 {
                assert!(raw.ends_with("{\"error\":\"request_failed\"}"));
            }
        }
        task.abort();
        let _ = task.await;
    }
}

mod ipc {

    use mtg_server::ipc::*;

    use std::io::{self, Read};

    #[test]
    fn framing_roundtrip_fragmentation_and_clean_eof() {
        let value = RequestFrame {
            ipc_version: 1,
            request_id: 1,
            command: WorkerCommand::Advance,
        };
        struct Fragments<'a>(&'a [u8]);
        impl Read for Fragments<'_> {
            fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
                let n = b.len().min(self.0.len()).min(1);
                b[..n].copy_from_slice(&self.0[..n]);
                self.0 = &self.0[n..];
                Ok(n)
            }
        }
        let bytes = encode(&value).unwrap();
        let mut input = Fragments(&bytes);
        assert_eq!(
            read_frame::<_, RequestFrame>(&mut input).unwrap(),
            Some(value)
        );
        assert_eq!(read_frame::<_, RequestFrame>(&mut input).unwrap(), None);
    }
    #[test]
    fn frame_limits_torn_data_duplicate_and_unknown_fields_reject() {
        for bytes in [
            vec![0],
            vec![0, 0, 0],
            vec![0, 0, 0, 2, b'{'],
            (MAX_FRAME_BYTES as u32 + 1).to_be_bytes().to_vec(),
            vec![0, 0, 0, 0],
        ] {
            assert!(read_frame::<_, RequestFrame>(&mut &bytes[..]).is_err());
        }
        for body in [
            br#"{"ipc_version":1,"request_id":1,"command":{"command":"advance"},"extra":true}"#
                .as_slice(),
            br#"{"ipc_version":1,"ipc_version":1,"request_id":1,"command":{"command":"advance"}}"#,
            br#"{"ipc_version":1,"request_id":1,"command":{"command":"advance","extra":true}}"#,
        ] {
            assert!(decode::<RequestFrame>(body).is_err());
        }
        assert!(encode(&"x".repeat(MAX_FRAME_BYTES)).is_err());
    }
}

mod lifecycle {
    use mtg_core::match_profile;
    use mtg_server::lifecycle::*;
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        sync::atomic::{AtomicBool, Ordering},
    };

    pub(super) fn binding() -> Binding {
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
                decks: p.decks.clone(),
                looks: Default::default(),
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
            assert!(first.same_but_seed(&next));
            starters.insert(next.starting_player());
        }
        assert_eq!(starters.len(), first.decks().len());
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

mod network {
    use axum::serve::Listener;
    use mtg_server::network::*;
    use std::time::Duration;
    use tokio::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn connection_lifetime_slots_bound_accept_and_release_on_drop() {
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap();
        let mut listener = LimitedListener::new(socket).unwrap();
        let mut clients = Vec::new();
        let mut accepted = Vec::new();
        for _ in 0..CONNECTION_LIMIT {
            clients.push(TcpStream::connect(address).await.unwrap());
            accepted.push(listener.accept().await.0);
        }
        clients.push(TcpStream::connect(address).await.unwrap());
        assert!(
            tokio::time::timeout(Duration::from_millis(20), listener.accept())
                .await
                .is_err()
        );
        accepted.pop();
        let (stream, _) = tokio::time::timeout(Duration::from_secs(1), listener.accept())
            .await
            .unwrap();
        assert_eq!(listener.slots.available_permits(), 0);
        drop(stream);
        assert_eq!(listener.slots.available_permits(), 1);
    }
}

mod policy {

    use mtg_core::{Answer, Candidate, Flag, JointRule, Shape, Slot};
    use mtg_server::policy::*;

    #[test]
    fn scripted_cancels_a_payment_that_keeps_rewinding() {
        use serde_json::json;
        let o = &mut serde_json::to_value(super::opening_observation()).unwrap();
        o["decision"]["reason"] = json!({"reason": "mana"});
        o["decision"]["cancel"] = true.into();
        o["decision"]["candidates"] = json!([{"candidate": "action", "action": {"action": "activate_mana", "object": "prism"}}]);
        let mut seats = super::seats("bot,person,person,person");
        let mut answer = |sources: serde_json::Value| {
            o["decision"]["shape"] = json!({"shape": "pay", "cost": {"generic": "0", "colored": ["U"]}, "pool": [],
                "step": {"step": "produce", "sources": sources, "tap_payers": [], "tapped": [], "equivalent": false}});
            let observation = serde_json::from_value(o.clone()).unwrap();
            let v = serde_json::to_value(seats.decide(0, &observation, 0).unwrap()).unwrap();
            v["pay"].get("step").unwrap_or(&v["answer"]).clone()
        };
        let (s, n) = (json!([{"candidate": 0, "options": []}]), json!([]));
        for _ in 0..PAY_FINISHES {
            assert_eq!(
                [answer(s.clone()), answer(n.clone())],
                ["activate", "finish"]
            );
        }
        assert_eq!([answer(n), answer(s)], ["cancel", "cancel"]);
    }
    // CR 306.8, 508.1b: the smaller attacker is enough for the planeswalker.
    #[test]
    fn scripted_attacks_a_planeswalker_it_can_remove_and_a_player() {
        use serde_json::json;
        let mut o = serde_json::to_value(super::opening_observation()).unwrap();
        for (at, power, loyalty) in [(0, "3", "0"), (1, "2", "0"), (9, "0", "2")] {
            let object = &mut o["view"]["objects"][at];
            object["zone"] = json!({"zone": "battlefield"});
            object["characteristics"]["power"] = power.into();
            object["loyalty_counters"] = loyalty.into();
        }
        let walker = &mut o["view"]["objects"][9];
        walker["characteristics"]["kind"] = "planeswalker".into();
        let objects = [0, 1, 9].map(|at| o["view"]["objects"][at]["handle"].clone());
        let row = |subject| json!({"subject": subject, "allowed": [2, 3], "most": 1, "wants": 0, "others": 0});
        o["decision"]["reason"] = json!({"reason": "attackers"});
        o["decision"]["shape"] = json!({"shape": "declare", "act": "attack",
            "rows": [row(0), row(1)], "pairs": [], "ends": [], "limits": []});
        o["decision"]["candidates"] = json!([
            {"candidate": "object", "object": objects[0]},
            {"candidate": "object", "object": objects[1]},
            {"candidate": "object", "object": objects[2]},
            {"candidate": "player", "player": 1}]);
        let observation = serde_json::from_value(o).unwrap();
        let picks = vec![vec![3], vec![2]];
        let answer = super::seats("bot,person,person,person").decide(0, &observation, 0);
        assert_eq!(answer.unwrap(), Answer::Pick { picks });
    }
    // CR 608.2d: up to three of two permanents of its own and one opponent's.
    #[test]
    fn scripted_picks_by_what_happens_to_the_chosen() {
        use serde_json::json;
        let mut o = serde_json::to_value(super::opening_observation()).unwrap();
        o["view"]["objects"][2]["controller"] = 1.into();
        let objects = [0, 1, 2].map(|at| {
            o["view"]["objects"][at]["zone"] = json!({"zone": "battlefield"});
            json!({"candidate": "object", "object": o["view"]["objects"][at]["handle"]})
        });
        o["decision"]["reason"] = json!({"reason": "resolve_entity_choice"});
        o["decision"]["candidates"] = json!(objects);
        o["decision"]["shape"] = json!({"shape": "pick", "rules": [],
            "slots": [{"role": {"role": "choice"}, "allowed": [0, 1, 2], "min": 0, "max": 3, "repeat": false}]});
        let mut picks = |fate: serde_json::Value| {
            o["decision_context"] = json!({"name": "", "prompt": "", "fate": fate});
            let observation = serde_json::from_value(o.clone()).unwrap();
            let answer = super::seats("bot,person,person,person").decide(0, &observation, 0);
            serde_json::to_value(answer.unwrap()).unwrap()["picks"][0].clone()
        };
        assert_eq!(picks(json!(null)), json!([]));
        assert_eq!(picks(json!("destroyed")), json!([2]));
        assert_eq!(picks(json!("kept")).as_array().unwrap().len(), 2);
    }
    // CR 734.1: no target or an unpaid attack rewinds. `Scripted`, which activates, plays on.
    #[test]
    fn practice_hands_over_the_turn_after_a_rewound_action() {
        use {mtg_server::practice::Practice, serde_json::json};
        let mut o = serde_json::to_value(super::opening_observation()).unwrap();
        o["view"]["turn"]["step"] = "precombat_main".into();
        o["view"]["turn"]["lands_played"] = 1.into();
        o["decision"]["candidates"] = json!([{"candidate": "action", "action": {"action": "pass"}},
            {"candidate": "action", "action": {"action": "activate_ability",
            "object": o["view"]["objects"][0]["handle"], "ability": {"ability": "printed", "index": 0}}}]);
        let mut shape = o["decision"]["shape"].clone();
        let priority = json!([{"reason": "priority"}, shape, false]);
        shape["slots"][0]["allowed"] = json!([]);
        let targets = json!([{"reason": "targets", "specs": []}, shape, true]);
        let attack = json!([{"reason": "attackers"}, {"shape": "declare", "act": "attack",
            "rows": [], "pairs": [], "ends": [], "limits": []}, false]);
        let bot = Automation::parse("bot,person,person,person@0").unwrap();
        let mut seats = Practice::seats(bot, &super::fixture_catalog().into());
        let mut play = |turn: u64, decision: &serde_json::Value| {
            o["view"]["turn"]["number"] = turn.into();
            let d = &mut o["decision"];
            [d["reason"], d["shape"], d["cancel"]] = [0, 1, 2].map(|i| decision[i].clone());
            let answer = seats.decide(0, &serde_json::from_value(o.clone()).unwrap(), 0);
            serde_json::to_value(answer.unwrap()).unwrap()["picks"].to_string()
        };
        let cancelled = [&priority, &targets, &priority].map(|d| play(1, d));
        assert_eq!(cancelled, ["[[0]]", "null", "[[1]]"]);
        let returned = [&priority, &attack, &priority, &attack, &priority].map(|d| play(2, d));
        assert_eq!(returned, ["[[0]]", "[]", "[[0]]", "[]", "[[1]]"]);
    }
    // CR 103.5: a hand with no land goes back until the next would be under
    // five cards, and the bottom never takes the only land.
    #[test]
    fn practice_mulligans_a_hand_with_no_land_down_to_five() {
        use {mtg_server::practice::Practice, serde_json::json};
        let bot = Automation::parse("bot,person,person,person@0").unwrap();
        let mut seats = Practice::seats(bot, &super::fixture_catalog().into());
        let mut o = serde_json::to_value(super::opening_observation()).unwrap();
        let spell = o["view"]["objects"][0]["characteristics"].clone();
        let mut hand = vec![];
        let mut land = json!(null);
        for card in o["view"]["objects"].as_array_mut().unwrap() {
            if card["zone"]["zone"] == "hand" {
                land = std::mem::replace(&mut card["characteristics"], spell.clone());
                hand.push(json!({"candidate": "object", "object": card["handle"]}));
            }
        }
        let mut answer = |o: &serde_json::Value| {
            let answer = seats.decide(0, &serde_json::from_value(o.clone()).unwrap(), 0);
            serde_json::to_value(answer.unwrap()).unwrap()
        };
        let mut flags = |o: &mut serde_json::Value| {
            [0, 1, 2, 3].map(|bottom| {
                o["decision"]["reason"]["mulligans_taken"] = bottom.into();
                o["decision"]["reason"]["bottom_if_mulligan"] = bottom.into();
                answer(o)["picks"][0][0].as_u64().unwrap()
            })
        };
        let (keep, mulligan) = (0, 1);
        assert_eq!(flags(&mut o), [mulligan, mulligan, mulligan, keep]);
        let last = &hand.last().unwrap()["object"];
        for card in o["view"]["objects"].as_array_mut().unwrap() {
            if card["handle"] == *last {
                card["characteristics"] = land.clone();
            }
        }
        assert_eq!(flags(&mut o), [keep; 4]);
        let only = hand.len() - 1;
        let items: Vec<_> = (0..hand.len()).collect();
        o["decision"]["reason"] = json!({"reason": "bottom_opening"});
        o["decision"]["candidates"] = json!(hand);
        o["decision"]["shape"] = json!({"shape": "order", "items": items, "min": 2, "max": 2});
        let order = answer(&o)["order"].clone();
        assert_eq!(order.as_array().unwrap().len(), 2);
        assert!(!order.as_array().unwrap().contains(&json!(only)));
    }
    // Two targets that must differ (CR 115.3): each slot's first candidate
    // collides, so the alternatives start with a distinct pair.
    #[test]
    fn alternatives_satisfy_joint_rules_the_minimum_pick_breaks() {
        let slot = Slot {
            role: mtg_core::SlotRole::Choice,
            subject: None,
            allowed: vec![0, 1],
            min: 1,
            max: 1,
            repeat: false,
        };
        let mut obs = super::opening_observation();
        let d = obs.decision.as_mut().unwrap();
        d.cancel = true;
        d.shape = Shape::Pick {
            slots: vec![slot.clone(), slot.clone()],
            rules: vec![JointRule::Distinct { slots: vec![0, 1] }],
        };
        let picks = [[0, 1], [1, 0]].map(|p| p.map(|i| vec![i]).to_vec());
        let [first, second] = picks.map(|picks| Answer::Pick { picks });
        assert_eq!(alternatives(d), [first, second, Answer::Cancel]);
        // A required pick with nothing to pick leaves only Cancel (CR 734.1).
        d.shape = Shape::Pick {
            slots: vec![Slot {
                allowed: vec![],
                ..slot.clone()
            }],
            rules: vec![],
        };
        assert_eq!(alternatives(d), [Answer::Cancel]);
        d.cancel = false;
        d.reason = mtg_core::Reason::ChosenObjectCost {
            action: mtg_core::CostChoiceAction::Tap,
        };
        d.candidates = (0..4)
            .map(|player| mtg_core::Candidate::Player {
                player: mtg_core::PlayerId(player),
            })
            .collect();
        d.shape = Shape::Pick {
            slots: vec![Slot {
                allowed: vec![0, 1, 2, 3],
                max: 4,
                ..slot.clone()
            }],
            rules: vec![JointRule::WeightAtLeast {
                weights: [0, 2, 4, 1].map(Into::into).to_vec(),
                min: 7.into(),
            }],
        };
        let mut seats = super::seats("bot,person,person,person");
        let picks = vec![vec![1, 2, 3]];
        assert_eq!(seats.decide(0, &obs, 0).unwrap(), Answer::Pick { picks });

        let offer_shape = Shape::Pick {
            slots: vec![slot],
            rules: vec![],
        };
        // A passive seat attacks if it must (CR 508.1d) and declines every "you may".
        let d = obs.decision.as_mut().unwrap();
        d.reason = mtg_core::Reason::Attackers;
        let row = |subject, wants| mtg_core::DeclareRow {
            subject,
            allowed: vec![3],
            most: 1,
            wants,
            others: 0,
        };
        let mut problem = mtg_core::Declare {
            act: mtg_contracts::kir::Declaration::Attack,
            rows: vec![row(0, 0), row(1, 1)],
            pairs: vec![],
            prices: vec![],
            ends: vec![],
            limits: vec![],
            default: None,
        };
        problem.default = Some(mtg_core::declare::repair(&problem, &[vec![], vec![]]));
        d.shape = Shape::Declare(problem);
        let mut seats = super::seats("passive,bot,bot,bot");
        let picks = vec![vec![], vec![3]];
        assert_eq!(seats.decide(0, &obs, 0).unwrap(), Answer::Pick { picks });
        let d = obs.decision.as_mut().unwrap();
        (d.reason, d.shape) = (mtg_core::Reason::OptionalEffect, offer_shape);
        let offer = [Flag::Accept, Flag::Decline].map(|flag| Candidate::Flag { flag });
        obs.decision.as_mut().unwrap().candidates = offer.into();
        let picks = vec![vec![1]];
        assert_eq!(seats.decide(0, &obs, 0).unwrap(), Answer::Pick { picks });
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
        let f = super::resume_reader::Fixture::new();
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

mod protocol {

    use mtg_server::protocol::*;

    use serde_json::Value;

    use serde_json::json;
    fn command(response: Value) -> Value {
        json!({"protocol_version":mtg_server::protocol::PROTOCOL_VERSION,"command_id":"0123456789abcdef0123456789abcdef","expected_revision":"0","command":{"kind":"decision","token":"viewer-token","answer":response}})
    }
    #[test]
    fn resume_schema_rejects_extra_fields_versions_and_size_is_inclusive() {
        let mut resume = SeatResume {
            protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
            match_id: "a1".into(),
            viewer: mtg_core::PlayerId(0),
            engine_build_id: "e".into(),
            server_build_id: "s".into(),
            profile: "commander-foundations-v1".into(),
            next: Counter::new(u64::MAX),
            state: ResumeState::Pending,
            lifecycle: None,
            stop: None,
            outcome: None,
            cards: vec![],
        };
        let validator = jsonschema::draft7::options()
            .build(&serde_json::to_value(resume_schema()).unwrap())
            .unwrap();
        let original = serde_json::to_value(&resume).unwrap();
        validator.validate(&original).unwrap();
        for field in ["seed", "profile_sha256", "viewer_revision", "work"] {
            let mut invalid = original.clone();
            invalid[field] = json!(0);
            assert!(!validator.is_valid(&invalid));
        }
        let mut invalid = original.clone();
        invalid["protocol_version"] = json!(1);
        assert!(!validator.is_valid(&invalid));
        let mut invalid = original;
        invalid["state"]["observation"] = json!(null);
        assert!(!validator.is_valid(&invalid));
        let length = checked_resume(&resume).unwrap().len();
        resume
            .match_id
            .push_str(&"x".repeat(MAX_RESUME_BYTES - length));
        assert_eq!(checked_resume(&resume).unwrap().len(), MAX_RESUME_BYTES);
        resume.match_id.push('x');
        assert!(checked_resume(&resume).is_err());
    }
    #[test]
    fn command_boundary_rejects_duplicates_unknown_fields_and_protocol_mismatch() {
        let decoder = CommandDecoder::new().unwrap();
        let base = command(json!({"answer":"pick","picks":[[0]]}));
        decoder.decode(&base.to_string()).unwrap();
        let mut extra = base.clone();
        extra["command"]["answer"]["seed"] = json!(1);
        assert!(decoder.decode(&extra.to_string()).is_err());
        let mut extra = base.clone();
        extra["command"]["extra"] = json!(1);
        assert!(decoder.decode(&extra.to_string()).is_err());
        let duplicate = base.to_string().replace(
            "\"answer\":\"pick\"",
            "\"answer\":\"order\",\"answer\":\"pick\"",
        );
        assert!(decoder.decode(&duplicate).is_err());
        let mut wrong = base.clone();
        wrong["protocol_version"] = json!(1);
        assert!(decoder.decode(&wrong.to_string()).is_err());
        let mut wrong = base.clone();
        wrong["command_id"] = json!("short");
        assert!(decoder.decode(&wrong.to_string()).is_err());
        let mut wrong = base.clone();
        wrong["expected_revision"] = json!(0);
        assert!(decoder.decode(&wrong.to_string()).is_err());
        let mut wrong = base.clone();
        wrong["command"]["kind"] = json!("raw_receipt");
        assert!(decoder.decode(&wrong.to_string()).is_err());
        assert!(decoder.decode(&" ".repeat(MAX_COMMAND_BYTES + 1)).is_err());
    }
    #[test]
    fn counters_are_exact_canonical_strings_and_overflow_is_explicit() {
        for n in [0, 1, JS_MAX_SAFE_INTEGER, JS_MAX_SAFE_INTEGER + 1, u64::MAX] {
            let counter = Counter::new(n);
            let encoded = serde_json::to_string(&counter).unwrap();
            assert_eq!(encoded, format!("\"{n}\""));
            assert_eq!(serde_json::from_str::<Counter>(&encoded).unwrap(), counter);
        }
        for invalid in ["01", "-0", "+1", " 1", "1 ", "1.0", "18446744073709551616"] {
            assert!(serde_json::from_value::<Counter>(json!(invalid)).is_err());
        }
        assert!(Counter::new(u64::MAX).checked_next().is_err());
        let schema = serde_json::to_value(schema::<Counter>(false)).unwrap();
        let validator = jsonschema::draft7::options().build(&schema).unwrap();
        for text in [
            "0",
            "1",
            "9999999999999999999",
            "10000000000000000000",
            "18446744073709551614",
            "18446744073709551615",
        ] {
            assert!(validator.is_valid(&json!(text)), "{text}");
        }
        for text in [
            "01",
            "-1",
            "18446744073709551616",
            "18446744073709551619",
            "18446744073709551620",
            "18446744073709552000",
            "19000000000000000000",
            "99999999999999999999",
        ] {
            assert!(!validator.is_valid(&json!(text)), "{text}");
        }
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
        Game::new(Prepared::admit_pod(super::fixture_catalog(), super::pod_config()).unwrap())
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
    fn counted(count: Arc<AtomicUsize>) -> Processor {
        Arc::new(move |job| {
            count.fetch_add(1, Ordering::SeqCst);
            actual_hash(job)
        })
    }
    #[test]
    fn every_record_in_full_and_partial_batches_is_actually_hashed_even_if_state_identical() {
        let game = game();
        for length in [0, 1, 5, 6, 7, 12, 13] {
            let count = Arc::new(AtomicUsize::new(0));
            let mut pool = pool(counted(count.clone()));
            for index in 1..=length {
                pool.enqueue(job(&game, index)).unwrap();
                assert!(pool.pending.len() <= BATCH_SIZE);
                if index % 6 == 0 {
                    pool.barrier().unwrap();
                }
            }
            pool.finish().unwrap();
            assert_eq!(
                count.load(Ordering::SeqCst),
                usize::try_from(length).unwrap()
            );
        }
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

mod resume_reader {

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
    pub(super) struct Fixture {
        pub root: PathBuf,
        pub directory: PathBuf,
        pub worker: Worker,
        _cleanup: FixtureRoot,
    }
    impl Fixture {
        pub(super) fn new() -> Self {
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
                super::pod_config(),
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
        pub(super) fn settle(&mut self) {
            for _ in 0..1000 {
                if !matches!(self.worker.host_state().phase, WorkerPhase::Running) {
                    return;
                }
                self.worker.advance(self.worker.test_clock()).unwrap();
            }
            panic!("bounded worker settle");
        }
        pub(super) fn reader(&self) -> Arc<ResumeReader> {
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
        pub(super) fn begin_first_cast(&mut self) {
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
        super::fixture_catalog()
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

mod views {

    use mtg_server::protocol::ViewChanges;
    use serde_json::Value;
    use serde_json::json;

    /// Applies changes the way a client does (protocol.rs `ViewChanges`).
    pub(super) fn apply(base: &mut Value, changes: &ViewChanges) {
        let top = base.as_object_mut().unwrap();
        changes.remove.iter().for_each(|key| drop(top.remove(key)));
        top.extend(changes.set.clone());
        let view = top.get_mut("view").unwrap().as_object_mut().unwrap();
        changes
            .view_remove
            .iter()
            .for_each(|key| drop(view.remove(key)));
        view.extend(changes.view_set.clone());
        let rows = view.get_mut("objects").unwrap().as_array_mut().unwrap();
        rows.retain(|row| !changes.removed_objects.iter().any(|h| row["handle"] == **h));
        for row in &changes.objects {
            match rows.iter_mut().find(|old| old["handle"] == row["handle"]) {
                Some(old) => *old = row.clone(),
                None => rows.push(row.clone()),
            }
        }
        if let Some(order) = &changes.object_order {
            rows.sort_by_key(|row| order.iter().position(|h| row["handle"] == **h));
        }
    }

    #[test]
    fn a_live_full_view_carries_the_advance_events_and_its_resume_form_none() {
        let at = |turn: u32| json!({"view": {"viewer": 0, "turn": {"number": turn}}});
        let look = json!({"kind": "revealed", "player": 1, "from": {"zone": "hand", "owner": 1},
            "cards": ["oracle"], "looked": true});
        let events = vec![serde_json::from_value(look.clone()).unwrap()];
        let read = |text: &str| serde_json::from_str::<Value>(text).unwrap();
        let e = mtg_server::views::Encoded::view(
            Some(&at(1)),
            &at(2),
            &at(2).to_string(),
            "",
            Some(events),
        );
        let (wire, latest) = e
            .map(|e| {
                (
                    read(&e.wire.render().unwrap()),
                    read(&e.latest.render().unwrap()),
                )
            })
            .unwrap();
        assert!(wire["kind"] == "view_replaced" && wire["events"] == json!([look]));
        assert!(latest.get("events").is_none() && latest["observation"] == wire["observation"]);
        let none = mtg_server::views::Encoded::view(
            None,
            &at(2),
            &at(2).to_string(),
            "",
            Some(Vec::new()),
        )
        .unwrap();
        assert_eq!(read(&none.wire.render().unwrap())["events"], json!([]));
        let unknown =
            mtg_server::views::Encoded::view(None, &at(2), &at(2).to_string(), "", None).unwrap();
        assert!(
            read(&unknown.wire.render().unwrap())
                .get("events")
                .is_none()
        );
    }
}

#[path = "."]
mod worker {
    // Private to the library: compiled here rather than exposed for the test.
    #[allow(dead_code)]
    #[path = "../../src/ipc/halt.rs"]
    mod halt;
    use mtg_contracts::{Catalog, canonical, digest};
    use mtg_core::{Answer, Budget, CoreInputIdentity, Game, PlayerId};
    use mtg_server::codec::exact as strict_read;
    use mtg_server::ipc::{WorkerErrorCode, WorkerReply};
    use mtg_server::protocol::{
        BoardAnswer, CommandBody, CommandEnvelope, CommandExecutionStatus, Counter,
        ExecutionStatus, GoOnOffer, LimitKind, Publication, RejectionReason, RulesResult,
        SubmissionResult,
    };
    use mtg_server::recent::Recent;
    use mtg_server::recovery_hashes::{AfterHashPool, BATCH_SIZE};
    use mtg_server::start::MatchStart;
    use mtg_server::store::Head;

    use mtg_server::worker::*;

    #[test]
    fn cause_markers_do_not_count_toward_the_table_event_limit() {
        use mtg_core::{VisibleBatchCause, VisibleTableEvent::*};
        let events = |n| {
            let cause = VisibleBatchCause::Turn;
            let drawn = Drawn {
                player: PlayerId(0),
                count: 1.into(),
            };
            let pair = vec![Batch { cause }, drawn];
            mtg_core::Seats::from([(); 4].map(|()| vec![pair.clone(); n].concat()))
        };
        let full = buffer_table_events(events(1000), events(24)).unwrap();
        assert_eq!(full[0].len(), 2048);
        assert!(buffer_table_events(full, events(1)).is_none());
    }

    use std::{
        fs::{self, OpenOptions},
        io::Write,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };
    struct Temp(super::TempDir);
    impl Temp {
        fn new() -> Self {
            Self(super::TempDir::new("mtg-worker"))
        }
        fn pod(&self) -> PathBuf {
            self.0.0.join("pod")
        }
    }
    fn catalog() -> Catalog {
        super::fixture_catalog()
    }
    fn create() -> (Temp, Worker) {
        let temp = Temp::new();
        let worker = Worker::create(
            &temp.pod(),
            catalog(),
            super::pod_config(),
            "a1",
            Instant::now(),
        )
        .unwrap();
        (temp, worker)
    }
    fn now(worker: &Worker) -> Instant {
        worker.last_sample.unwrap()
    }
    fn settle(worker: &mut Worker) {
        for _ in 0..1000 {
            if !matches!(worker.host.phase, WorkerPhase::Running) {
                return;
            }
            worker.advance(now(worker)).unwrap();
        }
        panic!("worker progress limit");
    }
    fn decision(worker: &Worker) -> (u8, mtg_core::Decision<mtg_core::Viewer>) {
        for seat in 0..4u8 {
            if let Some(request) = observe(&worker.game, seat).unwrap().decision {
                return (seat, request);
            }
        }
        panic!("no ready request")
    }
    /// Scripted answer for `seat`'s open decision.
    fn scripted_answer(
        seat: u8,
        observation: &mtg_core::Observation,
        policy: &mut mtg_server::policy::Scripted,
        seed: u64,
    ) -> Answer {
        use mtg_server::policy::{PolicyInput, SeatPolicy};
        let input = PolicyInput {
            seat,
            observation,
            seed,
            deadline: Instant::now(),
        };
        policy.decide(&input).unwrap()
    }
    fn request(worker: &Worker, seat: u8, id: u64, body: CommandBody) -> CommandEnvelope {
        CommandEnvelope {
            protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
            command_id: format!("{id:032x}"),
            expected_revision: Counter::new(worker.host.viewer_cursors[usize::from(seat)]),
            command: body,
        }
    }
    fn keep(worker: &Worker, id: u64) -> (u8, CommandEnvelope) {
        let (seat, r) = decision(worker);
        assert!(matches!(r.reason, mtg_core::Reason::OpeningHand { .. }));
        (
            seat,
            request(
                worker,
                seat,
                id,
                CommandBody::Decision {
                    token: r.id.clone(),
                    answer: r
                        .pick_one(&mtg_core::Candidate::Flag {
                            flag: mtg_core::Flag::Keep,
                        })
                        .unwrap(),
                },
            ),
        )
    }

    fn mutate_record(directory: &Path, mutate: impl FnOnce(&mut serde_json::Value)) {
        let db = rusqlite::Connection::open(directory.join("match.sqlite3")).unwrap();
        let body: String = db
            .query_row("SELECT body FROM records WHERE sequence=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&body).unwrap();
        mutate(&mut value);
        db.execute(
            "UPDATE records SET body=?1 WHERE sequence=1",
            [canonical(&value).unwrap()],
        )
        .unwrap();
    }
    /// A seat's stream as its client holds it: cursor, view, changes applied, turns begun.
    #[derive(Default)]
    struct Followed(u64, Option<serde_json::Value>, usize, Vec<u64>);
    /// Applies what `seat`'s stream has gained, checking every change against its digest.
    fn follow(w: &Worker, seat: u8, stream: &mut Followed) -> serde_json::Value {
        loop {
            let Followed(cursor, view, changed, turns) = &mut *stream;
            let page = w.stream_page(seat, *cursor, 32).unwrap().decode().unwrap();
            for entry in page.entries {
                match entry.publication {
                    Publication::ViewReplaced { observation, .. } => {
                        turns.push(observation.view.turn.number);
                        *view = Some(serde_json::to_value(observation).unwrap());
                    }
                    Publication::ViewChanged {
                        changes, digest, ..
                    } => {
                        let view = view.as_mut().unwrap();
                        super::views::apply(view, &changes);
                        assert_eq!(mtg_contracts::digest(view).unwrap(), digest);
                        assert_eq!(view["view"]["turn"]["number"], turns[turns.len() - 1]);
                        *changed += 1;
                    }
                    _ => {}
                }
            }
            *cursor = page.next.get();
            if !page.has_more {
                return view.clone().unwrap();
            }
        }
    }
    #[test]
    fn automated_seats_answer_through_the_command_path_and_fall_back_to_scripted() {
        use mtg_server::policy::{PolicyInput, Scripted, SeatPolicy, Threaded};
        struct Slow(Scripted);
        impl SeatPolicy for Slow {
            fn decide(&mut self, input: &PolicyInput<'_>) -> Result<Answer, String> {
                std::thread::sleep(Duration::from_millis(30));
                self.0.decide(input)
            }
        }
        struct Broken;
        impl SeatPolicy for Broken {
            fn decide(&mut self, _: &PolicyInput<'_>) -> Result<Answer, String> {
                Err("broken".into())
            }
        }
        let (temp, mut worker) = create();
        worker.set_automation(
            super::seats("person,bot,bot,bot")
                .with_policy(
                    1,
                    Box::new(Threaded::spawn(Slow(Scripted::default()))),
                    Duration::from_millis(2),
                )
                .with_policy(2, Box::new(Broken), Duration::from_millis(50)),
        );
        // Seat 0 and automated seat 3 follow their streams: each change rebuilds
        // its digest within one turn; each turn starts full.
        let mut s = [Followed::default(), Followed::default()];
        let mut human = Scripted::default();
        let mut status = worker.step(Instant::now(), Worker::advance).unwrap();
        for id in 0..60 {
            while matches!(status, ExecutionStatus::Running) {
                status = worker.step(Instant::now(), Worker::advance).unwrap();
            }
            follow(&worker, 0, &mut s[0]);
            follow(&worker, 3, &mut s[1]);
            // Only the human seat is ever left to act.
            assert!(matches!(status, ExecutionStatus::Waiting));
            assert_eq!(worker.host.ready, [true, false, false, false]);
            let obs = observe(&worker.game, 0).unwrap();
            let token = obs.decision.as_ref().unwrap().id.clone();
            let answer = scripted_answer(0, &obs, &mut human, 0);
            let request = request(&worker, 0, id, CommandBody::Decision { token, answer });
            assert!(matches!(
                worker.submit(0, request, Instant::now()).unwrap(),
                SubmissionResult::Accepted { .. }
            ));
            status = ExecutionStatus::Running;
        }
        for (seat, stream) in [0, 3].into_iter().zip(&mut s) {
            let got = follow(&worker, seat, stream);
            let mtg_server::protocol::ResumeState::Available { observation } =
                worker.resume(seat).unwrap().state
            else {
                panic!("committed view")
            };
            assert_eq!(got, serde_json::to_value(observation).unwrap());
            assert!(stream.2 > 0 && stream.3.windows(2).any(|p| p[0] < p[1]));
        }
        // The scripted seat plays: lands reach its battlefield.
        assert!(
            observe(&worker.game, 3)
                .unwrap()
                .view
                .objects
                .iter()
                .any(|o| {
                    o.controller == PlayerId(3)
                        && o.zone == mtg_core::Zone::Battlefield
                        && o.characteristics
                            .as_ref()
                            .is_some_and(|c| c.has_type(mtg_contracts::CardKind::Land))
                })
        );
        // Automated answers are ordinary durable records.
        let head = worker.head.clone();
        drop(worker);
        let recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(recovered.head, head);
        // A crash inside a step drops the whole step: recovery is back at
        // the previous step's digested head.
        let mut worker = recovered;
        worker.set_automation(super::seats("bot,bot,bot,bot"));
        worker.store.begin_batch().unwrap();
        worker.automate().unwrap();
        assert!(worker.head.sequence > head.sequence + 1);
        drop(worker);
        let mut worker = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(worker.head, head);
        // A seat answering past the streak limit in one step pauses the match.
        worker.streak_limit = 1;
        worker.set_automation(super::seats("bot,bot,bot,bot"));
        while worker.step(Instant::now(), Worker::advance).unwrap() == ExecutionStatus::Running {}
        let stalled = PauseReason::AutomationFailed;
        assert_eq!(worker.host.phase, WorkerPhase::Paused { reason: stalled });
    }
    /// A match of `players` of the dynamic profile, on exactly its decks' cards.
    fn dynamic_match(players: usize) -> (Temp, Catalog, Worker) {
        let mut config = super::pod_config();
        config.profile = mtg_core::HOSTED_DYNAMIC_PROFILE.into();
        let decks = config.decks.iter().cycle().take(players).cloned();
        config.decks = mtg_core::Seats::from_vec(decks.collect()).unwrap();
        let mut projection = catalog();
        let rows = || config.decks.iter().flat_map(|deck| &deck.cards);
        (projection.definitions).retain(|d| rows().any(|row| row.oracle_id == d.oracle_id));
        let (temp, now) = (Temp::new(), Instant::now());
        let worker = Worker::create(&temp.pod(), projection.clone(), config, "a1", now).unwrap();
        (temp, projection, worker)
    }
    #[test]
    fn matches_of_two_and_of_six_take_answers_restart_and_play_on() {
        for (players, modes) in [(2, "person,bot"), (6, "person,bot,bot,bot,bot,bot")] {
            let (temp, projection, mut worker) = dynamic_match(players);
            let mut policy = mtg_server::policy::Scripted::default();
            let mut play = |worker: &mut Worker, ids: std::ops::Range<u64>| {
                worker.set_automation(super::seats(modes));
                for id in ids {
                    while worker.step(now(worker), Worker::advance).unwrap()
                        == ExecutionStatus::Running
                    {}
                    let observation = observe(&worker.game, 0).unwrap();
                    let token = observation.decision.as_ref().unwrap().id.clone();
                    let answer = scripted_answer(0, &observation, &mut policy, id);
                    let command = request(worker, 0, id, CommandBody::Decision { token, answer });
                    let result = worker.submit(0, command, now(worker)).unwrap();
                    assert!(matches!(result, SubmissionResult::Accepted { .. }));
                }
                observe(&worker.game, 0).unwrap().view
            };
            let before = play(&mut worker, 1..20);
            assert_eq!(before.players.len(), players);
            assert!(worker.stream_page(players as u8, 0, 32).is_err());
            let head = worker.head.clone();
            drop(worker);
            let mut worker =
                Worker::recover(&temp.pod(), projection, "a1", Instant::now()).unwrap();
            assert_eq!(worker.head, head);
            assert_eq!(observe(&worker.game, 0).unwrap().view, before);
            assert!(play(&mut worker, 20..30).turn.number >= before.turn.number);
        }
    }
    #[test]
    fn hosted_dynamic_profile_plays_its_deck_projection_and_recovers() {
        let (temp, projection, mut worker) = dynamic_match(4);
        worker.set_automation(super::seats("bot,passive,bot,bot"));
        let turn = |worker: &Worker| observe(&worker.game, 0).map_or(0, |o| o.view.turn.number);
        for _ in 0..10_000 {
            if turn(&worker) > 4 {
                break;
            }
            worker.step(Instant::now(), Worker::advance).unwrap();
        }
        assert!(turn(&worker) > 4);
        // CR 514.1: the passive seat played none of its eight cards.
        let view = observe(&worker.game, 1).unwrap().view;
        let owner = PlayerId(1);
        let grave = |o: &&mtg_core::VisibleObject| o.zone == mtg_core::Zone::Graveyard { owner };
        let discarded = view.objects.iter().filter(grave).count();
        assert_eq!((view.players[1].hand_count, discarded), (7, 1));
        let head = worker.head.clone();
        drop(worker);
        let recovered = Worker::recover(&temp.pod(), projection, "a1", Instant::now()).unwrap();
        assert_eq!(recovered.head, head);
    }
    /// Two records that leave the game as it was, for `Worker::step`.
    fn pause_and_resume(w: &mut Worker, t: Instant) -> Result<ExecutionStatus, String> {
        w.clock(ClockControl::Pause, t)?;
        w.clock(ClockControl::Resume, now(w))
    }
    /// Submits the open decision's pass, or (`act`) its first other candidate.
    fn pick(worker: &mut Worker, id: u64, act: bool) {
        let (seat, offer) = decision(worker);
        let pass = mtg_core::Candidate::Action {
            action: mtg_core::Action::Pass,
        };
        let choice = (offer.candidates.iter()).find(|c| (**c != pass) == act);
        let answer = offer.pick_one(choice.unwrap()).unwrap();
        let token = offer.id;
        let command = request(worker, seat, id, CommandBody::Decision { token, answer });
        worker.submit(seat, command, now(worker)).unwrap();
    }
    const BEARS: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
    const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
    /// A board's seat with one card in hand and `mana` floating.
    fn board_seat(seat: u8, hand: &str, mana: serde_json::Value) -> serde_json::Value {
        let card = |zone: &str, i: u8, oracle_id: &str| {
            serde_json::json!({"handle": format!("{seat}{zone}{i}"), "oracle_id": oracle_id,
                "counters": [], "unexplained": []})
        };
        let library: Vec<_> = (0..9).map(|i| card("library", i, FOREST)).collect();
        serde_json::json!({
            "life": "31", "starting_life": "40", "counters": {}, "mana": mana,
            "citys_blessing": false, "ring_temptations": "0", "commanders": [],
            "hand": [card("hand", 0, hand)], "library": library, "graveyard": [],
            "exile": [], "command": [], "unexplained": []})
    }
    fn permanent(
        handle: &str,
        player: u8,
        kind: serde_json::Value,
        damage: &str,
        goaded_by: &[u8],
    ) -> serde_json::Value {
        serde_json::json!({"handle": handle, "kind": kind, "owner": player, "controller": player,
            "entered_this_turn": false, "ready": true, "tapped": false, "damage": damage,
            "counters": [], "unlocked": [], "prepared": false, "monstrous": false,
            "goaded_by": goaded_by, "back_face": false, "phased_out": false,
            "ring_bearer": false, "unexplained": []})
    }
    /// Seat 0's main phase on turn 6, in the second round.
    fn board_start(
        seats: &[serde_json::Value],
        battlefield: &[serde_json::Value],
    ) -> mtg_core::BoardStart {
        serde_json::from_value(serde_json::json!({
            "seats": seats, "active": 0, "turn": 6, "round": 2, "step": "precombat_main", "lands_played": 0,
            "battlefield": battlefield, "unexplained": []}))
        .unwrap()
    }
    /// The catalog for `board`, with the cards `extra` names from fixture `ir`.
    fn board_cards(ir: &str, extra: &[&str], board: &mtg_core::BoardStart) -> Catalog {
        let mut cards = catalog();
        cards
            .definitions
            .retain(|d| !extra.contains(&&*d.oracle_id));
        let more = Catalog::read(ir).unwrap().definitions;
        (cards.definitions).extend(more.into_iter().filter(|d| extra.contains(&&*d.oracle_id)));
        (cards.definitions).sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        mtg_core::board_catalog(&cards, board).unwrap()
    }
    /// The seat drafting an attack reads what every seat's view says once it is declared.
    #[test]
    fn a_drafted_attack_is_forecast_for_its_seat_and_then_shown_to_all() {
        use mtg_server::protocol::{Draft, DraftCheckRequest};
        let seats = [0, 1, 2].map(|seat| board_seat(seat, FOREST, serde_json::json!({})));
        let bears = serde_json::json!({"card": {"oracle_id": BEARS}});
        let board = Box::new(board_start(
            &seats,
            &[permanent("bears", 0, bears, "0", &[])],
        ));
        let (cards, seed) = (
            mtg_core::board_catalog(&catalog(), &board).unwrap(),
            [3; 32],
        );
        let looks = Default::default();
        let start = MatchStart::Board { board, looks, seed };
        let temp = Temp::new();
        let mut worker = Worker::create(&temp.pod(), cards, start, "a1", Instant::now()).unwrap();
        let mut id = 0;
        let offer = loop {
            settle(&mut worker);
            let (_, offer) = decision(&worker);
            if offer.reason == mtg_core::Reason::Attackers {
                break offer;
            }
            id += 1;
            pick(&mut worker, id, false);
        };
        let mtg_core::Shape::Declare(declare) = &offer.shape else {
            panic!("{offer:?}")
        };
        let picks = vec![vec![declare.rows[0].allowed[0]]];
        let asked = DraftCheckRequest {
            protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
            expected_revision: Counter::new(worker.host.viewer_cursors[0]),
            token: offer.id.clone(),
            draft: Draft::Pick {
                picks: picks.clone(),
            },
        };
        let (verdict, draft) = asked.check(worker.resume(0).unwrap()).unwrap();
        let mut draft = draft.unwrap();
        let rows = worker.combat_draft(&draft).unwrap();
        assert!(verdict.admissible);
        assert_eq!(rows[0].result.as_ref().unwrap().life, 29.into());
        draft.seat = 1;
        assert_eq!(worker.combat_draft(&draft), None);
        let (token, answer) = (offer.id, Answer::Pick { picks });
        let command = request(&worker, 0, id + 1, CommandBody::Decision { token, answer });
        let mut streams: [Followed; 3] = Default::default();
        let mut shown = |w: &Worker| -> Vec<Option<serde_json::Value>> {
            let views = (0..).zip(&mut streams).map(|(seat, s)| follow(w, seat, s));
            views.map(|v| v.get("combat_forecast").cloned()).collect()
        };
        assert_eq!(shown(&worker), vec![None; 3]);
        worker.submit(0, command, now(&worker)).unwrap();
        settle(&mut worker);
        let rows = serde_json::to_value(rows).unwrap();
        assert_eq!(shown(&worker), vec![Some(rows); 3]);
        // The damage dealt is the damage forecast, and takes the rows out of every stream.
        worker.set_automation(super::seats("bot,bot,bot"));
        while observe(&worker.game, 0).unwrap().view.players[1].life != 29.into() {
            worker.step(Instant::now(), Worker::advance).unwrap();
        }
        assert_eq!(shown(&worker), vec![None; 3]);
    }
    /// Every copy but half of each deck's Forests came in with a look that names
    /// its card, and the same game without looks never differs.
    #[test]
    fn a_card_shows_its_look_to_who_can_see_it_and_nothing_else_changes() {
        let config = super::pod_config();
        let look = |oracle_id: &str, copy| format!("{}-{copy}", &oracle_id[..8]);
        let looks = config.decks.iter().map(|deck| {
            let rows = deck.cards.iter().map(|row| {
                let looked = row.count / (1 + u32::from(row.oracle_id == FOREST));
                let copies = (0..looked).map(|copy| Some(look(&row.oracle_id, copy % 2)));
                (row.oracle_id.clone(), copies.collect::<Vec<_>>())
            });
            rows.collect::<std::collections::BTreeMap<_, _>>()
        });
        let looks = looks.collect::<Vec<_>>();
        let mut many = looks.clone();
        (many[0].values_mut().next().unwrap()).extend(vec![None; 100]);
        let start = |looks| MatchStart::Decks {
            config: config.clone(),
            looks,
        };
        assert!(start(looks.clone()).check_looks().is_ok());
        assert!(start(many).check_looks().is_err());
        let (temp, plain) = (Temp::new(), Temp::new());
        let create = |temp: &Temp, start| {
            let mut worker =
                Worker::create(&temp.pod(), catalog(), start, "a1", Instant::now()).unwrap();
            // Time never ends a step, so both games take the same ones.
            worker.step_budget = Duration::from_secs(600);
            worker.set_automation(super::seats("bot,bot,bot,bot"));
            worker
        };
        let mut worker = create(&temp, start(looks));
        let mut bare = create(&plain, start(Default::default()));
        let mut streams: [Followed; 4] = Default::default();
        let (mut shown, mut unlooked) = (std::collections::BTreeSet::new(), 0);
        let mut recovered = false;
        loop {
            for w in [&mut worker, &mut bare] {
                w.step(now(w), Worker::advance).unwrap();
            }
            assert_eq!(worker.state_sha256(), bare.state_sha256());
            let mut turn = 0;
            for (seat, stream) in (0..).zip(&mut streams) {
                let view = follow(&worker, seat, stream);
                turn = view["view"]["turn"]["number"].as_u64().unwrap();
                let empty = serde_json::json!({});
                let looks = view.get("card_looks").unwrap_or(&empty);
                let mut looks = looks.as_object().unwrap().clone();
                for row in view["view"]["objects"].as_array().unwrap() {
                    let (card, zone) = (row["oracle_id"].as_str().unwrap(), &row["zone"]);
                    match looks.remove(row["handle"].as_str().unwrap()) {
                        Some(look) => {
                            let look = look.as_str().unwrap();
                            assert!(look.starts_with(&card[..8]));
                            shown.insert((card.to_owned(), look.to_owned()));
                        }
                        None if card == FOREST => unlooked += 1,
                        None => assert!(card.is_empty() || row.get("copied_oracle_id").is_some()),
                    }
                    assert!(zone["zone"] != "hand" || zone["owner"] == seat);
                }
                assert!(looks.is_empty(), "a look without a card this seat sees");
            }
            if turn > 4 && recovered {
                break;
            }
            if turn > 2 && !recovered {
                recovered = true;
                let before = last_view(&worker);
                drop(worker);
                worker = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
                worker.step_budget = bare.step_budget;
                worker.set_automation(super::seats("bot,bot,bot,bot"));
                assert_eq!(last_view(&worker), before);
            }
        }
        assert!(unlooked > 0);
        let forests = shown.iter().filter(|(card, _)| card == FOREST);
        assert_eq!(forests.count(), 2);
        assert!(!last_view(&bare).contains("card_looks"));
    }
    fn last_view(worker: &Worker) -> String {
        canonical(&worker.resume(0).unwrap()).unwrap()
    }
    #[test]
    fn a_board_match_plays_on_and_recovers_and_a_refused_one_leaves_nothing() {
        // Bake into a Pie, which is on no seat's list.
        const FOOD_MAKER: &str = "1b9ec782-0ba1-41f1-bc39-d3302494ecb3";
        let seats = [0, 1, 2].map(|seat| board_seat(seat, FOREST, serde_json::json!({})));
        let food = serde_json::json!({"token": {
            "name": "Food", "legendary": false, "snow": false, "types": ["artifact"],
            "subtypes": ["Food"], "colors": [], "power": null, "toughness": null, "keywords": null,
            "text": "{2}, {T}, Sacrifice this token: You gain 3 life.", "makers": [FOOD_MAKER]}});
        let board = |damage: &str| -> mtg_core::BoardStart {
            let bears = serde_json::json!({"card": {"oracle_id": BEARS}});
            board_start(
                &seats,
                &[
                    permanent("bears", 1, bears, damage, &[2]),
                    permanent("food", 1, food.clone(), "0", &[]),
                ],
            )
        };
        let composed =
            include_str!("../../../game-engine/tests/fixtures/expected-composition-ir.json");
        let cards = board_cards(composed, &[FOOD_MAKER], &board("1"));
        let board = |damage| {
            let (board, seed) = (Box::new(board(damage)), [3; 32]);
            let looks = Default::default();
            MatchStart::Board { board, looks, seed }
        };
        let temp = Temp::new();
        // CR 704.5g: the first check would destroy it.
        assert!(
            Worker::create(&temp.pod(), cards.clone(), board("2"), "a1", Instant::now()).is_err()
        );
        assert_eq!(std::fs::read_dir(temp.pod()).unwrap().count(), 0);
        let mut worker =
            Worker::create(&temp.pod(), cards.clone(), board("1"), "a1", Instant::now()).unwrap();
        settle(&mut worker);
        let view = observe(&worker.game, 0).unwrap().view;
        assert_eq!(
            (view.turn.number, view.players[0].life.clone()),
            (6, 31.into())
        );
        // Four people could be here: none of them may see the others' hands.
        assert!(worker.board().is_err());
        worker.set_automation(super::seats("person,passive,bot"));
        let Ok(BoardAnswer::Ready { export }) = worker.board() else {
            panic!("an open main phase");
        };
        let handles = export.board.battlefield.iter().map(|p| p.handle.0.as_str());
        assert_eq!(handles.collect::<Vec<_>>(), ["bears", "food"]);
        // Seat 0 plays its land, then taps it for mana.
        for id in 1..=2 {
            pick(&mut worker, id, true);
            settle(&mut worker);
        }
        // CR 508.1d: the passive seat's goaded bears must attack seat 0. The turn
        // after seat 2's is seat 0's.
        worker.set_automation(super::seats("passive,passive,bot"));
        worker.step_budget = Duration::ZERO;
        let turn = |worker: &Worker| observe(&worker.game, 0).unwrap().view.turn.number;
        for _ in 0..1000 {
            if turn(&worker) == 9 {
                break;
            }
            worker.step(Instant::now(), Worker::advance).unwrap();
        }
        let view = observe(&worker.game, 0).unwrap().view;
        assert_eq!(
            (view.turn.number, view.turn_owner, &view.players[0].life),
            (9, PlayerId(0), &29.into())
        );
        worker.set_automation(super::seats("person,passive,bot"));
        let reason = mtg_core::NotNow::NotMainPhase;
        assert_eq!(worker.board(), Ok(BoardAnswer::NotNow { reason }));
        let (head, state) = (worker.head.clone(), worker.state_sha256().unwrap());
        drop(worker);
        let open = |hook| {
            Worker::recover_forcing_fault(&temp.pod(), cards.clone(), "a1", Instant::now(), hook)
        };
        let mut recovered = open(None).unwrap();
        assert_eq!(recovered.head, head);
        assert_eq!(recovered.state_sha256().unwrap(), state);
        let objects = observe(&recovered.game, 0).unwrap().view.objects;
        let mut tokens = objects.iter().filter_map(|object| object.token.as_ref());
        let food = tokens.next().unwrap();
        assert_eq!(food.creator_oracle_id.as_deref(), Some(FOOD_MAKER));
        // A rule fault keeps the last main phase, though from before the snapshot.
        recovered.set_automation(super::seats("person,passive,bot"));
        let mut kept = None;
        for id in 3.. {
            settle(&mut recovered);
            match recovered.board().unwrap() {
                BoardAnswer::Ready { export } => kept = mtg_contracts::canonical(&export).ok(),
                BoardAnswer::NotNow { .. } if kept.is_some() => break,
                BoardAnswer::NotNow { .. } => {}
            }
            pick(&mut recovered, id, false);
        }
        for _ in 0..40 {
            recovered.step(now(&recovered), pause_and_resume).unwrap();
        }
        drop(recovered);
        // The match as test material: the same board, from the start, and nothing in a checkout.
        let game = &temp.0.0;
        let saved = game.join("registry/matches/a1");
        fs::create_dir_all(&saved).unwrap();
        std::os::unix::fs::symlink(temp.pod(), saved.join("worker")).unwrap();
        fs::write(saved.join("catalog.json"), canonical(&cards).unwrap()).unwrap();
        let mut binding = super::lifecycle::binding();
        binding.id = "a1".into();
        for (name, body) in [
            ("owner.lock", ""),
            ("binding.json", &*canonical(&binding).unwrap()),
        ] {
            fs::write(game.join(name), body).unwrap();
            fs::set_permissions(game.join(name), fs::Permissions::from_mode(0o600)).unwrap();
        }
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("board13-case");
        assert!(case(game, &checkout, usize::MAX).is_err() && !checkout.exists());
        // Outside the game.
        let out = super::TempDir::new("mtg-case");
        case(game, &out.join("out"), usize::MAX).unwrap();
        let written = fs::read_dir(out.join("out")).unwrap().count();
        let made = fs::read_to_string(out.join("out/board.json")).ok();
        assert_eq!((written, &made), (2, &kept));
        let mut worker = open(None).unwrap();
        pick(&mut worker, 99, false);
        worker.forced_fault = Some(worker.state_sha256().unwrap());
        worker.set_automation(super::seats("person,passive,bot"));
        worker.advance(now(&worker)).unwrap();
        let fault = worker.forced_fault.clone();
        drop(worker);
        open(fault).unwrap();
        let file = temp.pod().join(mtg_server::worker::KEPT_BOARD_FILE);
        assert_eq!(std::fs::read_to_string(file).ok(), kept);
    }
    #[test]
    fn rule_fault_pauses_at_the_last_good_boundary_and_replays() {
        let (temp, mut worker) = create();
        settle(&mut worker);
        let (seat, keep) = keep(&worker, 1);
        let id = keep.command_id.clone();
        worker.submit(seat, keep, now(&worker)).unwrap();
        let (before, cursor) = (worker.state_sha256().unwrap(), worker.host.viewer_cursors);
        worker.forced_fault = Some(before.clone());
        let status = worker.advance(now(&worker)).unwrap();
        assert_eq!(status, ExecutionStatus::ResourcePaused);
        let reason = PauseReason::RuleFault;
        assert_eq!(worker.host.phase, WorkerPhase::Paused { reason });
        let fault = worker.host.rule_fault.clone().unwrap();
        assert_eq!((fault.fault, fault.boundary), (None, worker.head.boundary));
        assert_eq!(worker.state_sha256().unwrap(), before);
        let pending = worker.command_execution(seat, &id).unwrap().unwrap();
        assert_eq!(pending.status, CommandExecutionStatus::Pending);
        // Each seat gets only the pause: no view, delta or event.
        for (index, after) in cursor.into_iter().enumerate() {
            let page = worker.stream_page(index as u8, after, 8).unwrap();
            let entries = page.decode().unwrap().entries;
            let [entry] = &entries[..] else {
                panic!("one entry")
            };
            let status = ExecutionStatus::ResourcePaused;
            assert_eq!(
                entry.publication,
                Publication::Lifecycle { status, stop: None }
            );
        }
        assert!(worker.clock(ClockControl::Resume, now(&worker)).is_err());
        let (head, host) = (worker.head.clone(), worker.host.clone());
        drop(worker);
        // The record is proved by running the advance again: the real engine
        // does not fault here, so recovery fails closed.
        let open = |hook| {
            Worker::recover_forcing_fault(&temp.pod(), catalog(), "a1", Instant::now(), hook)
        };
        assert!(open(None).is_err());
        let recovered = open(Some(before)).unwrap();
        assert_eq!((recovered.head, recovered.host), (head, host));
    }
    /// Seat 0 has cast Secure the Wastes for `x` Warriors and passed, and play
    /// has gone on as far as it can; with what opens the match again.
    fn wastes(x: i64) -> (Temp, Worker, impl Fn(&Temp) -> Result<Worker, String>) {
        const WASTES: &str = "b2347910-d6c6-4681-8316-7ef27056485c";
        let seats = [0, 1, 2].map(|seat| match seat {
            0 => board_seat(0, WASTES, serde_json::json!({"W": (x + 1).to_string()})),
            _ => board_seat(seat, FOREST, serde_json::json!({})),
        });
        let board = board_start(&seats, &[]);
        let composed =
            include_str!("../../../game-engine/tests/fixtures/expected-composition-ir.json");
        let cards = board_cards(composed, &[WASTES], &board);
        let (temp, board, seed) = (Temp::new(), Box::new(board), [3; 32]);
        let mut worker = Worker::create(
            &temp.pod(),
            cards.clone(),
            MatchStart::Board {
                board,
                looks: Default::default(),
                seed,
            },
            "a1",
            Instant::now(),
        )
        .unwrap();
        settle(&mut worker);
        pick(&mut worker, 1, true);
        let mut scripted = mtg_server::policy::Scripted::default();
        for id in 2.. {
            settle(&mut worker);
            if !matches!(worker.host.phase, WorkerPhase::Waiting) {
                break;
            }
            let (seat, offer) = decision(&worker);
            let answer = match offer.reason {
                mtg_core::Reason::AnnounceX => Answer::Number { value: x.into() },
                mtg_core::Reason::Priority => {
                    pick(&mut worker, id, false);
                    continue;
                }
                _ => scripted_answer(
                    seat,
                    &observe(&worker.game, seat).unwrap(),
                    &mut scripted,
                    0,
                ),
            };
            let token = offer.id;
            let command = request(&worker, seat, id, CommandBody::Decision { token, answer });
            worker.submit(seat, command, now(&worker)).unwrap();
        }
        let open =
            move |temp: &Temp| Worker::recover(&temp.pod(), cards.clone(), "a1", Instant::now());
        (temp, worker, open)
    }
    /// What `seat` is told of a limit when it opens the game.
    fn told(worker: &Worker, seat: u8) -> Option<mtg_server::protocol::LimitStop> {
        worker.resume(seat).unwrap().stop
    }
    /// Seat `seat` sends Go on to room `to`.
    fn go_on(worker: &mut Worker, seat: u8, id: u64, to: u32) -> SubmissionResult {
        let command = request(worker, seat, id, CommandBody::GoOn { to });
        worker.submit(seat, command, now(worker)).unwrap()
    }
    #[test]
    fn a_token_limit_pauses_and_go_on_gives_room() {
        let (temp, mut worker, open) = wastes(600);
        // The seat that cast it and one that didn't: their own views name it.
        for seat in [0, 1] {
            let told = told(&worker, seat).unwrap();
            assert_eq!((told.limit, told.number), (LimitKind::Tokens, Some(512)));
            assert_eq!(told.cause.unwrap().names.unwrap(), ["Secure the Wastes"]);
            let (to, next, player) = (1024, 1024, PlayerId(0));
            assert_eq!(told.go_on, Some(GoOnOffer { to, next, player }));
        }
        let mut view = observe(&worker.game, 1).unwrap().view;
        assert!(mtg_server::worker::limit_cause(&view, 0).is_some());
        view.objects.iter_mut().for_each(|o| o.face_down = true);
        assert_eq!(mtg_server::worker::limit_cause(&view, 0), None);
        let paused = (worker.head.clone(), worker.host.clone());
        drop(worker);
        worker = open(&temp).unwrap();
        assert_eq!((worker.head.clone(), worker.host.clone()), paused);

        for control in [ClockControl::Resume, ClockControl::Pause] {
            assert!(worker.clock(control, now(&worker)).is_err());
        }
        let pass = request(&worker, 0, 90, CommandBody::Concede);
        for (result, why) in [
            (
                go_on(&mut worker, 1, 91, 1024),
                RejectionReason::InvalidResponse,
            ),
            (
                go_on(&mut worker, 0, 92, 2048),
                RejectionReason::InvalidResponse,
            ),
            (
                worker.submit(0, pass, now(&worker)).unwrap(),
                RejectionReason::ResourcePaused,
            ),
        ] {
            let SubmissionResult::Rejected { reason, .. } = result else {
                panic!("play stands still")
            };
            assert_eq!(reason, why);
        }
        let went = go_on(&mut worker, 0, 93, 1024);
        assert!(matches!(went, SubmissionResult::Accepted { .. }));
        let execution = worker
            .command_execution(0, &format!("{:032x}", 93))
            .unwrap();
        assert_eq!(
            execution.unwrap().status,
            CommandExecutionStatus::ConsumedByRules
        );
        // Going on: running, and still told of the limit it goes past.
        let resume = worker.resume(0).unwrap();
        assert_eq!(resume.lifecycle, Some(ExecutionStatus::Running));
        assert!(resume.stop.is_some());
        settle(&mut worker);
        assert_eq!(told(&worker, 0), None);
        let objects = observe(&worker.game, 0).unwrap().view.objects;
        assert_eq!(objects.iter().filter(|o| o.token.is_some()).count(), 600);
        let after = (worker.head.clone(), worker.host.clone());
        drop(worker);
        let recovered = open(&temp).unwrap();
        assert_eq!((recovered.head, recovered.host), after);
    }
    #[test]
    fn a_last_stop_offers_nothing_and_keeps_the_last_view() {
        let (temp, mut worker, open) = wastes(3000);
        for (id, to) in [(91, 1024), (92, 2048)] {
            go_on(&mut worker, 0, id, to);
            settle(&mut worker);
        }
        let last = told(&worker, 0).unwrap();
        assert_eq!((last.number, last.go_on), (Some(2048), None));
        drop(worker);
        let worker = open(&temp).unwrap();
        assert_eq!(told(&worker, 0).unwrap().number, Some(2048));

        // A view too large to send: the pause is committed in its place.
        let (temp, mut worker) = create();
        settle(&mut worker);
        let view = worker.resume(0).unwrap().state;
        let reason = PauseReason::LimitStop;
        let pause = ClockControl::ResourcePause { reason };
        worker.clock(pause, now(&worker)).unwrap();
        drop(worker);
        let worker = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        let resume = worker.resume(0).unwrap();
        assert_eq!(resume.state, view);
        let stop = resume.stop.unwrap();
        assert_eq!(
            (stop.limit, stop.cause, stop.go_on),
            (LimitKind::View, None, None)
        );
    }
    /// Hold Main 1 and every stack object for the human.
    fn main_pilot() -> mtg_server::protocol::AutopilotRequest {
        use mtg_core::TurnStep;
        use mtg_server::protocol::{AutopilotRequest, PassStops, StackRule};
        AutopilotRequest {
            protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
            stops: Some(PassStops {
                own: vec![TurnStep::PrecombatMain],
                others: vec![],
                stack: StackRule::Always,
                attacked: false,
                idle: false,
                full: false,
                yields: vec![],
                rules: vec![],
                mutes: vec![],
            }),
            pay: None,
            answer: None,
        }
    }
    /// Seat 0 sends `main_pilot`, with `pay`; also whether the payment began.
    fn pilot(
        worker: &mut Worker,
        pay: Option<mtg_server::protocol::AutoPay>,
    ) -> (ExecutionStatus, bool) {
        let mut paying = false;
        let mut request = main_pilot();
        request.pay = pay;
        let status = worker
            .step(Instant::now(), |worker, _| {
                paying = worker.set_autopilot(0, request)?;
                Ok(worker.host_state().phase.execution_status())
            })
            .unwrap();
        (status, paying)
    }
    #[test]
    fn stale_autopilot_answer_does_not_install_its_yield() {
        use mtg_server::protocol::{PassYield, YieldUntil};
        let (_temp, mut worker) = create();
        settle(&mut worker);
        let (seat, keep) = keep(&worker, 1);
        worker.set_autopilot(seat, main_pilot()).unwrap();
        let mut late = main_pilot();
        late.answer = worker.open_decision(seat);
        late.stops.as_mut().unwrap().yields.push(PassYield {
            at: late.answer.clone(),
            until: YieldUntil::Next { turn: 1 },
        });
        worker.submit(seat, keep, now(&worker)).unwrap();
        settle(&mut worker);
        worker.set_autopilot(seat, late).unwrap();
        assert!(worker.autopilot_status(seat).unwrap().yields.is_empty());
    }
    #[test]
    fn autopilot_passes_and_pays_for_the_human_inside_one_step() {
        use mtg_core::mana_advice::{PaymentAdvice, payment_advice};
        use mtg_core::{Reason, TurnStep};
        use mtg_server::policy::Scripted;
        use mtg_server::protocol::AutoPay;
        let (_temp, mut worker) = create();
        worker.set_automation(super::seats("person,bot,bot,bot"));
        // Every step ends at its bound, so each can publish.
        worker.step_budget = Duration::ZERO;
        let run = |worker: &mut Worker, mut status: ExecutionStatus| {
            for _ in 0..10_000 {
                if !matches!(status, ExecutionStatus::Running) {
                    return status;
                }
                status = worker.step(Instant::now(), Worker::advance).unwrap();
                // One stop: no committed step, bounded ones included, shows
                // the human an empty-stack priority but its Main 1.
                if let mtg_server::protocol::ResumeState::Available { observation: o } =
                    worker.resume(0).unwrap().state
                    && o.view.stack.is_empty()
                    && o.decision
                        .is_some_and(|d| matches!(d.reason, Reason::Priority))
                {
                    let turn = (o.view.turn.step, o.view.turn_owner);
                    assert_eq!(turn, (TurnStep::PrecombatMain, o.view.viewer));
                }
            }
            panic!("worker progress limit");
        };
        let mut human = Scripted::default();
        let mut status = pilot(&mut worker, None).0;
        for id in 0..60 {
            status = run(&mut worker, status);
            assert!(matches!(status, ExecutionStatus::Waiting));
            let observation = observe(&worker.game, 0).unwrap();
            let decision = observation.decision.clone().unwrap();
            if let Some(PaymentAdvice::Plan {
                anchor: mtg_core::PaymentAnchor::Stack { stack },
                activations,
                ..
            }) = payment_advice(&worker.catalog, &observation)
            {
                assert!(!activations.is_empty());
                // A planned option that no longer adds what it showed hands back.
                let pay = mtg_server::autopilot::plan(&worker.catalog, &observation, None).unwrap();
                let mut changed = observation.clone();
                let mut host = mtg_server::autopilot::Autopilot {
                    pay: Some(pay),
                    ..Default::default()
                };
                let Some(mtg_core::Shape::Pay {
                    step: mtg_core::PayStep::Produce { sources, .. },
                    ..
                }) = changed.decision.as_mut().map(|d| &mut d.shape)
                else {
                    panic!("auto-pay starts at a Produce step");
                };
                for option in sources.iter_mut().flat_map(|s| &mut s.options) {
                    option.reversible = !option.reversible;
                }
                assert_eq!(host.answer(&changed), None);
                assert!(host.pay.is_none());
                // CR 605.4a: a color question is the seat's; then the run goes on.
                let pay = mtg_server::autopilot::plan(&worker.catalog, &observation, None);
                host.pay = Some(pay.unwrap());
                changed.decision = Some(decision.clone());
                changed.decision.as_mut().unwrap().reason = Reason::ManaColor {
                    source: None,
                    amount: None,
                };
                assert_eq!(host.answer(&changed), None);
                assert!(host.answer(&observation).is_some());
                let expected_revision = Counter::new(worker.host.viewer_cursors[0]);
                let (next, paying) = pilot(
                    &mut worker,
                    Some(AutoPay {
                        expected_revision,
                        token: decision.id,
                        taps: vec![],
                        plan: None,
                        reserve: None,
                    }),
                );
                assert!(paying);
                // One request finished the payment, by any number of host steps.
                run(&mut worker, next);
                let after = observe(&worker.game, 0).unwrap();
                assert!(
                    after
                        .view
                        .stack
                        .iter()
                        .any(|row| row.handle.as_ref() == Some(&stack) && row.cast_complete)
                );
                return;
            }
            // The human passes turn 1, so bot turns run before it pays.
            let pass = mtg_server::autopilot::offered_pass(&decision);
            let pass = pass.filter(|_| observation.view.turn.number == 1);
            let answer = pass.unwrap_or_else(|| scripted_answer(0, &observation, &mut human, 0));
            let token = decision.id;
            let request = request(&worker, 0, id, CommandBody::Decision { token, answer });
            assert!(matches!(
                worker.submit(0, request, Instant::now()).unwrap(),
                SubmissionResult::Accepted { .. }
            ));
            status = ExecutionStatus::Running;
        }
        panic!("the human never paid for a spell");
    }
    /// CR 601.2g-h, 605.3a: what the preview shows, auto-pay does: a pick
    /// pays its part, and by hand the unpicked reserve stays.
    #[test]
    fn auto_pay_leaves_the_mana_the_preview_shows() {
        use mtg_contracts::Color::{self, B, R, U};
        use mtg_core::CostPart::{self, Color as Of, Generic};
        use mtg_core::{Candidate, ObjectHandle};
        use mtg_server::protocol::{
            AutoPay, PaymentAdviceRequest, PaymentAdviceResponse, PlannedMana, ReservePick,
        };
        const ISLAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
        const MOUNTAIN: &str = "a3fb7228-e76b-4e96-a40e-20b5fed75685";
        const SIGNET: &str = "2fda4fe7-8b0c-489c-a000-6d358e614e34";
        const SPHERE: &str = "0bd8917c-bec4-4603-bc3f-8e0c2afae56a";
        const CROW: &str = "000d5588-5a4c-434e-988d-396632ade42c";
        const ADEPT: &str = "fd9b5462-6578-4bf6-8026-23eaf5af3eee";
        const CRUISE: &str = "5b6bdf5a-2742-4851-92cd-a857a3852836";
        type Staged = &'static [(usize, Option<CostPart>)];
        struct Row {
            spell: &'static str,
            /// Each land or artifact, and whether it is untapped afterwards.
            board: &'static [(&'static str, bool)],
            staged: Staged,
            /// The steps picked for the own cost of another of the board, by hand.
            funds: &'static [(usize, usize)],
            /// Whether {B} floats, and by hand the part it is picked for.
            floats: bool,
            reserve: Option<Option<CostPart>>,
            auto: bool,
            /// What still floats; none when the picks are refused.
            left: Option<&'static [Color]>,
        }
        let row = |spell, board, staged, reserve, auto, left: Option<&'static [Color]>| Row {
            floats: ![ADEPT, CRUISE].contains(&spell),
            spell,
            board,
            staged,
            funds: &[],
            reserve,
            auto,
            left,
        };
        for (n, row) in [
            row(
                SPHERE,
                &[(MOUNTAIN, false)],
                &[(0, None)],
                None,
                false,
                Some(&[B][..]),
            ),
            row(
                SPHERE,
                &[(MOUNTAIN, true)],
                &[(0, None)],
                Some(Some(Generic)),
                false,
                Some(&[]),
            ),
            row(SPHERE, &[], &[], Some(None), true, Some(&[])),
            // CR 702.66a: lands alone pay for a delve spell, so it exiles nothing.
            row(CRUISE, &[(ISLAND, false); 8], &[], None, true, Some(&[])),
            // The Mountain funds the Signet; the reserve isn't touched.
            row(
                CROW,
                &[(MOUNTAIN, false), (SIGNET, false)],
                &[(1, None), (0, None)],
                Some(None),
                false,
                Some(&[B]),
            ),
            row(
                CROW,
                &[(ISLAND, false), (ISLAND, false), (MOUNTAIN, true)],
                &[(0, Some(Generic))],
                Some(None),
                true,
                Some(&[B]),
            ),
            // Only the Signet makes the second {U}.
            row(
                ADEPT,
                &[(ISLAND, false), (MOUNTAIN, false), (SIGNET, false)],
                &[(0, Some(Of(U)))],
                Some(None),
                true,
                Some(&[]),
            ),
            // The {U} is still owed, so the Mountain funds the Signet, which waits
            // for it when staged first.
            row(
                ADEPT,
                &[(ISLAND, false), (MOUNTAIN, false), (SIGNET, false)],
                &[(0, None)],
                None,
                true,
                Some(&[]),
            ),
            row(
                ADEPT,
                &[(ISLAND, false), (MOUNTAIN, false), (SIGNET, false)],
                &[(0, None), (2, None)],
                None,
                true,
                Some(&[]),
            ),
            // Both Signets wait. The Mountain funds the second, which makes
            // the {U} still owed and the mana that funds the first.
            row(
                ADEPT,
                &[(SIGNET, false), (SIGNET, false), (MOUNTAIN, false)],
                &[(0, Some(Of(U))), (1, None)],
                None,
                true,
                Some(&[]),
            ),
            // The first Signet pays for the second. What either has to spare
            // pays for the third once Auto picks it.
            Row {
                funds: &[(1, 2), (2, 1)],
                ..row(
                    ADEPT,
                    &[
                        (ISLAND, false),
                        (SIGNET, false),
                        (SIGNET, false),
                        (SIGNET, false),
                    ],
                    &[(2, Some(Of(U))), (1, None), (0, None), (3, Some(Of(U)))],
                    Some(None),
                    true,
                    Some(&[R]),
                )
            },
            row(
                CROW,
                &[(ISLAND, true), (MOUNTAIN, true)],
                &[(1, Some(Of(U)))],
                None,
                false,
                None,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mana = |seat| match seat {
                0 if row.floats => serde_json::json!({"B": "1"}),
                _ => serde_json::json!({}),
            };
            let mut seats = [0, 1, 2].map(|seat| board_seat(seat, row.spell, mana(seat)));
            let seat = seats[0].as_object_mut().unwrap();
            let mut buried = seat["hand"][0].clone();
            buried["handle"] = "buried".into();
            seat["graveyard"] = vec![buried].into();
            let handles: Vec<_> = (0..row.board.len()).map(|i| format!("land{i}")).collect();
            let lands: Vec<_> = (row.board.iter().zip(&handles))
                .map(|((id, _), handle)| {
                    let card = serde_json::json!({"card": {"oracle_id": id}});
                    permanent(handle, 0, card, "0", &[])
                })
                .collect();
            let board = board_start(&seats, &lands);
            let ir = include_str!("../../../game-engine/tests/fixtures/expected-witness-ir.json");
            let extra = [ISLAND, MOUNTAIN, SIGNET, SPHERE, CROW, ADEPT, CRUISE];
            let cards = board_cards(ir, &extra, &board);
            let start = MatchStart::Board {
                board: Box::new(board),
                looks: Default::default(),
                seed: [3; 32],
            };
            let temp = Temp::new();
            let mut worker =
                Worker::create(&temp.pod(), cards, start, "a1", Instant::now()).unwrap();
            worker.set_automation(super::seats("person,passive,bot,bot"));
            settle(&mut worker);
            let (_, offer) = decision(&worker);
            let cast = (offer.candidates.iter()).find(|c| {
                matches!(
                    c,
                    Candidate::Action {
                        action: mtg_core::Action::Cast { .. }
                    }
                )
            });
            let body = CommandBody::Decision {
                answer: offer.pick_one(cast.unwrap()).unwrap(),
                token: offer.id.clone(),
            };
            let cast = request(&worker, 0, 1, body);
            worker.submit(0, cast, now(&worker)).unwrap();
            settle(&mut worker);
            // The real handles, found again by card.
            let view = observe(&worker.game, 0).unwrap();
            let mut taken: Vec<ObjectHandle> = vec![];
            for (id, _) in row.board {
                let found = view.view.objects.iter().find(|o| {
                    o.zone == mtg_core::Zone::Battlefield
                        && o.oracle_id == *id
                        && !taken.contains(&o.handle)
                });
                taken.push(found.unwrap().handle.clone());
            }
            let mut staged: Vec<_> = (row.staged.iter())
                .map(|(at, pays)| PlannedMana {
                    source: taken[*at].clone(),
                    option: 0,
                    output: Some(0),
                    hybrid: vec![],
                    pays: pays.map(|part| mtg_core::ManaUse::Part { part }),
                })
                .collect();
            for (step, to) in row.funds {
                let source = taken[*to].clone();
                staged[*step].pays = Some(mtg_core::ManaUse::Source { source });
            }
            let reserve: Option<Vec<_>> = row.reserve.map(|pick| {
                let pick = pick.map(|part| ReservePick {
                    mana: mtg_core::PickedMana::Pool { group: 0 },
                    pays: mtg_core::ManaUse::Part { part },
                    amount: 1.into(),
                });
                pick.into_iter().collect()
            });
            let token = view.decision.unwrap().id;
            let expected_revision = Counter::new(worker.host.viewer_cursors[0]);
            let ask = PaymentAdviceRequest {
                protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
                expected_revision: expected_revision.clone(),
                token: token.clone(),
                staged: staged.clone(),
                reserve: reserve.clone(),
            };
            let resume = worker.resume(0).unwrap();
            let shown = PaymentAdviceResponse::for_publication(&worker.catalog, ask, resume);
            let shown = shown.unwrap().staged;
            assert_eq!(shown.is_some(), row.left.is_some(), "row {n}");
            let (mut plan, mut reserve, mut progress) = (staged, reserve, None);
            if let Some(shown) = shown {
                progress = Some(shown.paid);
                if row.auto {
                    assert!(progress.is_some_and(|paid| !paid.covered), "row {n}");
                    plan.extend(shown.fill);
                    reserve
                        .iter_mut()
                        .for_each(|r| r.extend(shown.fill_reserve.clone()));
                    progress = shown.projected;
                }
            }
            let pay = AutoPay {
                expected_revision,
                token,
                plan: Some(plan),
                taps: vec![],
                reserve,
            };
            let (mut status, paying) = pilot(&mut worker, Some(pay));
            assert_eq!(paying, row.left.is_some(), "row {n}");
            let Some(left) = row.left else { continue };
            while status == ExecutionStatus::Running {
                status = worker.step(Instant::now(), Worker::advance).unwrap();
            }
            let view = observe(&worker.game, 0).unwrap().view;
            assert!(
                view.stack.iter().all(|spell| spell.cast_complete),
                "row {n}"
            );
            let untapped = |handle: &ObjectHandle| {
                let object = view.objects.iter().find(|o| o.handle == *handle);
                object.is_some_and(|o| !o.tapped)
            };
            let mut graves = view.objects.iter().map(|o| &o.zone);
            let grave = mtg_core::Zone::Graveyard { owner: PlayerId(0) };
            assert!(graves.any(|zone| *zone == grave), "row {n}");
            let kept: Vec<_> = taken.iter().map(untapped).collect();
            let expected: Vec<_> = row.board.iter().map(|(_, kept)| *kept).collect();
            assert_eq!(kept, expected, "row {n}");
            let progress = progress.unwrap();
            let told: Vec<_> = progress.left.iter().filter_map(|mana| mana.color).collect();
            let floats: Vec<_> = view.players[0].mana.iter().map(|mana| mana.color).collect();
            assert!(progress.covered, "row {n}");
            assert_eq!((&told[..], &floats[..]), (left, left), "row {n}");
        }
    }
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
    fn pending_acceptance_is_durable_before_progress_and_retry_precedes_staleness() {
        let (temp, mut worker) = create();
        settle(&mut worker);
        let (seat, input) = keep(&worker, 1);
        let before_boundary = worker.head.boundary;
        let cursor = worker.host.viewer_cursors;
        let accepted = worker.submit(seat, input.clone(), now(&worker)).unwrap();
        assert!(matches!(accepted, SubmissionResult::Accepted { .. }));
        assert_eq!(worker.head.boundary, before_boundary);
        assert_eq!(worker.host.viewer_cursors, cursor);
        assert_eq!(worker.game.journal().len(), 1);
        let digest = worker.state_sha256().unwrap();
        let head = worker.head.clone();
        drop(worker);
        let mut recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(recovered.head, head);
        assert_eq!(recovered.state_sha256().unwrap(), digest);
        assert_eq!(recovered.game.journal().len(), 1);
        let mut reference = recovered.game.fork();
        let expected = AdvanceStop::from_advance(reference.advance(Budget::new(QUANTUM))).unwrap();
        recovered.advance(now(&recovered)).unwrap();
        assert_eq!(
            recovered.state_sha256().unwrap(),
            reference.state_digest().unwrap()
        );
        assert!(matches!(
            expected,
            AdvanceStop::Awaiting { .. } | AdvanceStop::Suspended
        ));
        let after = recovered.head.clone();
        assert_eq!(
            recovered
                .submit(seat, input.clone(), now(&recovered))
                .unwrap(),
            accepted
        );
        assert_eq!(recovered.head, after);
        assert_eq!(recovered.game.journal().len(), 1);
        let mut conflict = input;
        conflict.command = CommandBody::Concede;
        assert!(recovered.submit(seat, conflict, now(&recovered)).is_err());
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
        for (other, (left, before)) in worker.host.remaining_ns.iter().zip(before_left).enumerate()
        {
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
        burst(&mut worker, 600);
        let head = worker.host.viewer_cursors[0];
        let pages = |worker: &Worker| {
            [head - 1_100, head - 3]
                .map(|after| worker.stream_page(0, after, 32).unwrap().decode().unwrap())
        };
        let before = pages(&worker);
        assert_eq!(before[0].entries[0].cursor.get(), head - 1_099);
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
    fn replay_history_fixture() -> (Temp, Worker, Game, HostState, Head) {
        let (temp, mut worker) = create();
        let initial_game = worker.game.fork();
        let initial_host = worker.host.clone();
        let initial_head = worker.head.clone();
        settle(&mut worker);
        for id in 1..=4 {
            let (seat, input) = keep(&worker, id);
            worker.submit(seat, input, now(&worker)).unwrap();
            settle(&mut worker);
        }
        worker.clock(ClockControl::Pause, now(&worker)).unwrap();
        worker.clock(ClockControl::Resume, now(&worker)).unwrap();
        let input = request(&worker, 3, 90, CommandBody::Concede);
        worker.submit(3, input, now(&worker)).unwrap();
        settle(&mut worker);
        (temp, worker, initial_game, initial_host, initial_head)
    }
    #[test]
    fn recovery_parallel_hash_chain_matches_old_before_oracle_for_every_record() {
        let (temp, worker, initial_game, initial_host, initial_head) = replay_history_fixture();
        let expected_head = worker.head.clone();
        let expected_host = worker.host.clone();
        let expected_sha = worker.game.state_digest().unwrap();
        let records = worker.store.records_after(0, 128).unwrap();
        assert!(records.len() > 12);
        let mut reference = vec![];
        for serial_oracle in [true, false] {
            let mut cursor = ReplayCursor {
                game: initial_game.fork(),
                host: initial_host.clone(),
                recent: Recent::new(initial_game.seating(), Default::default()),
                expected_head: initial_head.clone(),
                forced_fault: None,
            };
            let mut pool = AfterHashPool::new().unwrap();
            for (index, record) in records.iter().enumerate() {
                if serial_oracle {
                    // The old implementation hashed both sides of EVERY record.
                    assert_eq!(cursor.game.state_digest().ok(), record.before_state_sha256);
                }
                let (job, _) = cursor
                    .stage_record(&worker.store, &worker.decoder, record.clone())
                    .unwrap();
                let job = job.unwrap();
                if serial_oracle {
                    assert_eq!(job.game.state_digest().ok(), job.expected.state_sha256);
                    assert_eq!(job.game.rule_boundary(), job.expected.boundary);
                } else {
                    pool.enqueue(job).unwrap();
                    if (index + 1) % BATCH_SIZE == 0 {
                        pool.barrier().unwrap();
                    }
                }
                let actual = (
                    cursor.expected_head.clone(),
                    cursor.game.state_digest().unwrap(),
                    digest(&cursor.host).unwrap(),
                    cursor.game.replay_journal(),
                );
                if serial_oracle {
                    reference.push(actual);
                } else {
                    assert_eq!(actual, reference[index]);
                }
            }
            pool.finish().unwrap();
            assert_eq!(cursor.expected_head, expected_head);
            assert_eq!(cursor.host, expected_host);
            assert_eq!(cursor.game.state_digest().unwrap(), expected_sha);
        }
        drop(worker);
        let recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(recovered.head, expected_head);
        assert_eq!(recovered.host, expected_host);
        assert_eq!(recovered.game.state_digest().unwrap(), expected_sha);
    }
    #[test]
    fn snapshot_and_tail_recovery_matches_a_full_replay() {
        use mtg_core::PayAnswer::Finish;
        use mtg_server::policy::Scripted;
        let (temp, mut worker) = create();
        worker.set_automation(super::seats("bot,bot,bot,bot"));
        while worker.snapshot_sequence == 0 {
            worker
                .step(now(&worker), |w, at| match w.host.phase {
                    WorkerPhase::Running => w.advance(at),
                    _ => Ok(ExecutionStatus::Waiting),
                })
                .unwrap();
        }
        // Snapshot at Pay::Finish, then replay an advance with unchanged views.
        worker.set_automation(super::seats("person,person,person,person"));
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
            (|v: &mut serde_json::Value| {
                v["record"]["worker_record_version"] = (VERSION + 1).into()
            }) as fn(&mut serde_json::Value),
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
    fn command_status(
        worker: &Worker,
        seat: u8,
        input: &CommandEnvelope,
    ) -> CommandExecutionStatus {
        worker
            .command_execution(seat, &input.command_id)
            .unwrap()
            .unwrap()
            .status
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

    /// CR 705, 706: a published coin flip and die roll cross the hosted
    /// stream and resume boundaries exactly. The public schemas admit them,
    /// the private codec reads them back unchanged, and a malformed entry is
    /// refused. A worker admits only a reviewed profile pool
    /// (`validate_pod`), and the Foundations pool prints no flip or roll, so
    /// the entries are Mana Crypt's and Ancient Copper Dragon's as the engine
    /// projects them. The engine witnesses `cards/coin_flips.rs` and
    /// `cards/dice_and_random_picks.rs` prove that projection: every seat
    /// sees the same entries at one boundary, and each is kept for its turn
    /// and the next.
    #[test]
    fn a_published_coin_flip_and_die_roll_cross_the_stream_and_resume_schemas() {
        use mtg_core::{
            CoinFace, DecisionSourceKind, FlippedCoin, RandomOutcome, RandomOutcomeSource,
            RolledDie,
        };
        use mtg_server::protocol::{ResumeState, StreamEntry, checked_resume, resume_schema};
        let validator = |schema: schemars::Schema| {
            jsonschema::draft7::options()
                .build(&serde_json::to_value(schema).unwrap())
                .unwrap()
        };
        let (stream, resume_validator) = (
            validator(mtg_server::protocol::stream_schema()),
            validator(resume_schema()),
        );
        let (_temp, mut worker) = create();
        settle(&mut worker);
        for id in 1..=4 {
            let (seat, input) = keep(&worker, id);
            worker.submit(seat, input, now(&worker)).unwrap();
            settle(&mut worker);
        }
        for seat in 0..4u8 {
            let mut resume = worker.resume(seat).unwrap();
            let ResumeState::Available { observation } = &mut resume.state else {
                panic!("a kept hand publishes a view");
            };
            let source = RandomOutcomeSource {
                kind: DecisionSourceKind::Triggered,
                oracle_id: Some("2c63e4e1-89d2-4bc6-a232-94e75c4b1c8a".into()),
                object: observation.view.objects.first().map(|o| o.handle.clone()),
                ability: Some(0),
                gone: false,
            };
            observation.view.random_outcomes = vec![
                RandomOutcome::Coin {
                    id: 0,
                    turn: observation.view.turn.number,
                    player: PlayerId(seat),
                    source: source.clone(),
                    coins: vec![FlippedCoin {
                        heads: true,
                        call: Some(CoinFace::Tails),
                        won: Some(false),
                    }],
                },
                // Ancient Copper Dragon's d20 (`cards/dice_and_random_picks.rs`).
                RandomOutcome::Dice {
                    id: 1,
                    turn: observation.view.turn.number,
                    player: PlayerId(seat),
                    source: RandomOutcomeSource {
                        oracle_id: Some("48daee9d-ddaf-410f-8c3a-12fa1064ab56".into()),
                        ..source
                    },
                    dice: vec![RolledDie {
                        sides: 20,
                        natural: 15,
                    }],
                },
            ];
            let page = mtg_server::protocol::StreamPage {
                protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
                entries: vec![StreamEntry {
                    cursor: Counter::new(1),
                    publication: Publication::ViewReplaced {
                        observation: observation.clone(),
                        events: None,
                    },
                }],
                next: Counter::new(1),
                has_more: false,
                cards: vec![],
            };
            let text = serde_json::to_string(&page).unwrap();
            assert_eq!(
                strict_read::<mtg_server::protocol::StreamPage>(&text).unwrap(),
                page
            );
            let text = checked_resume(&resume).unwrap();
            assert_eq!(
                strict_read::<mtg_server::protocol::SeatResume>(&text).unwrap(),
                resume
            );
            let coin = [
                ("/kind", serde_json::json!("dice")),
                ("/coins/0/call", serde_json::json!("edge")),
                ("/coins/0/extra", serde_json::json!(1)),
                ("/source/gone", serde_json::json!(false)),
                ("/seed", serde_json::json!(0)),
            ];
            let dice = [
                ("/kind", serde_json::json!("coin")),
                ("/dice/0/sides", serde_json::json!("d20")),
                ("/dice/0/natural", serde_json::json!(-1)),
                ("/dice/0/extra", serde_json::json!(1)),
                ("/source/gone", serde_json::json!(false)),
            ];
            for (value, validator, outcomes) in [
                (
                    serde_json::to_value(&page).unwrap(),
                    &stream,
                    "/entries/0/publication/observation/view/random_outcomes",
                ),
                (
                    serde_json::to_value(&resume).unwrap(),
                    &resume_validator,
                    "/state/observation/view/random_outcomes",
                ),
            ] {
                validator.validate(&value).unwrap();
                for (index, kind, wrongs) in [(0, "coin", &coin), (1, "dice", &dice)] {
                    let entry = format!("{outcomes}/{index}");
                    assert_eq!(value.pointer(&entry).unwrap()["kind"], kind);
                    for (path, wrong) in wrongs.iter().cloned() {
                        let mut invalid = value.clone();
                        let entry = invalid.pointer_mut(&entry).unwrap();
                        let (parent, field) = path.rsplit_once('/').unwrap();
                        entry.pointer_mut(parent).unwrap()[field] = wrong;
                        assert!(!validator.is_valid(&invalid), "{kind}{path}");
                    }
                }
            }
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

        let root = super::TempDir::new("mtg-branch");
        let (src_id, dst_id, bad_id) = ("1".repeat(32), "2".repeat(32), "3".repeat(32));
        let (src_root, dst_root, bad_root) = (
            root.0.join(&src_id),
            root.0.join(&dst_id),
            root.0.join(&bad_id),
        );
        private_dir(&src_root).unwrap();
        let mut binding = super::lifecycle::binding();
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
                |d, c, g| {
                    Worker::create(d, c.clone(), g.clone(), &src_id, Instant::now()).map(|_| ())
                },
            )
            .unwrap();
        drop(reg);

        let open =
            |dir: &Path, id: &str| Worker::recover(dir, cat.clone(), id, Instant::now()).unwrap();
        let send = |w: &mut Worker, s: u8, n: u64, body| {
            w.submit(s, request(w, s, n, body), now(w)).unwrap()
        };
        let empty = PassStops {
            own: vec![],
            others: vec![],
            stack: StackRule::Others,
            attacked: false,
            idle: true,
            full: false,
            yields: vec![],
            rules: vec![],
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
        w.set_automation(super::seats("person,bot,bot,bot"));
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
        assert!(cfg.same_but_seed(&check(&dst_binding).unwrap()));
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
        p.set_automation(super::seats("person,bot,bot,bot"));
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
        assert!(
            branch(&dst_root, &bad_root, mk_req(&bad_id, 1, tok)).is_err() && !bad_root.exists()
        );
        assert_eq!(fs::read(src_root.join("binding.json")).unwrap(), src_bind);
        assert_eq!(open(&item.worker_directory, &src_id).head, src_head);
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
