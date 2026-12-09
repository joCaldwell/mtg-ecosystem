//! Saved and resumed query Work caches rehydrate only on the same validated State.
use super::*;

#[test]
fn optimized_work_caches_rehydrate_and_never_cross_executor_or_state_boundaries() {
    let mut g = opening_root(0, false);
    let v = PlayerId(0);
    let QueryResult::Incomplete { work, .. } = g.observe(v, Budget::new(64)) else {
        panic!()
    };
    assert!(work.cache.effects.is_some() && work.cache.last_object.is_some());
    let saved = g.save_work(&work).unwrap();
    let fork = g.fork();
    let r = fork.resume_work(work, Budget::unlimited());
    assert!(matches!(
        r,
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    let rec = fork.restore_work(&saved).unwrap();
    assert!(rec.cache.effects.is_some() && rec.cache.last_object.is_some());
    let res = fork.resume_work(rec, Budget::unlimited());
    let QueryResult::Complete(QueryValue::Observation(view)) = res else {
        panic!("rec")
    };
    let exp_r = g.observe(v, Budget::unlimited());
    let QueryResult::Complete(QueryValue::Observation(exp)) = exp_r else {
        panic!("exp")
    };
    assert_eq!(view, exp);
    let mut bad: serde_json::Value = serde_json::from_str(&saved).unwrap();
    bad["data"]["task"]["builder"]["cursor"] = 1.into();
    assert!(g.restore_work(&bad.to_string()).is_err());
    let QueryResult::Incomplete { work, .. } = g.observe(v, Budget::new(64)) else {
        panic!()
    };
    g.concede(PlayerId(3)).unwrap();
    let r2 = g.resume_work(work, Budget::unlimited());
    assert!(matches!(
        r2,
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    assert!(g.restore_work(&saved).is_err());
}
