use super::*;
use crate::support::lib;
use TurnStep::*;

fn tp_game() -> Game {
    base_game(ScenarioConfig::turns_permanents())
}
fn until(g: &mut Game, number: u64, step: TurnStep) {
    let d = g.pass_until(|g, d| {
        (g.state.rules.turn.number == number && g.state.rules.turn.step == step)
            || !matches!(d.reason, Reason::Priority | Reason::Attackers)
    });
    let t = &g.state.rules.turn;
    assert!(t.number == number && t.step == step, "{d:?}");
}
fn play_land(g: &mut Game, card: u32) {
    let a = g.req().land(c(card));
    ans(g, None, a);
    g.req();
}
fn cast_bears(g: &mut Game) {
    Driver::cast(g, c(2));
    let d = g.req();
    assert!(d.player == p(0) && matches!(d.reason, Reason::Mana { .. }));
    g.finish_pay().pay(&[0, 1]).to_priority();
    let s = &g.state.rules.stack;
    assert!(s.len() == 1 && s[0].targets.count() == 0 && s[0].payment.paid.is_some());
}

#[test]
fn complete_turn_loop_preserves_permanents_draws_mana_privacy_forgeries_and_replay() {
    let mut g = tp_game();
    assert!(g.state.rules.turn.number == 1 && g.state.rules.turn.step == PostcombatMain);
    let mut em = g.fork();
    let tap = em.req().activate_mana(em.obj(0));
    ans(&mut em, None, tap);
    until(&mut em, 1, End);
    assert!(em.state.rules.players[0].mana.is_empty() && em.state.rules.objects[&c(0)].tapped);
    until(&mut em, 5, PrecombatMain);
    play_land(&mut em, 1);
    cast_bears(&mut em);
    pass_round(&mut em);
    assert!(
        em.state.rules.turn.step == PrecombatMain && em.card_zone(2) == Some(Zone::Battlefield)
    );

    play_land(&mut g, 1);
    assert!(g.state.rules.turn.lands_played == 1 && g.state.rules.stack.is_empty());
    let muts: [fn(&mut Snapshot); 5] = [
        |s| s.state.rules.turn.number += 1,
        |s| s.state.rules.turn.step = PrecombatMain,
        |s| s.state.rules.turn.lands_played = 0,
        |s| s.state.rules.frame = Frame::EnterStep,
        |s| s.state.rules.objects.get_mut(&c(4)).unwrap().zone = hand(0),
    ];
    reject_forged_snaps(&g, &muts);
    let l3 = g.next_test_decision().land(c(3));
    reject_resp(&mut g, p(0), l3);
    cast_bears(&mut g);
    for seat in 0..4 {
        assert_eq!(g.state.rules.priority, p(seat));
        pass_n(&mut g, 1);
        assert!(seat == 3 || g.state.rules.stack.len() == 1);
    }
    let r = &g.state.rules;
    assert!(r.stack.is_empty() && r.turn.step == PostcombatMain && r.priority == p(0));
    assert!(g.card_zone(2) == Some(Zone::Battlefield) && g.obj(2).incarnation == 2);
    let done = |e: &Event| matches!(e, Event::SpellCompleted { resolved: true, .. });
    assert!(diag_n(&g, done) > 0);
    let gy_mv = |e: &OccurrenceResult| {
        let Some(m) = &e.actual.movement else {
            return false;
        };
        m.previous.card == c(2) && matches!(m.destination, Zone::Graveyard { .. })
    };
    assert!(!g.trace().occurrences().any(gy_mv));

    until(&mut g, 2, Upkeep);
    assert_eq!(g.card_zone(5), Some(lib(1)));
    until(&mut g, 2, Draw);
    assert_eq!(g.card_zone(5), Some(hand(1)));
    let before = g.snapshot().unwrap();
    for s in [3, 1, 0, 2, 1] {
        let own = obs(&g, s);
        let objs = &own.view.objects;
        let ok = |o: &VisibleObject| {
            !matches!(o.zone, Zone::Library { .. })
                && !matches!(o.zone, Zone::Hand { owner } if owner != p(s))
        };
        assert!(objs.iter().all(ok));
        assert!(own.view.players[1].hand_count == 1 && own.view.players[1].library_count == 0);
        assert_eq!(
            objs.iter().filter(|o| o.zone == hand(1)).count(),
            usize::from(s == 1)
        );
        let sc = g.search_context(p(s), "turns-search".into(), Budget::new(1));
        let val = crate::support::complete(&g, sc);
        assert!(matches!(val, QueryValue::SearchContext(_)));
    }
    assert_eq!(g.snapshot().unwrap(), before);

    until(&mut g, 5, Upkeep);
    assert!(!g.state.rules.objects[&c(0)].tapped && g.card_zone(4) == Some(lib(0)));
    until(&mut g, 5, PrecombatMain);
    assert_eq!(g.state.rules.turn.lands_played, 0);
    play_land(&mut g, 3);
    let l4 = g.next_test_decision().land(c(4));
    reject_resp(&mut g, p(0), l4);
    let r = &g.state.rules;
    assert!(
        r.turn.lands_played == 1
            && r.active == Some(p(0))
            && r.priority == p(0)
            && r.stack.is_empty()
    );
    let bf_ok = |id| {
        let o = &r.objects[&c(id)];
        o.zone == Zone::Battlefield && !o.tapped && o.controller == p(0)
    };
    assert!([0, 1, 2, 3].into_iter().all(bf_ok));
    let h_ok = |(id, s)| r.objects[&c(id)].zone == hand(s) && r.objects[&c(id)].id.incarnation == 1;
    assert!([(4, 0), (5, 1), (6, 2), (7, 3)].into_iter().all(h_ok));
    assert!(
        r.players
            .iter()
            .all(|pl| pl.mana.is_empty() && pl.life == q(40))
    );
    assert_replay_eq(&g);
}

