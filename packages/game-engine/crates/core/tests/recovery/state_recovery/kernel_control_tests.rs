//! Audited kernel continuations and interactive choice paths.
use super::formats_tests::{actions_scenario, cast_edict, cast_edict_at};
use super::*;
use mtg_contracts::kir::{Context, Node, Tiers, ValueKind};

fn edict_prep(f: impl FnOnce(&mut Prepared, &mut SpellProgram)) -> Prepared {
    let (mut p, mut tmp) = (actions_scenario(), actions_scenario());
    let cat = Arc::make_mut(&mut p.catalog);
    let d = cat.definitions.iter_mut().find(|d| d.name == "Cruel Edict");
    let prog = d.unwrap().spell.as_mut().unwrap();
    let mut copy = prog.clone();
    f(&mut tmp, &mut copy);
    (p.config, *prog) = (tmp.config, copy);
    p.catalog_digest = digest(cat).unwrap();
    p
}
fn spell_kir(node: &Node, p: &SpellProgram) -> Tiers {
    kir_check(
        node,
        Context::Spell,
        FunctioningZone::Stack,
        &p.targets,
        None,
    )
    .unwrap()
}
fn k_inst(node: Node) -> Vec<Instruction> {
    vec![Instruction::Kernel {
        node,
        source_block: 0,
    }]
}
fn edict_json(raw: &str, domain: TargetDomain) -> Prepared {
    let node: Node = j(raw);
    edict_prep(|_, p| {
        let bf = domain == TargetDomain::BattlefieldPermanent;
        p.targets[0].filter = bf.then(|| PermanentFilter::any().with_types([CardKind::Creature]));
        p.targets[0].domain = domain;
        spell_kir(&node, p);
        p.instructions = k_inst(node);
    })
}
fn choose_creature(g: &mut Game) {
    let d = g.req();
    assert_eq!(d.reason, Reason::ResolveObjectChoice);
    g.reply(&d, d.pick_object(d.objects_offered()[0]));
}
fn pay_zero(g: &mut Game) {
    ans(g, finish_pay(false));
    let pay = PayAnswer::Spend {
        unrestricted: BTreeMap::new(),
    };
    ans(g, Answer::Pay { pay });
}
fn run_restored(mut orig: Game, check_replay: bool, f: impl Fn(&mut Game)) {
    let prep = orig.prepared.as_ref().clone();
    let mut rest = Game::restore(prep.clone(), &orig.snapshot().unwrap()).unwrap();
    for g in [&mut orig, &mut rest] {
        f(g);
    }
    assert_eq!(orig.state_digest().unwrap(), rest.state_digest().unwrap());
    if check_replay {
        assert_eq!(orig.snapshot().unwrap(), rest.snapshot().unwrap());
        let mut rep = Game::replay(prep, &orig.replay_journal()).unwrap();
        rep.advance(Budget::unlimited());
        assert_eq!(orig.state_digest().unwrap(), rep.state_digest().unwrap());
    }
}

pub(crate) fn suspended_control() -> Game {
    let raw = r#"{"op":"kernel","node":{"seq":[{"if":{"condition":{"cond":"exists","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]}},"then":{"optional":{"chooser":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"node":{"do":{"verb":"gain_life","player":{"player":"opponents_of","of":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"amount":{"amount":"fixed","value":"2"}}}}}}},{"choose":{"var":3,"chooser":{"by":"decision","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"domain":{"domain":"objects","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]},"minimum":{"amount":"fixed","value":"1"},"maximum":{"amount":"fixed","value":"1"}},"body":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"count","set":{"set":"pool","pool":{"ref":"bound_var","id":3}}}}}}},{"unless_pays":{"payer":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"payment":{"term":"pay_life","amount":{"amount":"fixed","value":"3"}},"node":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"10"}}}}},{"unless_pays":{"payer":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"payment":{"term":"mana","cost":{"generic":{"amount":"fixed","value":"0"},"colored":[]}},"node":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"10"}}}}}]},"source_block":0}"#;
    let mut g = cast_edict(edict_prep(|_, p| p.instructions = vec![j(raw)]));
    assert!(g.req().reason == Reason::OptionalEffect && g.state.rules.frames.len() > 1);
    g.validate_state().unwrap();
    g
}

