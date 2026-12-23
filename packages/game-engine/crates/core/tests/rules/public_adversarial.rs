//! Public-API adversarial and closed-pool admission proofs using `crate::support` only.
use crate::support::{
    Fixture, cmd, complete, finish_pay, fixture_catalog, gy, hand, lib, observe, pass_default,
    pick, q, request, settle_budget, submit,
};
use mtg_contracts::{Catalog, Color, Definition, Instruction, Quantity};
use mtg_core::{
    CardId as C, Flag::*, PlayerId as P, QueryRejection::*, TurnStep::*, Zone::Battlefield, *,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const ISAMARU: &str = "cfb756dd-6fe1-430a-8f04-8b10cac62a86";
fn visible_controller(o: &VisibleObject) -> PlayerId {
    o.controller
}
fn action_scenario(config: ScenarioConfig) -> Prepared {
    Prepared::admit(fixture_catalog(Fixture::Action).clone(), config).unwrap()
}
fn settle(g: &mut Game) -> Advance {
    g.advance(Budget::unlimited())
}
fn input(g: &mut Game, response: Answer) {
    let finish = matches!(
        response,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    );
    submit(g, response);
    if finish
        && let Advance::AwaitingDecision(r) = settle(g)
        && let QueryResult::Complete(QueryValue::Decision(Some(Decision {
            id: token,
            shape:
                Shape::Pay {
                    cost,
                    pool:
                        ManaPool {
                            unrestricted: mut pool,
                            ..
                        },
                    ..
                },
            reason: Reason::SpendMana { .. },
            ..
        }))) = g.player_decision_for(r.player, Budget::unlimited())
    {
        let mut spend = BTreeMap::<_, Quantity>::new();
        for c in cost.colored {
            pool.get_mut(&c).unwrap().subtract(&q(1));
            spend.entry(c).or_default().add(&q(1));
        }
        let mut rem = cost.generic;
        for (c, n) in pool {
            let a = std::cmp::min(n, rem.clone());
            if a > Quantity::zero() {
                spend.entry(c).or_default().add(&a);
                rem.subtract(&a);
            }
        }
        assert_eq!(rem, Quantity::zero());
        let ans = Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: spend,
            },
        };
        let QueryResult::Complete(QueryValue::Validated(rcpt)) =
            g.check_player_response(r.player, token, ans, Budget::unlimited())
        else {
            panic!("spend rejected")
        };
        g.submit(rcpt).unwrap();
    }
    await_dec(settle(g));
}
fn replay_equal(g: &Game, prepared: &Prepared, mode: TraceMode) {
    let r = Game::replay_with_trace(prepared.clone(), &g.replay_journal(), mode).unwrap();
    assert_eq!(r.state_digest().unwrap(), g.state_digest().unwrap());
}
fn reject(g: &Game, actor: PlayerId, token: DecisionToken, response: Answer) {
    let before = g.snapshot().unwrap();
    let mut r = g.check_player_response(actor, token, response, Budget::new(0));
    for _ in 0..2000 {
        match r {
            QueryResult::Rejected(_) => return assert_eq!(before, g.snapshot().unwrap()),
            QueryResult::Incomplete { work, .. } => r = g.resume_work(work, Budget::new(1)),
            QueryResult::Complete(_) => panic!("illegal response accepted"),
        }
    }
    panic!("rejection did not finish")
}
fn zone_of(g: &Game, card: u32) -> Option<Zone> {
    g.zone(g.object_id(C(card)).unwrap())
}
fn tax(g: &Game, card: u32, s: u8) -> Quantity {
    g.commander_ledger().tax(C(card), P(s)).unwrap()
}
fn def<'a>(cat: &'a mut Catalog, pre: &str) -> &'a mut Definition {
    let defs = &mut cat.definitions;
    defs.iter_mut().find(|d| d.name.starts_with(pre)).unwrap()
}
fn pow_def(cat: &mut Catalog) -> &mut Definition {
    let defs = &mut cat.definitions;
    defs.iter_mut()
        .find(|d| d.characteristics.power.is_some())
        .unwrap()
}
fn await_dec(adv: Advance) {
    assert!(matches!(adv, Advance::AwaitingDecision(_)));
}
fn vd_in(g: &mut Game, f: impl FnOnce(Decision<Viewer>) -> Answer) {
    let a = f(g.next_test_viewer_decision());
    input(g, a);
}
fn find_obj(g: &Game, v: u8, f: impl Fn(&VisibleObject) -> bool) -> ObjectHandle {
    let objs = observe(g, P(v)).view.objects;
    objs.into_iter().find(f).unwrap().handle
}
fn tap_land(g: &mut Game, s: u8) {
    let ok = |o: &VisibleObject| {
        visible_controller(o) == P(s)
            && o.zone == Battlefield
            && !o.tapped
            && o.oracle_id != ISAMARU
    };
    let h = find_obj(g, s, ok);
    vd_in(g, |d| d.activate_mana(h));
}
fn cast_h(g: &mut Game, card: ObjectHandle) {
    let action = Action::Cast { card };
    vd_in(g, |d| d.select(Candidate::Action { action }));
}
fn flag_a(g: &Game, flag: Flag) -> Answer {
    let d = g.next_test_viewer_decision();
    d.select(Candidate::Flag { flag })
}
fn pick_flag(g: &mut Game, flag: Flag) {
    vd_in(g, |d| d.select(Candidate::Flag { flag }));
}
fn pass_n(g: &mut Game, n: usize) {
    (0..n).for_each(|_| input(g, pick(0)));
}
fn until(g: &mut Game, want: impl Fn(&Game, &Decision<Viewer>) -> bool) -> Decision<Viewer> {
    for _ in 0..250 {
        let req = request(g).1;
        if want(g, &req) {
            return req;
        }
        input(g, pass_default(&req));
    }
    panic!("boundary not reached")
}
fn state_json(g: &Game) -> Value {
    serde_json::from_str::<Value>(&g.snapshot().unwrap()).unwrap()["state"].clone()
}
fn lib_order(g: &Game, s: u8) -> Vec<CardId> {
    serde_json::from_value(state_json(g)["libraries"][s.to_string()].clone()).unwrap()
}
fn reject_forged(prep: &Prepared, snap: &str, f: impl FnOnce(&mut Value)) {
    let mut v: Value = serde_json::from_str(snap).unwrap();
    f(&mut v);
    v["state_sha256"] = mtg_contracts::digest(&v["state"]).unwrap().into();
    let raw = serde_json::to_string(&v).unwrap();
    let res = std::panic::catch_unwind(|| Game::restore(prep.clone(), &raw));
    assert!(res.is_ok() && res.unwrap().is_err());
}
fn assert_restore(g: &Game, prep: &Prepared) {
    let r = Game::restore(prep.clone(), &g.snapshot().unwrap()).unwrap();
    assert_eq!(r.state_digest().unwrap(), g.state_digest().unwrap());
}
fn match_cfg() -> MatchConfig {
    MatchConfig::for_profile("commander-foundations-v1", [17; 32], P(2)).unwrap()
}
fn match_in(g: &mut Game, f: impl FnOnce(Decision<Viewer>) -> Answer) {
    let a = f(g.next_test_viewer_decision());
    submit(g, a);
    await_dec(settle_budget(g, 1));
}
fn match_flag(g: &mut Game, flag: Flag) {
    match_in(g, |d| d.select(Candidate::Flag { flag }));
}

