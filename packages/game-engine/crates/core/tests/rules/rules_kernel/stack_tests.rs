use super::*;

fn cast(g: &mut Game, s: u8) {
    let a1 = g.req().activate_mana(g.obj(sr_land(s).0));
    ans(g, Some(s), a1);
    let a2 = g.req().cast(sr_spell(s));
    ans(g, Some(s), a2);
    let a3 = g.req().targets(vec![oid(2, 0)]);
    ans(g, Some(s), a3);
    ans(g, Some(s), finish_pay(false));
    let d = g.req();
    assert!(d.player == p(s) && d.reason == Reason::Priority);
}
fn completed(g: &Game) -> Vec<(StackId, bool)> {
    let f = |e: &Event| match e {
        Event::SpellCompleted { stack_id, resolved } => Some((*stack_id, *resolved)),
        _ => None,
    };
    g.trace().diagnostics().filter_map(f).collect()
}

#[test]
fn each_opponent_can_respond_and_each_top_requires_its_own_pass_round() {
    for resp in 1..4 {
        let mut g = sr_game();
        cast(&mut g, 0);
        for seat in 0..resp {
            ans(&mut g, Some(seat), pick(0));
        }
        cast(&mut g, resp);
        assert!(g.state.rules.stack.len() == 2 && g.state.rules.passes.is_empty());
        let before = g.observe_seat(0);
        let st = &before.view.stack;
        assert_eq!(
            st.iter().map(|s| s.controller).collect::<Vec<_>>(),
            [p(0), p(resp)]
        );
        assert!(
            st.iter()
                .all(|s| s.cast_complete && s.targets[0].current_object().is_some())
        );
        pass_round(&mut g);
        let r = &g.state.rules;
        assert!(r.stack.len() == 1 && r.priority == p(0) && r.passes.is_empty());
        assert_eq!(g.card_zone(2), Some(hand(1)));
        let after = g.observe_seat(0);
        let announced = |target: &VisibleStackTarget| match target {
            VisibleStackTarget::Object { object } => object.announced.clone(),
            _ => panic!("a target that is not an object"),
        };
        let t = &after.view.stack[0].targets[0];
        assert!(announced(t) == announced(&st[0].targets[0]) && t.current_object().is_none());
        assert!(g.resolve_handle(p(0), &announced(t)).is_err());
        assert!(!after.view.objects.iter().any(|o| o.oracle_id == BEARS));
        let p1_objs = &g.observe_seat(1).view.objects;
        assert!(p1_objs.iter().any(|o| o.oracle_id == BEARS));
        pass_round(&mut g);
        assert!(g.state.rules.stack.is_empty());
        assert_eq!(completed(&g), [(StackId(1), true), (StackId(0), false)]);
        assert_replay_eq(&g);
    }
}

#[test]
fn four_entry_chain_is_lifo_and_recovery_preserves_all_lower_spells() {
    let mut g = sr_game();
    for s in 0..4 {
        if s > 0 {
            ans(&mut g, Some(s - 1), pick(0));
        }
        cast(&mut g, s);
    }
    let st = &g.observe_seat(2).view.stack;
    assert_eq!(
        st.iter().map(|s| s.controller).collect::<Vec<_>>(),
        [p(0), p(1), p(2), p(3)]
    );
    (0..4).for_each(|_| pass_round(&mut g));
    assert!(g.state.rules.stack.is_empty());
    let exp = [(3, true), (2, false), (1, false), (0, false)].map(|(i, ok)| (StackId(i), ok));
    assert_eq!(completed(&g), exp);
}

#[test]
fn stack_rejections_forgeries_and_resumable_sidecar_queries() {
    let mut g = sr_game();
    cast(&mut g, 0);
    let bad = g.next_test_decision().cast(sr_spell(2));
    reject_resp(&mut g, p(0), bad);
    ans(&mut g, Some(0), pick(0));
    let mut qg = g.fork();
    cast(&mut qg, 1);
    let reference = qg.observe_seat(2);
    let before = qg.state_digest().unwrap();
    let work = incomp(qg.observe(p(2), Budget::new(13)));
    let (rest, rec) = roundtrip_work(&qg, &qg.snapshot().unwrap(), &work);
    let res = rest.resume_work(rec, Budget::unlimited());
    assert!(matches!(res, QueryResult::Complete(QueryValue::Observation(a)) if a == reference));
    assert_eq!(before, qg.state_digest().unwrap());
    let hands_ok = |o: &VisibleObject| !matches!(o.zone, Zone::Hand { .. }) || o.owner == p(2);
    assert!(reference.view.objects.iter().all(hands_ok));
    let c1 = g.req().cast(sr_spell(1));
    ans(&mut g, Some(1), c1);
    g.req();
    reject_resp(
        &mut g,
        p(1),
        Answer::Pick {
            picks: vec![vec![u32::MAX]],
        },
    );
    let muts: [fn(&mut Snapshot); 5] = [
        |s| s.state.rules.stack.swap(0, 1),
        |s| s.state.rules.stack[0].payment.paid = None,
        |s| s.state.rules.stack[1].id = s.state.rules.stack[0].id,
        |s| {
            let picked = &mut s.state.rules.stack[0].targets.0[0][0].target;
            if let AnnouncedTarget::Object { handles, .. } = picked {
                handles[0] = "forged".into();
            }
        },
        |s| {
            if let Frame::Targets { cast } = &mut s.state.rules.frame {
                cast.prior_passes.push(p(3));
            }
        },
    ];
    reject_forged_snaps(&g, &muts);
}

#[test]
fn opponent_announcement_and_resolution_sacrifice_have_distinct_choosers() {
    let mut g = Game::new(FixtureCatalog::Action.admit(ScenarioConfig::actions()));
    g.play_spell(4)
        .targets(vec![TargetEntity::Player { player: p(1) }])
        .pay(&[2, 3])
        .to_priority();
    assert_eq!(
        g.observe_seat(0).view.stack[0].targets,
        [VisibleStackTarget::Player { player: p(1) }]
    );
    pass_round(&mut g);
    let d = g.req();
    assert!(d.player == p(1) && d.reason == Reason::Sacrifice);
    let cands = d.objects_offered();
    assert_eq!(
        cands.iter().map(|o| o.card).collect::<Vec<_>>(),
        [c(0), c(1), c(5)]
    );
    assert!(g.observe_seat(0).decision.is_none() && g.observe_seat(1).view.priority.is_none());
    reject_resp(&mut g, p(0), d.pick_object(cands[1]));
    g.reply(&d, d.pick_object(cands[1]));
    g.req();
    assert!(g.card_zone(1) == Some(gy(1)) && g.card_zone(4) == Some(gy(0)));
}
