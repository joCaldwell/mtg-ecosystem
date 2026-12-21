use super::*;
use mtg_compiler::compile_frozen_witness as compile_fixture;
use mtg_core::{Budget, Game, QueryResult, QueryValue};

macro_rules! c {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}
fn j<T: serde::de::DeserializeOwned>(s: &str) -> T {
    serde_json::from_str(s).unwrap()
}
fn lower(raw: &str) -> mtg_contracts::Definition {
    match compile_fixture(mtg_compiler::fixtures::CURRENT_HEADER, raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        _ => panic!("lower"),
    }
}
fn cat_with(profile: &str, raws: &[&str]) -> Catalog {
    let mut c = mtg_compiler::catalog::embedded_catalog(profile).unwrap();
    raws.iter()
        .for_each(|r| insert_mana_fixture(&mut c, lower(r)));
    c
}
fn strat(c: &Catalog) -> Strategy<'_> {
    Strategy::new(c, Policy::Develop, [0; 4])
}
fn obs(view: PermittedView, decision: Option<Decision<Viewer>>) -> Observation {
    Observation {
        observation_version: mtg_core::formats::OBSERVATION_VERSION,
        decision_context: None,
        decision,
        view,
    }
}
fn prio(v: &PermittedView, acts: Vec<Action<Viewer>>) -> Observation {
    let mut d: Decision<Viewer> = j(
        r#"{"token":"p","player":3,"reason":{"reason":"priority"},"candidates":[],"shape":{"shape":"pick","slots":[{"role":{"role":"choice"},"subject":null,"allowed":[],"min":1,"max":1,"repeat":false}],"rules":[]}}"#,
    );
    d.candidates = acts
        .into_iter()
        .map(|action| Candidate::Action { action })
        .collect();
    if let Shape::Pick { slots, .. } = &mut d.shape {
        slots[0].allowed = (0..d.candidates.len() as u32).collect();
    }
    obs(v.clone(), Some(d))
}
fn named(c: &Catalog, name: &str, h: &str, owner: u8) -> VisibleObject {
    let mut o = visible_card(c, name, owner, Zone::Battlefield);
    o.handle = ObjectHandle(h.into());
    o
}