#[test]
fn structural_ir_validity_never_substitutes_for_definition_or_setup_admission() {
    let base = fixture_catalog(Fixture::Action);
    let check_cat = |cfg: &ScenarioConfig, m: fn(&mut Catalog)| {
        let mut cat = base.clone();
        m(&mut cat);
        cat.validate().unwrap();
        assert!(Prepared::admit(cat, cfg.clone()).is_err());
    };
    let cmd_muts: [fn(&mut Catalog); 6] = [
        |x| def(x, "Plains").name.push_str(" renamed"),
        |x| def(x, "Plains").characteristics.color_identity = vec![Color::U],
        |x| def(x, "Isamaru").characteristics.mana_cost.generic = q(2),
        |x| def(x, "Isamaru").characteristics.mana_cost.colored = vec![Color::U],
        |x| def(x, "Isamaru").characteristics.power = Some(q(3)),
        |x| def(x, "Plains").provenance.source_index += 1,
    ];
    let cfgs1 = [
        ScenarioConfig::command_casting(),
        ScenarioConfig::commander_lifecycle(),
        ScenarioConfig::commander_exile(),
    ];
    for cfg in cfgs1 {
        cmd_muts.into_iter().for_each(|m| check_cat(&cfg, m));
    }
    let cfg_muts: [fn(&mut ScenarioConfig); 11] = [
        |x| x.mode = Mode::CommanderMatch,
        |x| x.commanders.clear(),
        |x| x.commanders = vec![C(999)],
        |x| x.commanders.push(C(1)),
        |x| x.cards[1].oracle_id = "b2c6aa39-2d2a-459c-a555-fb48ba993373".into(),
        |x| x.cards[1].oracle_id = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6".into(),
        |x| x.cards[0].owner = P(2),
        |x| x.cards[0].zone = Zone::Exile,
        |x| x.cards[0].id = C(999),
        |x| x.cards.push(x.cards[1].clone()),
        |x| x.cards.reverse(),
    ];
    let cat_muts: [fn(&mut Catalog); 3] = [
        |x| x.definitions.last_mut().unwrap().provenance.source_index += 1,
        |x| pow_def(x).characteristics.power = Some(q(7)),
        |x| pow_def(x).characteristics.mana_cost.generic = q(0),
    ];
    let cfgs2 = [
        ScenarioConfig::commander_damage(),
        ScenarioConfig::commander_damage_borrowed(),
        ScenarioConfig::commander_library(),
    ];
    for cfg in cfgs2 {
        for m in cfg_muts {
            let mut bad = cfg.clone();
            m(&mut bad);
            assert!(bad == cfg || Prepared::admit(base.clone(), bad).is_err());
        }
        cat_muts.into_iter().for_each(|m| check_cat(&cfg, m));
    }
    check_cat(&ScenarioConfig::commander_library(), |x| {
        let ebb = def(x, "Time Ebb");
        let dst = mtg_contracts::kir::Destination::OwnerHand;
        ebb.spell.as_mut().unwrap().instructions = vec![Instruction::move_target(0, dst, 0)];
        ebb.capabilities = ebb.requirements();
    });
}

