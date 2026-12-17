//! Exact serialization-domain and real-game correctness for StoredHistory.
use super::*;
use serde_json::json;

fn pub_fix() -> PermittedView {
    Game::new(land_return()).state.knowledge.visibility[0]
        .last_view
        .as_ref()
        .unwrap()
        .to_public()
}
fn with<T: Clone>(x: &T, f: impl FnOnce(&mut T)) -> T {
    let mut c = x.clone();
    f(&mut c);
    c
}
fn assert_views(h: &StoredHistory, pub_v: &[PermittedView]) {
    assert_eq!(h.len(), pub_v.len());
    assert_eq!(
        serde_json::to_string(h).unwrap(),
        serde_json::to_string(pub_v).unwrap()
    );
    assert_eq!(canonical(h).unwrap(), canonical(&pub_v).unwrap());
    for (v, e) in h.iter().zip(pub_v) {
        let mut b = vec![];
        v.write_canonical(&mut b).unwrap();
        assert_eq!((&v.to_public(), b), (e, canonical(e).unwrap().into_bytes()));
    }
}
fn push_all(views: &[PermittedView]) -> StoredHistory {
    let mut h = StoredHistory::default();
    views.iter().for_each(|v| h.push_public(v.clone()));
    h
}

#[test]
fn stored_history_preserves_ordered_values_and_persistent_stack() {
    let first = pub_fix();
    let unch = with(&first, |v| v.turn.number += 1);
    let ch = with(&unch, |v| v.objects[0].tapped = !v.objects[0].tapped);
    let rem = with(&ch, |v| v.objects.clear());
    let ret = with(&ch, |v| v.turn.number += 2);
    let reord = with(&ret, |v| v.objects.reverse());
    let dup = with(&reord, |v| v.objects.push(v.objects[0].clone()));
    let uneq = with(&dup, |v| {
        v.objects.last_mut().unwrap().marked_damage = 777.into()
    });
    let other = with(&first, |v| v.viewer = PlayerId(3));
    let public = vec![first, unch, ch, rem, ret, reord, dup, uneq, other];
    assert_views(&push_all(&public), &public);

    let row_s = r#"{"handle":"s","spell":"a","ability":null,"controller":0,"cast_complete":true,"targets":[{"announced":"old","current":null,"legal":false}],"entity_targets":[{"entity":"player","player":2}],"stack_targets":[{"announced":"s2","current":null,"legal":false}],"player_targets":[3]}"#;
    let base = with(&pub_fix(), |v| v.stack = vec![j(row_s); 3]);
    let ch = with(&base, |v| v.stack[2].controller = PlayerId(2));
    let reord = with(&ch, |v| v.stack.reverse());
    let pop = with(&ch, |v| {
        v.stack.pop();
    });
    let other = with(&base, |v| v.viewer = PlayerId(3));
    let spub = vec![base.clone(), base, ch, pop, reord, other];
    let sh = push_all(&spub);
    assert_views(&sh, &spub);
    let rest: StoredHistory = j(&serde_json::to_string(&sh).unwrap());
    assert_views(&rest, &spub);
    assert_eq!(rest.retention_charge(), sh.retention_charge());
    let (mut sib, mut ed) = (sh.clone(), spub.clone());
    sib[1].update_public(|v| v.stack[0].player_targets = vec![PlayerId(1)]);
    ed[1].stack[0].player_targets = vec![PlayerId(1)];
    assert_views(&sib, &ed);
    assert_views(&sh, &spub);
}

fn assert_search_ok(g: &Game, seed: &str, step: u64) -> SearchContext {
    let res = g.search_context(PlayerId(0), seed.into(), Budget::new(step));
    let QueryValue::SearchContext(ctx) = complete(g, res) else {
        panic!("ctx")
    };
    let k = &g.state.knowledge.visibility[0];
    let lv = k.last_view.as_ref().map(StoredPermittedView::to_public);
    assert_eq!(
        (
            ctx.permitted_history.len() as u64,
            ctx.permitted_history.iter().last()
        ),
        (k.history_len, lv)
    );
    ctx
}

