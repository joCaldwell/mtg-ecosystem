//! A person's seat handed to passing, to a bot and back: races, crashes, replay and bearers.
use crate::{
    support::{self, TempDir},
    worker_support::{Temp, dynamic_match, now, request, scripted_answer},
};
use mtg_contracts::Catalog;
use mtg_server::{
    ipc::{WorkerCommand, WorkerErrorCode, WorkerReply, handle},
    policy::{Scripted, SeatMode},
    protocol::{CommandBody, ExecutionStatus},
    worker::*,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const PEOPLE: &str = "person,person,person,bot";
fn change(worker: &mut Worker, seat: u8, to: SeatMode) -> SeatOutcome {
    let asked = SeatChange {
        seat,
        to,
        changes: worker.host.handed(seat).changes,
        decision: None,
    };
    ask(worker, &asked)
}
fn ask(worker: &mut Worker, asked: &SeatChange) -> SeatOutcome {
    let mut outcome = SeatOutcome::Stale;
    let at = now(worker);
    (worker.step(at, |w, at| {
        outcome = w.change_seat(asked, at)?;
        Ok(w.host.phase.execution_status())
    }))
    .unwrap();
    outcome
}
/// Each person answers their own decisions until `done`.
fn play(worker: &mut Worker, id: &mut u64, done: impl Fn(&Worker) -> bool) {
    let mut policy = Scripted::default();
    for _ in 0..20_000 {
        while worker.step(now(worker), Worker::advance).unwrap() == ExecutionStatus::Running {}
        if done(worker) {
            return;
        }
        let seat = worker.host.ready.iter().position(|ready| *ready).unwrap() as u8;
        assert_eq!(worker.host.handed(seat).player, SeatMode::Person);
        let observation = observe(&worker.game, seat).unwrap();
        let token = observation.decision.as_ref().unwrap().id.clone();
        let answer = scripted_answer(seat, &observation, &mut policy, *id);
        let command = request(worker, seat, *id, CommandBody::Decision { token, answer });
        worker.submit(seat, command, now(worker)).unwrap();
        *id += 1;
    }
    panic!("the game does not go on");
}
fn turn(worker: &Worker) -> u64 {
    observe(&worker.game, 0).map_or(0, |o| o.view.turn.number)
}
fn waits(worker: &Worker, seat: u8) -> bool {
    worker.host.ready[usize::from(seat)]
}
fn reopen(temp: &Temp, cards: &Catalog) -> Worker {
    let mut worker = Worker::recover(&temp.pod(), cards.clone(), "a1", Instant::now()).unwrap();
    worker.set_automation(support::seats(PEOPLE));
    worker
}
fn state(worker: &Worker) -> (impl PartialEq + std::fmt::Debug + use<>, HostState, String) {
    let game = worker.game.state_digest().unwrap();
    (worker.head.clone(), worker.host.clone(), game)
}

#[test]
fn a_seat_is_passed_for_and_given_back_and_every_restart_agrees() {
    let (temp, cards, mut worker) = dynamic_match(4);
    worker.set_automation(support::seats(PEOPLE));
    let (sql, mut id) = (temp.pod().join("match.sqlite3"), 1);
    let sql = || rusqlite::Connection::open(&sql).unwrap();
    play(&mut worker, &mut id, |w| turn(w) >= 1 && waits(w, 1));

    // What was asked of another moment, or of the same player, changes nothing.
    let untouched = state(&worker);
    let asked = |to, changes, decision: Option<&str>| SeatChange {
        seat: 1,
        to,
        changes,
        decision: decision.map(str::to_owned),
    };
    for stale in [
        asked(SeatMode::Passive, 1, None),
        asked(SeatMode::Passive, 0, Some("answered")),
        asked(SeatMode::Person, 0, None),
    ] {
        assert_eq!(ask(&mut worker, &stale), SeatOutcome::Stale);
    }
    assert_eq!(state(&worker), untouched);
    let seen: i64 = sql()
        .query_row(
            "SELECT count(*) FROM records WHERE body LIKE '%\"handed\"%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(seen, 0, "a seat nobody took over is not mentioned");

    // Died before the write: it never happened. Died after: it did, once.
    sql().execute_batch("CREATE TRIGGER fail_record BEFORE INSERT ON records BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    let open = observe(&worker.game, 1).unwrap().decision.unwrap().id;
    let passing = asked(SeatMode::Passive, 0, Some(&open.0));
    let at = now(&worker);
    assert!(worker.change_seat(&passing, at).is_err());
    drop(worker);
    sql().execute_batch("DROP TRIGGER fail_record;").unwrap();
    worker = reopen(&temp, &cards);
    assert_eq!(state(&worker), untouched);
    let at = now(&worker);
    assert_eq!(worker.change_seat(&passing, at), Ok(SeatOutcome::Changed));
    let saved = state(&worker);
    drop(worker);
    worker = reopen(&temp, &cards);
    assert_eq!(state(&worker), saved);
    assert_eq!(ask(&mut worker, &passing), SeatOutcome::Stale);

    // Rounds go on without asking them, and nothing they sent before counts.
    assert!(!worker.commands(1, 0));
    let since = turn(&worker);
    play(&mut worker, &mut id, |w| turn(w) > since + 4);
    // Back in the middle of another's turn, they are asked at their next decision.
    assert_eq!(
        change(&mut worker, 1, SeatMode::Person),
        SeatOutcome::Changed
    );
    assert!(!worker.commands(1, 0) && worker.commands(1, 1));
    play(&mut worker, &mut id, |w| waits(w, 1));

    // Passed for and back while nothing else happened: what they sent before is stale.
    let sent = request(&worker, 1, id, CommandBody::Concede);
    for to in [SeatMode::Passive, SeatMode::Person] {
        let asked = SeatChange {
            seat: 1,
            to,
            changes: worker.host.handed(1).changes,
            decision: None,
        };
        let at = now(&worker);
        assert_eq!(worker.change_seat(&asked, at), Ok(SeatOutcome::Changed));
    }
    let mtg_server::protocol::SubmissionResult::Rejected { reason, .. } =
        worker.submit(1, sent, now(&worker)).unwrap()
    else {
        panic!("a concession from before")
    };
    assert_eq!(reason, mtg_server::protocol::RejectionReason::StaleRevision);
    id += 1;

    // Time that ran out is not passed for: a bot plays on.
    let late = now(&worker) + Duration::from_secs(24 * 60 * 60);
    let passing = SeatChange {
        seat: 1,
        to: SeatMode::Passive,
        changes: worker.host.handed(1).changes,
        decision: None,
    };
    assert_eq!(worker.change_seat(&passing, late), Ok(SeatOutcome::Stale));

    // Gone for good, a bot plays the open decision and on. A bot's own seat stays its own.
    assert_eq!(change(&mut worker, 1, SeatMode::Bot), SeatOutcome::Changed);
    let since = turn(&worker);
    play(&mut worker, &mut id, |w| turn(w) > since + 3);
    let at = now(&worker);
    let bots = SeatChange {
        seat: 3,
        ..asked(SeatMode::Person, 0, None)
    };
    assert_eq!(worker.change_seat(&bots, at), Err(NOT_A_PERSONS.into()));

    // A concession is no change of seat: who left has nothing to come back to.
    play(&mut worker, &mut id, |w| waits(w, 2));
    let concede = request(&worker, 2, id, CommandBody::Concede);
    worker.submit(2, concede, now(&worker)).unwrap();
    id += 1;
    play(&mut worker, &mut id, |w| waits(w, 0));
    assert_eq!(change(&mut worker, 2, SeatMode::Passive), SeatOutcome::Out);

    // The last who played their own seat concedes: no bot plays on to a result.
    let concede = request(&worker, 0, id, CommandBody::Concede);
    worker.submit(0, concede, now(&worker)).unwrap();
    let mut status = ExecutionStatus::Running;
    for _ in 0..50 {
        status = worker.step(now(&worker), Worker::advance).unwrap();
    }
    assert_eq!(status, ExecutionStatus::Waiting);

    let played = state(&worker);
    drop(worker);
    sql().execute("DELETE FROM snapshot", []).unwrap();
    assert_eq!(state(&reopen(&temp, &cards)), played);
}

/// The host's request decides who may read and command a seat; a bearer from
/// before a return opens nothing, not even with a command already under way.
#[tokio::test(flavor = "multi_thread")]
async fn coming_back_gives_a_new_bearer_and_ends_the_one_before() {
    use mtg_server::{
        http::{Host, HostedMatch},
        registry::MatchRegistry,
        seat_desk::SeatDesk,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let holder = TempDir::new("mtg-seats");
    let root = holder.join("match");
    mtg_server::lifecycle::private_dir(&root).unwrap();
    let id = "1".repeat(32);
    let cards = support::fixture_catalog();
    let mut registry = MatchRegistry::open(&root.join("registry")).unwrap();
    let issued = root.join("operator.json");
    let start = support::pod_config().into();
    let made = (registry.create(&id, &cards, &start, &issued, |at, cards, start| {
        Worker::create(at, cards.clone(), start.clone(), &id, Instant::now()).map(|_| ())
    }))
    .unwrap();
    let origin = "http://127.0.0.1:10620";
    let open = |handed| {
        let keys = registry.seat_keys(&id, &[0, 1], origin, &issued, root.clone());
        let credentials = registry.snapshot_auth().unwrap().remove(&id).unwrap();
        SeatDesk::open(credentials, keys.unwrap(), handed).unwrap()
    };
    let bearer = |file: &str, pointer: &str| {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.pointer(pointer).unwrap().as_str().unwrap().to_owned()
    };
    let desk = std::sync::Arc::new(open(vec![]));
    let operator = bearer("operator.json", "/initial/operator");
    let first = bearer("seat-1.json", "/capability");

    let broker = crate::broker::idle();
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let serve = {
        let (broker, stop, cards) = (broker.clone(), stop.clone(), cards.clone());
        let (directory, id) = (made.worker_directory.clone(), id.clone());
        std::thread::spawn(move || {
            let mut worker = Worker::recover(&directory, cards, &id, Instant::now()).unwrap();
            worker.set_automation(support::seats("person,person,bot,bot"));
            while !stop.load(Ordering::Relaxed) {
                let next = broker.queue.lock().unwrap().requests.pop_front();
                match next {
                    Some(next) => {
                        let reply = handle(&mut worker, &directory, next.command);
                        broker.expose_reply(Ok(reply), next.replies);
                    }
                    None => std::thread::sleep(Duration::from_millis(1)),
                }
            }
            worker.host.handed.clone()
        })
    };
    let hosted = HostedMatch::with_desk(desk.clone(), cards, broker.clone()).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = Host::new(vec![hosted]).unwrap().router_at(address).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let post = async |route: &str, bearer: &str, body: serde_json::Value| {
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        let body = body.to_string();
        let sent = format!(
            "POST /v1/matches/{id}/{route} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {bearer}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(sent.as_bytes()).await.unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().parse::<u16>().unwrap();
        (status, body.to_owned())
    };
    let to = |to: &str, changes: u32| serde_json::json!({"seat": 1, "to": to, "changes": changes, "waiting_since": null});
    let concede = |id: u64| mtg_server::protocol::CommandEnvelope {
        protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
        command_id: format!("{id:032x}"),
        expected_revision: mtg_server::protocol::Counter::new(0),
        command: CommandBody::Concede,
    };

    assert_eq!(post("seat", &first, to("passive", 0)).await.0, 401);
    let passed = post("seat", &operator, to("passive", 0)).await;
    let told = r#"{"state":"changed","player":"passive","changes":1}"#;
    assert_eq!(passed, (200, told.into()));
    let command = serde_json::to_value(concede(1)).unwrap();
    assert_eq!(post("commands", &first, command.clone()).await.0, 409);
    // Two ask at once: one change, and the other hears who plays now.
    let (one, two) = tokio::join!(
        post("seat", &operator, to("person", 1)),
        post("seat", &operator, to("person", 1))
    );
    let mut states = [one.1, two.1];
    states.sort();
    assert!(states[0].contains("changed") && states[1].contains("stale"));
    let second = bearer("seat-1.json", "/capability");
    assert_ne!(first, second);
    assert_eq!(post("commands", &first, command.clone()).await.0, 401);
    let late = WorkerCommand::Submit {
        seat: 1,
        grant: 0,
        request: concede(1),
    };
    let refused = WorkerReply::Error {
        code: WorkerErrorCode::Conflict,
    };
    assert_eq!(broker.call(late).await, Ok(refused));
    assert_eq!(post("commands", &second, command).await.0, 200);

    // A host that starts again finds the same bearer.
    server.abort();
    stop.store(true, Ordering::Relaxed);
    let handed = serve.join().unwrap();
    let again = open(handed);
    assert_eq!(bearer("seat-1.json", "/capability"), second);
    assert_eq!(again.current().seat(&second), Some((1, 1)));
    assert_eq!(again.current().seat(&first), None);
}
