//! Independent replay verification rejects forged terminal facts.
use super::*;

fn setup() -> (Catalog, MatchConfig, Prepared) {
    let cat = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let cfg = MatchConfig::for_profile("commander-foundations-v1", [31; 32], PlayerId(0)).unwrap();
    let prep = Prepared::admit_pod(cat.clone(), cfg.clone()).unwrap();
    (cat, cfg, prep)
}

#[test]
fn verified_replay_rejects_forged_terminal_facts() {
    let (cat, config, prep) = setup();
    let mut g = Game::with_trace(prep, TraceMode::Detailed);
    for p in [PlayerId(1), PlayerId(2), PlayerId(3)] {
        g.concede(p).unwrap();
    }
    assert!(matches!(
        g.advance(Budget::unlimited()),
        Advance::Finished {
            winner: PlayerId(0)
        }
    ));
    let mut e = Evidence {
        config,
        policy: Policy::Develop,
        mulligans: [0; 4].into(),
        journal: g.replay_journal(),
        trace_mode: TraceMode::Detailed,
        losses: losses(&g),
        checkpoints: vec![],
        outcome: "finished".into(),
        winner: Some(PlayerId(0)),
        decisions: g.journal().len(),
        advances: 0,
        rule_steps: g.rule_boundary(),
        query_calls: 0,
        work_limit: WORK_LIMIT,
        quantum: 1024,
        turns: g.turn().number,
        final_state_sha256: g.state_digest().unwrap(),
        surviving_seats: g.live_players(),
        survivor_counts: survivor_counts(&g).unwrap(),
        elapsed_millis: 0,
    };
    let v = verify_replay(&cat, &e).unwrap();
    let want: serde_json::Value = serde_json::from_str(
        r#"[{"seat":1,"reason":"conceded"},{"seat":2,"reason":"conceded"},{"seat":3,"reason":"conceded"}]"#,
    ).unwrap();
    assert!(v.losses == e.losses && v.report(&e.final_state_sha256)["losses"] == want);
    e.winner = Some(PlayerId(1));
    assert_eq!(
        verify_replay(&cat, &e).err().unwrap(),
        "match terminal result or reported winner mismatch"
    );
    (e.winner, e.final_state_sha256) = (Some(PlayerId(0)), "forged".into());
    assert_eq!(
        verify_replay(&cat, &e).err().unwrap(),
        "match replay digest mismatch"
    );
}

#[test]
#[ignore = "slow tier"]
fn foundations_stream_delivers_every_record_through_terminal_triggers() {
    use crate::events::{EventSink, PodOutcome};
    use mtg_core::{Answer, Event, TraceRecord};
    #[derive(Default)]
    struct Records(Vec<TraceRecord>);
    impl EventSink for Records {
        fn record(&mut self, r: &TraceRecord) -> Result<(), String> {
            assert_eq!(r.sequence, self.0.len() as u64);
            self.0.push(r.clone());
            Ok(())
        }
        fn decision(&mut self, _: &Observation, _: &Answer) -> Result<(), String> {
            Ok(())
        }
        fn finish(&mut self, o: &PodOutcome) -> Result<(), String> {
            assert!(o.terminal);
            Ok(())
        }
    }
    let (cat, cfg, prep) = setup();
    let mut sink = Records::default();
    let e = run(
        *crate::BUILD,
        &cat,
        cfg,
        Policy::Develop,
        [0; 4].into(),
        1024,
        Some(&mut sink),
        |_| Ok(()),
    )
    .unwrap();
    let det = Game::replay_with_trace(prep, &e.journal, TraceMode::Detailed).unwrap();
    assert!(
        e.final_state_sha256 == det.state_digest().unwrap()
            && e.losses == losses(&det)
            && e.survivor_counts == survivor_counts(&det).unwrap()
    );
    let v = verify_replay(&cat, &e).unwrap();
    let rep = v.report(&e.final_state_sha256);
    let rows = rep["losses"].as_array().unwrap();
    assert!(!e.losses.is_empty() && v.losses == e.losses && rows.len() == e.losses.len());
    let mut prev = 1;
    for (row, (seat, reason)) in rows.iter().zip(&e.losses) {
        assert!(
            row["seat"] == serde_json::json!(seat) && row["reason"] == serde_json::json!(reason)
        );
        let turn = row["turn"].as_u64().unwrap();
        assert!(prev <= turn && turn <= e.turns);
        prev = turn;
    }
    let dep: Vec<_> = e.losses.iter().map(|(s, _)| *s).collect();
    let surv: Vec<_> = (0..4).map(PlayerId).filter(|s| !dep.contains(s)).collect();
    assert!(prev == e.turns && surv == e.surviving_seats);
    assert!(
        det.trace()
            .diagnostics()
            .any(|ev| matches!(ev, Event::TriggerCollected { .. }))
            && sink.0.iter().eq(det.trace().records.iter())
    );
}
