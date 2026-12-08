//! Independent legal-pod, private setup, deterministic-shuffle and full-match proofs.
//! Pinned CR103.2c/103.3/103.5/103.5c/103.8c,702.3,903.5–.7.
use mtg_core::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;

use crate::support::catalog;

fn oracle(name: &str) -> String {
    catalog()
        .definitions
        .iter()
        .find(|d| d.name == name)
        .unwrap()
        .oracle_id
        .clone()
}
fn config() -> MatchConfig {
    MatchConfig::for_profile("commander-foundations-v1", [17; 32], PlayerId(2)).unwrap()
}

#[test]
fn pod_normalization_constructs_exact_four_hundred_cards_without_scenario_overrides() {
    let cat = catalog().clone();
    let original = config();
    let p = validate_pod(&cat, &original).unwrap();
    let mut permuted = original.clone();
    for (seat, deck) in permuted.decks.iter_mut().enumerate() {
        let basic = oracle(if seat.is_multiple_of(2) {
            "Plains"
        } else {
            "Forest"
        });
        let row = deck
            .cards
            .iter_mut()
            .find(|r| r.oracle_id == basic)
            .unwrap();
        row.count -= 10;
        deck.cards.push(DeckEntry {
            oracle_id: basic,
            count: 10,
        });
        deck.cards.reverse();
    }
    let q = validate_pod(&cat, &permuted).unwrap();
    assert_eq!(p.normalized_config(), q.normalized_config());
    assert_eq!(p.identity_digest().unwrap(), q.identity_digest().unwrap());
    assert_eq!(p.physical_config(), q.physical_config());
    let physical = p.physical_config();
    assert_eq!(physical.cards.len(), 400);
    assert_eq!(
        physical.commanders,
        vec![CardId(0), CardId(100), CardId(200), CardId(300)]
    );
    let ids = physical.cards.iter().map(|c| c.id).collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), 400);
    for seat in 0..4 {
        let owner = PlayerId(seat);
        let cards = physical
            .cards
            .iter()
            .filter(|c| c.owner == owner)
            .collect::<Vec<_>>();
        assert_eq!(cards.len(), 100);
        assert!(
            cards
                .iter()
                .all(|CardSetup { controller, .. }| *controller == owner)
        );
        assert_eq!(
            cards
                .iter()
                .filter(|c| c.zone == Zone::Command { owner })
                .count(),
            1
        );
        assert_eq!(
            cards
                .iter()
                .filter(|c| c.zone == Zone::Library { owner })
                .count(),
            99
        );
    }
    assert!(
        Prepared::admit(cat, physical.clone()).is_err(),
        "valid layouts cannot bypass sealed pod admission"
    );
}

fn prepared_match(c: MatchConfig) -> Prepared {
    Prepared::admit_pod(catalog().clone(), c).unwrap()
}
fn finish_query(g: &Game, mut result: QueryResult) -> QueryValue {
    for _ in 0..100000 {
        match result {
            QueryResult::Complete(value) => return value,
            QueryResult::Incomplete { work, .. } => result = g.resume_work(work, Budget::new(16)),
            QueryResult::Rejected(e) => panic!("query rejected {e:?}"),
        }
    }
    panic!("query work bound")
}
fn settle_match(g: &mut Game, budget: u64) -> Advance {
    for _ in 0..20000 {
        let a = g.advance(Budget::new(budget));
        if !matches!(a, Advance::Suspended { .. }) {
            return a;
        }
    }
    panic!("automatic work bound")
}
fn observation(g: &Game, player: PlayerId) -> Observation {
    let QueryValue::Observation(o) = finish_query(g, g.observe(player, Budget::new(100000))) else {
        panic!("observation")
    };
    o
}
fn request(g: &Game) -> (PlayerId, Decision<Viewer>) {
    let p = g
        .live_players()
        .into_iter()
        .find(|p| g.decision_for(*p).unwrap().is_some())
        .expect("acting player");
    let QueryValue::Decision(Some(r)) =
        finish_query(g, g.player_decision_for(p, Budget::new(100000)))
    else {
        panic!("request")
    };
    (p, r)
}
fn submit_match(g: &mut Game, response: Answer) {
    let (p, r) = request(g);
    let QueryValue::Validated(receipt) = finish_query(
        g,
        g.check_player_response(p, r.id.clone(), response, Budget::new(100000)),
    ) else {
        panic!("receipt")
    };
    g.submit(receipt).unwrap();
}
fn input_match(g: &mut Game, response: Answer) {
    submit_match(g, response);
    assert!(matches!(settle_match(g, 1), Advance::AwaitingDecision(_)));
}
fn assert_restore(g: &Game, p: &Prepared) {
    let restored = Game::restore(p.clone(), &g.snapshot().unwrap()).unwrap();
    assert_eq!(restored.state_digest().unwrap(), g.state_digest().unwrap());
}
fn assert_replay(g: &Game, p: &Prepared) {
    let replay = Game::replay_with_trace(p.clone(), &g.replay_journal(), TraceMode::Off).unwrap();
    assert_eq!(replay.state_digest().unwrap(), g.state_digest().unwrap());
}
fn state(g: &Game) -> Value {
    serde_json::from_str::<Value>(&g.snapshot().unwrap()).unwrap()["state"].clone()
}
fn reject_input(g: &Game, p: PlayerId, token: DecisionToken, response: Answer) {
    let before = g.snapshot().unwrap();
    let mut r = g.check_player_response(p, token, response, Budget::new(0));
    for _ in 0..10000 {
        match r {
            QueryResult::Rejected(_) => {
                assert_eq!(before, g.snapshot().unwrap());
                return;
            }
            QueryResult::Incomplete { work, .. } => r = g.resume_work(work, Budget::new(16)),
            _ => panic!("illegal response accepted"),
        }
    }
    panic!("rejection work bound")
}
fn initial_match(c: MatchConfig, budget: u64) -> (Prepared, Game) {
    let p = prepared_match(c);
    let mut g = Game::with_trace(p.clone(), TraceMode::Off);
    assert!(matches!(
        settle_match(&mut g, budget),
        Advance::AwaitingDecision(_)
    ));
    (p, g)
}
fn hand_count(g: &Game, player: PlayerId) -> u32 {
    observation(g, player)
        .view
        .players
        .into_iter()
        .find(|p| p.player == player)
        .unwrap()
        .hand_count
}