#[test]
fn complete_declarations_reject_duplicates_foreign_defenders_and_stale_tokens() {
    let base = fixture_catalog(Fixture::Base).clone();
    let mut g = Game::new(Prepared::admit(base, ScenarioConfig::combat_interactions()).unwrap());
    let handle = |g: &Game, v: u8, ctrl: u8, idx: usize| {
        let objs = observe(g, P(v)).view.objects;
        let f = |o: &VisibleObject| visible_controller(o) == P(ctrl) && o.zone == Battlefield;
        objs.into_iter().filter(f).nth(idx).unwrap().handle
    };
    let req = until(&mut g, |_, r| r.reason == Reason::Attackers);
    let (actor, atks, tok) = (req.player, req.subjects(), req.id);
    let vd = g.next_test_viewer_decision();
    let a0 = atks[0].clone();
    for bad in [
        vec![(a0.clone(), P(0))],
        vec![(a0.clone(), P(4))],
        vec![(a0.clone(), P(1)), (a0.clone(), P(2))],
        vec![(ObjectHandle("unseen-object".into()), P(1))],
        vec![(handle(&g, 0, 1, 0), P(1))],
    ] {
        reject(&g, actor, tok.clone(), vd.attack(bad));
    }
    reject(&g, P(1), tok.clone(), vd.attack(vec![]));
    let ok = vec![(a0, P(1)), (atks[1].clone(), P(2))];
    input(&mut g, vd.attack(ok));
    reject(&g, actor, tok, vd.attack(vec![]));
    let req = until(&mut g, |_, r| r.reason == Reason::Blockers);
    let (actor, cands, atks, tok) = (req.player, req.subjects(), req.allowed_objects(), req.id);
    assert!(actor == P(1) && atks.len() == 1);
    let vd = g.next_test_viewer_decision();
    let (c0, a0) = (cands[0].clone(), atks[0].clone());
    for bad in [
        vec![(c0.clone(), handle(&g, 1, 0, 1))],
        vec![(c0.clone(), a0.clone()), (c0, a0.clone())],
        vec![(handle(&g, 1, 2, 0), a0)],
    ] {
        reject(&g, actor, tok.clone(), vd.block(bad));
    }
    reject(&g, actor, tok, pick(0));
    input(&mut g, vd.block(vec![]));
    assert_eq!(request(&g).0, P(2));
}