#[test]
fn nested_controls_restore_replay_and_decline_selected_branches() {
    let orig = suspended_control();
    let before = [0, 1, 2, 3].map(|s| orig.life(s));
    let mut dec = orig.fork();
    dec.answer_optional(false);
    choose_creature(&mut dec);
    dec.answer_optional(false);
    dec.answer_optional(false);
    assert_eq!(
        (dec.req().reason, dec.life(0)),
        (Reason::Priority, plus(&before[0], 21))
    );
    dec.validate_state().unwrap();

    run_restored(orig, true, |g| {
        pick_flag(g, Flag::Accept);
        choose_creature(g);
        g.validate_state().unwrap();
        for _ in 0..2 {
            pick_flag(g, Flag::Accept);
            g.validate_state().unwrap();
        }
        assert!(matches!(g.req().reason, Reason::Mana { .. }));
        let fs = &g.state.rules.frames;
        assert!(fs.iter().any(|f| matches!(f, Frame::Kernel { .. })));
        let non_k = fs.iter().filter(|f| !matches!(f, Frame::Kernel { .. }));
        let it = non_k
            .chain([&g.state.rules.frame])
            .map(stored_history::payload_charge);
        assert_eq!(g.mana_continuation_charge(), it.sum::<usize>());
        pay_zero(g);
        assert!(g.req().reason == Reason::Priority && g.state.rules.frames.is_empty());
        g.validate_state().unwrap();
        for (i, p) in g.state.rules.players.iter().enumerate() {
            assert_eq!(p.life, plus(&before[i], if i == 0 { -2 } else { 2 }));
        }
    });
}

#[test]
fn a_nested_verb_keeps_its_own_player_choice_and_returns_to_the_sequence() {
    let ch_s = r#"{"choose":{"var":3,"chooser":{"by":"decision","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"domain":{"domain":"objects","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]},"minimum":{"amount":"count","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]}},"maximum":{"amount":"count","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]}}},"body":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"count","set":{"set":"pool","pool":{"ref":"bound_var","id":3}}}}}}}"#;
    let prep = edict_prep(|_, p| {
        let Instruction::Kernel { node, .. } = &p.instructions[0];
        let next = Node::Seq(vec![node.clone(), j(ch_s)]);
        spell_kir(&next, p);
        p.instructions = k_inst(next);
    });
    let mut game = cast_edict(prep);
    let d = game.req();
    assert_eq!((&d.reason, d.player), (&Reason::Sacrifice, PlayerId(1)));
    let (cands, before) = (d.objects_offered(), game.life(0));
    game.validate_state().unwrap();
    run_restored(game, false, |g| {
        let sel = g.next_test_decision().pick_object(cands[0]);
        ans(g, sel);
        for _ in 0..64 {
            match g.advance(Budget::new(1)) {
                Advance::AwaitingDecision(d)
                    if matches!(d.reason, Reason::CommanderReturn { .. }) =>
                {
                    pick_flag(g, Flag::Destination)
                }
                Advance::Suspended { .. } => {}
                o => panic!("unexpected: {o:?}"),
            }
            if matches!(&g.state.rules.frame, Frame::Resolve { frame } if frame.cursor == 1)
                && g.state.rules.frames.is_empty()
            {
                break;
            }
        }
        let Frame::Resolve { frame } = &g.state.rules.frame else {
            panic!("resolve")
        };
        let [InstructionOutcome::Kernel { outcomes }] = frame.outcomes.as_slice() else {
            panic!()
        };
        assert!(matches!(outcomes.as_slice(), [
            InstructionOutcome::Sacrificed { player: PlayerId(1), movement: Some(m) },
            InstructionOutcome::Life { actual: Some(EventFacts { life: Some(c), .. }) }
        ] if m.previous == cands[0] && c.player == PlayerId(0) && c.amount() == 2.into()));
        assert_restorable(g);
        assert_eq!(g.life(0), plus(&before, 2));
    });
}