#[test]
fn seed_shuffle_budget_partition_and_private_setup_views_are_deterministic() {
    let p = prepared_match(config());
    let mut a = Game::with_trace(p.clone(), TraceMode::Off);
    assert!(matches!(
        a.observe(PlayerId(0), Budget::new(100)),
        QueryResult::Rejected(QueryRejection::UnavailableDuringSetup)
    ));
    assert!(matches!(
        a.search_context(PlayerId(0), "public-sampling-seed".into(), Budget::new(100)),
        QueryResult::Rejected(QueryRejection::UnavailableDuringSetup)
    ));
    assert!(matches!(
        settle_match(&mut a, 1),
        Advance::AwaitingDecision(_)
    ));
    let mut b = Game::with_trace(p.clone(), TraceMode::Off);
    assert!(matches!(
        settle_match(&mut b, 4096),
        Advance::AwaitingDecision(_)
    ));
    assert_eq!(a.state_digest().unwrap(), b.state_digest().unwrap());
    assert_eq!(request(&a).0, PlayerId(2));
    assert_restore(&a, &p);
    assert_replay(&a, &p);
    for seat in 0..4 {
        let view = observation(&a, PlayerId(seat));
        assert_eq!(
            view.observation_version,
            mtg_core::formats::OBSERVATION_VERSION
        );
        assert!(view.view.priority.is_none());
        assert_eq!(view.view.commanders.len(), 4);
        assert!(
            view.view
                .objects
                .iter()
                .all(|o| o.zone == Zone::Command { owner: o.owner }
                    || o.zone
                        == Zone::Hand {
                            owner: PlayerId(seat)
                        })
        );
        assert_eq!(
            view.view
                .objects
                .iter()
                .filter(|o| o.zone
                    == Zone::Hand {
                        owner: PlayerId(seat)
                    })
                .count(),
            7
        );
        assert!(
            view.view
                .players
                .iter()
                .all(|p| p.hand_count == 7 && p.library_count == 92)
        );
        let json = serde_json::to_string(&view).unwrap();
        for secret in ["seat_random", "match_state", "random", "seed", "libraries"] {
            assert!(!json.contains(&format!("\"{secret}\"")));
        }
    }
    let original = a.snapshot().unwrap();
    let mut fork = a.fork();
    {
        let selected_answer = fork.next_test_viewer_decision().select(Candidate::Flag {
            flag: Flag::Mulligan,
        });
        input_match(&mut fork, selected_answer)
    };
    assert_eq!(a.snapshot().unwrap(), original);
    let mut other = config();
    other.seed[0] ^= 1;
    let (_, different) = initial_match(other, 4096);
    assert_ne!(state(&a)["libraries"], state(&different)["libraries"]);
}

