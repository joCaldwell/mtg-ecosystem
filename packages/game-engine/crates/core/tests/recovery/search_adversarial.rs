//! Independent permitted-capture and hypothetical-origin adversarial proofs.
//! CR103.5/.5c,117.3/.4,302.6,400.2/.7,401.2/.3,402.3,701.24a,734.1/.2.
//! Constructors below read capture DTOs only; trusted real snapshots are used
//! separately to verify that paired test roots actually differ in hidden state.
use mtg_contracts::{CardKind, canonical, digest, sha256};
use mtg_core::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

use crate::support::catalog;

// The view's public turn and an engine registration's private turn share a
// field name. Bind the public DTO type explicitly at this boundary.
fn turn(view: &PermittedView) -> &TurnState {
    let PermittedView { turn, .. } = view;
    turn
}
fn source_config(index: u16) -> MatchConfig {
    let seed = sha256(format!("p7-independent-capture/{index}").as_bytes());
    let bytes = std::array::from_fn(|i| u8::from_str_radix(&seed[2 * i..2 * i + 2], 16).unwrap());
    MatchConfig::for_profile("commander-foundations-v1", bytes, PlayerId(0)).unwrap()
}
fn finish_query(g: &Game, mut q: QueryResult) -> QueryValue {
    for _ in 0..100_000 {
        match q {
            QueryResult::Complete(v) => return v,
            QueryResult::Incomplete { work, .. } => q = g.resume_work(work, Budget::new(16)),
            QueryResult::Rejected(e) => panic!("query rejected {e:?}"),
        }
    }
    panic!("query bound")
}
fn observe(g: &Game, p: PlayerId) -> Observation {
    let QueryValue::Observation(o) = finish_query(g, g.observe(p, Budget::new(100_000))) else {
        panic!("observation")
    };
    o
}
fn request(g: &Game) -> (PlayerId, Decision<Viewer>) {
    for p in g.live_players() {
        let QueryValue::Decision(r) =
            finish_query(g, g.player_decision_for(p, Budget::new(100_000)))
        else {
            panic!("decision")
        };
        if let Some(r) = r {
            return (p, r);
        }
    }
    panic!("no player request")
}
fn settle(g: &mut Game) {
    for _ in 0..100_000 {
        match g.advance(Budget::new(1024)) {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(_) => return,
            _ => panic!("root preparation terminated"),
        }
    }
    panic!("advance bound")
}
fn submit(g: &mut Game, response: Answer) {
    let (p, r) = request(g);
    let QueryValue::Validated(receipt) = finish_query(
        g,
        g.check_player_response(p, r.id.clone(), response, Budget::new(100_000)),
    ) else {
        panic!("receipt")
    };
    g.submit(receipt).unwrap();
    settle(g);
}
fn root(
    config: MatchConfig,
    mulligans: [u8; 4],
    own_turn: usize,
    departures: &[PlayerId],
) -> (Prepared, Game) {
    let p = Prepared::admit_pod(catalog().clone(), config).unwrap();
    let mut g = Game::with_trace(p.clone(), TraceMode::Off);
    for player in departures {
        g.concede(*player).unwrap();
    }
    settle(&mut g);
    let mut seen = BTreeSet::new();
    for _ in 0..20_000 {
        let (player, r) = request(&g);
        let response = match r.clone() {
            Decision {
                reason: Reason::OpeningHandAction,
                ..
            } => Answer::Pick {
                picks: vec![vec![]],
            },
            Decision {
                reason:
                    Reason::OpeningHand {
                        mulligans_taken, ..
                    },
                ..
            } => r.select(Candidate::Flag {
                flag: if mulligans_taken < mulligans[player.0 as usize] {
                    Flag::Mulligan
                } else {
                    Flag::Keep
                },
            }),
            found @ Decision {
                reason: Reason::BottomOpening,
                ..
            } => {
                let count = found.required_count();
                let candidates = found.objects_offered();
                r.order_objects(candidates.into_iter().rev().take(count).collect())
            }
            Decision {
                reason: Reason::Priority,
                ..
            } => {
                let view = observe(&g, player).view;
                if player == PlayerId(0)
                    && view.active == Some(player)
                    && turn(&view).step == TurnStep::PrecombatMain
                {
                    seen.insert(turn(&view).number);
                    if seen.len() == own_turn && turn(&view).lands_played == 0 {
                        return (p, g);
                    }
                }
                let land = view.objects.iter().find(|o| {
                    o.zone == Zone::Hand { owner: player }
                        && o.characteristics
                            .as_ref()
                            .is_some_and(|c| c.kind == CardKind::Land)
                });
                if view.active == Some(player)
                    && turn(&view).step == TurnStep::PrecombatMain
                    && turn(&view).lands_played == 0
                {
                    if let Some(land) = land {
                        r.select(Candidate::Action {
                            action: Action::PlayLand {
                                object: land.handle.clone(),
                            },
                        })
                    } else {
                        Answer::Pick {
                            picks: vec![vec![0]],
                        }
                    }
                } else {
                    Answer::Pick {
                        picks: vec![vec![0]],
                    }
                }
            }
            Decision {
                reason: Reason::Attackers,
                ..
            } => r.attack(vec![]),
            Decision {
                reason: Reason::Blockers,
                ..
            } => r.block(vec![]),
            found @ Decision {
                reason: Reason::Discard,
                ..
            } => {
                let count = found.required_count();
                let candidates = found.objects_offered();
                r.pick_objects(candidates.into_iter().take(count).collect())
            }
            _ => panic!("unexpected root preparation request"),
        };
        submit(&mut g, response);
    }
    panic!("root preparation decision bound")
}
fn capture(g: &Game, quantum: u64) -> SearchCapture {
    let mut result = g.capture_search(PlayerId(0), Budget::new(quantum));
    for _ in 0..1_000_000 {
        match result {
            CaptureOutcome::Complete(c) => return c,
            CaptureOutcome::Incomplete {
                work,
                required_minimum,
            } => result = g.resume_search_capture(work, Budget::new(quantum.max(required_minimum))),
            CaptureOutcome::Rejected(e) => panic!("capture rejected {e:?}"),
        }
    }
    panic!("capture work bound")
}
fn take(pool: &mut BTreeMap<String, u32>, id: &str) {
    let n = pool
        .get_mut(id)
        .unwrap_or_else(|| panic!("missing remaining definition {id}"));
    assert!(*n > 0);
    *n -= 1;
}
/// A deterministic test constructor, deliberately separate from the production
/// sampler. All arguments are permitted capture data; no actual Game is read.
pub(crate) fn proposal(capture: &SearchCapture, reverse: bool) -> WorldProposal {
    let data = capture.data();
    let view = &data.context.observation.view;
    let mut serial = 0u64;
    let mut card = |owner: usize, id: String| {
        let c = HypotheticalCard {
            symbol: format!("hypothesis-{owner}-{serial}"),
            oracle_id: id,
        };
        serial += 1;
        c
    };
    let seats = std::array::from_fn(|seat| {
        let player = PlayerId(seat as u8);
        if view.players[seat].status != PlayerStatus::Live {
            return SeatHypothesis {
                hidden_hand: vec![],
                ordered_library: vec![],
            };
        }
        let mut pool: BTreeMap<String, u32> = data.profile.decks[seat]
            .cards
            .iter()
            .map(|r| (r.oracle_id.clone(), r.count))
            .collect();
        for object in view.objects.iter().filter(|o| o.owner == player) {
            take(&mut pool, &object.oracle_id)
        }
        let mut hand = vec![];
        if player != view.viewer {
            for memory in data.known_hands.iter().filter(|m| m.player == player) {
                take(&mut pool, &memory.oracle_id);
                hand.push(card(seat, memory.oracle_id.clone()));
            }
        }
        let bottom = if player == view.viewer {
            data.known_bottom
                .iter()
                .map(|m| m.oracle_id.clone())
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
        for id in &bottom {
            take(&mut pool, id)
        }
        let mut remaining = pool
            .into_iter()
            .flat_map(|(id, n)| std::iter::repeat_n(id, n as usize))
            .collect::<Vec<_>>();
        if reverse {
            remaining.reverse();
        }
        let hand_size = if player == view.viewer {
            0
        } else {
            view.players[seat].hand_count as usize
        };
        while hand.len() < hand_size {
            hand.push(card(seat, remaining.remove(0)));
        }
        let library = remaining
            .into_iter()
            .chain(bottom)
            .map(|id| card(seat, id))
            .collect::<Vec<_>>();
        assert_eq!(library.len(), view.players[seat].library_count as usize);
        SeatHypothesis {
            hidden_hand: hand,
            ordered_library: library,
        }
    });
    WorldProposal {
        proposal_version: mtg_core::formats::PROPOSAL_VERSION,
        context_id: capture.context_id().into(),
        sampler_version: mtg_core::SEARCH_SAMPLER.into(),
        world_index: 0,
        seats,
        future_seed: [73; 32],
    }
}
pub(crate) fn build(
    c: &SearchCapture,
    p: WorldProposal,
    quantum: u64,
) -> (SampledGame, RootHandleMap) {
    let mut result = SampledGame::build(catalog().clone(), c, p, Budget::new(quantum));
    for _ in 0..1_000_000 {
        match result {
            SampleBuildOutcome::Complete { game, root_map } => return (game, root_map),
            SampleBuildOutcome::Incomplete {
                work,
                required_minimum,
            } => result = work.resume(Budget::new(quantum.max(required_minimum))),
            SampleBuildOutcome::Rejected(e) => panic!("sample rejected {e:?}"),
        }
    }
    panic!("sample build work bound")
}
fn sample_query(g: &SampledGame, mut q: QueryResult) -> QueryValue {
    for _ in 0..100_000 {
        match q {
            QueryResult::Complete(v) => return v,
            QueryResult::Incomplete { work, .. } => q = g.resume_work(work, Budget::new(16)),
            QueryResult::Rejected(e) => panic!("sample query rejected {e:?}"),
        }
    }
    panic!("sample query work bound")
}
fn sample_observe(g: &SampledGame, p: PlayerId) -> Observation {
    let QueryValue::Observation(o) = sample_query(g, g.observe(p, Budget::new(100_000))) else {
        panic!("sample observation")
    };
    o
}

#[test]
fn capture_is_permitted_seed_free_and_budget_partitions_preserve_full_history() {
    let (_, g) = root(source_config(0), [2, 0, 0, 0], 2, &[]);
    let before = g.state_digest().unwrap();
    let a = capture(&g, 1);
    let b = capture(&g, 100_000);
    assert_eq!(canonical(a.data()).unwrap(), canonical(b.data()).unwrap());
    assert_eq!(a.context_id(), b.context_id());
    let data = a.data();
    let history_digest = digest(&data.context.permitted_history).unwrap();
    assert_eq!(
        a.context_id(),
        digest(&(
            "capture-identity-v1",
            data.capture_version,
            &data.profile,
            &data.context.observation,
            &data.projection,
            &data.own_knowledge,
            &data.known_bottom,
            &data.known_hands,
            history_digest
        ))
        .unwrap()
    );
    assert_eq!(before, g.state_digest().unwrap());
    assert!(a.data().context.permitted_history.len() > 4);
    assert!(!a.data().own_knowledge.is_empty());
    let value = serde_json::to_value(a.data()).unwrap();
    fn no_hidden_fields(value: &Value) {
        match value {
            Value::Object(map) => {
                for (k, v) in map {
                    assert!(
                        ![
                            "state_sha256",
                            "profile_digest",
                            "match_state",
                            "seat_random",
                            "seed",
                            "source_state"
                        ]
                        .contains(&k.as_str()),
                        "forbidden field {k}"
                    );
                    no_hidden_fields(v)
                }
            }
            Value::Array(values) => {
                for v in values {
                    no_hidden_fields(v)
                }
            }
            _ => {}
        }
    }
    no_hidden_fields(&value);
    assert_eq!(
        a.data().profile.reconstruction_schema,
        "foundations-fresh-precombat-v1"
    );
    assert_eq!(
        a.data().profile.information_policy,
        "foundations-open-decklists-v1"
    );
}

pub(crate) fn root_with_public_lands() -> Game {
    root(source_config(12), [0; 4], 2, &[]).1
}

#[test]
fn projected_root_and_each_chooser_keep_own_hands_private_with_no_hypothesis_handles() {
    let (_, g) = root(source_config(3), [2, 0, 0, 0], 2, &[]);
    let c = capture(&g, 100_000);
    let p = proposal(&c, false);
    let (game, map) = build(&c, p.clone(), 1);
    assert_eq!(
        map.mapped_observation(&sample_observe(&game, PlayerId(0)))
            .unwrap(),
        c.data().context.observation
    );
    let context = &c.data().context.observation;
    for object in &context.view.objects {
        assert!(map.object(&object.handle).is_ok());
    }
    assert!(
        map.object(&ObjectHandle(p.seats[1].hidden_hand[0].symbol.clone()))
            .is_err()
    );
    for viewer in 0..4 {
        let view = sample_observe(&game, PlayerId(viewer)).view;
        for object in &view.objects {
            if let Zone::Hand { owner } = object.zone {
                assert_eq!(owner, PlayerId(viewer));
            }
        }
        let encoded = canonical(&view).unwrap();
        for seat in &p.seats {
            for card in seat.hidden_hand.iter().chain(&seat.ordered_library) {
                assert!(!encoded.contains(&card.symbol));
            }
        }
    }
}

#[test]
fn hidden_library_order_and_future_rng_do_not_fingerprint_any_current_chooser_view() {
    let (_, g) = root(source_config(3), [2, 0, 0, 0], 2, &[]);
    let c = capture(&g, 100_000);
    let a = proposal(&c, false);
    let mut b = a.clone();
    let library = &mut b.seats[1].ordered_library;
    let different = library
        .iter()
        .position(|card| card.oracle_id != library[0].oracle_id)
        .expect("the black-green deck has distinct remaining definitions");
    library.swap(0, different);
    b.future_seed[0] ^= 1;
    assert_ne!(
        a.assignment_digest().unwrap(),
        b.assignment_digest().unwrap()
    );
    let (mut first, first_map) = build(&c, a, 100_000);
    let (mut second, second_map) = build(&c, b, 100_000);
    assert_ne!(
        first.state_digest().unwrap(),
        second.state_digest().unwrap()
    );
    for viewer in 0..4 {
        assert_eq!(
            sample_observe(&first, PlayerId(viewer)),
            sample_observe(&second, PlayerId(viewer)),
            "hidden assignment fingerprints viewer {viewer} before it is learned"
        );
    }
    assert_eq!(
        first_map
            .mapped_observation(&sample_observe(&first, PlayerId(0)))
            .unwrap(),
        second_map
            .mapped_observation(&sample_observe(&second, PlayerId(0)))
            .unwrap()
    );
    // Even a subsequent public transition may not expose an origin fingerprint.
    sample_pass(&mut first);
    sample_pass(&mut second);
    for viewer in 0..4 {
        assert_eq!(
            sample_observe(&first, PlayerId(viewer)),
            sample_observe(&second, PlayerId(viewer))
        );
    }
}

fn sample_pass(g: &mut SampledGame) {
    let o = sample_observe(g, PlayerId(0));
    let r = o.decision.expect("root priority");
    let QueryValue::Validated(receipt) = sample_query(
        g,
        g.check_player_response(
            PlayerId(0),
            r.id.clone(),
            Answer::Pick {
                picks: vec![vec![0]],
            },
            Budget::new(100_000),
        ),
    ) else {
        panic!("sample receipt")
    };
    g.submit_validated(receipt).unwrap();
    for _ in 0..10000 {
        if !matches!(g.advance(Budget::new(1)), Advance::Suspended { .. }) {
            return;
        }
    }
    panic!("sample pass advance bound")
}

#[test]
fn hypothetical_query_work_and_receipts_are_foreign_stale_and_recovery_prefix_scoped() {
    let (_, g) = root(source_config(7), [0; 4], 2, &[]);
    let c = capture(&g, 100_000);
    let (mut a, _) = build(&c, proposal(&c, false), 1);
    let (b, _) = build(&c, proposal(&c, true), 1);
    let o = sample_observe(&a, PlayerId(0));
    let token = o.decision.unwrap().id.clone();
    let QueryResult::Incomplete { work, .. } = a.check_player_response(
        PlayerId(0),
        token.clone(),
        Answer::Pick {
            picks: vec![vec![0]],
        },
        Budget::new(0),
    ) else {
        panic!("zero-budget check")
    };
    let sidecar = a.save_work(&work).unwrap();
    assert!(b.restore_work(&sidecar).is_err());
    let mut bad: Value = serde_json::from_str(&sidecar).unwrap();
    bad["data"]["units_done"] = json!(999999999u64);
    assert!(a.restore_work(&canonical(&bad).unwrap()).is_err());
    let recovered = a.restore_work(&sidecar).unwrap();
    let QueryValue::Validated(receipt) =
        sample_query(&a, a.resume_work(recovered, Budget::new(100_000)))
    else {
        panic!("recovered receipt")
    };
    let mut fork = a.fork();
    assert!(fork.submit_validated(receipt).is_err());
    let QueryValue::Validated(receipt) = sample_query(
        &a,
        a.check_player_response(
            PlayerId(0),
            token,
            Answer::Pick {
                picks: vec![vec![0]],
            },
            Budget::new(100_000),
        ),
    ) else {
        panic!("receipt")
    };
    a.submit_validated(receipt).unwrap();
    assert!(a.restore_work(&sidecar).is_err());
    assert!(matches!(
        a.resume_work(work, Budget::new(1)),
        QueryResult::Rejected(_)
    ));
}

fn sample_step(g: &mut SampledGame) -> (PlayerId, Decision<Viewer>) {
    for _ in 0..10000 {
        match g.advance(Budget::new(1024)) {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(r) => {
                let p = r.player;
                let o = sample_observe(g, p);
                return (p, o.decision.expect("sample acting decision"));
            }
            _ => panic!("sample rollout unexpectedly terminated"),
        }
    }
    panic!("sample automatic work bound")
}
fn sample_submit(g: &mut SampledGame, p: PlayerId, r: &Decision<Viewer>, response: Answer) {
    let QueryValue::Validated(receipt) = sample_query(
        g,
        g.check_player_response(p, r.id.clone(), response, Budget::new(100_000)),
    ) else {
        panic!("sample receipt")
    };
    g.submit_validated(receipt).unwrap();
}
fn sample_to_own_draw(g: &mut SampledGame, library: u32) -> Observation {
    for _ in 0..1000 {
        let (p, r) = sample_step(g);
        let own = sample_observe(g, PlayerId(0));
        if own.view.players[0].library_count == library - 1 {
            return own;
        }
        let view = sample_observe(g, p).view;
        for object in &view.objects {
            if let Zone::Hand { owner } = object.zone {
                assert_eq!(owner, p);
            }
        }
        let response = match &r {
            Decision {
                reason: Reason::Priority,
                ..
            } => Answer::Pick {
                picks: vec![vec![0]],
            },
            Decision {
                reason: Reason::Attackers,
                ..
            } => r.attack(vec![]),
            Decision {
                reason: Reason::Blockers,
                ..
            } => r.block(vec![]),
            found @ Decision {
                reason: Reason::Discard,
                ..
            } => {
                let count = &found.required_count();
                let candidates = found.objects_offered();
                r.pick_objects(candidates.iter().take(*count).cloned().collect())
            }
            _ => panic!("unexpected no-action sample rollout choice"),
        };
        sample_submit(g, p, &r, response);
    }
    panic!("next own draw decision bound")
}
#[test]
fn future_draw_uses_hypothesized_library_without_touching_true_game_or_other_sample() {
    let (_, real) = root(source_config(9), [0; 4], 2, &[]);
    let before = real.state_digest().unwrap();
    let c = capture(&real, 100_000);
    let mut a = proposal(&c, false);
    let different = a.seats[0]
        .ordered_library
        .iter()
        .position(|card| card.oracle_id != a.seats[0].ordered_library[0].oracle_id)
        .expect("two future own definitions");
    let mut b = a.clone();
    b.seats[0].ordered_library.swap(0, different);
    a.future_seed = [43; 32];
    b.future_seed = [44; 32];
    let a_top = a.seats[0].ordered_library[0].oracle_id.clone();
    let b_top = b.seats[0].ordered_library[0].oracle_id.clone();
    assert_ne!(a_top, b_top);
    let (mut ga, ma) = build(&c, a, 1);
    let (mut gb, mb) = build(&c, b, 1);
    assert_eq!(
        ma.mapped_observation(&sample_observe(&ga, PlayerId(0)))
            .unwrap(),
        c.data().context.observation
    );
    assert_eq!(
        mb.mapped_observation(&sample_observe(&gb, PlayerId(0)))
            .unwrap(),
        c.data().context.observation
    );
    let independent = gb.state_digest().unwrap();
    let library = c.data().context.observation.view.players[0].library_count;
    let oa = sample_to_own_draw(&mut ga, library);
    assert_eq!(gb.state_digest().unwrap(), independent);
    let ob = sample_to_own_draw(&mut gb, library);
    let hand = |o: &Observation| {
        let mut counts = BTreeMap::<String, usize>::new();
        for object in &o.view.objects {
            if object.zone == (Zone::Hand { owner: PlayerId(0) }) {
                *counts.entry(object.oracle_id.clone()).or_default() += 1;
            }
        }
        counts
    };
    let mut ac = hand(&oa);
    let mut bc = hand(&ob);
    *ac.get_mut(&a_top).unwrap() -= 1;
    *bc.get_mut(&b_top).unwrap() -= 1;
    ac.retain(|_, n| *n > 0);
    bc.retain(|_, n| *n > 0);
    assert_eq!(ac, bc);
    assert_eq!(before, real.state_digest().unwrap());
}
