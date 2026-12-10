use super::*;
use Flag::*;

fn action_game(cfg: ScenarioConfig) -> Game {
    Game::new(FixtureCatalog::Action.admit(cfg))
}
fn tax(g: &Game, card: u32, seat: u8) -> Quantity {
    g.commander_ledger().tax(c(card), p(seat)).unwrap()
}

#[test]
fn command_casts_charge_exact_tax_failed_cast_reverses_and_forgeries_reject() {
    let mut g = action_game(ScenarioConfig::command_casting());
    let orig = g.obj(0);
    Driver::cast(&mut g, c(0));
    let pay_ok = |s: &Shape, n: i64| matches!(s, Shape::Pay { cost, .. } if cost.generic == q(n) && cost.colored == [Color::W]);
    assert!(pay_ok(&g.req().shape, 0));
    ans(&mut g, None, finish_pay(true));
    g.req();
    assert!(
        g.object_id(c(0)) == Some(orig) && g.card_zone(0) == Some(cmd(0)) && tax(&g, 0, 0) == q(0)
    );

    g.play_spell(0).pay(&[1]).to_priority();
    assert_eq!(tax(&g, 0, 0), q(2));
    pass_round(&mut g);
    Driver::pass(&mut g);
    let cmdr = g.obj(0);
    g.play_spell(7)
        .targets(vec![TargetEntity::Object { object: cmdr }])
        .pay(&[6])
        .to_priority();
    pass_round(&mut g);
    let d = g.req();
    assert!(
        d.player == p(0)
            && matches!(d.reason, Reason::CommanderReturn { destination, .. } if destination == hand(0))
    );
    let smuts: [fn(&mut Snapshot); 2] = [
        |s| {
            let rec = s.state.rules.commanders.records.get_mut(&c(0)).unwrap();
            rec.command_casts.insert(p(0), q(20));
        },
        |s| {
            let o = s.state.rules.objects[&c(0)].id;
            s.state.rules.commander_returns.insert(o);
        },
    ];
    reject_forged_snaps(&g, &smuts);
    let jmuts: [fn(&mut serde_json::Value); 2] = [
        |v| {
            let r = &mut v["state"]["frame"]["order"]["request"];
            assert!(r["choice"]["offer"]["commander_consent"] == true && r["chooser"] == 0);
            r["chooser"] = 2.into();
        },
        |v| v["state"]["frames"][0]["frame"]["cursor"] = 1.into(),
    ];
    reject_forged_json(&g, &jmuts);

    pick_flag(&mut g, CommandZone);
    g.req();
    let returned = g.obj(0);
    Driver::cast(&mut g, c(0));
    assert!(pay_ok(&g.req().shape, 2));
    Driver::pay(&mut g, &[2]);
    g.req();
    assert!(g.object_id(c(0)) == Some(returned) && !g.state.rules.objects[&c(2)].tapped);
    assert_eq!(tax(&g, 0, 0), q(2));
    g.play_spell(0).pay(&[2, 3, 4]).to_priority();
    assert!(tax(&g, 0, 0) == q(4) && g.top().unwrap().paid.as_ref().unwrap().generic == q(2));
    pass_round(&mut g);
}

#[test]
fn lethal_combat_enters_graveyard_then_fresh_sba_choice_is_consumed_once() {
    let mut g = action_game(ScenarioConfig::commander_lifecycle());
    let d = g.pass_until(|_, d| d.reason == Reason::Attackers);
    let cmdr = g.obj(0);
    g.reply(&d, d.attack(vec![(cmdr, p(1))]));
    let d = g.pass_until(|_, d| d.reason == Reason::Blockers);
    let blk = g.obj(14);
    g.reply(&d, d.block(vec![(blk, cmdr)]));
    g.pass_until(|_, d| matches!(d.reason, Reason::CommanderReturn { .. }));
    let (dc, db) = (g.obj(0), g.obj(14));
    let r = &g.state.rules;
    assert!(g.card_zone(0) == Some(gy(0)) && g.card_zone(14) == Some(gy(1)));
    assert!(r.graveyards[0] == [dc] && r.graveyards[1] == [db] && r.commander_returns.is_empty());
    for to_cmd in [true, false] {
        let mut br = g.fork();
        pick_flag(&mut br, if to_cmd { CommandZone } else { Destination });
        assert!(
            br.req().reason == Reason::Priority
                && br.card_zone(0) == Some(if to_cmd { cmd(0) } else { gy(0) })
        );
        let r = &br.state.rules;
        assert!(
            r.graveyards[0].last().copied() == (!to_cmd).then_some(dc) && r.graveyards[1] == [db]
        );
        assert_eq!(pass_n(&mut br, 1).reason, Reason::Priority);
    }
}