#[test]
fn ordered_draws_and_cleanup_discard_preserve_hidden_information() {
    let base = fixture_catalog(Fixture::Base).clone();
    let mut g = Game::new(Prepared::admit(base, ScenarioConfig::combat_game()).unwrap());
    let mut discarded = false;
    for _ in 0..350 {
        await_dec(settle_budget(&mut g, 1));
        let (actor, req) = request(&g);
        for v in g.live_players() {
            let ok = |o: &VisibleObject| {
                !matches!(o.zone, Zone::Library { .. })
                    && !matches!(o.zone, Zone::Hand { owner } if owner != v)
            };
            assert!(observe(&g, v).view.objects.iter().all(ok));
        }
        if req.reason == Reason::Discard {
            let cands = req.objects_offered();
            assert!(actor == P(3) && req.required_count() == 2 && cands.len() == 9);
            let vd = g.next_test_viewer_decision();
            let is_fgn = |o: &VisibleObject| visible_controller(o) == P(0) && o.zone == Battlefield;
            let fgn = find_obj(&g, 3, is_fgn);
            let x = cands[0].clone();
            for objs in [
                vec![],
                vec![x.clone()],
                vec![x.clone(), x.clone()],
                vec![x, fgn],
            ] {
                reject(&g, actor, req.id.clone(), vd.pick_objects(objs));
            }
            discarded = true;
        }
        if g.turn().number == 5 && g.turn().step == PrecombatMain {
            assert!(discarded && observe(&g, P(3)).view.players[3].hand_count == 7);
            for (card, z) in [(6, hand(0)), (4, lib(0)), (16, hand(2)), (15, lib(2))] {
                assert_eq!(zone_of(&g, card), Some(z));
            }
            return;
        }
        submit(&mut g, pass_default(&req));
    }
    panic!("turn 5 not reached")
}