pub(super) fn suspended_counted_draw() -> Game {
    let raw = r#"{"op":"kernel","node":{"seq":[{"optional":{"chooser":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"node":{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"target","slot":0}},"amount":{"amount":"fixed","value":"2"}}}}},{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"target","slot":0}},"amount":{"amount":"fixed","value":"0"}}},{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"0"}}},{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"var","of":{"ref":"step_result","step":0,"role":"amount"}}}}]},"source_block":0}"#;
    let prep = edict_prep(|_, p| {
        (p.targets[0].domain, p.instructions) = (TargetDomain::AnyPlayer, vec![j(raw)]);
    });
    let mut g = cast_edict(prep);
    pick_flag(&mut g, Flag::Accept);
    let init = g.state.rules.libraries[&PlayerId(1)].len();
    for _ in 0..16 {
        susp1(&mut g);
        if g.state.rules.libraries[&PlayerId(1)].len() + 1 == init {
            return g;
        }
    }
    panic!("draw did not commit")
}

fn targeted_draw_scenario(node_json: &str, targets: u32, hidden_card: &str) -> Prepared {
    let mut cat = FixtureCatalog::Action.get().clone();
    let mut cfg = ScenarioConfig::actions();
    let hid = oracle_id(&cat, hidden_card).to_string();
    let lib1 = Zone::Library { owner: PlayerId(1) };
    for c in cfg.cards.iter_mut().filter(|c| c.zone == lib1) {
        c.oracle_id = hid.clone();
    }
    patch_def(&mut cat, "Cruel Edict", |e| {
        let p = e.spell.as_mut().unwrap();
        let mk_t = |s: u32| {
            let t = format!(
                r#"{{"slot":{s},"selection_id":"line:0:{}","chooser":"controller","stage":"announcement","domain":"any_player"}}"#,
                s + 1
            );
            j(&t)
        };
        (p.targets, p.instructions) = ((0..targets).map(mk_t).collect(), k_inst(j(node_json)));
    });
    witness_scenario(cat, cfg)
}

#[test]
fn partial_illegal_target_skips_its_draw_and_resolves_the_other() {
    let raw = r#"{"seq":[{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"target","slot":0}},"amount":{"amount":"fixed","value":"2"}}},{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"target","slot":1}},"amount":{"amount":"fixed","value":"2"}}}]}"#;
    let prep = targeted_draw_scenario(raw, 2, "Plains");
    let mut g = cast_edict_at(prep, vec![PlayerId(1), PlayerId(2)]);
    let (legal, lib) = (PlayerId(2), g.state.rules.libraries[&PlayerId(2)].clone());
    g.concede(PlayerId(1)).unwrap();
    assert_recoverable((&g).into());
    for _ in 0..32 {
        susp1(&mut g);
        if matches!(&g.state.rules.frame, Frame::Resolve { frame } if frame.cursor == 1) {
            break;
        }
    }
    let Frame::Resolve { frame } = &g.state.rules.frame else {
        panic!("draw")
    };
    assert_eq!(frame.legal_targets, [false, true]);
    let [InstructionOutcome::Kernel { outcomes }] = frame.outcomes.as_slice() else {
        panic!()
    };
    assert!(matches!(outcomes.as_slice(), [
        InstructionOutcome::Effect { actual: None },
        InstructionOutcome::DrawAttempts { player, attempted, failed }
    ] if *player == legal && *attempted == 2.into() && *failed == Quantity::zero()));
    assert_eq!(g.state.rules.libraries[&legal].as_slice(), &lib[2..]);
    assert_recoverable((&g).into());
    assert_eq!(g.req().reason, Reason::Priority);
    let mut diag = g.trace().diagnostics();
    assert!(diag.any(|e| matches!(e, Event::SpellCompleted { resolved: true, .. })));
    assert_recoverable((&g).into());
}

