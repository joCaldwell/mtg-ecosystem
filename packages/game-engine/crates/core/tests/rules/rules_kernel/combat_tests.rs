use super::*;
use crate::support::gy;

const ALL: &[u8] = &[0, 1, 2, 3];
fn mill_ev(g: &Game, seat: u8, n: i64) -> ProposedEvent {
    let cards = g.library_prefix(p(seat), &q(n)).unwrap();
    ProposedEvent::Mill {
        player: p(seat),
        count: q(n),
        cards,
    }
}
fn fix_sim(g: &mut Game, occurrences: Vec<ProposedEvent>) -> CommittedBatch {
    let grp = EventGroup::Simultaneous { occurrences };
    g.commit_batch(BatchCause::Fixture, grp).unwrap()
}

#[test]
fn sba_losses_damage_aggregation_and_cleanup_repeat_contracts() {
    let base = base_game(ScenarioConfig::combat_interactions());

    let mut g = base.fork();
    for pl in &mut g.state.rules.players {
        pl.life = q(0);
    }
    g.stabilize().unwrap();
    let susp = Advance::Suspended {
        required_minimum: 1,
    };
    assert_eq!(g.advance(Budget::new(0)), susp);
    assert!(g.advance(Budget::new(1)) == Advance::Draw && g.live_players().is_empty());
    assert_eq!(diag_n(&g, |e| matches!(e, Event::GameWon { .. })), 0);
    assert_eq!(diag_n(&g, |e| matches!(e, Event::GameDrawn)), 1);

    let mut g = base.fork();
    g.stabilize().unwrap();
    g.req();
    let draw = ProposedEvent::DrawAttempt {
        player: p(1),
        inherited: vec![],
    };
    let cause = BatchCause::DrawStep { player: p(1) };
    g.commit(draw, cause).unwrap();
    g.stabilize().unwrap();
    g.req();
    assert_eq!(g.live_players(), [p(0), p(2), p(3)]);
    let lost = |b: &CommittedBatch| b.player_losses().eq([(p(1), PlayerLossReason::FailedDraw)]);
    assert!(g.trace().batches().any(lost));

    let mut g = base.fork();
    let defs = &mut Arc::make_mut(&mut Arc::make_mut(&mut g.prepared).catalog).definitions;
    let def = defs.iter_mut().find(|d| d.oracle_id == BEARS).unwrap();
    def.characteristics.toughness = Some(q(0));
    g.stabilize().unwrap();
    g.advance(Budget::unlimited());
    let occs = || g.trace().occurrences();
    let loss_n = |r| occs().filter(|e| e.actual.creature_loss == Some(r)).count();
    assert_eq!(loss_n(CreatureLossReason::ZeroToughness), 6);
    assert_eq!(loss_n(CreatureLossReason::LethalDamage), 0);

    let mut g = base.fork();
    let (a, b, c_obj) = (g.obj(0), g.obj(3), g.obj(4));
    let kind = mtg_contracts::kir::CounterKind::MinusOneMinusOne;
    let ctr = CounterStack {
        kind,
        count: q(1),
        timestamp: 1,
    };
    obj_mut(&mut g, 3).counters = vec![ctr.clone()];
    obj_mut(&mut g, 4).counters = vec![ctr];
    let pa = DamageRecipient::Permanent { object: a };
    let pb = DamageRecipient::Permanent { object: b };
    let hits = vec![
        dmg_occ(b, 1, pa, 1),
        dmg_occ(c_obj, 1, pa, 1),
        dmg_occ(a, 0, pb, 2),
    ];
    let batch = g.commit_combat_damage(hits).unwrap();
    assert_eq!(g.current(a).unwrap().marked_damage, q(2));
    assert_eq!(g.characteristics(a).unwrap().toughness, Some(q(2)));
    assert!(batch.before.objects.iter().all(|o| o.marked_damage == q(0)));
    let res = batch.result(&[]).unwrap();
    assert_eq!(res.damage.as_ref().unwrap().results.len(), 2);
    g.stabilize().unwrap();
    g.advance(Budget::new(1));
    assert!(g.card_zone(0) == Some(gy(0)) && g.card_zone(3) == Some(gy(1)));

    let mut g = base;
    let r = &mut g.state.rules;
    r.turn.step = TurnStep::Cleanup;
    r.turn.schedule = PhaseSchedule::printed_at(TurnStep::Cleanup);
    r.frame = Frame::CleanupClear;
    r.players[1].life = q(0);
    obj_mut(&mut g, 0).marked_damage = q(1);
    let d = g.req();
    assert!(d.player == p(0) && d.reason == Reason::Priority && g.state.rules.cleanup_repeat);
    assert_eq!(g.state.rules.objects[&c(0)].marked_damage, q(0));
    let d = pass_n(&mut g, 3);
    let t = &g.state.rules.turn;
    assert!(d.player == p(2) && d.reason == Reason::Priority);
    assert!(t.number == 2 && t.step == TurnStep::Upkeep);
    let is_clean = |e: &OccurrenceResult| matches!(e.proposed, ProposedEvent::CleanupEffects);
    assert_eq!(g.trace().occurrences().filter(|e| is_clean(e)).count(), 2);
}

