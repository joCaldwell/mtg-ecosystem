use super::*;

fn depart(g: &mut Game, seat: u8) {
    g.concede(p(seat)).unwrap();
    assert!(!matches!(g.advance(Budget::new(1)), Advance::Fault(_)));
}

#[test]
fn departure_revalidates_pending_priority_casts_without_losing_the_journal() {
    let prep = FixtureCatalog::Base.admit(ScenarioConfig::land_return());
    for dep in [1, 2, 3] {
        let mut g = Game::with_trace(prep.clone(), TraceMode::Detailed);
        let orig = g.obj(1);
        Driver::cast(&mut g, c(1));
        let journal = g.journal().clone();
        g.concede(p(dep)).unwrap();
        let mut unint = g.fork();
        let expected = unint.advance(Budget::unlimited());
        let outcome = g.advance(Budget::new(1));
        assert!(g.journal() == &journal && g.object_id(c(1)) == Some(orig));
        assert!(g.zone(orig) == Some(hand(0)) && g.state.rules.stack.is_empty());
        if dep == 3 {
            let susp = Advance::Suspended {
                required_minimum: 1,
            };
            assert!(outcome == susp && g.state.rules.pending.is_some());
            let adv = g.advance(Budget::unlimited());
            let ok = matches!(adv, Advance::AwaitingDecision(d) if matches!(d.reason, Reason::Targets { .. }) && d.objects_offered().len() == 1);
            assert!(ok);
        } else {
            let out = if matches!(outcome, Advance::Suspended { .. }) {
                g.advance(Budget::unlimited())
            } else {
                outcome
            };
            let ok = matches!(out, Advance::AwaitingDecision(d) if d.player == p(0) && d.reason == Reason::Priority);
            let od = g.observe_seat(0).decision.unwrap();
            assert!(
                ok && g.state.rules.pending.is_none()
                    && od.player == p(0)
                    && od.reason == Reason::Priority
            );
        }
        assert!(g.advance(Budget::new(0)) == expected && g.state == unint.state);
        assert_eq!(g.trace(), unint.trace());
        assert_replay_eq(&g);
    }
}

#[test]
fn owner_departure_removes_owned_objects_but_retains_physical_and_player_history() {
    let mut g = base_game(ScenarioConfig::land_return());
    let orig = g.obj(2);
    depart(&mut g, 1);
    assert!(g.object_id(c(2)).is_none() && g.state.rules.cards.contains_key(&c(2)));
    let left = ProposedEvent::LeaveGame {
        object: orig,
        departing_owner: p(1),
    };
    assert!(g.trace().occurrences().any(|o| o.proposed == left));
    let moved = |o: &OccurrenceResult| {
        o.actual
            .movement
            .as_ref()
            .is_some_and(|m| m.previous == orig)
    };
    assert!(!g.trace().occurrences().any(moved));
    assert_eq!(
        g.state.rules.players[1].last_known.as_ref().unwrap().life,
        q(40)
    );
    assert_eq!(g.observe_seat(0).view.players[1].status, PlayerStatus::Left);
    assert_eq!(g.live_players(), [p(0), p(2), p(3)]);
}

#[test]
fn departure_does_not_publish_the_departed_owners_hidden_positions() {
    let build = |a, b| {
        let mut g = match_game(
            "hidden-departure",
            &[(1, 'l', a), (1, 'l', b), (1, 'b', "Island")],
        );
        g.concede(p(1)).unwrap();
        g
    };
    let (mut l, mut r) = (
        build("Forest", "Grizzly Bears"),
        build("Grizzly Bears", "Forest"),
    );
    pair_dec(&mut l, &mut r, &[0, 2, 3]);
    assert!(!l.live_players().contains(&p(1)) && l.object_id(c(2)).is_none());
    assert_recoverable((&l).into());
    assert_recoverable((&r).into());
}

