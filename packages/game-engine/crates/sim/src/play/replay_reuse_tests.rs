//! Independent replay verification rejects forged terminal facts.
use super::*;

fn retained(game: &Game, config: MatchConfig) -> Evidence {
    Evidence {
        config,
        policy: Policy::Develop,
        mulligans: [0; 4],
        journal: game.replay_journal(),
        trace_mode: TraceMode::Detailed,
        losses: losses(game),
        checkpoints: vec![],
        outcome: "finished".into(),
        winner: Some(PlayerId(0)),
        decisions: game.journal().len(),
        advances: 0,
        rule_steps: game.rule_boundary(),
        query_calls: 0,
        work_limit: WORK_LIMIT,
        quantum: 1024,
        turns: game.turn().number,
        final_state_sha256: game.state_digest().unwrap(),
        surviving_seats: game.live_players(),
        survivor_counts: survivor_counts(game).unwrap(),
        elapsed_millis: 0,
    }
}
fn setup() -> (Catalog, MatchConfig, Prepared) {
    let catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let config =
        MatchConfig::for_profile("commander-foundations-v1", [31; 32], PlayerId(0)).unwrap();
    let prepared = Prepared::admit_pod(catalog.clone(), config.clone()).unwrap();
    (catalog, config, prepared)
}

#[test]
fn verified_replay_rejects_forged_terminal_facts() {
    let (catalog, config, prepared) = setup();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    for player in [PlayerId(1), PlayerId(2), PlayerId(3)] {
        game.concede(player).unwrap();
    }
    assert!(matches!(
        game.advance(Budget::unlimited()),
        Advance::Finished {
            winner: PlayerId(0)
        }
    ));
    let mut e = retained(&game, config);
    let verified = verify_replay(&catalog, &e).unwrap();
    assert_eq!(verified.losses, e.losses);
    // Concessions are the report's one loss reason outside `PlayerLossReason`.
    assert_eq!(
        verified.report(&e.final_state_sha256)["losses"],
        serde_json::json!([
            {"seat": 1, "reason": "conceded"},
            {"seat": 2, "reason": "conceded"},
            {"seat": 3, "reason": "conceded"},
        ])
    );
    e.winner = Some(PlayerId(1));
    assert_eq!(
        verify_replay(&catalog, &e).err().unwrap(),
        "match terminal result or reported winner mismatch"
    );
    e.winner = Some(PlayerId(0));
    e.final_state_sha256 = "forged".into();
    assert_eq!(
        verify_replay(&catalog, &e).err().unwrap(),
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
        fn record(&mut self, record: &TraceRecord) -> Result<(), String> {
            assert_eq!(record.sequence, self.0.len() as u64);
            self.0.push(record.clone());
            Ok(())
        }
        fn decision(&mut self, _: &Observation, _: &Answer) -> Result<(), String> {
            Ok(())
        }
        fn finish(&mut self, outcome: &PodOutcome) -> Result<(), String> {
            assert!(outcome.terminal);
            Ok(())
        }
    }

    let (catalog, config, prepared) = setup();
    let mut sink = Records::default();
    let evidence = run(
        *crate::BUILD,
        &catalog,
        config,
        Policy::Develop,
        [0; 4],
        1024,
        Some(&mut sink),
        |_| Ok(()),
    )
    .unwrap();
    let detailed =
        Game::replay_with_trace(prepared, &evidence.journal, TraceMode::Detailed).unwrap();
    assert_eq!(
        evidence.final_state_sha256,
        detailed.state_digest().unwrap()
    );
    assert!(!evidence.losses.is_empty());
    assert_eq!(evidence.losses, losses(&detailed));
    assert_eq!(
        evidence.survivor_counts,
        survivor_counts(&detailed).unwrap()
    );
    let verified = verify_replay(&catalog, &evidence).unwrap();
    assert_eq!(verified.losses, evidence.losses);
    // The report names each departed seat's verified reason and turn, in
    // commit order. The last loss ends the game, so it falls on the final turn.
    let report = verified.report(&evidence.final_state_sha256);
    let rows = report["losses"].as_array().unwrap();
    assert_eq!(rows.len(), evidence.losses.len());
    let mut previous = 1;
    for (row, (seat, reason)) in rows.iter().zip(&evidence.losses) {
        assert_eq!(row["seat"], serde_json::json!(seat));
        assert_eq!(row["reason"], serde_json::json!(reason));
        let turn = row["turn"].as_u64().unwrap();
        assert!(previous <= turn && turn <= evidence.turns);
        previous = turn;
    }
    assert_eq!(previous, evidence.turns);
    let departed: Vec<_> = evidence.losses.iter().map(|(seat, _)| *seat).collect();
    assert_eq!(
        (0..4)
            .map(PlayerId)
            .filter(|seat| !departed.contains(seat))
            .collect::<Vec<_>>(),
        evidence.surviving_seats
    );
    assert!(
        detailed
            .trace()
            .diagnostics()
            .any(|e| matches!(e, Event::TriggerCollected { .. }))
    );
    assert!(sink.0.iter().eq(detailed.trace().records.iter()));
}
