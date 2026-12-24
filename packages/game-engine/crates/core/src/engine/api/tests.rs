//! Narrow in-crate anchors over the executor: receipts, staging, forgery, and projections.
use mtg_core::testkit::*;

fn prepared() -> Prepared {
    let raw = include_str!("../../../../../tests/fixtures/expected-ir.json");
    Prepared::admit(Catalog::read(raw).unwrap(), ScenarioConfig::land_return()).unwrap()
}
fn oid(card: u32) -> ObjectId {
    ObjectId {
        face: Default::default(),
        card: CardId(card),
        incarnation: 0,
    }
}
fn step(g: &mut Game, f: impl FnOnce(&Decision<Rules>) -> Answer) {
    let Advance::AwaitingDecision(r) = g.advance(Budget::unlimited()) else {
        panic!()
    };
    let ans = f(&r);
    let fin = matches!(
        ans,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    );
    g.respond(r.player, r.id, ans).unwrap();
    if fin {
        g.complete_test_mana();
    }
}
fn complete(g: &mut Game) {
    step(g, |d| d.targets(vec![oid(2)]));
    step(g, |_| Answer::Pay {
        pay: PayAnswer::Finish {
            undo_on_failure: false,
        },
    });
    for _ in 0..4 {
        step(g, |d| d.pass());
    }
    assert!(matches!(
        g.advance(Budget::unlimited()),
        Advance::AwaitingDecision(_)
    ));
}

#[test]
fn snapshot_fork_replay_receipts_and_fail_closed_validation() {
    let p = prepared();
    let mut g = Game::new(p.clone());
    let before = g.state_digest().unwrap();
    for v in 0..4 {
        let _ = g.decision_for(PlayerId(v)).unwrap();
    }
    let _ = g.characteristics(g.object_id(CardId(2)).unwrap()).unwrap();
    let _ = g.mana_abilities(g.object_id(CardId(0)).unwrap()).unwrap();
    for (pl, id, pk) in [(1, 0, 0), (0, 99, 0), (0, 0, u32::MAX)] {
        assert!(
            g.respond(
                PlayerId(pl),
                id,
                Answer::Pick {
                    picks: vec![vec![pk]]
                }
            )
            .is_err()
        );
    }
    assert_eq!(g.state_digest().unwrap(), before);

    step(&mut g, |d| d.activate_mana(oid(0)));
    step(&mut g, |d| d.cast(CardId(1)));
    let _ = g.advance(Budget::unlimited());
    let (bad_before, rev) = (g.state_digest().unwrap(), g.state.rules.revision);
    assert!(
        g.respond(
            PlayerId(0),
            rev,
            Answer::Pick {
                picks: vec![vec![u32::MAX]]
            }
        )
        .is_err()
    );
    assert_eq!(g.state_digest().unwrap(), bad_before);
    let mut restored = Game::restore(p.clone(), &g.snapshot().unwrap()).unwrap();
    let mut fork = g.fork();
    let req = g.decision_for(PlayerId(0)).unwrap().unwrap();
    let rc = g
        .check_response(PlayerId(0), req.id, req.targets(vec![oid(2)]))
        .unwrap();
    assert!(fork.submit(rc).is_err());
    for x in [&mut g, &mut restored, &mut fork] {
        complete(x);
    }
    assert!(g.state == restored.state && g.state == fork.state);
    assert_eq!(
        g.state,
        Game::replay(p.clone(), &g.replay_journal()).unwrap().state
    );

    let mut pend = Game::new(p.clone());
    let Advance::AwaitingDecision(r) = pend.advance(Budget::unlimited()) else {
        panic!()
    };
    pend.respond(PlayerId(0), r.id, r.activate_mana(oid(0)))
        .unwrap();
    let mut pr = Game::restore(p.clone(), &pend.snapshot().unwrap()).unwrap();
    assert_eq!(pend.state, pr.state);
    let _ = (
        pend.advance(Budget::unlimited()),
        pr.advance(Budget::unlimited()),
    );
    assert_eq!(pend.state, pr.state);

    let rehash = |raw: &str, edit: fn(&mut Snapshot)| {
        let mut s: Snapshot = strict_read(raw).unwrap();
        edit(&mut s);
        s.state_sha256 = digest(&s.state).unwrap();
        canonical(&s).unwrap()
    };
    let bad_mana = rehash(&pend.snapshot().unwrap(), |s| {
        s.state.rules.players[0].mana =
            std::collections::BTreeMap::from([(Color::U, 99.into())]).into()
    });
    assert!(Game::restore(p.clone(), &bad_mana).is_err());

    let mut fresh = Game::new(p.clone());
    let id = fresh.object_id(CardId(0)).unwrap();
    assert_eq!(fresh.mana_abilities(id).unwrap(), [Color::U]);
    let mv = fresh
        .move_object(id, Zone::Hand { owner: PlayerId(0) })
        .unwrap();
    assert!(fresh.mana_abilities(mv.successor).unwrap().is_empty());
    assert!(
        Game::restore(
            p.clone(),
            &fresh.snapshot().unwrap().replace(build_id(), "wrong-build")
        )
        .is_err()
    );
    let bad_id = rehash(&Game::new(p.clone()).snapshot().unwrap(), |s| {
        s.state.rules.objects.get_mut(&CardId(2)).unwrap().id.card = CardId(99);
    });
    assert!(Game::restore(p, &bad_id).is_err());
}

