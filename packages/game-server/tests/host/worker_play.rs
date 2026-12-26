//! Worker gameplay, bot automation, dynamic profiles, board starts, limits and auto-pay tests.
use crate::worker_support::{
    BEARS, FOREST, Followed, Temp, board_cards, board_seat, board_start, catalog, create, decision,
    dynamic_match, follow, go_on, hosted_match, keep, last_view, now, pause_and_resume, permanent,
    pick, request, scripted_answer, settle, told, wastes,
};
use mtg_contracts::canonical;
use mtg_core::{Answer, PlayerId};
use mtg_server::protocol::{
    BoardAnswer, CommandBody, CommandExecutionStatus, Counter, ExecutionStatus, GoOnOffer,
    LimitKind, Publication, RejectionReason, RulesResult, SubmissionResult,
};
use mtg_server::start::MatchStart;
use mtg_server::worker::*;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    time::{Duration, Instant},
};
#[test]
fn automated_seats_answer_through_the_command_path_and_fall_back_to_scripted() {
    use mtg_server::policy::{PolicyInput, Scripted, SeatPolicy, Threaded};
    struct Blocked(std::sync::mpsc::Receiver<()>);
    impl SeatPolicy for Blocked {
        fn decide(&mut self, _: &PolicyInput<'_>) -> Result<Answer, String> {
            let _ = self.0.recv();
            Err("stopped".into())
        }
    }
    struct Broken;
    impl SeatPolicy for Broken {
        fn decide(&mut self, _: &PolicyInput<'_>) -> Result<Answer, String> {
            Err("broken".into())
        }
    }
    let (_hold, rx) = std::sync::mpsc::channel();
    let (temp, mut worker) = create();
    worker.set_automation(
        crate::support::seats("person,bot,bot,bot")
            .with_policy(1, Box::new(Threaded::spawn(Blocked(rx))), Duration::ZERO)
            .with_policy(2, Box::new(Broken), Duration::from_millis(50)),
    );
    // Seat 0 and automated seat 3 follow their streams: each change rebuilds
    // its digest within one turn; each turn starts full.
    let mut s = [Followed::default(), Followed::default()];
    let mut human = Scripted::default();
    let mut status = worker.step(Instant::now(), Worker::advance).unwrap();
    for id in 0..40 {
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
    worker.set_automation(crate::support::seats("bot,bot,bot,bot"));
    worker.store.begin_batch().unwrap();
    worker.automate().unwrap();
    assert!(worker.head.sequence > head.sequence + 1);
    drop(worker);
    let mut worker = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
    assert_eq!(worker.head, head);
    // A seat answering past the streak limit in one step pauses the match.
    worker.streak_limit = 1;
    worker.set_automation(crate::support::seats("bot,bot,bot,bot"));
    while worker.step(Instant::now(), Worker::advance).unwrap() == ExecutionStatus::Running {}
    let stalled = PauseReason::AutomationFailed;
    assert_eq!(worker.host.phase, WorkerPhase::Paused { reason: stalled });
}

#[test]
fn matches_of_two_and_of_six_take_answers_restart_and_play_on() {
    for (players, modes) in [(2, "person,bot"), (6, "person,bot,bot,bot,bot,bot")] {
        let (temp, projection, mut worker) = dynamic_match(players);
        let mut policy = mtg_server::policy::Scripted::default();
        let mut play = |worker: &mut Worker, ids: std::ops::Range<u64>| {
            worker.set_automation(crate::support::seats(modes));
            for id in ids {
                while worker.step(now(worker), Worker::advance).unwrap() == ExecutionStatus::Running
                {
                }
                let observation = observe(&worker.game, 0).unwrap();
                let token = observation.decision.as_ref().unwrap().id.clone();
                let answer = scripted_answer(0, &observation, &mut policy, id);
                let command = request(worker, 0, id, CommandBody::Decision { token, answer });
                let result = worker.submit(0, command, now(worker)).unwrap();
                assert!(matches!(result, SubmissionResult::Accepted { .. }));
            }
            observe(&worker.game, 0).unwrap().view
        };
        let before = play(&mut worker, 1..10);
        assert_eq!(before.players.len(), players);
        assert!(worker.stream_page(players as u8, 0, 32).is_err());
        let head = worker.head.clone();
        drop(worker);
        let mut worker = Worker::recover(&temp.pod(), projection, "a1", Instant::now()).unwrap();
        assert_eq!(worker.head, head);
        assert_eq!(observe(&worker.game, 0).unwrap().view, before);
        assert!(play(&mut worker, 10..16).turn.number >= before.turn.number);
    }
}
#[test]
fn two_people_play_to_the_end_each_on_their_own_stream() {
    let (_temp, _, mut worker) = dynamic_match(2);
    worker.set_automation(crate::support::seats("person,person"));
    let mut policy = mtg_server::policy::Scripted::default();
    let mut answered = [0; 2];
    for id in 1..40 {
        while worker.step(now(&worker), Worker::advance).unwrap() == ExecutionStatus::Running {}
        let seat = (0..2u8)
            .find(|&seat| observe(&worker.game, seat).unwrap().decision.is_some())
            .unwrap();
        let observation = observe(&worker.game, seat).unwrap();
        let token = observation.decision.as_ref().unwrap().id.clone();
        let answer = scripted_answer(seat, &observation, &mut policy, id);
        let command = request(&worker, seat, id, CommandBody::Decision { token, answer });
        let result = worker.submit(seat, command, now(&worker)).unwrap();
        assert!(matches!(result, SubmissionResult::Accepted { .. }));
        answered[usize::from(seat)] += 1;
    }
    assert!(answered.iter().all(|&count| count > 1), "{answered:?}");
    let concede = request(&worker, 1, 40, CommandBody::Concede);
    worker.submit(1, concede, now(&worker)).unwrap();
    while worker.step(now(&worker), Worker::advance).unwrap() == ExecutionStatus::Running {}
    for seat in 0..2u8 {
        let (mut after, mut outcomes) = (0, vec![]);
        loop {
            let page = worker
                .stream_page(seat, after, 32)
                .unwrap()
                .decode()
                .unwrap();
            for entry in &page.entries {
                match &entry.publication {
                    Publication::ViewReplaced { observation, .. } => {
                        assert_eq!(observation.view.viewer, PlayerId(seat));
                        let asked = observation.decision.as_ref();
                        assert!(asked.is_none_or(|d| d.player == PlayerId(seat)));
                    }
                    Publication::Outcome { result } => outcomes.push(result.clone()),
                    _ => {}
                }
            }
            match page.entries.last() {
                Some(_) if page.next.get() > after => after = page.next.get(),
                _ => break,
            }
        }
        let won = RulesResult::Win {
            player: PlayerId(0),
        };
        assert_eq!(outcomes, [won]);
    }
}

#[test]
fn hosted_dynamic_profile_plays_its_deck_projection_and_recovers() {
    let (temp, projection, mut worker) = dynamic_match(4);
    worker.set_automation(crate::support::seats("bot,passive,bot,bot"));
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

/// Two decks of a format: created, stopped midway, restarted from disk, played to a result.
#[test]
fn a_game_of_each_kind_of_format_stops_restarts_and_ends() {
    let mut commander = crate::support::pod_config();
    let decks = commander.decks.iter().take(2).cloned().collect();
    commander.decks = mtg_core::Seats::from_vec(decks).unwrap();
    let mut pioneer = commander.clone();
    pioneer.format = mtg_contracts::format::FormatId::parse("pioneer").unwrap();
    for deck in pioneer.decks.iter_mut() {
        let row = |oracle_id: &str, count| mtg_core::DeckEntry {
            oracle_id: oracle_id.into(),
            count,
        };
        deck.commanders.clear();
        deck.cards = vec![row(FOREST, 56), row(BEARS, 4)];
    }
    for (config, life) in [(commander, 40), (pioneer, 20)] {
        let (temp, projection, mut worker) = hosted_match(config);
        while observe(&worker.game, 0).is_err() {
            worker.step(Instant::now(), Worker::advance).unwrap();
        }
        let players = observe(&worker.game, 0).unwrap().view.players;
        assert!(players.iter().all(|player| player.life == life.into()));
        worker.set_automation(crate::support::seats("bot,bot"));
        while !observe(&worker.game, 0).is_ok_and(|obs| obs.view.turn.number >= 2) {
            worker.step(Instant::now(), Worker::advance).unwrap();
        }
        let head = worker.head.clone();
        drop(worker);
        let mut worker = Worker::recover(&temp.pod(), projection, "a1", Instant::now()).unwrap();
        assert_eq!(worker.head, head);
        worker.set_automation(crate::support::seats("bot,bot"));
        while !observe(&worker.game, 0).is_ok_and(|obs| obs.view.turn.number >= 3) {
            worker.step(Instant::now(), Worker::advance).unwrap();
        }
        let concede = request(&worker, 1, 1, CommandBody::Concede);
        worker.submit(1, concede, now(&worker)).unwrap();
        while worker.step(Instant::now(), Worker::advance).unwrap() == ExecutionStatus::Running {}
        assert!(matches!(worker.host.phase, WorkerPhase::Finished { .. }));
    }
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
    worker.set_automation(crate::support::seats("bot,bot,bot"));
    while observe(&worker.game, 0).unwrap().view.players[1].life != 29.into() {
        worker.step(Instant::now(), Worker::advance).unwrap();
    }
    assert_eq!(shown(&worker), vec![None; 3]);
}
/// Every copy but half of each deck's Forests came in with a look that names
/// its card, and the same game without looks never differs.
#[test]
fn a_card_shows_its_look_to_who_can_see_it_and_nothing_else_changes() {
    let config = crate::support::pod_config();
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
        worker.set_automation(crate::support::seats("bot,bot,bot,bot"));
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
        if turn >= 3 && recovered {
            break;
        }
        if turn >= 2 && !recovered {
            recovered = true;
            let before = last_view(&worker);
            drop(worker);
            worker = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
            worker.step_budget = bare.step_budget;
            worker.set_automation(crate::support::seats("bot,bot,bot,bot"));
            assert_eq!(last_view(&worker), before);
        }
    }
    assert!(unlooked > 0);
    let forests = shown.iter().filter(|(card, _)| card == FOREST);
    assert_eq!(forests.count(), 2);
    assert!(!last_view(&bare).contains("card_looks"));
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
    mtg_sim::install_catalog_provider();
    let composed = mtg_core::fixture_catalog_json("composition");
    let cards = board_cards(composed, &[FOOD_MAKER], &board("1"));
    let board = |damage| {
        let (board, seed) = (Box::new(board(damage)), [3; 32]);
        let looks = Default::default();
        MatchStart::Board { board, looks, seed }
    };
    let temp = Temp::new();
    // CR 704.5g: the first check would destroy it.
    assert!(Worker::create(&temp.pod(), cards.clone(), board("2"), "a1", Instant::now()).is_err());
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
    worker.set_automation(crate::support::seats("person,passive,bot"));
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
    worker.set_automation(crate::support::seats("passive,passive,bot"));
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
    worker.set_automation(crate::support::seats("person,passive,bot"));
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
    recovered.set_automation(crate::support::seats("person,passive,bot"));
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
    let mut binding = crate::lifecycle_and_reader::lifecycle::binding();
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
    let out = crate::support::TempDir::new("mtg-case");
    case(game, &out.join("out"), usize::MAX).unwrap();
    let written = fs::read_dir(out.join("out")).unwrap().count();
    let made = fs::read_to_string(out.join("out/board.json")).ok();
    assert_eq!((written, &made), (2, &kept));
    let mut worker = open(None).unwrap();
    pick(&mut worker, 99, false);
    worker.forced_fault = Some(worker.state_sha256().unwrap());
    worker.set_automation(crate::support::seats("person,passive,bot"));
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
    let open =
        |hook| Worker::recover_forcing_fault(&temp.pod(), catalog(), "a1", Instant::now(), hook);
    assert!(open(None).is_err());
    let recovered = open(Some(before)).unwrap();
    assert_eq!((recovered.head, recovered.host), (head, host));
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
    // The owner's seat is a bot's and the next person concedes: the one after is asked.
    let bot = mtg_server::worker::SeatChange {
        seat: 0,
        to: mtg_server::policy::SeatMode::Bot,
        changes: 0,
        decision: None,
    };
    worker.change_seat(&bot, now(&worker)).unwrap();
    go_on(&mut worker, 1, 91, 1024);
    let concede = request(&worker, 1, 92, CommandBody::Concede);
    worker.submit(1, concede, now(&worker)).unwrap();
    settle(&mut worker);
    let asked = told(&worker, 2).unwrap().go_on.unwrap().player;
    assert_eq!(asked, PlayerId(2));
    go_on(&mut worker, 2, 93, 2048);
    settle(&mut worker);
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
