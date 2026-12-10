//! Fork isolation, replay and stream ordering.
use super::*;

fn full_equal(a: &Game, b: &Game) {
    assert_eq!(
        (&a.state, &a.trace, a.config()),
        (&b.state, &b.trace, b.config())
    );
    assert_eq!(a.prepared.match_config(), b.prepared.match_config());
    assert_eq!(a.prepared.catalog_digest(), b.prepared.catalog_digest());
    assert_eq!(a.prepared.profile_digest(), b.prepared.profile_digest());
    let wire = canonical(&a.state).unwrap();
    assert_eq!(wire, canonical(&b.state).unwrap());
    let sha = sha256(wire.as_bytes());
    assert_eq!(
        (a.state_digest().unwrap(), b.state_digest().unwrap()),
        (sha.clone(), sha)
    );
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
}
fn checked_pass(g: &Game) -> ValidatedResponse {
    let tok = observe_q(g, PlayerId(0), 1, 1).decision.unwrap().id;
    let res = g.check_player_response(PlayerId(0), tok, pass_pick(), Budget::new(1));
    let QueryValue::Validated(r) = finish_query(g, res, 1) else {
        panic!("pass")
    };
    r
}

#[test]
fn prepared_forks_match_then_keep_receipts_and_work_scoped() {
    let parent = Game::with_trace(land_return(), TraceMode::Detailed);
    let mut shared = parent.fork();
    full_equal(&shared, &parent);
    let before = canonical(&shared.state).unwrap();
    assert!(shared.submit(checked_pass(&parent)).is_err());
    assert_eq!(before, canonical(&shared.state).unwrap());
    let QueryResult::Incomplete { work, .. } = parent.observe(PlayerId(0), Budget::new(0)) else {
        panic!("b0")
    };
    let rej = shared.resume_work(work, Budget::unlimited());
    assert!(matches!(
        rej,
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    shared.submit(checked_pass(&shared)).unwrap();
    assert!(shared.state != parent.state && parent.state.rules.pending.is_none());
}

#[test]
fn prepared_arc_private_cow_tamper_does_not_mutate_admitted_parent() {
    let parent = Game::with_trace(foundations_pod([21; 32], PlayerId(0)), TraceMode::Off);
    let mut br = parent.fork();
    let orig = canonical(parent.config()).unwrap();
    Arc::make_mut(&mut br.prepared).config.cards[0].owner = PlayerId(3);
    assert!(!Arc::ptr_eq(&parent.prepared, &br.prepared));
    assert_eq!(canonical(parent.config()).unwrap(), orig);
    assert!(parent.validate_state().is_ok() && br.validate_state().is_err());
    let p = parent.prepared.as_ref().clone();
    full_equal(
        &parent,
        &Game::restore(p, &parent.snapshot().unwrap()).unwrap(),
    );
}

#[test]
fn stream_delivers_committed_non_step_batches_in_order() {
    let p = land_return();
    let (mut s, mut d) = (
        Game::with_trace(p.clone(), TraceMode::Stream),
        Game::with_trace(p, TraceMode::Detailed),
    );
    for g in [&mut s, &mut d] {
        for c in [0, 2] {
            let proposed = ProposedEvent::Tap { object: g.obj(c) };
            g.commit_batch(BatchCause::Fixture, EventGroup::Occurrence { proposed })
                .unwrap();
        }
    }
    let nb = d
        .trace()
        .records
        .iter()
        .filter(|r| matches!(r.record, EvidenceRecord::Batch { .. }))
        .count();
    assert_eq!(nb, 2);
    let mut recs = vec![];
    s.drain_trace(&mut |r| recs.push(r.clone()));
    assert!(recs.iter().eq(d.trace().records.iter()));
}