#[test]
fn lands_and_creatures_reject_nonactive_timing_stack_and_wrong_source() {
    let rej_all = |g: &mut Game, s, acts: &[Answer]| {
        acts.iter().for_each(|a| reject_resp(g, p(s), a.clone()));
    };
    let mut g = tp_game();
    let d = g.req();
    rej_all(
        &mut g,
        0,
        &[d.land(c(2)), d.land(c(0)), d.land(c(4)), d.cast(c(1))],
    );
    let d = pass_n(&mut g, 1);
    rej_all(&mut g, 1, &[d.land(c(1)), d.cast(c(2))]);
    let d = pass_n(&mut g, 3);
    assert_eq!(g.state.rules.turn.step, End);
    rej_all(&mut g, 0, &[d.land(c(1)), d.cast(c(2))]);
    until(&mut g, 2, Draw);
    assert_eq!(g.card_zone(5), Some(hand(1)));
    let l5 = g.req().land(c(5));
    reject_resp(&mut g, p(1), l5);
    until(&mut g, 2, PrecombatMain);
    let d = pass_n(&mut g, 3);
    assert_eq!(g.state.rules.priority, p(0));
    rej_all(&mut g, 0, &[d.cast(c(2)), d.land(c(1))]);
    let mut g = tp_game();
    g.state.rules.players[0].mana.insert(Color::G, q(2));
    Driver::cast(&mut g, c(2));
    ans(&mut g, None, finish_pay(true));
    let l1 = g.req().land(c(1));
    reject_resp(&mut g, p(0), l1);
}

#[test]
fn public_land_queries_recover_and_handles_tokens_and_receipts_expire() {
    let mut g = tp_game();
    let own = obs(&g, 0);
    assert_eq!(own.observation_version, formats::OBSERVATION_VERSION);
    let tok = own.decision.unwrap().id;
    let h = g.handle_for(p(0), g.obj(1)).unwrap();
    let action = Action::PlayLand { object: h.clone() };
    let vd = g.next_test_viewer_decision();
    let play = vd.select(Candidate::Action { action });
    let (id, l1) = (g.req().id, g.next_test_decision().land(c(1)));
    let foreign = g.check_response(p(0), id, l1).unwrap();
    let mut fork = g.fork();
    assert!(fork.submit(foreign).is_err());
    verify_resumable_receipt(&mut g, tok.clone(), play.clone(), true);
    let q1 = g.check_player_response(p(0), tok, play, Budget::unlimited());
    assert_q_rej(q1, QueryRejection::InvalidResponse);
    let tok2 = obs(&g, 0).decision.unwrap().id;
    let tap = fork.next_test_viewer_decision().activate_mana(h);
    let q2 = g.check_player_response(p(0), tok2, tap, Budget::unlimited());
    assert_q_rej(q2, QueryRejection::InvalidResponse);
    assert!(g.state != fork.state && fork.obj(1).incarnation == 0);
}

#[test]
fn concessions_at_each_casting_and_scheduler_stage_remain_recoverable_seat_1() {
    let mut g = tp_game();
    let mut samples = BTreeMap::new();
    for _ in 0..6000 {
        let r = &g.state.rules;
        let stg = serde_json::to_value(&r.frame).unwrap()["stage"].clone();
        let pend = r.pending.as_ref().map(|x| &x.answer);
        let key = format!("{:?}/{stg}/{pend:?}", r.turn.step);
        samples.entry(key).or_insert_with(|| g.snapshot().unwrap());
        match g.advance(Budget::new(1)) {
            Advance::Suspended { .. } => {
                if matches!(g.state.rules.frame, Frame::EnterStep | Frame::Transition) {
                    assert!((0..4).all(|s| g.decision_for(p(s)).unwrap().is_none()));
                }
            }
            Advance::AwaitingDecision(req) => {
                let r = &g.state.rules;
                if r.turn.number == 3 {
                    break;
                }
                let t1p0 = r.turn.number == 1 && req.player == p(0);
                let a = match (&req.reason, &req.shape) {
                    (Reason::SpendMana { .. }, Shape::Pay { cost, pool, .. }) => {
                        let rem = g.payment_pool(req.player, cost).unwrap();
                        let mut sp = BTreeMap::new();
                        for (col, amt) in &pool.unrestricted {
                            let mut n = amt.clone();
                            n.subtract(&rem.get(col).cloned().unwrap_or_default());
                            if n > q(0) {
                                sp.insert(*col, n);
                            }
                        }
                        spend_pay(sp)
                    }
                    (Reason::Mana { .. }, _) => {
                        if let Some(id) = [c(0), c(1)].into_iter().find(|i| !r.objects[i].tapped) {
                            req.activate_mana(r.objects[&id].id)
                        } else {
                            finish_pay(true)
                        }
                    }
                    _ if t1p0 && r.objects[&c(1)].zone == hand(0) => req.land(c(1)),
                    _ if t1p0 && r.objects[&c(2)].zone == hand(0) => req.cast(c(2)),
                    _ => default_answer(&req),
                };
                g.reply(&req, a);
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
    }
    assert!(samples.len() >= 20);
    for (boundary, snap) in samples {
        let mut br = restore(&g, &snap).unwrap();
        br.concede(p(1)).unwrap();
        let res = Driver::settle(&mut br, u64::MAX);
        assert!(
            matches!(res, Advance::AwaitingDecision(_) | Advance::Finished { .. }),
            "{boundary}"
        );
        assert_replay_eq(&br);
    }
}
