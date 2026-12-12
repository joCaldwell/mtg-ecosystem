use super::*;
use Color::*;
use payments::{AnnouncementCompleted, AnnouncementPayment};

fn sr_game() -> Game {
    let prep = FixtureCatalog::Base.admit(ScenarioConfig::stack_response());
    Game::with_trace(prep, TraceMode::Detailed)
}
fn step_mana(g: &mut Game, s: u8, a: Answer) {
    ans(g, Some(s), a);
    let d = g.req();
    assert!(d.player == p(s) && matches!(d.reason, Reason::Mana { .. }));
}
fn announce(g: &mut Game, s: u8) {
    let cast = g.req().cast(sr_spell(s));
    ans(g, Some(s), cast);
    let tgt = g.req().targets(vec![g.obj(2)]);
    step_mana(g, s, tgt);
}
fn activate(g: &mut Game, s: u8, card: CardId) {
    let act = g.req().activate_mana(g.obj(card.0));
    step_mana(g, s, act);
}
fn cast_mut(s: &mut Snapshot) -> &mut Casting {
    let Frame::Mana { cast } = &mut s.state.rules.frame else {
        panic!()
    };
    cast
}

#[test]
fn casting_mana_stages_rejections_forgeries_and_m3_foundation_contracts() {
    let mut g = sr_game();
    g.req();
    let rej_cast = |g: &mut Game, s: u8| {
        let before = g.snapshot().unwrap();
        assert!(g.announce_priority_spell(p(s), c(1)).is_err() && g.snapshot().unwrap() == before);
    };
    rej_cast(&mut g, 1);
    let mut exile = g.fork();
    obj_mut(&mut exile, 1).zone = Zone::Exile;
    rej_cast(&mut exile, 0);
    let mut mid = g.fork();
    let c1 = mid.req().cast(c(1));
    ans(&mut mid, None, c1);
    mid.req();
    rej_cast(&mut mid, 0);

    announce(&mut g, 0);
    assert!(g.state.rules.stack[0].paid.is_none() && g.state.rules.players[0].mana.is_empty());
    let empty_m =
        matches!(&g.state.rules.frame, Frame::Mana { cast } if cast.mana_activations.is_empty());
    assert!(empty_m);
    let orig_id = g.req().id;
    let d = g.next_test_decision();
    for (s, a) in [
        (1, finish_pay(true)),
        (0, pass_ans()),
        (0, d.cast(sr_spell(0))),
        (0, d.activate_mana(g.obj(sr_land(1).0))),
        (0, d.activate_mana(oid(sr_land(0).0, 1))),
    ] {
        reject_resp(&mut g, p(s), a);
    }

    activate(&mut g, 0, sr_land(0));
    let one_m =
        matches!(&g.state.rules.frame, Frame::Mana { cast } if cast.mana_activations.len() == 1);
    assert!(one_m && g.mana(p(0), U) == Some(q(1)));
    let tap0 = g.next_test_decision().activate_mana(g.obj(sr_land(0).0));
    reject_resp(&mut g, p(0), tap0);
    let before = g.snapshot().unwrap();
    assert!(g.respond(p(0), orig_id, finish_pay(true)).is_err() && g.snapshot().unwrap() == before);
    assert!((1..4).all(|s| g.decision_for(p(s)).unwrap().is_none()));
    let muts: [fn(&mut Snapshot); 7] = [
        |s| cast_mut(s).mana_activations[0].player = p(1),
        |s| cast_mut(s).mana_activations[0].credits[0].buckets[0].color = G,
        |s| cast_mut(s).mana_activations[0].credits[0].buckets[0].amount = q(2),
        |s| cast_mut(s).mana_activations[0].source.object.incarnation = 1,
        |s| cast_mut(s).mana_activations[0].credits[0].absent.clear(),
        |s| cast_mut(s).undo_mana = true,
        |s| cast_mut(s).mana_activations.clear(),
    ];
    reject_forged_snaps(&g, &muts);

    let mut m3 = g.fork();
    let Frame::Mana { mut cast } = m3.state.rules.frame.clone() else {
        panic!()
    };
    cast.spending = Some([(U, q(1))].into());
    let (frame, prio) = (m3.state.rules.frame.clone(), m3.state.rules.priority);
    let want = AnnouncementCompleted {
        stack_id: cast.stack_id,
        controller: p(0),
    };
    assert_eq!(
        m3.pay_announcement_costs(&cast).unwrap(),
        AnnouncementPayment::Completed(want)
    );
    assert!(m3.state.rules.frame == frame && m3.state.rules.priority == prio);
    assert_eq!(
        m3.top().unwrap().paid.as_ref(),
        Some(&m3.top().unwrap().total_cost)
    );
    assert_eq!(m3.mana(p(0), U), Some(q(0)));
    let (st, tr) = (m3.state.clone(), m3.trace.clone());
    let err = m3.pay_announcement_costs(&cast).unwrap_err();
    assert!(err.contains("binding") && m3.state == st && m3.trace == tr);
    assert_eq!(diag_n(&m3, |e| matches!(e, Event::SpellCast { .. })), 1);

    let r = g.decision_for(p(0)).unwrap().unwrap();
    g.respond(r.player, r.id, finish_pay(true)).unwrap();
    let adv = g.advance(Budget::new(1));
    let spend_q =
        matches!(adv, Advance::AwaitingDecision(d) if matches!(d.reason, Reason::SpendMana { .. }));
    assert!(spend_q && g.state.rules.stack[0].paid.is_none() && g.mana(p(0), U) == Some(q(1)));
    ans(&mut g, Some(0), spend_pay([(U, q(1))].into()));
    let d = g.req();
    assert!(
        d.player == p(0) && d.reason == Reason::Priority && g.state.rules.stack[0].paid.is_some()
    );
    assert!(g.state.rules.objects[&sr_land(0)].tapped && g.mana(p(0), U) == Some(q(0)));
    assert_replay_eq(&g);
}

