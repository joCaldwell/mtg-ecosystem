use super::*;
use crate::search_adversarial::proposal;

fn cat() -> Catalog {
    FixtureCatalog::Match.get().clone()
}
fn build(c: &SearchCapture, p: WorldProposal) -> (SampledGame, RootHandleMap) {
    match SampledGame::build(cat(), c, p, Budget::unlimited()) {
        SampleBuildOutcome::Complete { game, root_map } => (game, root_map),
        SampleBuildOutcome::Rejected(e) => panic!("{e:?}"),
        _ => panic!("unlimited build"),
    }
}
fn sobs(g: &SampledGame, v: PlayerId) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(o)) = g.observe(v, Budget::unlimited())
    else {
        panic!("obs")
    };
    o
}

#[test]
fn paid_opening_capture_world_projection_namespace_and_independent_hidden_origin() {
    let g = opening_root(2, false);
    let c = capture(&g);
    let d = c.data();
    assert_eq!(d.known_bottom.len(), 1);
    assert!(
        d.own_knowledge
            .iter()
            .any(|a| matches!(a, OwnKnowledgeAction::OpeningRedraw))
    );
    assert!(
        d.own_knowledge
            .iter()
            .any(|a| matches!(a, OwnKnowledgeAction::Drawn { .. }))
    );
    let p = proposal(&c, false);
    let (sample, map) = build(&c, p.clone());
    assert_eq!(
        map.mapped_observation(&sobs(&sample, PlayerId(0))).unwrap(),
        d.context.observation
    );
    let tok = d.context.observation.decision.as_ref().unwrap().id.clone();
    assert_ne!(map.token(&tok).unwrap(), tok);
    let rej = sample.check_player_response(PlayerId(0), tok, pass_pick(), Budget::unlimited());
    assert!(matches!(rej, QueryResult::Rejected(_)));

    let mut inv = p.clone();
    inv.seats[1].ordered_library.reverse();
    (inv.future_seed, inv.world_index) = ([123; 32], 73);
    let (other_w, _) = build(&c, inv);
    for v in (0..4).map(PlayerId) {
        assert_eq!(sobs(&sample, v), sobs(&other_w, v));
    }
    let QueryResult::Incomplete { work, .. } = sample.observe(PlayerId(0), Budget::new(1)) else {
        panic!("work")
    };
    let r = other_w.resume_work(work, Budget::unlimited());
    assert!(matches!(
        r,
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));

    let mut rel = p.clone();
    (rel.future_seed, rel.world_index) = ([2; 32], 42);
    for s in &mut rel.seats {
        for card in s.hidden_hand.iter_mut().chain(&mut s.ordered_library) {
            card.symbol.push('x');
        }
    }
    assert_eq!(
        p.assignment_digest().unwrap(),
        rel.assignment_digest().unwrap()
    );

    let mut other = g.fork();
    other.state.rules.match_state.as_mut().unwrap().random.table = 12345;
    other
        .state
        .rules
        .libraries
        .get_mut(&PlayerId(1))
        .unwrap()
        .reverse();
    let c2 = capture(&other);
    assert_eq!(
        sample.state_digest().unwrap(),
        build(&c2, p).0.state_digest().unwrap()
    );
}

#[test]
fn reconstruction_budget_forks_restore_and_complete_accounting_are_strict() {
    let g = opening_root(0, false);
    let c = capture(&g);
    let p = proposal(&c, false);
    let (exp, _) = build(&c, p.clone());
    let (mut out, mut units) = (SampledGame::build(cat(), &c, p.clone(), Budget::new(0)), 0);
    let (mut sampled, map) = loop {
        match out {
            SampleBuildOutcome::Incomplete { work, .. } => {
                units += 1;
                out = work.resume(Budget::new(1));
            }
            SampleBuildOutcome::Complete { game, root_map } => break (game, root_map),
            SampleBuildOutcome::Rejected(e) => panic!("{e:?}"),
        }
    };
    assert!(units >= 400 && sampled.state_digest().unwrap() == exp.state_digest().unwrap());

    let tok = map
        .token(&c.data().context.observation.decision.as_ref().unwrap().id)
        .unwrap();
    let r = sampled.check_player_response(PlayerId(0), tok, pass_pick(), Budget::unlimited());
    let QueryResult::Complete(QueryValue::Validated(rec)) = r else {
        panic!("pass")
    };
    sampled.submit_validated(rec).unwrap();
    let json = sampled.snapshot().unwrap();
    let mut rest = SampledGame::restore(cat(), &c, &json, Budget::new(0));
    let restored = loop {
        match rest {
            SampleRestoreOutcome::Incomplete { work, .. } => rest = work.resume(Budget::new(1)),
            SampleRestoreOutcome::Complete(g) => break g,
            SampleRestoreOutcome::Rejected(e) => panic!("{e:?}"),
        }
    };
    assert_eq!(
        sampled.state_digest().unwrap(),
        restored.state_digest().unwrap()
    );
    let prep = g.prepared.as_ref().clone();
    assert!(Game::restore(prep.clone(), &json).is_err());
    assert!(Game::restore_from_reader(prep, &mut std::io::Cursor::new(json.as_bytes())).is_err());

    let mut ov: serde_json::Value = serde_json::from_str(&json).unwrap();
    ov["proposal"]["seats"][1]["ordered_library"][0]["symbol"] = "x".repeat(129).into();
    let r = SampledGame::restore(cat(), &c, &ov.to_string(), Budget::new(0));
    assert!(
        matches!(r, SampleRestoreOutcome::Rejected(SearchRejection::InvalidProposal(m)) if m == "hypothetical identity length bound")
    );

    let before = sampled.state_digest().unwrap();
    sampled.fork().advance(Budget::new(1));
    assert_eq!(sampled.state_digest().unwrap(), before);

    let (mut big, mut short, mut dup) = (p.clone(), p.clone(), p);
    big.seats[1].ordered_library[0].symbol = "x".repeat(129);
    assert!(big.assignment_digest().is_err());
    assert!(matches!(
        SampledGame::build(cat(), &c, big, Budget::new(0)),
        SampleBuildOutcome::Rejected(SearchRejection::InvalidProposal(_))
    ));
    short.seats[1].ordered_library.pop();
    dup.seats[1].ordered_library[0].symbol = dup.seats[2].ordered_library[0].symbol.clone();
    for bad in [short, dup] {
        let r = SampledGame::build(cat(), &c, bad, Budget::unlimited());
        assert!(matches!(
            r,
            SampleBuildOutcome::Rejected(SearchRejection::InvalidProposal(_))
        ));
    }
}

#[test]
fn search_admission_uses_flags_and_retains_the_catalog_pin() {
    for p in MATCH_PROFILES.iter() {
        let cfg = MatchConfig::for_profile(&p.name, [0; 32], PlayerId(0)).unwrap();
        let prep = Prepared::admit_pod(p.catalog().clone(), cfg).unwrap();
        let mut g = Game::with_trace(prep, TraceMode::Off);
        advance_opening_to_main(&mut g, 0, false);
        let inc = matches!(
            g.capture_search(PlayerId(0), Budget::new(0)),
            CaptureOutcome::Incomplete { .. }
        );
        assert_eq!(inc, p.search, "{}", p.name);
        if p.search {
            Arc::make_mut(&mut g.prepared).catalog_digest = "changed".into();
            assert!(matches!(
                g.capture_search(PlayerId(0), Budget::new(0)),
                CaptureOutcome::Rejected(_)
            ));
        }
    }
}
