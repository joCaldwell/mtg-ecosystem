//! Shared Worker test fixtures, board builders and command helpers for worker host tests.
use mtg_contracts::{Catalog, canonical};
use mtg_core::Answer;
use mtg_server::protocol::{
    CommandBody, CommandEnvelope, CommandExecutionStatus, Counter, ExecutionStatus, Publication,
    SubmissionResult,
};
use mtg_server::start::MatchStart;
use mtg_server::worker::*;
use std::{
    path::{Path, PathBuf},
    time::Instant,
};
pub(crate) struct Temp(pub(crate) crate::support::TempDir);
impl Temp {
    pub(crate) fn new() -> Self {
        Self(crate::support::TempDir::new("mtg-worker"))
    }
    pub(crate) fn pod(&self) -> PathBuf {
        self.0.0.join("pod")
    }
}
pub(crate) fn catalog() -> Catalog {
    crate::support::fixture_catalog()
}
pub(crate) fn create() -> (Temp, Worker) {
    let temp = Temp::new();
    let worker = Worker::create(
        &temp.pod(),
        catalog(),
        crate::support::pod_config(),
        "a1",
        Instant::now(),
    )
    .unwrap();
    (temp, worker)
}
pub(crate) fn now(worker: &Worker) -> Instant {
    worker.last_sample.unwrap()
}
pub(crate) fn settle(worker: &mut Worker) {
    for _ in 0..1000 {
        if !matches!(worker.host.phase, WorkerPhase::Running) {
            return;
        }
        worker.advance(now(worker)).unwrap();
    }
    panic!("worker progress limit");
}
pub(crate) fn decision(worker: &Worker) -> (u8, mtg_core::Decision<mtg_core::Viewer>) {
    for seat in 0..4u8 {
        if let Some(request) = observe(&worker.game, seat).unwrap().decision {
            return (seat, request);
        }
    }
    panic!("no ready request")
}
/// Scripted answer for `seat`'s open decision.
pub(crate) fn scripted_answer(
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
pub(crate) fn request(worker: &Worker, seat: u8, id: u64, body: CommandBody) -> CommandEnvelope {
    CommandEnvelope {
        protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
        command_id: format!("{id:032x}"),
        expected_revision: Counter::new(worker.host.viewer_cursors[usize::from(seat)]),
        command: body,
    }
}
pub(crate) fn keep(worker: &Worker, id: u64) -> (u8, CommandEnvelope) {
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
pub(crate) fn mutate_record(directory: &Path, mutate: impl FnOnce(&mut serde_json::Value)) {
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
pub(crate) struct Followed(
    pub(crate) u64,
    pub(crate) Option<serde_json::Value>,
    pub(crate) usize,
    pub(crate) Vec<u64>,
);
/// Applies what `seat`'s stream has gained, checking every change against its digest.
pub(crate) fn follow(w: &Worker, seat: u8, stream: &mut Followed) -> serde_json::Value {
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
                    crate::transport::views::apply(view, &changes);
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
/// A match of `players` of the dynamic profile, on exactly its decks' cards.
pub(crate) fn dynamic_match(players: usize) -> (Temp, Catalog, Worker) {
    let mut config = crate::support::pod_config();
    let decks = config.decks.iter().cycle().take(players).cloned();
    config.decks = mtg_core::Seats::from_vec(decks.collect()).unwrap();
    hosted_match(config)
}
/// A match of the dynamic profile with this config's format and decks.
pub(crate) fn hosted_match(mut config: mtg_core::MatchConfig) -> (Temp, Catalog, Worker) {
    config.profile = mtg_core::HOSTED_DYNAMIC_PROFILE.into();
    let mut projection = catalog();
    let rows = || config.decks.iter().flat_map(|deck| &deck.cards);
    (projection.definitions).retain(|d| rows().any(|row| row.oracle_id == d.oracle_id));
    let (temp, now) = (Temp::new(), Instant::now());
    let worker = Worker::create(&temp.pod(), projection.clone(), config, "a1", now).unwrap();
    (temp, projection, worker)
}
/// Two records that leave the game as it was, for `Worker::step`.
pub(crate) fn pause_and_resume(w: &mut Worker, t: Instant) -> Result<ExecutionStatus, String> {
    w.clock(ClockControl::Pause, t)?;
    w.clock(ClockControl::Resume, now(w))
}
/// Submits the open decision's pass, or (`act`) its first other candidate.
pub(crate) fn pick(worker: &mut Worker, id: u64, act: bool) {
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
pub(crate) const BEARS: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
pub(crate) const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
/// A board's seat with one card in hand and `mana` floating.
pub(crate) fn board_seat(seat: u8, hand: &str, mana: serde_json::Value) -> serde_json::Value {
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
pub(crate) fn permanent(
    handle: &str,
    player: u8,
    kind: serde_json::Value,
    damage: &str,
    goaded_by: &[u8],
) -> serde_json::Value {
    let goaded = |by| serde_json::json!({"name": "goaded", "by": by});
    let marks: Vec<_> = goaded_by.iter().map(goaded).collect();
    serde_json::json!({"handle": handle, "kind": kind, "owner": player, "controller": player,
        "entered_this_turn": false, "ready": true, "tapped": false, "damage": damage,
        "counters": [], "marks": marks, "back_face": false, "phased_out": false,
        "unexplained": []})
}
/// Seat 0's main phase on turn 6, in the second round.
pub(crate) fn board_start(
    seats: &[serde_json::Value],
    battlefield: &[serde_json::Value],
) -> mtg_core::BoardStart {
    serde_json::from_value(serde_json::json!({
        "seats": seats, "active": 0, "turn": 6, "round": 2, "step": "precombat_main", "lands_played": 0,
        "battlefield": battlefield, "unexplained": []}))
    .unwrap()
}
/// The catalog for `board`, with the cards `extra` names from fixture `ir`.
pub(crate) fn board_cards(ir: &str, extra: &[&str], board: &mtg_core::BoardStart) -> Catalog {
    let mut cards = catalog();
    cards
        .definitions
        .retain(|d| !extra.contains(&&*d.oracle_id));
    let more = Catalog::read(ir).unwrap().definitions;
    (cards.definitions).extend(more.into_iter().filter(|d| extra.contains(&&*d.oracle_id)));
    (cards.definitions).sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    mtg_core::board_catalog(&cards, board).unwrap()
}
pub(crate) fn last_view(worker: &Worker) -> String {
    canonical(&worker.resume(0).unwrap()).unwrap()
}
/// Seat 0 has cast Secure the Wastes for `x` Warriors and passed, and play
/// has gone on as far as it can; with what opens the match again.
pub(crate) fn wastes(x: i64) -> (Temp, Worker, impl Fn(&Temp) -> Result<Worker, String>) {
    const WASTES: &str = "b2347910-d6c6-4681-8316-7ef27056485c";
    let seats = [0, 1, 2].map(|seat| match seat {
        0 => board_seat(0, WASTES, serde_json::json!({"W": (x + 1).to_string()})),
        _ => board_seat(seat, FOREST, serde_json::json!({})),
    });
    let board = board_start(&seats, &[]);
    let composed = include_str!("../../../game-engine/tests/fixtures/expected-composition-ir.json");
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
    let open = move |temp: &Temp| Worker::recover(&temp.pod(), cards.clone(), "a1", Instant::now());
    (temp, worker, open)
}
/// What `seat` is told of a limit when it opens the game.
pub(crate) fn told(worker: &Worker, seat: u8) -> Option<mtg_server::protocol::LimitStop> {
    worker.resume(seat).unwrap().stop
}
/// Seat `seat` sends Go on to room `to`.
pub(crate) fn go_on(worker: &mut Worker, seat: u8, id: u64, to: u32) -> SubmissionResult {
    let command = request(worker, seat, id, CommandBody::GoOn { to });
    worker.submit(seat, command, now(worker)).unwrap()
}
/// Hold Main 1 and every stack object for the human.
pub(crate) fn main_pilot() -> mtg_server::protocol::AutopilotRequest {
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
            answers: vec![],
            mutes: vec![],
        }),
        pay: None,
        answer: None,
    }
}
/// Seat 0 sends `main_pilot`, with `pay`; also whether the payment began.
pub(crate) fn pilot(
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
pub(crate) fn command_status(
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