#[test]
fn priority_split_flash_legends_and_life_payment() {
    let c = cat_with("match", &[c!("fcdeb83f-531c-4087-9254-7f19eb065f00")]);
    let mut v = empty_policy_view();
    let (seat, hand) = (v.viewer, Zone::Hand { owner: v.viewer });
    (v.active, v.turn.step) = (Some(seat), TurnStep::PrecombatMain);
    let mut sp = visible_card(&c, "Assault", seat.0, hand);
    let pr = c.definition_by_oracle_id(&sp.oracle_id).unwrap();
    sp.characteristics = Some(pr.card_characteristics().into_owned());
    sp.faces = Some(j(&format!(
        r#"{{"layout":"split","front_name":"{}","back_name":"{}","active_face":null}}"#,
        pr.name,
        pr.back_face.as_ref().unwrap().name
    )));
    let land = visible_card(&c, "Forest", seat.0, hand);
    let (play, front, back) = (
        Action::PlayLand {
            object: land.handle.clone(),
        },
        Action::Cast {
            card: sp.handle.clone(),
        },
        Action::CastBackFace {
            card: sp.handle.clone(),
        },
    );
    v.objects.extend([sp, land]);
    v.players[3]
        .mana
        .extend([(Color::R, 3.into()), (Color::G, 1.into())]);
    let mut o = prio(&v, vec![play.clone(), front.clone(), back.clone()]);
    let mut pol = strat(&c);
    assert_eq!(pol.priority(&o).unwrap(), play);
    o.view.turn.lands_played = 1;
    assert_eq!(pol.priority(&o).unwrap(), front);
    pol.memory.payment.abandoned(seat);
    assert_eq!(pol.priority(&o).unwrap(), back);
    pol.memory.payment.abandoned(seat);
    assert_eq!(pol.priority(&o).unwrap(), Action::Pass);

    let mut wc = cat_with("witness", &[c!("1ff62220-be95-4901-b8d8-812b9a1a1b0a")]);
    let b = wc
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    b.keywords.push(mtg_contracts::KeywordAbility::Flash);
    b.spell.as_mut().unwrap().timing = mtg_contracts::SpellTiming::Instant;
    b.characteristics.mana_cost = ManaCost {
        generic: 0.into(),
        colored: vec![],
    };
    b.capabilities = b.requirements();
    let mut fv = empty_policy_view();
    (fv.active, fv.turn.step) = (Some(PlayerId(0)), TurnStep::End);
    fv.objects = vec![visible_card(&wc, "Grizzly Bears", 3, hand)];
    let cast = Action::Cast {
        card: ObjectHandle("Grizzly Bears".into()),
    };
    assert_eq!(strat(&wc).priority(&obs(fv.clone(), None)).unwrap(), cast);
    wc.definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap()
        .keywords
        .clear();
    assert_eq!(strat(&wc).priority(&obs(fv, None)).unwrap(), Action::Pass);

    let ld: Decision<Viewer> = j(
        r#"{"token":"l","player":3,"reason":{"reason":"legend_rule","previous":[]},"candidates":[{"candidate":"object","object":"one"},{"candidate":"object","object":"two"}],"shape":{"shape":"pick","slots":[{"role":{"role":"choice"},"subject":null,"allowed":[0,1],"min":1,"max":1,"repeat":false}],"rules":[]}}"#,
    );
    assert_eq!(
        strat(&wc)
            .choose(&obs(empty_policy_view(), Some(ld)))
            .unwrap(),
        Answer::Pick {
            picks: vec![vec![1]]
        }
    );

    let mut gv = empty_policy_view();
    (gv.active, gv.turn.step, gv.turn.lands_played) = (Some(seat), TurnStep::PrecombatMain, 1);
    gv.players[3].library_count = 10;
    gv.players[3].mana.insert(Color::B, 1.into());
    gv.objects = vec![visible_card(&wc, "Greed", 3, Zone::Battlefield)];
    let ab = ActivatedAbilityIdentity::Printed { index: 0 };
    let act = Action::ActivateAbility {
        object: ObjectHandle("Greed".into()),
        ability: ab,
    };
    assert_eq!(
        strat(&wc)
            .priority(&prio(&gv, vec![Action::Pass, act.clone()]))
            .unwrap(),
        act
    );
    gv.players[3].life = 1.into();
    assert_eq!(
        strat(&wc)
            .priority(&prio(&gv, vec![Action::Pass, act]))
            .unwrap(),
        Action::Pass
    );
}