#[test]
fn failed_payment_can_undo_or_keep_casting_mana_without_undoing_floated_mana() {
    for undo in [false, true] {
        let mut prep = FixtureCatalog::Base.admit(ScenarioConfig::stack_response());
        let cards = &mut prep.config.cards;
        let l1 = cards.iter_mut().find(|x| x.id == sr_land(1)).unwrap();
        l1.oracle_id = FOREST.into();
        let extra = c(cards.len() as u32);
        let mut setup = cards[0].clone();
        (setup.id, setup.oracle_id, setup.owner, setup.controller) =
            (extra, FOREST.into(), p(1), p(1));
        cards.push(setup);
        let mut g = Game::new(prep);
        announce(&mut g, 0);
        activate(&mut g, 0, sr_land(0));
        ans(&mut g, Some(0), finish_pay(true));
        assert_eq!(g.req().reason, Reason::Priority);
        ans(&mut g, Some(0), pass_ans());
        let tap = g.req().activate_mana(g.obj(extra.0));
        ans(&mut g, Some(1), tap);
        g.req();
        let before_pool = g.state.rules.players[1].mana.clone();
        announce(&mut g, 1);
        activate(&mut g, 1, sr_land(1));
        ans(&mut g, Some(1), finish_pay(undo));
        let d = g.req();
        let r = &g.state.rules;
        assert!(d.player == p(1) && d.reason == Reason::Priority && r.stack.len() == 1);
        assert!(
            g.obj(sr_spell(1).0).incarnation == 0 && g.card_zone(sr_spell(1).0) == Some(hand(1))
        );
        assert!(r.objects[&extra].tapped && r.objects[&sr_land(1)].tapped == !undo);
        if undo {
            assert_eq!(r.players[1].mana, before_pool);
        } else {
            assert_eq!(g.mana(p(1), G), Some(q(2)));
        }
    }
}

