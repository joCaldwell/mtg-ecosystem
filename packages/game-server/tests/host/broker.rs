//! Host broker queuing, cancellation, long-poll waking, reader admission and payment-advice HTTP boundary.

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
        let f = crate::lifecycle_and_reader::resume_reader::Fixture::new();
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
                PublicManifest, ResumeState,
            },
            resume_reader::ResumeReader,
            worker::Worker,
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let catalog = crate::support::fixture_catalog();
        let config = crate::support::pod_config();
        let mut fixture = crate::lifecycle_and_reader::resume_reader::Fixture::new();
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
            HostedMatch::new(
                credentials,
                PublicManifest::new("a1".into(), &catalog, &config.into()).unwrap(),
                catalog.clone(),
                broker.clone(),
            )
            .unwrap(),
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