#[test]
fn hidden_library_order_and_opponent_hand_do_not_change_public_projection() {
    let left = base_game(ScenarioConfig::combat_game());
    let mut right = left.fork();
    lib_mut(&mut right, 0).reverse();
    let cards = Arc::make_mut(&mut right.state.rules.cards);
    let a = cards[&c(18)].oracle_id.clone();
    let b = std::mem::replace(&mut cards.get_mut(&c(19)).unwrap().oracle_id, a);
    cards.get_mut(&c(18)).unwrap().oracle_id = b;
    right.refresh_visibility().unwrap();
    assert_eq!(left.observe_seat(0), right.observe_seat(0));
}

#[test]
fn unordered_hidden_entries_keep_existing_observer_trigger_positions_private() {
    let (v, w, f) = ("Elvish Visionary", "Essence Warden", "Forest");
    let c1 = [(0, 'l', v), (0, 'l', v), (0, 'b', w), (0, 'l', f)];
    let c2 = [(0, 'l', v), (0, 'l', f), (0, 'b', w), (0, 'l', v)];
    let mut left = match_game("unordered-hidden", &c1);
    let mut right = match_game("unordered-hidden", &c2);
    let swap = |id: &CardId| c([0, 3, 2, 1][id.0 as usize]);
    *lib_mut(&mut right, 0) = left.state.rules.libraries[&p(0)].iter().map(swap).collect();
    right.refresh_visibility().unwrap();
    compare_views(&left, &right, ALL);
    for g in [&mut left, &mut right] {
        let top2 = g.library_prefix(p(0), &q(2)).unwrap();
        let occs = top2.into_iter().map(|o| mv(o, Zone::Battlefield)).collect();
        let b = fix_sim(g, occs);
        let moved = b.occurrences.iter().filter(|r| r.actual.movement.is_some());
        assert_eq!(moved.count(), 2);
        g.stabilize().unwrap();
    }
    let (a, b) = pair_dec(&mut left, &mut right, ALL);
    assert!(a.reason == Reason::OrderTriggers && b.reason == Reason::OrderTriggers);
    let ord = Answer::Order {
        order: vec![3, 2, 1, 0],
    };
    for (g, d) in [(&mut left, a), (&mut right, b)] {
        assert_eq!(d.candidates.len(), 4);
        g.reply(&d, ord.clone());
    }
    let (a, b) = pair_dec(&mut left, &mut right, ALL);
    assert!(a.reason == Reason::Priority && b.reason == Reason::Priority);
    assert_eq!(obs(&left, 0).view.stack.len(), 4);
}

#[test]
fn mill_keeps_the_known_top_and_hides_the_rest_of_a_shared_wave() {
    let (f, gb, i, sw) = ("Forest", "Grizzly Bears", "Island", "Swamp");
    let mut left = match_game(
        "partly-known-mill",
        &[(0, 'l', f), (0, 'l', gb), (0, 'l', i), (1, 'l', sw)],
    );
    let top = left.library_prefix(p(0), &q(1)).unwrap()[0];
    left.state.knowledge.visibility[2]
        .looked_library
        .insert(top);
    left.refresh_visibility().unwrap();
    let mut right = left.fork();
    lib_mut(&mut right, 0).swap(1, 2);
    right.refresh_visibility().unwrap();
    compare_views(&left, &right, ALL);
    let kp = &obs(&left, 2).view.known_library_positions;
    assert!(
        kp.len() == 1
            && kp[0].position == 1
            && obs(&left, 0).view.known_library_positions.is_empty()
    );
    for g in [&mut left, &mut right] {
        let b = fix_sim(g, vec![mill_ev(g, 0, 3), mill_ev(g, 1, 1)]);
        assert!(
            b.occurrences[0].actual.movements.len() == 3
                && b.occurrences[1].actual.movements.len() == 1
        );
        g.refresh_visibility().unwrap();
        assert!(obs(g, 2).view.known_library_positions.is_empty());
    }
    compare_views(&left, &right, ALL);
    for seat in 0..4 {
        let pls = &obs(&left, seat).view.players;
        assert!(pls[0].graveyard.len() == 3 && pls[1].graveyard.len() == 1);
        assert!(pls[2..].iter().all(|r| r.graveyard.is_empty()));
    }
}