#[test]
fn target_departure_reverses_only_before_proposal_finishes() {
    for boundary in 0..4 {
        let mut g = base_game(ScenarioConfig::land_return());
        let tap = g.req().activate_mana(g.obj(0));
        ans(&mut g, None, tap);
        Driver::cast(&mut g, c(1));
        assert!(matches!(g.req().reason, Reason::Targets { .. }));
        if boundary > 0 {
            let tgt = g.req().targets(vec![g.obj(2)]);
            ans(&mut g, None, tgt);
        }
        if boundary >= 2 {
            let _ = g.advance(Budget::new(1));
            assert!(matches!(g.state.rules.frame, Frame::Mana { .. }));
        }
        if boundary == 3 {
            let d = g.req();
            g.reply(&d, finish_pay(false));
            let _ = g.advance(Budget::new(1));
            assert!(matches!(g.state.rules.frame, Frame::SpendMana { .. }));
        }
        depart(&mut g, 1);
        if boundary < 2 {
            assert!(g.card_zone(1) == Some(hand(0)) && g.obj(1).incarnation == 0);
            assert!(g.mana(p(0), Color::U) == Some(q(1)) && g.state.rules.stack.is_empty());
            assert_eq!(diag_n(&g, |e| matches!(e, Event::SpellCast { .. })), 0);
        } else {
            assert!(g.card_zone(1) == Some(Zone::Stack) && g.mana(p(0), Color::U) == Some(q(1)));
            if let Advance::AwaitingDecision(d) = g.advance(Budget::unlimited())
                && matches!(d.reason, Reason::Mana { .. })
            {
                g.reply(&d, finish_pay(false));
            }
            g.complete_test_mana();
            assert_eq!(g.mana(p(0), Color::U), Some(q(0)));
            assert!(diag_n(&g, |e| matches!(e, Event::SpellCast { .. })) > 0);
            while !g.state.rules.stack.is_empty() {
                pass_n(&mut g, 1);
            }
            assert_eq!(g.card_zone(1), Some(gy(0)));
        }
        let _ = g.advance(Budget::unlimited());
        let rep = Game::replay(g.prepared.as_ref().clone(), &g.replay_journal()).unwrap();
        assert_eq!(rep.state, g.state);
    }
}

#[test]
fn queued_concessions_invalidate_queries_and_receipts_and_end_at_one_survivor() {
    let mut g = base_game(ScenarioConfig::land_return());
    let work = incomp(g.observe(p(0), Budget::new(1)));
    let req = g.decision_for(p(0)).unwrap().unwrap();
    let receipt = g.check_response(p(0), req.id, pass_ans()).unwrap();
    for s in [0, 1, 2] {
        g.concede(p(s)).unwrap();
    }
    assert!(g.concede(p(3)).is_err() && g.submit(receipt).is_err());
    assert!(g.decision_for(p(0)).unwrap().is_none());
    assert_q_rej(
        g.resume_work(work, Budget::unlimited()),
        QueryRejection::StaleOrForeignWork,
    );
    assert_q_rej(
        g.observe(p(0), Budget::unlimited()),
        QueryRejection::UnsupportedBoundary,
    );
    for _ in 0..3 {
        let _ = g.advance(Budget::new(1));
    }
    assert_eq!(
        g.advance(Budget::new(0)),
        Advance::Finished { winner: p(3) }
    );
    assert!(g.concede(p(3)).is_err() && g.live_players() == [p(3)]);
    let prep = g.prepared.as_ref().clone();
    let mut j = g.replay_journal();
    assert_eq!(Game::replay(prep.clone(), &j).unwrap().state, g.state);
    j.concessions.swap(0, 1);
    assert_ne!(Game::replay(prep.clone(), &j).unwrap().state, g.state);
    j.concessions[0].boundary = 99;
    assert!(Game::replay(prep, &j).is_err());
}

#[test]
fn commander_and_departure_metadata_cannot_be_forged_in_rehashed_snapshots() {
    let mut g = base_game(ScenarioConfig::commander_foundation());
    depart(&mut g, 0);
    let muts: [fn(&mut Snapshot); 4] = [
        |s| {
            let rec = s.state.rules.commanders.records.get_mut(&c(3)).unwrap();
            rec.command_casts.insert(p(0), q(1));
        },
        |s| s.state.rules.players[0].last_known.as_mut().unwrap().life = q(1),
        |s| s.state.rules.original_seating.swap(1, 2),
        |s| s.state.rules.pending_concessions.push(p(0)),
    ];
    reject_forged_snaps(&g, &muts);
    let mut ledger = base_game(ScenarioConfig::commander_foundation())
        .commander_ledger()
        .clone();
    let big: Quantity = "18446744073709551616".parse().unwrap();
    let rec = ledger.records.get_mut(&c(3)).unwrap();
    rec.command_casts.insert(p(0), big);
    assert_eq!(
        ledger.tax(c(3), p(0)).unwrap().to_string(),
        "36893488147419103232"
    );
}
