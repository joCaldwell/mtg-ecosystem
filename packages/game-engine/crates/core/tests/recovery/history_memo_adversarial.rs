//! Independent public-API oracle for immutable history-byte memoization.
use crate::support::{
    Fixture, complete, fixture_catalog, pass_default, request, settle_budget, submit,
};
use mtg_contracts::{canonical, sha256};
use mtg_core::*;
use serde_json::Value;

fn oracle(g: &Game) -> Value {
    let raw = g.snapshot().unwrap();
    let env: Value = serde_json::from_str(&raw).unwrap();
    let exp = sha256(canonical(&env["state"]).unwrap().as_bytes());
    assert_eq!(env["state_sha256"], exp);
    for _ in 0..3 {
        assert_eq!(g.state_digest().unwrap(), exp);
    }
    assert_eq!(g.snapshot().unwrap(), raw);
    env
}

#[test]
fn warmed_multi_chunk_history_preserves_whole_state_bytes_queries_and_replay() {
    let name = "commander-foundations-v1";
    let mut cfg = MatchConfig::for_profile(name, [201; 32], PlayerId(0)).unwrap();
    let d0 = match_profile(name).unwrap().decks[0].clone();
    cfg.decks = std::array::from_fn(|_| d0.clone());
    let prep = Prepared::admit_pod(fixture_catalog(Fixture::Match).clone(), cfg).unwrap();
    let mut g = Game::with_trace(prep.clone(), TraceMode::Off);
    assert!(matches!(
        settle_budget(&mut g, 64),
        Advance::AwaitingDecision(_)
    ));
    for _ in 0..68 {
        let (_, req) = request(&g);
        submit(&mut g, pass_default(&req));
        assert!(matches!(
            settle_budget(&mut g, 64),
            Advance::AwaitingDecision(_)
        ));
    }
    let env = oracle(&g);
    for k in env["state"]["visibility"].as_array().unwrap() {
        assert!(k["history_len"].as_u64().unwrap() > 64 && k["last_view"].is_object());
        assert_eq!(k["history_digest"].as_str().unwrap().len(), 64);
        assert!(!k.as_object().unwrap().contains_key("history"));
    }
    let before = g.snapshot().unwrap();
    for p in g.live_players() {
        let obs = complete(&g, g.observe(p, Budget::new(0)));
        assert!(matches!(obs, QueryValue::Observation(_)));
        complete(&g, g.player_decision_for(p, Budget::new(0)));
    }
    assert_eq!(g.snapshot().unwrap(), before);
    let rest = Game::restore(prep.clone(), &before).unwrap();
    let rep = Game::replay_with_trace(prep, &g.replay_journal(), TraceMode::Off).unwrap();
    assert_eq!(
        (&oracle(&rest)["state"], &oracle(&rep)["state"]),
        (&env["state"], &env["state"])
    );
}
