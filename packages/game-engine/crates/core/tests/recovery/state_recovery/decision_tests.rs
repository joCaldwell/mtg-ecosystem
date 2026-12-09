//! CR 118.12: decision records survive recovery, depart-to-unable, and reject tampered/illegal reads.
use super::*;
use mtg_contracts::kir::{Context, KirError, Node, StepDecision as SD};

fn prep_spell(node: Node, hand: &[&str]) -> Prepared {
    let cat = edit_def(FixtureCatalog::Witness, "Unsummon", |s| {
        let p = s.spell.as_mut().unwrap();
        p.targets.clear();
        kir_check(
            &node,
            Context::Spell,
            FunctioningZone::Stack,
            &p.targets,
            None,
        )
        .unwrap();
        p.instructions = vec![Instruction::Kernel {
            node,
            source_block: 0,
        }];
    });
    let mut b = Board::from_catalog(cat, "dec")
        .hand(0, "Unsummon")
        .battlefield(0, "Island");
    for n in hand {
        b = b.hand(0, n);
    }
    b.libraries("Forest", 4).prepare()
}
fn start(p: Prepared) -> Game {
    let mut g = Game::new(p);
    g.play_spell(0).pay(&[1]).to_priority();
    pass_round(&mut g);
    g
}
fn count_zone(g: &Game, z: Zone) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == z)
        .count()
}
fn decs(v: &mut serde_json::Value) -> Option<&mut serde_json::Value> {
    match v {
        serde_json::Value::Object(m) => {
            if m.contains_key("decisions") {
                m.get_mut("decisions")
            } else {
                m.values_mut().find_map(decs)
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().find_map(decs),
        _ => None,
    }
}

#[test]
fn a_decision_recovers_and_a_tampered_record_is_rejected() {
    let raw = r#"{"seq":[{"optional":{"chooser":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"node":{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"1"}}}}},{"optional":{"chooser":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"node":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"1"}}}}},{"if":{"condition":{"cond":"decision","step":0,"is":"accepted"},"then":{"do":{"verb":"discard","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"1"},"random":false}}}}]}"#;
    let mut orig = start(prep_spell(j(raw), &["Sol Ring", "Darksteel Relic"]));
    assert_eq!(orig.req().reason, Reason::OptionalEffect);
    pick_flag(&mut orig, Flag::Accept);
    assert_eq!(orig.req().reason, Reason::OptionalEffect);
    orig.validate_state().unwrap();

    let frames = serde_json::to_value(&orig.state.rules.frames).unwrap();
    let mut saved = frames.clone();
    let exp_d = Some(serde_json::json!([[[[0], []], "accepted"]]));
    assert_eq!(decs(&mut saved).cloned(), exp_d);
    for (step, exp) in [
        (2, "not name a decision step"),
        (1, "does not precede current work"),
    ] {
        let mut ch = frames.clone();
        decs(&mut ch).unwrap()[0][0][0] = serde_json::json!([step]);
        let mut g = orig.fork();
        g.state.rules.frames = jval(ch);
        assert!(g.validate_state().unwrap_err().contains(exp));
    }
    let mut dup = frames;
    let rows = decs(&mut dup).unwrap();
    let row = rows[0].clone();
    rows.as_array_mut().unwrap().push(row);
    assert!(serde_json::from_value::<Vec<Frame>>(dup).is_err());

    let p = orig.prepared.as_ref().clone();
    let mut rest = Game::restore(p, &orig.snapshot().unwrap()).unwrap();
    let hand = Zone::Hand { owner: PlayerId(0) };
    for g in [&mut orig, &mut rest] {
        let (held, mut asked) = (count_zone(g, hand), 0);
        loop {
            let d = g.req();
            let a = match d.reason {
                Reason::Priority => break,
                Reason::OptionalEffect => {
                    asked += 1;
                    d.select(Candidate::Flag {
                        flag: Flag::Decline,
                    })
                }
                _ => d.pick_object(d.objects_offered()[0]),
            };
            g.reply(&d, a);
            g.validate_state().unwrap();
        }
        assert_eq!((asked, count_zone(g, hand)), (1, held - 1));
    }
    assert_eq!(orig.snapshot().unwrap(), rest.snapshot().unwrap());
}

#[test]
fn another_players_decision_and_their_departure_records_cannot() {
    let opt = r#"{"optional":{"chooser":{"player":"is","who":{"ref":"event_player","role":"active_player"}},"node":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"event_player","role":"active_player"}},"amount":{"amount":"fixed","value":"1"}}}}}"#;
    let sac = r#"{"if_pays":{"payer":{"player":"is","who":{"ref":"event_player","role":"active_player"}},"payment":{"term":"object","cost":{"subject":"chosen","action":"sacrifice","filter":[{"atom":"type","kind":"creature"}],"count":1,"another":false}},"required":true,"node":{"seq":[]}}}"#;
    let cond_s = r#"{"event":{"pattern":{"event":"step_begins","step":"beginning_of_combat","active":{"player":"opponents_of","of":{"player":"is","who":{"ref":"controller","role":"ability_controller"}}}}}}"#;
    let isa: &[&str] = &["Isamaru, Hound of Konda"];
    let cases: [(&str, &[&str], bool, SD); 6] = [
        (opt, &[], true, SD::Accepted),
        (opt, &[], false, SD::Declined),
        (opt, &[], true, SD::Unable),
        (sac, isa, true, SD::Accepted),
        (sac, &[], true, SD::Unable),
        (sac, isa, true, SD::Unable),
    ];
    for (idx, (dec, bf, accept, exp)) in cases.into_iter().enumerate() {
        let optional = dec == opt;
        let node_s = format!(
            r#"{{"seq":[{dec},{{"if":{{"condition":{{"cond":"decision","step":0,"is":"accepted"}},"then":{{"do":{{"verb":"gain_life","player":{{"player":"is","who":{{"ref":"controller","role":"ability_controller"}}}},"amount":{{"amount":"fixed","value":"1"}}}}}}}}}},{{"if":{{"condition":{{"cond":"not","condition":{{"cond":"decision","step":0,"is":"accepted"}}}},"then":{{"do":{{"verb":"gain_life","player":{{"player":"is","who":{{"ref":"controller","role":"ability_controller"}}}},"amount":{{"amount":"fixed","value":"10"}}}}}}}}}},{{"if":{{"condition":{{"cond":"decision","step":0,"is":"unable"}},"then":{{"do":{{"verb":"gain_life","player":{{"player":"is","who":{{"ref":"controller","role":"ability_controller"}}}},"amount":{{"amount":"fixed","value":"100"}}}}}}}}}}]}}"#
        );
        let (node, cond): (Node, TriggerCondition) = (j(&node_s), j(cond_s));
        let fz = FunctioningZone::Battlefield;
        kir_check(&node, Context::Triggered, fz, &[], Some(&cond)).unwrap();
        let trig_s = format!(
            r#"{{"functioning_zone":"battlefield","condition":{cond_s},"program":{{"timing":"instant","functioning_zone":"stack","targets":[],"resolution":"instructions","instructions":[{{"op":"kernel","source_block":0,"node":{node_s}}}]}}}}"#
        );
        let cat = edit_def(FixtureCatalog::Action, "Grizzly Bears", |b| {
            b.triggered.push(j(&trig_s))
        });
        let b0 = Board::new(cat, "dec-ev").step(TurnStep::PrecombatMain);
        let mut bd = b0.permanent_or_hand("Grizzly Bears", 0, 0, false);
        for n in bf {
            bd = bd.permanent_or_hand(n, 1, 1, false);
        }
        let mut g = Game::new(bd.libraries("Forest", 4).prepare());
        while g.state.rules.stack.is_empty() {
            let d = g.req();
            let a = match d.reason {
                Reason::Attackers => d.attack(vec![]),
                Reason::Priority => d.pass(),
                r => panic!("{r:?}"),
            };
            g.reply(&d, a);
        }
        assert_eq!(g.state.rules.active, Some(PlayerId(1)));
        let departs = exp == SD::Unable && (optional || !bf.is_empty());
        if departs {
            g.concede(PlayerId(1)).unwrap();
            g.validate_state().unwrap();
        }
        let before = g.life(0);
        loop {
            let d = g.req();
            let a = match d.reason {
                Reason::Priority if g.state.rules.stack.is_empty() => break,
                Reason::Priority => d.pass(),
                Reason::OptionalEffect => {
                    assert_eq!(d.player, PlayerId(1), "case {idx}");
                    d.select(Candidate::Flag {
                        flag: if accept { Flag::Accept } else { Flag::Decline },
                    })
                }
                _ => d.pick_object(d.objects_offered()[0]),
            };
            g.reply(&d, a);
            g.validate_state().unwrap();
        }
        let delta = match exp {
            SD::Accepted => 1,
            SD::Declined => 10,
            SD::Unable => 110,
        };
        assert_eq!(g.life(0), plus(&before, delta), "case {idx}: {exp:?}");
        if !departs && !optional {
            assert_eq!(
                count_zone(&g, Zone::Graveyard { owner: PlayerId(1) }),
                bf.len()
            );
        }
        assert_recoverable((&g).into());
    }
}

#[test]
fn reads_of_a_wrapped_step_or_across_a_loop_fault() {
    let b0 = r#"{"seq":[{"optional":{"chooser":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"node":{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"1"}}}}},{"if":{"condition":{"cond":"decision","step":0,"is":"accepted"},"then":{"seq":[{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"10"}}},{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"100"}}}]}}},{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"var","of":{"ref":"step_result","step":1,"role":"amount"}}}}]}"#;
    let b1 = r#"{"seq":[{"optional":{"chooser":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"node":{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"1"}}}}},{"for_each":{"var":0,"over":{"over":"players","players":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"body":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"var","of":{"ref":"step_result","step":0,"role":"amount"}}}}}}]}"#;
    let ok = r#"{"seq":[{"optional":{"chooser":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"node":{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"1"}}}}},{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"1"}}}]}"#;
    for (bad, reason) in [
        (b0, "missing step producer"),
        (b1, "step result outside sequence"),
    ] {
        let node: Node = j(bad);
        let r = kir_check(&node, Context::Spell, FunctioningZone::Stack, &[], None);
        assert!(matches!(r, Err(KirError::Scope(_))));
        let mut prep = prep_spell(j(ok), &[]);
        let cat = Arc::make_mut(&mut prep.catalog);
        let d = cat
            .definitions
            .iter_mut()
            .find(|d| d.name == "Unsummon")
            .unwrap();
        d.spell.as_mut().unwrap().instructions = vec![Instruction::Kernel {
            node,
            source_block: 0,
        }];
        prep.catalog_digest = digest(cat).unwrap();
        let mut g = start(prep);
        pick_flag(&mut g, Flag::Accept);
        let fault = (0..256).find_map(|_| match g.advance(Budget::new(1)) {
            Advance::Fault(f) => Some(f),
            Advance::Suspended { .. } => None,
            o => panic!("{o:?}"),
        });
        assert!(
            fault.as_deref().is_some_and(|f| f.contains(reason)),
            "{fault:?}"
        );
    }
}