#[test]
fn natural_commander_damage_counts_actual_hits_and_loses_at_next_sba() {
    let cfgs = [
        ScenarioConfig::commander_damage(),
        ScenarioConfig::commander_damage_borrowed(),
    ];
    for (idx, cfg) in cfgs.into_iter().enumerate() {
        let mut g = action_game(cfg);
        let atk = p(idx as u8);
        let mut witnessed = vec![];
        for _ in 0..5000 {
            let res = g.advance(Budget::new(1));
            let hist = g.commander_ledger().history(c(0)).unwrap();
            let dmg = hist.combat_damage.get(&p(2)).cloned().unwrap_or_default();
            if dmg > q(0) && witnessed.last() != Some(&dmg) {
                witnessed.push(dmg.clone());
                assert!(g.is_live(p(2)) && g.life(2) == q(if dmg == q(18) { 22 } else { 4 }));
            }
            if !g.is_live(p(2)) {
                break;
            }
            if let Advance::AwaitingDecision(req) = res {
                let a = if req.player == atk && req.reason == Reason::Attackers {
                    req.attack(vec![(g.obj(0), p(2))])
                } else {
                    default_answer(&req)
                };
                g.reply(&req, a);
            } else {
                assert!(matches!(res, Advance::Suspended { .. }));
            }
        }
        assert!(witnessed == [q(18), q(36)] && !g.is_live(p(2)) && g.life(2) == q(4));
        let lost = |b: &CommittedBatch| {
            b.player_losses()
                .eq([(p(2), PlayerLossReason::CommanderDamage)])
        };
        assert!(g.trace().batches().any(lost));
        g.req();
        let replay = Game::replay(g.prepared.as_ref().clone(), &g.replay_journal()).unwrap();
        assert_eq!(replay.state_digest().unwrap(), g.state_digest().unwrap());
    }
}

#[test]
fn top_library_replacement_and_draw_replacement_are_separate_owner_choices() {
    let sees = |g: &Game, s: u8| {
        g.observe_seat(s)
            .view
            .objects
            .iter()
            .any(|o| o.oracle_id == ISAMARU)
    };
    let mut base = action_game(ScenarioConfig::commander_library());
    let orig = base.obj(4);
    let sp = base
        .play_spell(0)
        .targets(vec![TargetEntity::Object { object: orig }]);
    sp.pay(&[1, 2, 3]).to_priority();
    pass_round(&mut base);
    let d = base.req();
    let is_top = matches!(d.reason, Reason::CommanderReturn { object, destination, .. } if object == Some(orig) && destination == lib(1));
    assert!(d.player == p(1) && is_top);
    let own = base.observe_seat(1);
    let Reason::CommanderReturn {
        object: Some(handle),
        designation,
        ..
    } = own.decision.unwrap().reason
    else {
        panic!()
    };
    assert_eq!(designation, own.view.commanders[0].designation);

    let mut to_cmd = base.fork();
    pick_flag(&mut to_cmd, CommandZone);
    to_cmd.req();
    assert!(to_cmd.resolve_handle(p(1), &handle).is_err());
    assert!(
        to_cmd.state.rules.libraries[&p(1)] == [c(10), c(11)]
            && to_cmd.card_zone(4) == Some(cmd(1))
    );

    pick_flag(&mut base, Destination);
    base.req();
    assert!(base.resolve_handle(p(1), &handle).is_err());
    assert!(
        base.state.rules.libraries[&p(1)] == [c(4), c(10), c(11)]
            && (0..4).all(|s| !sees(&base, s))
    );
    let is_hr = |_: &Game, d: &Decision<Rules>| matches!(d.reason, Reason::CommanderReturn { destination, .. } if destination == hand(1));
    base.pass_until(is_hr);
    let seen = base.observe_seat(1);
    let r = seen.decision.unwrap().reason;
    let ok = matches!(r, Reason::CommanderReturn { object: None, designation: d2, destination, .. } if d2 == designation && destination == hand(1));
    assert!(ok && seen.view.players[1].library_count == 3 && seen.view.priority.is_none());
    assert!((0..4).all(|s| !sees(&base, s)));
}

#[test]
fn commander_and_life_loss_candidates_commit_one_simultaneous_wave() {
    let mut g = action_game(ScenarioConfig::commander_damage());
    let src = g.obj(0);
    let oid = g.definition(src.card).unwrap().oracle_id.clone();
    let defs = &mut Arc::make_mut(&mut Arc::make_mut(&mut g.prepared).catalog).definitions;
    defs.iter_mut()
        .find(|d| d.oracle_id == oid)
        .unwrap()
        .characteristics
        .power = Some(q(21));
    let hit = dmg_occ(src, 0, DamageRecipient::Player { player: p(1) }, 21);
    g.commit_combat_damage(vec![hit]).unwrap();
    g.state.rules.players[2].life = q(0);
    g.state.rules.players[3].failed_draw = true;
    g.stabilize().unwrap();
    assert_eq!(
        g.advance(Budget::new(1)),
        Advance::Finished { winner: p(0) }
    );
    let has_loss = |b: &&CommittedBatch| b.player_losses().next().is_some();
    let waves: Vec<_> = g.trace().batches().filter(has_loss).collect();
    assert!(waves.len() == 1 && waves[0].cause == BatchCause::StateBased);
    let want = [
        (p(1), PlayerLossReason::CommanderDamage),
        (p(2), PlayerLossReason::Life),
        (p(3), PlayerLossReason::FailedDraw),
    ];
    assert!(waves[0].player_losses().eq(want));
    let cd = CommanderDamageBefore {
        commander: c(0),
        recipient: p(1),
        previous: q(21),
    };
    assert_eq!(waves[0].before.commander_damage, [cd]);
    assert_eq!(diag_n(&g, |e| matches!(e, Event::GameWon { .. })), 1);
}