#[test]
fn mana_response_queries_reject_priority_target_and_foreign_handle_actions() {
    let mut g = base_game(ScenarioConfig::land_return());
    Driver::cast(&mut g, c(1));
    let d = g.req();
    let tgt = g.obj(2);
    g.reply(&d, d.targets(vec![tgt]));
    assert!(matches!(g.req().reason, Reason::Mana { .. }));
    let own = obs(&g, 0);
    let tok = own.decision.unwrap().id;
    let objs = &own.view.objects;
    let land = objs
        .iter()
        .find(|o| o.oracle_id == ISLAND)
        .unwrap()
        .handle
        .clone();
    let vd = g.next_test_viewer_decision();
    let action = Action::Cast { card: land.clone() };
    let cast_land = vd.select(Candidate::Action { action });
    for (s, a) in [
        (0, pass_ans()),
        (0, cast_land),
        (0, vd.targets(vec![land])),
        (0, vd.activate_mana(ObjectHandle("v1-o0".into()))),
        (1, finish_pay(true)),
    ] {
        let res = g.check_player_response(p(s), tok.clone(), a, Budget::unlimited());
        assert_q_rej(res, QueryRejection::InvalidResponse);
    }
    for undo in [false, true] {
        let res = g.check_player_response(p(0), tok.clone(), finish_pay(undo), Budget::unlimited());
        assert!(matches!(
            res,
            QueryResult::Complete(QueryValue::Validated(_))
        ));
    }
}

#[test]
fn ordered_reversal_restores_sources_and_exact_pool_shape() {
    let cause = BatchCause::CastReversal {
        stack_id: StackId(0),
        player: p(0),
    };
    let credit = |g: &mut Game, src: ObjectId| -> ManaActivationReceipt {
        let before = g.object_before(src).unwrap();
        let bucket = ManaBucket {
            color: U,
            amount: q(1),
            restriction: None,
            kept: false,
        };
        let absent: std::collections::BTreeSet<_> =
            (!g.state.rules.players[0].mana.contains_key(&U))
                .then_some(U)
                .into_iter()
                .collect();
        let add = ProposedEvent::AddMana {
            player: p(0),
            source: src,
            buckets: vec![bucket.clone()],
            activation: None,
        };
        let b = commit_ord(
            g,
            cause.clone(),
            vec![ProposedEvent::Tap { object: src }, add],
        );
        let tap = EventId {
            occurrence: b.occurrences[0].id.clone(),
            member: 0,
        };
        let cr = serde_json::json!({
            "occurrence": b.occurrences[1].id, "player": p(0), "buckets": [bucket], "absent": absent,
        });
        let ab = ManaAbilityIdentity::<ObjectId>::Intrinsic { color: U };
        let val = serde_json::json!({
            "player": p(0), "source": before, "credits": [cr], "own_tap": tap,
            "own_tap_facts": g.object_before(src).unwrap(), "spent": {},
            "sacrificed": false, "ability": ab, "cost_events": [tap],
        });
        serde_json::from_value(val).unwrap()
    };
    let rev = |r: &ManaActivationReceipt| ProposedEvent::ReverseManaActivation {
        receipt: Box::new(r.clone()),
    };
    let mut g = sr_game();
    let (first, second) = (g.obj(0), g.obj(3));
    let (r1, r2) = (credit(&mut g, first), credit(&mut g, second));
    let batch = commit_ord(&mut g, cause.clone(), vec![rev(&r2), rev(&r1)]);
    assert!(batch.rules == ["734.1", "734.2"] && batch.before.objects.len() == 2);
    assert_eq!(batch.before.players[0].mana[&U], q(2));
    assert_eq!(batch.occurrences[1].before.players[0].mana[&U], q(1));
    assert!(g.state.rules.players[0].mana.is_empty());
    assert!(!g.current(first).unwrap().tapped && !g.current(second).unwrap().tapped);
    assert_eq!(g.current(second).unwrap().controller, p(1));
    g.state.rules.players[0].mana.insert(U, q(0));
    let r = credit(&mut g, first);
    g.commit(rev(&r), cause).unwrap();
    assert_eq!(g.state.rules.players[0].mana[&U], q(0));
}