#[test]
fn targets_optional_ward_filters_blocks_and_produced_mana() {
    let mut c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mut v = empty_policy_view();
    v.stack.push(j(r#"{"handle":"Lightning Bolt","spell":"Lightning Bolt","controller":3,"cast_complete":true,"targets":[{"announced":"gone","current":null},{"announced":"Storm Crow","current":"Storm Crow"}]}"#));
    v.objects = vec![
        visible_card(&c, "Storm Crow", 0, Zone::Battlefield),
        visible_card(&c, "Lightning Bolt", 3, Zone::Stack),
    ];
    let p = c
        .definitions
        .iter_mut()
        .find(|d| d.name == "Lightning Bolt")
        .unwrap()
        .spell
        .as_mut()
        .unwrap();
    let opt = j(
        r#"{"optional":{"chooser":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"node":{"do":{"verb":"destroy","what":{"set":"one","object":{"ref":"target","slot":1}}}}}}"#,
    );
    p.instructions = vec![
        I::pump(kir::SetExpr::target(0), 1.into(), 1.into(), 0),
        I::Kernel {
            node: opt,
            source_block: 0,
        },
    ];
    assert!(strat(&c).optional_effect(&v, None));

    let p = c
        .definitions
        .iter_mut()
        .find(|d| d.name == "Lightning Bolt")
        .unwrap()
        .spell
        .as_mut()
        .unwrap();
    p.instructions = [0, 1].map(|s| I::act(j(&format!(r#"{{"verb":"damage","source":{{"ref":"source"}},"hits":[{{"to":[{{"to":"ref","who":{{"ref":"target","slot":{s}}}}}],"amount":{{"amount":"fixed","value":"3"}}}}]}}"#)), 0)).into();
    let mut t1 = p.targets[0].clone();
    (t1.slot, t1.selection_id) = (1, "second".into());
    p.targets.push(t1);
    let mut td: Decision<Viewer> = j(
        r#"{"token":"t","player":3,"reason":{"reason":"targets","specs":[]},"candidates":[{"candidate":"player","player":0},{"candidate":"player","player":1}],"shape":{"shape":"pick","slots":[{"role":{"role":"target","spec":0},"subject":null,"allowed":[0,1],"min":1,"max":1,"repeat":false},{"role":{"role":"target","spec":1},"subject":null,"allowed":[0,1],"min":1,"max":1,"repeat":false}],"rules":[{"rule":"distinct","slots":[0,1]}]}}"#,
    );
    td.reason = Reason::Targets {
        specs: p.targets.clone(),
    };
    assert!(
        matches!(strat(&c).choose(&obs(v, Some(td))).unwrap(), Answer::Pick { picks } if picks.len() == 2 && picks[0] != picks[1])
    );

    let wc = cat_with(
        "match",
        &[
            c!("b68cf4e6-205e-40b6-b28b-f4b7d8af7017"),
            c!("50c477c1-8457-40f6-bba9-1a4ba0862178"),
        ],
    );
    for (name, lands, life, paid) in [
        ("Tomakul Honor Guard", 2, 40, true),
        ("Tomakul Honor Guard", 1, 40, false),
        ("Owlin Shieldmage", 0, 6, true),
        ("Owlin Shieldmage", 0, 5, false),
    ] {
        let mut v = empty_policy_view();
        let def = wc.definitions.iter().find(|d| d.name == name).unwrap();
        let idx = def
            .triggered
            .iter()
            .position(|t| {
                matches!(
                    t.condition.event(),
                    Some(kir::EventPattern::BecomesTarget { .. })
                )
            })
            .unwrap();
        let js = format!(
            r#"{{"handle":"ward","controller":0,"cast_complete":true,"targets":[],"triggered":{{"handle":"ward","source":{{"announced":"{name}","current":"{name}"}},"oracle_id":"{}","ability":{{"origin":"intrinsic","index":{idx}}}}}}}"#,
            def.oracle_id
        );
        v.stack.push(j(&js));
        v.objects
            .push(visible_card(&wc, name, 0, Zone::Battlefield));
        v.objects
            .extend((0..lands).map(|n| named(&wc, "Forest", &format!("l{n}"), 3)));
        v.players[3].life = life.into();
        assert_eq!(strat(&wc).optional_effect(&v, None), paid);
    }

    let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mut v = empty_policy_view();
    let (sm, lg) = (
        named(&c, "Storm Crow", "s", 0),
        named(&c, "Colossal Dreadmaw", "l", 0),
    );
    let mut cl = named(&c, "Storm Crow", "cl", 0);
    cl.characteristics.as_mut().unwrap().additional_types = vec![CardKind::Land];
    let mut ph = named(&c, "Colossal Dreadmaw", "ph", 0);
    ph.phased_out = true;
    v.objects = vec![sm.clone(), lg.clone(), cl.clone(), ph.clone()];
    let s = strat(&c);
    let strong: TargetSpec = j(
        r#"{"slot":0,"selection_id":"line:0:0","chooser":"controller","stage":"announcement","domain":"battlefield_permanent","filter":{"types":["creature"],"non_types":[],"non_colors":[],"opponent":true,"tapped":false,"power":{"comparison":"at_least","value":"4"}}}"#,
    );
    assert!(
        s.object_matches(&v, &lg, &strong, false)
            && !s.object_matches(&v, &sm, &strong, false)
            && !s.object_matches(&v, &ph, &strong, true)
    );
    let (nl, cr) = (
        SetExpr::battlefield(kir::Pred::nonland_permanents()),
        SetExpr::battlefield(kir::Pred::creatures()),
    );
    assert!(
        s.in_kernel_set(&v, &sm, &nl)
            && !s.in_kernel_set(&v, &cl, &nl)
            && !s.in_kernel_set(&v, &ph, &nl)
    );
    assert!(s.in_kernel_set(&v, &cl, &cr) && !s.in_kernel_set(&v, &ph, &cr));

    v.objects = vec![
        named(&c, "Grizzly Bears", "a", 0),
        named(&c, "Colossal Dreadmaw", "b", 3),
        named(&c, "Colossal Dreadmaw", "c", 3),
    ];
    let mut bd: Decision<Viewer> = j(
        r#"{"token":"b","player":3,"reason":{"reason":"blockers"},"candidates":[{"candidate":"object","object":"a"},{"candidate":"object","object":"b"},{"candidate":"object","object":"c"}],"shape":{"shape":"pick","slots":[{"role":{"role":"block_with"},"subject":1,"allowed":[0],"min":0,"max":1,"repeat":false},{"role":{"role":"block_with"},"subject":2,"allowed":[0],"min":0,"max":1,"repeat":false}],"rules":[]}}"#,
    );
    let min_b = |count| JointRule::PickedAtLeast {
        candidates: vec![0],
        count,
    };
    let max_1 = JointRule::PickedAtMost {
        candidates: vec![0],
        count: 1,
    };
    for (rs, ok) in [(vec![min_b(2)], true), (vec![min_b(2), max_1], false)] {
        if let Shape::Pick { rules, .. } = &mut bd.shape {
            *rules = rs;
        }
        let ans = strat(&c).choose(&obs(v.clone(), Some(bd.clone()))).unwrap();
        bd.shape.check(&ans).unwrap();
        assert_eq!(
            matches!(ans, Answer::Pick { picks } if picks.iter().any(|p| !p.is_empty())),
            ok
        );
    }

    use mtg_core::testkit::{Board, CardId, Driver, FixtureCatalog, TurnStep};
    let mut cat = FixtureCatalog::Witness.get().clone();
    insert_mana_fixture(&mut cat, lower(c!("97159138-c34b-416e-b079-5c952383a243")));
    insert_mana_fixture(&mut cat, lower(c!("046f5783-cc7b-416a-8cf6-2bcef9c2cc1a")));
    let board = Board::new(cat.clone(), "mana-policy-produced-type")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Simic Growth Chamber", 0, 0, false)
        .permanent_or_hand("Mana Flare", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .libraries("Forest", 4);
    let mut game = Game::new(board.prepare());
    Driver::cast(&mut game, CardId(2));
    let mut pol = strat(&cat);
    let mut step = || {
        let req = Driver::request(&mut game, 1);
        let QueryResult::Complete(QueryValue::Observation(o)) =
            game.observe(req.player, Budget::unlimited())
        else {
            panic!()
        };
        let ans = pol.choose_with_game(&o, &game).unwrap();
        game.respond(req.player, req.id, ans.clone()).unwrap();
        (req.reason, ans)
    };
    use PayAnswer::*;
    let seq = [step(), step(), step(), step()];
    assert!(
        matches!(
            seq[0].1,
            Answer::Pay {
                pay: Activate { .. }
            }
        ) && matches!(seq[1], (Reason::ManaColor { .. }, Answer::Pick { .. }))
    );
    assert!(
        matches!(seq[2].1, Answer::Pay { pay: Finish { .. } })
            && matches!(seq[3].1, Answer::Pay { pay: Spend { .. } })
    );
    assert!(
        Driver::request(&mut game, 1).reason == Reason::Priority
            && game.state.rules.stack.len() == 1
    );
}