#[test]
fn command_tax_freeze_and_departure_invalidating_accepted_return_receipts() {
    let cfgs = [
        ScenarioConfig::command_casting(),
        ScenarioConfig::commander_exile(),
    ];
    for cfg in cfgs {
        let prep = action_scenario(cfg.clone());
        let mut g = Game::new(prep.clone());
        if cfg == ScenarioConfig::command_casting() {
            settle(&mut g);
            let card = find_obj(&g, 0, |o| o.zone == cmd(0));
            cast_h(&mut g, card);
            let d = request(&g).1;
            assert!(matches!(d.reason, Reason::Mana { .. }) && tax(&g, 0, 0) == q(0));
            let pay0 = |s: &Shape| matches!(s, Shape::Pay { cost, .. } if cost.generic == q(0) && cost.colored == [Color::W]);
            assert!(pay0(&d.shape));
            let ann = g.snapshot().unwrap();
            assert!(Game::restore(prep.clone(), &ann).is_ok());
            reject_forged(&prep, &ann, |v| {
                v["state"]["stack"][0]["payment"]["total"]["generic"] = "2".into()
            });
            let fh = json!({"zone": "hand", "owner": 0});
            reject_forged(&prep, &ann, |v| v["state"]["stack"][0]["cast"]["from"] = fh);
            tap_land(&mut g, 0);
            input(&mut g, finish_pay(false));
            assert!(request(&g).1.reason == Reason::Priority && tax(&g, 0, 0) == q(2));
            let done = g.snapshot().unwrap();
            assert!(Game::restore(prep.clone(), &done).is_ok());
            let v: Value = serde_json::from_str(&done).unwrap();
            let s0 = &v["state"]["stack"][0];
            assert!(
                s0["payment"]["total"]["generic"] == "0" && s0["payment"]["paid"]["generic"] == "0"
            );
            reject_forged(&prep, &done, |v| {
                v["state"]["stack"][0]["payment"]["total"]["generic"] = "2".into();
                v["state"]["stack"][0]["payment"]["paid"]["generic"] = "2".into();
            });
            pass_n(&mut g, 5);
            tap_land(&mut g, 1);
            let sp = find_obj(&g, 1, |o| o.zone == hand(1));
            cast_h(&mut g, sp);
            let cands = request(&g).1.objects_offered();
            vd_in(&mut g, |d| d.targets(cands));
            input(&mut g, finish_pay(true));
            pass_n(&mut g, 4);
        } else {
            g.concede(P(1)).unwrap();
            await_dec(settle(&mut g));
        }
        let (owner, req) = request(&g);
        assert!(owner == P(0) && matches!(req.reason, Reason::CommanderReturn { .. }));
        let res = g.check_player_response(owner, req.id, flag_a(&g, CommandZone), Budget::new(0));
        let QueryValue::Validated(receipt) = complete(&g, res) else {
            panic!()
        };
        g.concede(owner).unwrap();
        assert!(g.submit(receipt).is_err());
        await_dec(settle(&mut g));
        assert!(g.object_id(C(0)).is_none());
        assert_eq!(g.commander_ledger().history(C(0)).unwrap().owner, owner);
        replay_equal(&g, &prep, TraceMode::Detailed);
    }
}

#[test]
fn lethal_damage_graveyard_return_uses_a_separate_wave_and_decline_is_one_shot() {
    let prep = action_scenario(ScenarioConfig::commander_lifecycle());
    let mut g = Game::new(prep.clone());
    let atk = until(&mut g, |_, r| r.reason == Reason::Attackers).subjects();
    assert_eq!(atk.len(), 1);
    vd_in(&mut g, |d| d.attack(vec![(atk[0].clone(), P(1))]));
    let blk = until(&mut g, |_, r| r.reason == Reason::Blockers);
    let pair = vec![(blk.subjects()[0].clone(), blk.allowed_objects()[0].clone())];
    vd_in(&mut g, |d| d.block(pair));
    let is_ret =
        |_: &Game, r: &Decision<Viewer>| matches!(r.reason, Reason::CommanderReturn { .. });
    until(&mut g, is_ret);
    assert_eq!(zone_of(&g, 0), Some(gy(0)));
    assert_eq!(zone_of(&g, 14), Some(gy(1)));
    assert_eq!(g.object_id(C(0)).unwrap().incarnation, 1);
    for to_cmd in [false, true] {
        let mut br = g.fork();
        pick_flag(&mut br, if to_cmd { CommandZone } else { Destination });
        let inc = if to_cmd { 2 } else { 1 };
        assert_eq!(br.object_id(C(0)).unwrap().incarnation, inc);
        assert_eq!(zone_of(&br, 0), Some(if to_cmd { cmd(0) } else { gy(0) }));
        assert!(zone_of(&br, 14) == Some(gy(1)) && request(&br).1.reason == Reason::Priority);
        tap_land(&mut br, 0);
        assert!(request(&br).1.reason == Reason::Priority && tax(&br, 0, 0) == q(0));
        replay_equal(&br, &prep, TraceMode::Detailed);
    }
}

