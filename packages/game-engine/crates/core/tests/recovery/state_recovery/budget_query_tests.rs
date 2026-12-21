use super::*;

fn h_of(o: &Observation, oid: &str) -> ObjectHandle {
    o.view
        .objects
        .iter()
        .find(|x| x.oracle_id == oid)
        .unwrap()
        .handle
        .clone()
}
fn rej_inv(r: QueryResult) {
    assert!(matches!(
        r,
        QueryResult::Rejected(QueryRejection::InvalidResponse)
    ));
}

#[test]
fn player_views_handles_tokens_receipts_and_empty_domains_are_checked() {
    let mut g = Game::new(land_return());
    let (own, other) = (observe(&g, PlayerId(0)), observe(&g, PlayerId(1)));
    let counts = (
        own.view.objects.len(),
        other.view.objects.len(),
        other.view.players[0].hand_count,
    );
    assert_eq!(counts, (3, 2, 1));
    assert!(!other.view.objects.iter().any(|o| o.oracle_id == SPELL));
    let raw = canonical(&other).unwrap();
    for k in [
        "incarnation",
        "source_json",
        "state_sha256",
        "physical",
        "frame",
        "journal",
    ] {
        assert!(!raw.contains(k));
    }
    let mut lib_g = g.fork();
    lib_g.state.rules.objects.get_mut(&CardId(1)).unwrap().zone =
        Zone::Library { owner: PlayerId(0) };
    lib_g.refresh_visibility().unwrap();
    let o = observe(&lib_g, PlayerId(0));
    assert!(
        o.view.players[0].library_count == 1
            && !o.view.objects.iter().any(|o| o.oracle_id == SPELL)
    );

    let tok = own.decision.as_ref().unwrap().id.clone();
    let (ol, fl) = (h_of(&own, ISLAND), h_of(&other, ISLAND));
    let chk = |g: &Game, t, a, b| g.check_player_response(PlayerId(0), t, a, Budget::new(b));
    let (ma_f, ma_o) = (
        g.next_test_viewer_decision().activate_mana(fl),
        g.next_test_viewer_decision().activate_mana(ol),
    );
    rej_inv(chk(&g, tok.clone(), ma_f, u64::MAX));
    let QueryValue::Validated(rec) = complete(&g, chk(&g, tok.clone(), ma_o, 1)) else {
        panic!("rec")
    };
    let stale = g.check_response(PlayerId(0), 0, pass_pick()).unwrap();
    g.submit(rec).unwrap();
    assert!(g.submit(stale).is_err());
    let _ = g.advance(Budget::unlimited());
    rej_inv(chk(&g, tok, pass_pick(), u64::MAX));
    g.respond(PlayerId(0), 1, g.next_test_decision().cast(CardId(1)))
        .unwrap();
    let _ = g.advance(Budget::unlimited());
    let sc = g.search_context(PlayerId(0), "seed".into(), Budget::unlimited());
    assert!(matches!(
        sc,
        QueryResult::Rejected(QueryRejection::UnsupportedBoundary)
    ));
    let stale_h = h_of(&observe(&g, PlayerId(0)), BEARS);
    let old = g.obj(2);
    g.move_object(old, Zone::Hand { owner: PlayerId(1) })
        .unwrap();
    g.refresh_visibility().unwrap();
    let QueryResult::Incomplete { work, .. } = g.player_decision_for(PlayerId(0), Budget::new(0))
    else {
        panic!("inc")
    };
    let v = complete(&g, g.resume_work(work, Budget::new(1)));
    let QueryValue::Decision(Some(found)) = v else {
        panic!("tgt")
    };
    assert!(matches!(found.reason, Reason::Targets { .. }) && found.objects_offered().is_empty());
    let bad_t = g.next_test_viewer_decision().targets(vec![stale_h]);
    rej_inv(chk(&g, found.id, bad_t, u64::MAX));
    assert!(
        observe(&g, PlayerId(0))
            .view
            .objects
            .iter()
            .all(|o| o.oracle_id != BEARS)
    );
}