#[test]
fn suspended_draw_keeps_the_drawers_cards_private_across_worlds() {
    let node = r#"{"optional":{"chooser":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"node":{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"target","slot":0}},"amount":{"amount":"fixed","value":"2"}}}}}"#;
    let [mut a, mut b] =
        ["Plains", "Forest"].map(|c| cast_edict(targeted_draw_scenario(node, 1, c)));
    let (dr, vw) = (PlayerId(1), PlayerId(0));
    let obs = |g: &Game, v| observe_q(g, v, u64::MAX, 1);
    let llen = |g: &Game| g.state.rules.libraries[&dr].len();
    let rec2 = |a: &Game, b: &Game| {
        assert_recoverable(a.into());
        assert_recoverable(b.into());
    };
    assert_eq!((llen(&a), llen(&b)), (2, 2));
    assert_ne!(a.state_digest().unwrap(), b.state_digest().unwrap());
    assert_eq!(Driver::request(&mut a, 1).reason, Reason::OptionalEffect);
    assert_eq!(Driver::request(&mut b, 1).reason, Reason::OptionalEffect);
    assert!(obs(&a, vw) == obs(&b, vw) && obs(&a, vw).decision.is_some());
    rec2(&a, &b);
    pick_flag(&mut a, Flag::Accept);
    pick_flag(&mut b, Flag::Accept);
    for rem in [1, 0] {
        for _ in 0..16 {
            susp1(&mut a);
            susp1(&mut b);
            assert_eq!(obs(&a, vw), obs(&b, vw));
            if llen(&a) == rem {
                break;
            }
        }
        assert_eq!((llen(&a), llen(&b)), (rem, rem));
        assert_ne!(obs(&a, dr), obs(&b, dr));
        rec2(&a, &b);
    }
    assert_eq!(
        (a.req().reason, b.req().reason),
        (Reason::Priority, Reason::Priority)
    );
    assert_eq!(obs(&a, vw), obs(&b, vw));
    rec2(&a, &b);
}

#[test]
fn if_pays_performs_only_once_paid_and_restores_at_the_offer() {
    let raw = r#"{"seq":[{"if_pays":{"payer":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"payment":{"term":"pay_life","amount":{"amount":"fixed","value":"3"}},"node":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"10"}}}}},{"if_pays":{"payer":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"payment":{"term":"mana","cost":{"generic":{"amount":"fixed","value":"0"},"colored":[]}},"node":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"5"}}}}}]}"#;
    let node: Node = j(raw);
    let prep = edict_prep(|_, p| {
        assert_eq!(spell_kir(&node, p), Tiers::EXECUTES);
        p.instructions = k_inst(node);
    });
    let mut orig = cast_edict(prep);
    assert_eq!(orig.req().reason, Reason::OptionalEffect);
    orig.validate_state().unwrap();
    let before = orig.life(0);
    run_restored(orig, true, |g| {
        for _ in 0..2 {
            pick_flag(g, Flag::Accept);
            g.validate_state().unwrap();
        }
        pay_zero(g);
        assert!(g.req().reason == Reason::Priority && g.state.rules.frames.is_empty());
        g.validate_state().unwrap();
        assert_eq!(g.life(0), plus(&before, 12));
    });
}

#[test]
fn a_suspended_set_move_restores_when_its_set_would_now_differ() {
    let mv = r#"{"do":{"verb":"move","what":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]},"to":{"to":"owner_hand"}}}"#;
    let mut g = cast_edict(edict_json(mv, TargetDomain::OpponentPlayer));
    assert!(matches!(g.req().reason, Reason::CommanderReturn { .. }));
    let bears = serde_json::to_value(g.obj(1)).unwrap();
    let raw = rehash_json(&g.snapshot().unwrap(), |s| {
        let res = s["state"]["frame"]["order"]["resume"].as_u64().unwrap() as usize;
        let objs = s["state"]["frames"][res]["task"]["stage"]["objects"]
            .as_array_mut()
            .unwrap();
        let n = objs.len();
        objs.retain(|o| *o != bears);
        assert_eq!(objs.len() + 1, n);
    });
    let (mut rest, _) = Game::read_snapshot(g.prepared.as_ref().clone(), &raw).unwrap();
    assert!(matches!(rest.req().reason, Reason::CommanderReturn { .. }));
    pick_flag(&mut rest, Flag::CommandZone);
    assert_eq!(rest.req().reason, Reason::Priority);
    rest.validate_state().unwrap();
    let z = |c| rest.state.rules.objects[&CardId(c)].zone;
    assert_eq!(z(0), Zone::Command { owner: PlayerId(1) });
    assert_eq!(
        (z(1), z(5)),
        (Zone::Battlefield, Zone::Hand { owner: PlayerId(1) })
    );
}