#[test]
fn identical_copies_stay_interchangeable_after_a_public_copy_is_concealed() {
    let cat = FixtureCatalog::Match.get().clone();
    let mut b = Board::new(cat, "milled-identical-copies").seed([21; 32]);
    b = b.battlefield(0, "Forest").library_card("Forest", 0);
    let mut left = Game::new(b.empty_libraries().prepare());
    let old_h = left.handle_for(p(1), left.obj(0)).unwrap();
    let fix = |g: &mut Game, e| {
        g.commit(e, BatchCause::Fixture).unwrap();
        g.refresh_visibility().unwrap();
    };
    let conceal = |g: &mut Game, cards: &[u32]| {
        for &id in cards {
            g.commit(mv(g.obj(id), lib(0)), BatchCause::Fixture)
                .unwrap();
        }
        fix(
            g,
            ProposedEvent::ShuffleLibrary {
                player: p(0),
                except: vec![],
            },
        );
    };
    conceal(&mut left, &[0]);
    assert!(left.resolve_handle(p(1), &old_h).is_err());
    let mut right = left.fork();
    for _ in 0..2 {
        lib_mut(&mut right, 0).reverse();
        compare_views(&left, &right, ALL);
        let mut picked = Vec::new();
        for g in [&mut left, &mut right] {
            let m = mill_ev(g, 0, 2);
            fix(g, m);
            let pile = &obs(g, 1).view.players[0].graveyard;
            assert_eq!(pile.len(), 2);
            let sel = pile.last().unwrap().clone();
            let id = g.resolve_handle(p(1), &sel).unwrap();
            assert_eq!(g.zone(id), Some(gy(0)));
            picked.push((sel, id));
        }
        compare_views(&left, &right, ALL);
        assert!(picked[0].0 == picked[1].0 && picked[0].1.card != picked[1].1.card);
        for (g, (_, sel)) in [&mut left, &mut right].into_iter().zip(picked) {
            fix(g, mv(sel, Zone::Exile));
        }
        compare_views(&left, &right, ALL);
        for g in [&mut left, &mut right] {
            conceal(g, &[0, 1]);
        }
    }
}

#[test]
fn cleanup_discards_publish_the_same_set_across_private_orders() {
    let cat = FixtureCatalog::Match.get().clone();
    let mk = |h: [&str; 2]| {
        let mut b = Board::new(cat.clone(), "paired-cleanup").step(TurnStep::End);
        b = b.library_card("Forest", 1);
        for name in h.into_iter().chain(["Forest"; 7]) {
            b = b.hand(0, name);
        }
        let mut g = Game::new(b.empty_libraries().prepare());
        let d = pass_n(&mut g, 4);
        assert!(d.reason == Reason::Discard && d.player == p(0));
        g
    };
    let (mut left, mut right) = (
        mk(["Grizzly Bears", "Island"]),
        mk(["Island", "Grizzly Bears"]),
    );
    compare_views(&left, &right, &[1, 2, 3]);
    for (g, rev) in [(&mut left, false), (&mut right, true)] {
        let view = obs(g, 0);
        let find = |nm: &str| {
            let ok = |r: &&VisibleObject| {
                r.zone == hand(0) && r.names.as_deref().unwrap_or(&[]).iter().any(|n| n == nm)
            };
            view.view.objects.iter().find(ok).unwrap().handle.clone()
        };
        let mut picks = [find("Grizzly Bears"), find("Island")];
        if rev {
            picks.reverse();
        }
        crate::support::submit(g, view.decision.unwrap().pick_objects(picks.into()));
    }
    pair_dec(&mut left, &mut right, &[1, 2, 3]);
    let objs = &obs(&left, 1).view.objects;
    assert_eq!(objs.iter().filter(|r| r.zone == gy(0)).count(), 2);
    assert_recoverable((&left).into());
    assert_recoverable((&right).into());
}