#[test]
fn declined_tuck_has_hidden_draw_replacement_then_exactly_one_draw_and_recast() {
    let prep = action_scenario(ScenarioConfig::commander_library());
    let mut g = Game::new(prep.clone());
    let is_isa = |o: &VisibleObject| o.oracle_id == ISAMARU && o.zone == Battlefield;
    let old = find_obj(&g, 1, is_isa);
    let desig = observe(&g, P(1)).view.commanders[0].designation.clone();
    let card = find_obj(&g, 0, |o| o.zone == hand(0));
    cast_h(&mut g, card);
    let tgt = find_obj(&g, 0, is_isa);
    vd_in(&mut g, |d| d.targets(vec![tgt]));
    (0..3).for_each(|_| tap_land(&mut g, 0));
    input(&mut g, finish_pay(true));
    pass_n(&mut g, 4);
    let (owner, top) = request(&g);
    let to_lib = matches!(&top.reason, Reason::CommanderReturn { object: Some(h), designation, destination, .. } if *h == old && *designation == desig && *destination == lib(1));
    assert!(owner == P(1) && to_lib);
    let mut tuck = g.fork();
    pick_flag(&mut tuck, CommandZone);
    assert!(lib_order(&tuck, 1) == [C(10), C(11)] && zone_of(&tuck, 4) == Some(cmd(1)));
    pick_flag(&mut g, Destination);
    assert_eq!(lib_order(&g, 1), [C(4), C(10), C(11)]);
    let is_hr = |_: &Game, r: &Decision<Viewer>| {
        matches!(
            r.reason,
            Reason::CommanderReturn {
                destination: Zone::Hand { .. },
                ..
            }
        )
    };
    let req = until(&mut g, is_hr);
    assert!(g.turn().step == Draw && request(&g).0 == P(1));
    let tok = req.id;
    let ok_r = matches!(&req.reason, Reason::CommanderReturn { object: None, designation, .. } if *designation == desig);
    assert!(ok_r);
    for v in g.live_players() {
        let view = observe(&g, v).view;
        let ok = |o: &VisibleObject| {
            !matches!(o.zone, Zone::Library { .. }) && o.oracle_id != ISAMARU && o.handle != old
        };
        let hidden = view.objects.iter().all(ok) && view.priority.is_none();
        assert!(hidden && view.players[1].library_count == 3);
    }
    [0, 2, 3]
        .into_iter()
        .for_each(|s| reject(&g, P(s), tok.clone(), flag_a(&g, CommandZone)));
    reject(&g, P(1), tok.clone(), pick(u32::MAX));
    for to_cmd in [false, true] {
        let mut br = g.fork();
        let f = if to_cmd { CommandZone } else { Destination };
        pick_flag(&mut br, f);
        assert_eq!(lib_order(&br, 1), [C(10), C(11)]);
        assert_eq!(zone_of(&br, 4), Some(if to_cmd { cmd(1) } else { hand(1) }));
        assert_eq!(br.object_id(C(4)).unwrap().incarnation, 2);
        for v in br.live_players() {
            let seen = observe(&br, v)
                .view
                .objects
                .iter()
                .any(|o| o.oracle_id == ISAMARU);
            assert_eq!(seen, to_cmd || v == P(1));
        }
        reject(&br, P(1), tok.clone(), flag_a(&br, f));
        let p1m = |g: &Game, r: &Decision<Viewer>| {
            g.turn().step == PrecombatMain && r.player == P(1) && r.reason == Reason::Priority
        };
        until(&mut br, p1m);
        let vd = br.next_test_viewer_decision();
        let action = Action::Cast { card: old.clone() };
        reject(
            &br,
            P(1),
            request(&br).1.id,
            vd.select(Candidate::Action { action }),
        );
        let card = find_obj(&br, 1, |o| o.oracle_id == ISAMARU);
        cast_h(&mut br, card);
        assert!(matches!(&request(&br).1.shape, Shape::Pay { cost, .. } if cost.generic == q(0)));
        tap_land(&mut br, 1);
        input(&mut br, finish_pay(true));
        assert!(
            tax(&br, 4, 1) == q(if to_cmd { 2 } else { 0 }) && lib_order(&br, 1) == [C(10), C(11)]
        );
        replay_equal(&br, &prep, TraceMode::Detailed);
    }
}