#[test]
fn real_state_wire_hash_and_owned_search_export_stay_complete_after_sharing() {
    let prep = foundations_pod([13; 32], PlayerId(0));
    let mut g = Game::new(prep.clone());
    crate::search_work::advance_opening_to_main(&mut g, 2, false);
    assert!(matches!(g.state.rules.frame, Frame::Priority) && g.state.rules.pending.is_none());
    let exp = canonical(&g.state).unwrap();
    let mut act = vec![];
    state_digest::write_state(&g.state, &mut act).unwrap();
    assert_eq!(
        (act.as_slice(), g.state_digest().unwrap()),
        (exp.as_bytes(), sha256(exp.as_bytes()))
    );
    let rest = Game::restore(prep.clone(), &g.snapshot().unwrap()).unwrap();
    let rep = Game::replay(prep, &g.replay_journal()).unwrap();
    assert_eq!(
        (
            canonical(&rest.state).unwrap(),
            canonical(&rep.state).unwrap()
        ),
        (exp.clone(), exp)
    );

    let ctx = assert_search_ok(&g, "full-owned-history", 1);
    assert_eq!(
        view_chain(ctx.permitted_history.iter()),
        g.state.knowledge.visibility[0].history_digest
    );
    assert_eq!(assert_search_ok(&rest, "full-owned-history", u64::MAX), ctx);

    let mut conc = g.fork();
    conc.concede(PlayerId(3)).unwrap();
    assert_eq!(conc.req().reason, Reason::Priority);
    let cctx = assert_search_ok(&conc, "mid-concede", u64::MAX);
    let cp = conc.prepared.as_ref().clone();
    let rcon = Game::restore(cp, &conc.snapshot().unwrap()).unwrap();
    assert_eq!(assert_search_ok(&rcon, "mid-concede", u64::MAX), cctx);
}

#[test]
fn stored_collections_and_player_rows_share_and_charge_only_new_rows() {
    let mut first = pub_fix();
    let row = first.objects[0].clone();
    first.objects = (0..33)
        .map(|i| with(&row, |r| r.handle.0 = format!("cap-{i}")))
        .collect();
    let cmd = json!({"designation": "collection-domain-commander", "oracle_id": row.oracle_id, "next_tax": "2", "history": {"owner": 0, "color_identity": ["W"], "command_casts": {"0": "1"}, "combat_damage": {"3": "2"}}});
    first.commanders = vec![jval(cmd)];
    let public: Vec<_> = (0..65)
        .map(|i| with(&first, |n| n.turn.number += i))
        .collect();
    let hist = push_all(&public);
    let shared = |h: &StoredHistory| {
        for i in 1..h.len() {
            assert!(Arc::ptr_eq(&h[0].data.objects, &h[i].data.objects));
            assert!(Arc::ptr_eq(&h[0].data.players, &h[i].data.players));
            assert!(Arc::ptr_eq(&h[0].data.commanders, &h[i].data.commanders));
        }
    };
    assert_views(&hist, &public);
    shared(&hist);
    let rest: StoredHistory = j(&serde_json::to_string(&public).unwrap());
    assert_views(&rest, &public);
    assert!(!Arc::ptr_eq(&hist[0].data.objects, &rest[0].data.objects));
    shared(&rest);
    let val = serde_json::to_value(&first).unwrap();
    for f in ["objects", "players", "commanders"] {
        let (mut b1, mut b2) = (val.clone(), val.clone());
        b1[f] = json!({"shared_allocation": 123});
        b2[f][0]["unknown_collection_field"] = true.into();
        assert!(serde_json::from_value::<StoredPermittedView>(b1).is_err());
        assert!(serde_json::from_value::<StoredPermittedView>(b2).is_err());
    }

    let ex = (0..1000)
        .map(|i| ObjectHandle(format!("exile-{i}")))
        .collect();
    let first_p = with(&first, |f| f.players[1].exile = ex);
    let (mut ppub, mut ph) = (vec![first_p.clone()], push_all(&[first_p]));
    let before = ph.retention_charge();
    for turn in 10..30 {
        let next = with(ppub.last().unwrap(), |n| {
            n.turn.number = turn;
            n.players[0].life.add(&1.into());
        });
        ph.push_public(next.clone());
        ppub.push(next);
    }
    assert_views(&ph, &ppub);
    for i in 1..ph.len() {
        assert!(Arc::ptr_eq(&ph[0].players[1].0, &ph[i].players[1].0));
        assert!(!Arc::ptr_eq(&ph[i - 1].players[0].0, &ph[i].players[0].0));
    }
    assert!(ph.retention_charge() - before < 20 * 1500);
    let prest: StoredHistory = j(&canonical(&ph).unwrap());
    assert_eq!(prest.retention_charge(), ph.retention_charge());
    assert_views(&prest, &ppub);
    ph.push_public(with(ppub.last().unwrap(), |v| v.viewer = PlayerId(3)));
    for o in &*ph[20].players {
        assert!(ph[21].players.iter().all(|n| !Arc::ptr_eq(&o.0, &n.0)));
    }
}
