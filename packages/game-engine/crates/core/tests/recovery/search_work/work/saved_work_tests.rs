//! Saved and resumed query Work: caches rehydrate only on the same validated
//! State, never cross executors or later states, and forged history, cursors,
//! budgets or build identities are rejected before any unit is accepted.
use super::*;

fn match_root() -> Game {
    let c = FixtureCatalog::Match.get().clone();
    let mut game = Game::with_trace(
        Prepared::admit_pod(
            c,
            MatchConfig::for_profile("commander-foundations-v1", [0; 32], PlayerId(0)).unwrap(),
        )
        .unwrap(),
        TraceMode::Off,
    );
    for _ in 0..100 {
        let Advance::AwaitingDecision(request) = game.advance(Budget::unlimited()) else {
            panic!("opening")
        };
        if matches!(
            request,
            Decision {
                player: PlayerId(0),
                reason: Reason::Priority,
                ..
            }
        ) && game.turn().step == TurnStep::PrecombatMain
        {
            return game;
        }
        let response = match request {
            Decision {
                reason: Reason::OpeningHandAction,
                ..
            } => Answer::Pick {
                picks: vec![vec![]],
            },
            Decision {
                reason: Reason::OpeningHand { .. },
                ..
            } => request.select(Candidate::Flag { flag: Flag::Keep }),
            Decision {
                reason: Reason::Priority,
                ..
            } => Answer::Pick {
                picks: vec![vec![0]],
            },
            _ => panic!("unexpected opening choice"),
        };
        game.respond(request.player, request.id, response).unwrap();
    }
    panic!("opening did not finish")
}
#[test]
fn optimized_work_caches_rehydrate_and_never_cross_executor_or_state_boundaries() {
    let mut game = match_root();
    let viewer = PlayerId(0);
    let QueryResult::Incomplete { work, .. } = game.observe(viewer, Budget::new(64)) else {
        panic!("mid observation")
    };
    assert!(work.cache.effects.is_some());
    assert!(work.cache.last_object.is_some());
    let saved = game.save_work(&work).unwrap();
    let fork = game.fork();
    assert!(matches!(
        fork.resume_work(work, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    let recovered = fork.restore_work(&saved).unwrap();
    assert!(recovered.cache.effects.is_some());
    assert!(recovered.cache.last_object.is_some());
    let QueryResult::Complete(QueryValue::Observation(view)) =
        fork.resume_work(recovered, Budget::unlimited())
    else {
        panic!("recovered observation")
    };
    let QueryResult::Complete(QueryValue::Observation(expected)) =
        game.observe(viewer, Budget::unlimited())
    else {
        panic!("expected observation")
    };
    assert_eq!(view, expected);
    let mut tampered: serde_json::Value = serde_json::from_str(&saved).unwrap();
    tampered["data"]["task"]["builder"]["cursor"] = 1.into();
    assert!(game.restore_work(&tampered.to_string()).is_err());
    let QueryResult::Incomplete { work, .. } = game.observe(viewer, Budget::new(64)) else {
        panic!("new work")
    };
    game.concede(PlayerId(3)).unwrap();
    assert!(matches!(
        game.resume_work(work, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    assert!(game.restore_work(&saved).is_err());
}