#[test]
fn multiplayer_free_paid_mulligans_and_explicit_bottom_order_survive_restore() {
    let (p, mut g) = initial_match(config(), 4096);
    for i in 0..4 {
        {
            let selected_answer = g.next_test_viewer_decision().select(Candidate::Flag {
                flag: if i == 0 { Flag::Mulligan } else { Flag::Keep },
            });
            input_match(&mut g, selected_answer)
        };
    }
    assert_eq!(request(&g).0, PlayerId(2));
    {
        let selected_answer = g.next_test_viewer_decision().select(Candidate::Flag {
            flag: Flag::Mulligan,
        });
        input_match(&mut g, selected_answer)
    };
    let (actor, req) = request(&g);
    let found @ Decision {
        reason: Reason::BottomOpening,
        ..
    } = &req
    else {
        panic!("paid bottom")
    };
    let count = &found.required_count();
    let candidates = found.objects_offered();
    assert_eq!(actor, PlayerId(2));
    assert_eq!(*count, 1);
    assert_eq!(candidates.len(), 7);
    reject_input(
        &g,
        PlayerId(3),
        req.id.clone(),
        g.next_test_viewer_decision()
            .order_objects(vec![candidates[0].clone()]),
    );
    reject_input(
        &g,
        actor,
        req.id.clone(),
        g.next_test_viewer_decision().order_objects(vec![]),
    );
    {
        let selected_answer = g
            .next_test_viewer_decision()
            .order_objects(vec![candidates[0].clone()]);
        input_match(&mut g, selected_answer)
    };
    assert_eq!(hand_count(&g, actor), 6);
    {
        let selected_answer = g.next_test_viewer_decision().select(Candidate::Flag {
            flag: Flag::Mulligan,
        });
        input_match(&mut g, selected_answer)
    };
    let (
        _,
        found @ Decision {
            reason: Reason::BottomOpening,
            ..
        },
    ) = request(&g)
    else {
        panic!("second paid bottom")
    };
    let count = found.required_count();
    let candidates = found.objects_offered();
    assert_eq!(count, 2);
    let mut a = g.fork();
    let mut b = g.fork();
    {
        let selected_answer = a
            .next_test_viewer_decision()
            .order_objects(candidates[..2].to_vec());
        input_match(&mut a, selected_answer)
    };
    {
        let selected_answer = b
            .next_test_viewer_decision()
            .order_objects(vec![candidates[1].clone(), candidates[0].clone()]);
        input_match(&mut b, selected_answer)
    };
    assert_eq!(hand_count(&a, actor), 5);
    assert_eq!(hand_count(&b, actor), 5);
    let sa = state(&a);
    let sb = state(&b);
    let la = sa["libraries"]["2"].as_array().unwrap();
    let lb = sb["libraries"]["2"].as_array().unwrap();
    assert_eq!(&la[..la.len() - 2], &lb[..lb.len() - 2]);
    assert_eq!(la[la.len() - 2], lb[lb.len() - 1]);
    assert_eq!(la[la.len() - 1], lb[lb.len() - 2]);
    for seat in [PlayerId(0), PlayerId(1), PlayerId(3)] {
        assert_eq!(
            crate::support::observe(&a, seat),
            crate::support::observe(&b, seat)
        );
    }
    assert_restore(&a, &p);
    assert_restore(&b, &p);
    {
        let selected_answer = a
            .next_test_viewer_decision()
            .select(Candidate::Flag { flag: Flag::Keep });
        input_match(&mut a, selected_answer)
    };
    {
        let selected_answer = b
            .next_test_viewer_decision()
            .select(Candidate::Flag { flag: Flag::Keep });
        input_match(&mut b, selected_answer)
    };
    assert_replay(&a, &p);
    assert_replay(&b, &p);
}

#[test]
fn setup_restore_rejects_rehashed_random_order_and_declaration_forgery() {
    let p = prepared_match(config());
    let mut g = Game::with_trace(p.clone(), TraceMode::Off);
    assert!(matches!(
        g.advance(Budget::new(1)),
        Advance::Suspended { .. }
    ));
    assert_restore(&g, &p);
    assert!(matches!(
        settle_match(&mut g, 4096),
        Advance::AwaitingDecision(_)
    ));
    let original: Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    for change in 0..6 {
        let mut forged = original.clone();
        match change {
            0 => forged["state"]["match_state"]["random"]["seed"][0] = json!(99),
            1 => forged["state"]["match_state"]["random"]["open"] = json!({"stream": 0, "word": 1}),
            2 => forged["state"]["match_state"]["random"]["seat_random"][0] = json!(1),
            3 => forged["state"]["match_state"]["setup"]["players"][2]["kept"] = json!(true),
            4 => forged["state"]["libraries"]["2"]
                .as_array_mut()
                .unwrap()
                .swap(0, 1),
            _ => forged["state"]["match_state"]["random"]["version"] = json!(1),
        }
        forged["state_sha256"] = json!(mtg_contracts::digest(&forged["state"]).unwrap());
        assert!(
            Game::restore(p.clone(), &serde_json::to_string(&forged).unwrap()).is_err(),
            "forgery{change}"
        );
    }
    assert_restore(&g, &p);
    assert_replay(&g, &p);
}