#[test]
fn player_projections_keep_private_cards_and_recovery_fields_out() {
    let g = Game::new(prepared());
    let obs = |v| match g.observe(PlayerId(v), Budget::unlimited()) {
        QueryResult::Complete(QueryValue::Observation(o)) => serde_json::to_value(o).unwrap(),
        _ => panic!(),
    };
    let (own, other) = (obs(0), obs(1));
    let raw = include_str!("../../../../../tests/fixtures/expected-ir.json");
    let un = Catalog::read(raw)
        .unwrap()
        .definitions
        .into_iter()
        .find(|d| d.name == "Unsummon")
        .unwrap()
        .oracle_id;
    fn objs(v: &serde_json::Value) -> &[serde_json::Value] {
        v["view"]["objects"].as_array().unwrap()
    }
    assert!(
        objs(&own).iter().any(|o| o["oracle_id"] == un)
            && !objs(&other).iter().any(|o| o["oracle_id"] == un)
    );
    assert_eq!(other["view"]["players"][0]["hand_count"], 1);
    let QueryResult::Complete(QueryValue::SearchContext(ctx)) =
        g.search_context(PlayerId(1), "independent-seed".into(), Budget::unlimited())
    else {
        panic!()
    };
    let ctx = serde_json::to_value(ctx).unwrap();
    assert_eq!(ctx["sampling_seed"], "independent-seed");
    const BAD: [&str; 15] = [
        "state_sha256",
        "state",
        "initial_snapshot",
        "journal",
        "incarnation",
        "rule_steps",
        "source_json",
        "frame",
        "game_seed",
        "trace",
        "verification",
        "batch_id",
        "next_batch_id",
        "next_event_sequence",
        "before",
    ];
    fn check(v: &serde_json::Value) {
        match v {
            serde_json::Value::Array(a) => a.iter().for_each(check),
            serde_json::Value::Object(m) => m.iter().for_each(|(k, c)| {
                assert!(!BAD.contains(&k.as_str()), "{k}");
                check(c);
            }),
            _ => {}
        }
    }
    for v in [&own, &other, &ctx] {
        check(v);
    }
    let hs: Vec<_> = objs(&own).iter().map(|o| &o["handle"]).collect();
    assert!(!objs(&other).iter().any(|o| hs.contains(&&o["handle"])));
}
