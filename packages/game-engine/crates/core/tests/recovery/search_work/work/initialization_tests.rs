use super::*;

#[test]
fn initialization_and_first_body_prefix_recover_for_every_query_kind() {
    let g = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    let token = g.next_test_viewer_decision().id.clone();
    let v = PlayerId(0);
    let queries = [
        Query::Observe { viewer: v },
        Query::Decision { viewer: v },
        Query::Check {
            viewer: v,
            token,
            answer: pass_pick(),
        },
        Query::Search {
            viewer: v,
            sampling_seed: "initialize-recovery".into(),
        },
    ];
    let rest = Game::restore((*g.prepared).clone(), &g.snapshot().unwrap()).unwrap();
    for q in queries {
        let mut work = g.start_work(q).unwrap();
        for init in [false, true] {
            assert_eq!(matches!(work.data.task, Task::Initialize), !init);
            let saved = g.save_work(&work).unwrap();
            let env: serde_json::Value = serde_json::from_str(&saved).unwrap();
            assert_eq!(
                env["work_version"],
                mtg_core::testkit::formats::WORK_VERSION
            );
            let cold = rest.restore_work(&saved).unwrap();
            assert_eq!(cold.data, work.data);
            assert!(cold.belongs_to_viewer(v) && !cold.belongs_to_viewer(PlayerId(1)));
            let mut old = env.clone();
            old["work_version"] = 23.into();
            assert!(rest.restore_work(&old.to_string()).is_err());
            let mut ch = env;
            ch["data"]["units_done"] = (u64::from(init) + 1).into();
            assert!(rest.restore_work(&ch.to_string()).is_err());
            if !init {
                let r = g.resume_work(work, Budget::new(1));
                let QueryResult::Incomplete {
                    work: n,
                    required_minimum: 1,
                } = r
                else {
                    panic!()
                };
                work = n;
            }
        }
        assert!(matches!(
            g.resume_work(work, Budget::unlimited()),
            QueryResult::Complete(_)
        ));
    }
}
