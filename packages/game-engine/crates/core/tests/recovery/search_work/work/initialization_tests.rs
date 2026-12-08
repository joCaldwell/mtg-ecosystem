use super::*;

fn fixture() -> Game {
    Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()))
}
fn incomplete(result: QueryResult) -> Work {
    match result {
        QueryResult::Incomplete {
            work,
            required_minimum: 1,
        } => work,
        _ => panic!("expected suspended query work"),
    }
}

#[test]
fn initialization_and_first_body_prefix_recover_for_every_query_kind() {
    let game = fixture();
    let token = game.next_test_viewer_decision().id.clone();
    let queries = [
        Query::Observe {
            viewer: PlayerId(0),
        },
        Query::Decision {
            viewer: PlayerId(0),
        },
        Query::Check {
            viewer: PlayerId(0),
            token,
            answer: Answer::Pick {
                picks: vec![vec![0]],
            },
        },
        Query::Search {
            viewer: PlayerId(0),
            sampling_seed: "initialize-recovery".into(),
        },
    ];
    let restored = Game::restore((*game.prepared).clone(), &game.snapshot().unwrap()).unwrap();
    for query in queries {
        let mut work = game.start_work(query).unwrap();
        for initialized in [false, true] {
            assert_eq!(matches!(work.data.task, Task::Initialize), !initialized);
            let saved = game.save_work(&work).unwrap();
            let envelope: serde_json::Value = serde_json::from_str(&saved).unwrap();
            assert_eq!(
                envelope["work_version"],
                mtg_core::testkit::formats::WORK_VERSION
            );
            let cold = restored.restore_work(&saved).unwrap();
            assert_eq!(cold.data, work.data);
            assert!(cold.belongs_to_viewer(PlayerId(0)));
            assert!(!cold.belongs_to_viewer(PlayerId(1)));
            let mut old = envelope.clone();
            old["work_version"] = 23.into();
            assert!(restored.restore_work(&old.to_string()).is_err());
            let mut changed = envelope;
            changed["data"]["units_done"] = (u64::from(initialized) + 1).into();
            assert!(restored.restore_work(&changed.to_string()).is_err());
            if !initialized {
                work = incomplete(game.resume_work(work, Budget::new(1)));
            }
        }
        let expected = game.resume_work(work, Budget::unlimited());
        assert!(matches!(expected, QueryResult::Complete(_)));
    }
}