pub(crate) fn suspended_computed_payment() -> Game {
    let raw = r#"{"op":"kernel","node":{"if_pays":{"payer":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"payment":{"term":"mana","cost":{"generic":{"amount":"count","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"land"},{"atom":"untapped"},{"atom":"controlled_by","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}}]}},"colored":[]}},"node":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"1"}}}}},"source_block":0}"#;
    let prep = edict_prep(|_, p| {
        (p.targets[0].domain, p.instructions) = (TargetDomain::OpponentPlayer, vec![j(raw)]);
    });
    let mut g = cast_edict(prep);
    assert_eq!(g.next_test_decision().reason, Reason::OptionalEffect);
    pick_flag(&mut g, Flag::Accept);
    let cost_of = |g: &mut Game| match g.req().shape {
        Shape::Pay { cost, .. } => cost,
        _ => panic!("missing payment price"),
    };
    let orig = cost_of(&mut g);
    assert!(orig.generic > Quantity::zero());
    let land = Driver::object(&g, 7);
    let mana = g.next_test_decision().activate_mana(land);
    ans(&mut g, mana);
    assert!(cost_of(&mut g) == orig && g.current(land).unwrap().tapped);
    g
}

fn creature_payment_game(has_creature: bool, required: bool) -> Game {
    let req = if required { r#","required":true"# } else { "" };
    let inst = format!(
        r#"{{"op":"kernel","node":{{"if_pays":{{"payer":{{"player":"is","who":{{"ref":"controller","role":"spell_controller"}}}},"payment":{{"term":"object","cost":{{"subject":"chosen","action":"sacrifice","filter":[{{"atom":"type","kind":"creature"}}],"count":1,"another":false}}}}{req},"node":{{"do":{{"verb":"gain_life","player":{{"player":"is","who":{{"ref":"controller","role":"spell_controller"}}}},"amount":{{"amount":"fixed","value":"5"}}}}}}}}}},"source_block":0}}"#
    );
    cast_edict(edict_prep(|prep, p| {
        if has_creature {
            prep.config.cards[1].controller = PlayerId(0);
        }
        p.instructions = vec![j(&inst)];
    }))
}

pub(super) fn suspended_creature_payment(required: bool) -> Game {
    let mut g = creature_payment_game(true, required);
    let exp = if required {
        Reason::Sacrifice
    } else {
        Reason::OptionalEffect
    };
    assert_eq!(g.req().reason, exp);
    g.validate_state().unwrap();
    g
}

#[test]
fn creature_payment_checks_feasibility_and_restores_the_exact_choice() {
    let mut unavail = creature_payment_game(false, false);
    let start = unavail.life(0);
    assert_eq!(
        (unavail.req().reason, unavail.life(0)),
        (Reason::Priority, start.clone())
    );
    for pay in [true, false] {
        let orig = suspended_creature_payment(false);
        let p = orig.prepared.as_ref().clone();
        let mut g = Game::restore(p, &orig.snapshot().unwrap()).unwrap();
        let ch = if pay {
            Candidate::Object { object: g.obj(1) }
        } else {
            Candidate::Flag {
                flag: Flag::Decline,
            }
        };
        pick_cand(&mut g, &ch);
        assert_eq!(g.req().reason, Reason::Priority);
        g.validate_state().unwrap();
        assert_eq!(g.life(0), plus(&start, if pay { 5 } else { 0 }));
    }
}

#[test]
fn sacrifice_siblings_read_actual_amount_objects_and_player() {
    let raw = r#"{"seq":[{"do":{"verb":"sacrifice","player":{"player":"is","who":{"ref":"target","slot":0}},"count":{"amount":"fixed","value":"1"},"what":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]}}},{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"step_result","step":0,"role":"player"}},"amount":{"amount":"var","of":{"ref":"step_result","step":0,"role":"amount"}}}},{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"count","set":{"set":"pool","pool":{"ref":"step_result","step":0,"role":"objects"}}}}}]}"#;
    let mut g = cast_edict(edict_json(raw, TargetDomain::OpponentPlayer));
    let before = [0, 1].map(|s| g.life(s));
    let req = Driver::request(&mut g, 1);
    assert_eq!((&req.reason, req.player), (&Reason::Sacrifice, PlayerId(1)));
    assert_recoverable((&g).into());
    let sac = g.obj(1);
    g.reply(&req, req.pick_object(sac));
    assert_eq!(g.req().reason, Reason::Priority);
    for (s, life) in before.into_iter().enumerate() {
        assert_eq!(g.life(s as u8), plus(&life, 1));
    }
    assert!(g.current(sac).is_err());
    assert_recoverable((&g).into());
}

#[test]
fn clause_only_exiled_result_reads_the_card_the_step_put_in_exile() {
    for (kind, matches) in [("land", true), ("creature", false)] {
        let node = format!(
            r#"{{"seq":[{{"do":{{"verb":"exile_library_top","player":{{"player":"is","who":{{"ref":"target","slot":0}}}},"amount":{{"amount":"fixed","value":"1"}}}}}},{{"if":{{"condition":{{"cond":"compare","left":{{"amount":"count","set":{{"set":"result","step":0,"filter":[{{"atom":"type","kind":"{kind}"}}],"destination":{{"zone":"exile"}}}}}},"cmp":"at_least","right":{{"amount":"fixed","value":"1"}}}},"then":{{"do":{{"verb":"gain_life","player":{{"player":"is","who":{{"ref":"controller","role":"spell_controller"}}}},"amount":{{"amount":"fixed","value":"1"}}}}}}}}}},{{"do":{{"verb":"move","what":{{"set":"live_result","step":0,"zone":"exile","filter":[]}},"to":{{"to":"owner_hand"}}}}}},{{"if":{{"condition":{{"cond":"compare","left":{{"amount":"count","set":{{"set":"result","step":0,"filter":[{{"atom":"type","kind":"{kind}"}}],"destination":{{"zone":"exile"}}}}}},"cmp":"at_least","right":{{"amount":"fixed","value":"1"}}}},"then":{{"do":{{"verb":"gain_life","player":{{"player":"is","who":{{"ref":"controller","role":"spell_controller"}}}},"amount":{{"amount":"fixed","value":"10"}}}}}}}}}}]}}"#
        );
        let prep = edict_json(&node, TargetDomain::AnyPlayer);
        let digs = [1, u64::MAX].map(|q| {
            let mut g = cast_edict(prep.clone());
            let (top, life) = (g.state.rules.libraries[&PlayerId(1)][0], g.life(0));
            assert_eq!(Driver::request(&mut g, q).reason, Reason::Priority);
            let h1 = Some(Zone::Hand { owner: PlayerId(1) });
            assert_eq!(g.zone(g.object_id(top).unwrap()), h1);
            assert_eq!(g.life(0), plus(&life, if matches { 11 } else { 0 }));
            assert_recoverable((&g).into());
            g.state_digest().unwrap()
        });
        assert_eq!(digs[0], digs[1]);
    }
}

fn twice_voted(answered: usize) -> Game {
    let raw = r#"{"op":"kernel","node":{"choose":{"var":0,"chooser":{"by":"vote","starting":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"domain":{"domain":"words","words":["death","torture"]},"body":{"choose":{"var":1,"chooser":{"by":"vote","starting":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"domain":{"domain":"words","words":["death","torture"]},"body":{"choose":{"var":3,"chooser":{"by":"decision","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"domain":{"domain":"objects","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]},"minimum":{"amount":"fixed","value":"1"},"maximum":{"amount":"fixed","value":"1"}},"body":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"sum","terms":[{"amount":"votes","var":0,"word":0},{"amount":"votes","var":1,"word":0}]}}}}}}}}},"source_block":0}"#;
    let mut g = cast_edict(edict_prep(|_, p| p.instructions = vec![j(raw)]));
    let vote = Reason::ChooseValue {
        kind: ValueKind::Vote,
    };
    for _ in 0..answered {
        let d = g.req();
        assert_eq!(d.reason, vote);
        g.reply(&d, pass_pick());
    }
    assert_eq!(g.req().reason == vote, answered < 8);
    g.validate_state().unwrap();
    g
}

pub(crate) fn suspended_votes() -> [Game; 2] {
    [twice_voted(1), twice_voted(8)]
}