#[test]
fn pod_normalization_constructs_exact_four_hundred_cards_without_scenario_overrides() {
    let cat = fixture_catalog(Fixture::Match).clone();
    let orig = match_cfg();
    let a = validate_pod(&cat, &orig).unwrap();
    let mut perm = orig.clone();
    for (seat, deck) in perm.decks.iter_mut().enumerate() {
        let nm = if seat % 2 == 0 { "Plains" } else { "Forest" };
        let d = cat.definitions.iter().find(|d| d.name == nm).unwrap();
        let oracle_id = d.oracle_id.clone();
        let cs = &mut deck.cards;
        cs.iter_mut()
            .find(|r| r.oracle_id == oracle_id)
            .unwrap()
            .count -= 10;
        let entry = DeckEntry {
            oracle_id,
            count: 10,
        };
        cs.push(entry);
        cs.reverse();
    }
    let b = validate_pod(&cat, &perm).unwrap();
    let phys = a.physical_config();
    assert_eq!(a.normalized_config(), b.normalized_config());
    assert_eq!(
        a.identity_digest("").unwrap(),
        b.identity_digest("").unwrap()
    );
    assert!(
        phys == b.physical_config() && phys.cards.len() == 400 && phys.mode == Mode::CommanderMatch
    );
    assert_eq!(phys.commanders, [C(0), C(100), C(200), C(300)]);
    let uniq: BTreeSet<_> = phys.cards.iter().map(|x| x.id).collect();
    assert_eq!(uniq.len(), 400);
    for s in 0..4 {
        let cards: Vec<_> = phys.cards.iter().filter(|x| x.owner == P(s)).collect();
        let nz = |z| cards.iter().filter(|x| x.zone == z).count();
        assert!(cards.len() == 100 && cards.iter().all(|x| x.controller == P(s)));
        assert!(nz(cmd(s)) == 1 && nz(lib(s)) == 99);
    }
    assert!(Prepared::admit(cat, phys.clone()).is_err());
}

#[test]
fn setup_determinism_views_mulligans_bottom_order_and_forgeries() {
    let cat = fixture_catalog(Fixture::Match);
    let prep = Prepared::admit_pod(cat.clone(), match_cfg()).unwrap();
    let mut a = Game::with_trace(prep.clone(), TraceMode::Off);
    let unavail = |r| matches!(r, QueryResult::Rejected(UnavailableDuringSetup));
    assert!(unavail(a.observe(P(0), Budget::new(100))));
    let sc = a.search_context(P(0), "public-sampling-seed".into(), Budget::new(100));
    assert!(unavail(sc));
    assert!(matches!(
        a.advance(Budget::new(1)),
        Advance::Suspended { .. }
    ));
    assert_restore(&a, &prep);
    let mut adv = a.advance(Budget::new(1));
    while matches!(adv, Advance::Suspended { .. }) {
        assert!(unavail(a.observe(P(0), Budget::new(1))));
        adv = a.advance(Budget::new(1));
    }
    await_dec(adv);
    let settled = |p: &Prepared| {
        let mut g = Game::with_trace(p.clone(), TraceMode::Off);
        await_dec(settle_budget(&mut g, 4096));
        g
    };
    let b = settled(&prep);
    assert!(a.state_digest().unwrap() == b.state_digest().unwrap() && request(&a).0 == P(2));
    assert_restore(&a, &prep);
    replay_equal(&a, &prep, TraceMode::Off);
    for s in 0..4 {
        let obs = observe(&a, P(s));
        let v = &obs.view;
        assert_eq!(obs.observation_version, formats::OBSERVATION_VERSION);
        assert!(v.priority.is_none() && v.commanders.len() == 4);
        let objs = &v.objects;
        let ok_o = |o: &VisibleObject| o.zone == cmd(o.owner.0) || o.zone == hand(s);
        assert!(objs.iter().all(ok_o) && objs.iter().filter(|o| o.zone == hand(s)).count() == 7);
        let ok_p = |r: &VisiblePlayer| r.hand_count == 7 && r.library_count == 92;
        assert!(v.players.iter().all(ok_p));
        let raw = serde_json::to_string(&obs).unwrap();
        let keys = ["seat_random", "match_state", "random", "seed", "libraries"];
        assert!(keys.iter().all(|k| !raw.contains(&format!("\"{k}\""))));
    }
    let snap = a.snapshot().unwrap();
    let muts: [fn(&mut Value); 6] = [
        |f| f["state"]["match_state"]["random"]["seed"][0] = json!(99),
        |f| f["state"]["match_state"]["random"]["open"] = json!({"stream": 0, "word": 1}),
        |f| f["state"]["match_state"]["random"]["seat_random"][0] = json!(1),
        |f| f["state"]["match_state"]["setup"]["players"][2]["kept"] = json!(true),
        |f| {
            let lib2 = f["state"]["libraries"]["2"].as_array_mut().unwrap();
            lib2.swap(0, 1);
        },
        |f| f["state"]["match_state"]["random"]["version"] = json!(1),
    ];
    muts.into_iter()
        .for_each(|m| reject_forged(&prep, &snap, m));
    let mut other = match_cfg();
    other.seed[0] ^= 1;
    let diff = settled(&Prepared::admit_pod(cat.clone(), other).unwrap());
    assert_ne!(state_json(&a)["libraries"], state_json(&diff)["libraries"]);

    let mut g = a.fork();
    let hlen = |g: &Game, s: PlayerId| observe(g, s).view.players[usize::from(s.0)].hand_count;
    (0..4).for_each(|i| match_flag(&mut g, if i == 0 { Mulligan } else { Keep }));
    assert!(a.snapshot().unwrap() == snap && request(&g).0 == P(2));
    match_flag(&mut g, Mulligan);
    let (actor, req) = request(&g);
    let cands = req.objects_offered();
    assert!(req.reason == Reason::BottomOpening && actor == P(2));
    assert!(req.required_count() == 1 && cands.len() == 7);
    let vd = g.next_test_viewer_decision();
    let c0 = vec![cands[0].clone()];
    reject(&g, P(3), req.id.clone(), vd.order_objects(c0.clone()));
    reject(&g, actor, req.id, vd.order_objects(vec![]));
    match_in(&mut g, |d| d.order_objects(c0));
    assert_eq!(hlen(&g, actor), 6);
    match_flag(&mut g, Mulligan);
    let req = request(&g).1;
    assert!(req.reason == Reason::BottomOpening && req.required_count() == 2);
    let cands = req.objects_offered();
    let (mut x, mut y) = (g.fork(), g.fork());
    let rev2 = vec![cands[1].clone(), cands[0].clone()];
    match_in(&mut x, |d| d.order_objects(cands[..2].to_vec()));
    match_in(&mut y, |d| d.order_objects(rev2));
    assert!(hlen(&x, actor) == 5 && hlen(&y, actor) == 5);
    let (sx, sy) = (state_json(&x), state_json(&y));
    let lx = sx["libraries"]["2"].as_array().unwrap();
    let ly = sy["libraries"]["2"].as_array().unwrap();
    let n = lx.len();
    assert!(lx[..n - 2] == ly[..n - 2] && lx[n - 2] == ly[n - 1] && lx[n - 1] == ly[n - 2]);
    [0, 1, 3]
        .into_iter()
        .for_each(|s| assert_eq!(observe(&x, P(s)), observe(&y, P(s))));
    for br in [&mut x, &mut y] {
        assert_restore(br, &prep);
        match_flag(br, Keep);
        replay_equal(br, &prep, TraceMode::Off);
    }
}
